//! `coverly dedupe`: find the same game stored more than once inside one
//! system and show which copy stays and where the others would go
//! (duplicates spec §14). A dry run unless `--apply`, whatever the "dry
//! run by default" setting says: then the extra copies are set aside in
//! the quarantine (`_Duplicados/` inside the library, or `--quarantine
//! DIR`) or sent to the Trash (`--trash`), journaled so `coverly undo`
//! puts them back. A paused job (exit 5) continues with `--resume JOB`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, BufWriter, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use clap::{Args, ValueEnum};
use coverly_core::archive::{Limits, ToolsOnDemand};
use coverly_core::cache::{Cache, CACHE_FILE};
use coverly_core::dedupe::apply::{
    apply_dedupe, load_dedupe_plan, resume_dedupe, DedupeApplyEnv, DedupeApplyNote,
    DedupeItemStatus, DedupeReport, DedupeSkip, DestLimit,
};
use coverly_core::dedupe::archive::ArchiveEntryListing;
use coverly_core::dedupe::disc::ReaderDiscProbe;
use coverly_core::dedupe::keys::DiskBytes;
use coverly_core::dedupe::DedupeEnv;
use coverly_core::dedupe::{
    plan_dedupe, plan_dedupe_locations, set_aside_rels, split_by_location, DedupeDecisions,
    DedupeError, DedupeOptions, DedupePart, DedupePhase, DedupePlan, DedupeProgress, DupGroup,
    GroupAction, GroupBasis, KeepReason, Member, PlanLocation, QuarantineChoice, Relation,
    ReportWhy, TravelKind,
};
use coverly_core::identify::dat::{DatStore, DATABASE_BASE};
use coverly_core::library::job_disks::dedupe_disks;
use coverly_core::net::{PoliteHttp, UreqHttp};
use coverly_core::organize::apply::ApplyError;
use coverly_core::paths::AppDirs;
use coverly_core::profiles::{fit_art, fit_to_root, Profile};
use coverly_core::scan::{scan_library, LibraryScan, ScanOptions};
use coverly_core::settings::{DedupeLevel, ExternalTools, KeepRule, RuleToggle};
use coverly_core::systems::SystemDb;
use coverly_core::volumes::OsVolumeResolver;
use coverly_core::write::trash::process_trash;
use coverly_core::write::{new_group_id, JournalTag, LocationTag};

use crate::profile::{check_root, choose_profile};
use crate::{print_stdout, table, Failure};

#[derive(Debug, Args)]
pub struct DedupeArgs {
    /// Library root (e.g. the SD card), the folder holding `ROMS`, `Roms`…
    #[arg(required_unless_present = "library", conflicts_with = "library")]
    root: Option<PathBuf>,
    /// Every connected location of the library instead of a folder.
    #[arg(long)]
    library: bool,
    /// With --library: the library database folder (default: the app's).
    #[arg(long, value_name = "DIR", requires = "library")]
    library_dir: Option<PathBuf>,
    /// Layout profile id (see `coverly profiles`), or `auto` to detect it
    /// (default: the `default_profile` setting, else `auto`).
    #[arg(long, value_name = "ID|auto")]
    profile: Option<String>,
    /// Only these systems: ids or folder names, comma-separated (see
    /// `coverly systems`).
    #[arg(long, value_name = "SYSTEMS", value_delimiter = ',')]
    system: Vec<String>,
    /// Levels to look for, comma-separated (default: the duplicates
    /// setting). `version` acts only with --one-game-one-rom.
    #[arg(long, value_enum, value_delimiter = ',')]
    level: Vec<LevelArg>,
    /// Also set aside other versions of a game (1G1R).
    #[arg(long)]
    one_game_one_rom: bool,
    /// Keeper rules in the order they are weighed, comma-separated; the
    /// rules not listed are off (has_save, played, in_library, verified,
    /// retail, region, revision, container, cover, catalogue_name).
    #[arg(long, value_name = "RULES", value_delimiter = ',')]
    keep_rules: Vec<String>,
    /// This copy stays, whatever the rules say. Repeatable.
    #[arg(long = "keep", value_name = "PATH")]
    keep: Vec<PathBuf>,
    /// Forget the keepers you chose in earlier runs.
    #[arg(long)]
    reset_choices: bool,
    /// Cached catalogues only: no download.
    #[arg(long)]
    offline: bool,
    /// Never run unrar, 7-Zip or bsdtar: RAR archives (and 7z coders the
    /// built-in reader lacks) are not read inside.
    #[arg(long)]
    no_external_tools: bool,
    /// Show the plan only (the default, whatever the "dry run by default"
    /// setting says).
    #[arg(long, conflicts_with = "apply")]
    dry_run: bool,
    /// Set the extra copies aside: into the quarantine (`_Duplicados/`
    /// inside the library unless --quarantine), or the Trash with --trash.
    /// Undo with `coverly undo`.
    #[arg(long)]
    apply: bool,
    /// Set the extra copies aside in this folder instead (anywhere but
    /// inside a system folder).
    #[arg(long, value_name = "DIR", conflicts_with = "trash")]
    quarantine: Option<PathBuf>,
    /// Send the extra copies to the Trash instead of the quarantine.
    #[arg(long)]
    trash: bool,
    /// Continue a paused or interrupted duplicates job from its saved plan
    /// (the options that shape a plan are refused).
    #[arg(
        long,
        value_name = "JOB_ID",
        conflicts_with_all = [
            "dry_run", "quarantine", "trash", "system", "level", "one_game_one_rom",
            "keep_rules", "keep", "reset_choices",
        ]
    )]
    resume: Option<String>,
    /// Output format.
    #[arg(long, value_enum, default_value_t = ReportArg::Table)]
    report: ReportArg,
    /// Write the report to this file instead of stdout.
    #[arg(long, value_name = "FILE")]
    output: Option<PathBuf>,
    /// Data folder (job journals; default: the backup location setting,
    /// else the app data folder).
    #[arg(long, value_name = "DIR")]
    data_dir: Option<PathBuf>,
    /// Cache folder (catalogues, content keys, remembered choices).
    #[arg(long, value_name = "DIR")]
    cache_dir: Option<PathBuf>,
    #[arg(long, hide = true)]
    database_url: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum LevelArg {
    Exact,
    Format,
    Version,
}

impl From<LevelArg> for DedupeLevel {
    fn from(l: LevelArg) -> DedupeLevel {
        match l {
            LevelArg::Exact => DedupeLevel::Exact,
            LevelArg::Format => DedupeLevel::Format,
            LevelArg::Version => DedupeLevel::Version,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum ReportArg {
    Table,
    Json,
}

fn fail(e: impl std::fmt::Display) -> Failure {
    Failure {
        code: 1,
        message: e.to_string(),
    }
}

/// The rule spelled `name` (`has_save`, `cover`…), as in the settings.
fn parse_rule(name: &str) -> Option<KeepRule> {
    let name = name.trim().to_ascii_lowercase().replace('-', "_");
    serde_json::from_value(serde_json::Value::String(name)).ok()
}

fn rule_names() -> String {
    KeepRule::ALL
        .iter()
        .filter_map(|r| serde_json::to_value(r).ok())
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `--keep-rules`: the listed rules on, in order, then the others off.
fn keep_rules(names: &[String]) -> Result<Vec<RuleToggle>, Failure> {
    let mut out: Vec<RuleToggle> = Vec::with_capacity(KeepRule::ALL.len());
    for name in names.iter().filter(|n| !n.trim().is_empty()) {
        let rule = parse_rule(name).ok_or_else(|| {
            Failure::usage(format!(
                "unknown keep rule `{name}`; expected some of: {}",
                rule_names()
            ))
        })?;
        if out.iter().any(|t| t.rule == rule) {
            return Err(Failure::usage(format!(
                "keep rule `{name}` is listed twice"
            )));
        }
        out.push(RuleToggle { rule, on: true });
    }
    for rule in KeepRule::ALL {
        if !out.iter().any(|t| t.rule == rule) {
            out.push(RuleToggle { rule, on: false });
        }
    }
    Ok(out)
}

/// `--system`: system ids, or folder names the system list knows.
fn system_ids(
    names: &[String],
    db: &SystemDb,
    profile: &Profile,
) -> Result<Option<Vec<String>>, Failure> {
    if names.is_empty() {
        return Ok(None);
    }
    let mut ids = Vec::new();
    for name in names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
        let lower = name.to_ascii_lowercase();
        let id = db
            .get(&lower)
            .or_else(|| db.resolve_folder_in(Some(profile), name))
            .map(|s| s.id.clone())
            .ok_or_else(|| {
                Failure::usage(format!(
                    "unknown system `{name}` in --system (see `coverly systems`)"
                ))
            })?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(Some(ids))
}

/// A `--keep` path as the plan spells paths: absolute, tried from the
/// working directory, then the library root, then its ROMs folder.
fn keep_path(path: &Path, root: &Path, roms_root: &str) -> io::Result<PathBuf> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    let from_cwd = std::path::absolute(path)?;
    let candidates = [
        from_cwd.clone(),
        root.join(path),
        root.join(roms_root).join(path),
    ];
    Ok(candidates
        .into_iter()
        .find(|p| p.exists())
        .unwrap_or(from_cwd))
}

/// Prints `fingerprints 40/631` lines to stderr, only when it is a
/// terminal: phase starts, ends and every 25th step.
fn progress_line(p: &DedupeProgress) {
    if !(p.done == 0 || p.done == p.total || p.done.is_multiple_of(25)) {
        return;
    }
    let phase = match p.phase {
        DedupePhase::Listing => "listing",
        DedupePhase::Sizes => "sizes",
        DedupePhase::Fingerprints => "fingerprints",
        DedupePhase::Serials => "serials",
        DedupePhase::Catalogues => "catalogues",
        _ => "planning",
    };
    if p.total == 0 {
        eprintln!("{phase}");
    } else {
        eprintln!("{phase} {}/{}", p.done, p.total);
    }
}

/// How the report was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    DryRun,
    Apply,
    Resume,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::DryRun => "dry-run",
            Mode::Apply => "apply",
            Mode::Resume => "resume",
        }
    }
}

/// The app folders, created, and the cache opened in them.
fn open_dirs(
    args: &DedupeArgs,
    s: &coverly_core::settings::Settings,
) -> Result<(AppDirs, Cache), Failure> {
    let data = crate::settings::data_dir(args.data_dir.as_deref(), s);
    let dirs = AppDirs::resolve(args.cache_dir.as_deref(), data.as_deref()).ok_or_else(|| {
        fail("cannot find the app cache/data folders; pass --cache-dir and --data-dir")
    })?;
    std::fs::create_dir_all(&dirs.cache).map_err(|e| {
        fail(format!(
            "cannot create the cache folder {}: {e}",
            dirs.cache.display()
        ))
    })?;
    let cache = Cache::open(&dirs.cache.join(CACHE_FILE)).map_err(fail)?;
    Ok((dirs, cache))
}

/// A quarantine inside a system folder is bad usage (exit 2); anything
/// else the planner refuses is an error (exit 1).
fn plan_failure(e: DedupeError) -> Failure {
    match e {
        DedupeError::QuarantineInSystemFolder(_) => Failure::usage(e.to_string()),
        e => fail(e),
    }
}

/// Not enough space names both numbers; a missing plan or a journal
/// error is a job error (exit 1).
fn apply_failure(e: ApplyError, plan: Option<&DedupePlan>) -> Failure {
    match (&e, plan) {
        (ApplyError::NoSpace { needed, free }, Some(plan)) => fail(format!(
            "not enough space in {}: {needed} bytes needed, {free} free; nothing was written",
            plan.quarantine.display()
        )),
        (ApplyError::Dedupe(DedupeError::QuarantineInSystemFolder(_)), _) => {
            Failure::usage(e.to_string())
        }
        _ => fail(e),
    }
}

/// Prints `setting aside 3/10` lines to stderr, only when it is a
/// terminal: the start, the end and every 25th copy.
fn apply_progress_line(done: usize, total: usize) {
    if done == 0 || done == total || done.is_multiple_of(25) {
        eprintln!("setting aside {done}/{total}");
    }
}

pub fn run(args: &DedupeArgs) -> Result<(), Failure> {
    // Absolute, never canonical: the plan's paths match what you typed.
    let root = match &args.root {
        Some(root) => {
            check_root(root)?;
            Some(std::path::absolute(root)?)
        }
        None => None,
    };
    let cli = crate::settings::load_cli_settings();
    let s = &cli.settings;
    let db = SystemDb::builtin();
    if let Some(job) = &args.resume {
        return resume(args, job, root.as_deref(), s, &db);
    }

    let mut opts = DedupeOptions::from_settings(&s.dedupe);
    if !args.level.is_empty() {
        let mut levels: Vec<DedupeLevel> = Vec::new();
        for l in args.level.iter().map(|l| DedupeLevel::from(*l)) {
            if !levels.contains(&l) {
                levels.push(l);
            }
        }
        opts.levels = levels;
    }
    if args.one_game_one_rom {
        opts.one_game_one_rom = true;
    }
    if !args.keep_rules.is_empty() {
        opts.rules = keep_rules(&args.keep_rules)?;
    }
    opts.offline = args.offline;
    opts.reset_choices = args.reset_choices;
    if args.trash {
        opts.quarantine = QuarantineChoice::Trash;
    } else if let Some(dir) = &args.quarantine {
        opts.quarantine = QuarantineChoice::Folder {
            path: std::path::absolute(dir)?,
        };
    }

    // The folders to look in: the one given, or each connected location.
    let whole = match &root {
        Some(_) => None,
        None if args.profile.is_some() => {
            return Err(Failure::usage(
                "--profile is for a folder; the library has its own layout",
            ))
        }
        None => Some(crate::library::whole_library(args.library_dir.as_deref())?),
    };
    let roots: Vec<PathBuf> = match (&root, &whole) {
        (None, Some(w)) => w.online.iter().map(|l| l.path.clone()).collect(),
        (root, _) => root.iter().cloned().collect(),
    };
    let base = match &whole {
        Some(w) => w.layout.clone(),
        None => choose_profile(&roots[0], args.profile.as_deref(), &cli)?.profile,
    };
    let profile = &s.art_profile(&base);
    opts.systems = system_ids(&args.system, &db, profile)?;
    opts.forced_keepers = args
        .keep
        .iter()
        .map(|p| {
            // In the library: the first location that has it.
            let mut first = None;
            for root in &roots {
                let path = keep_path(p, root, &profile.roms_root)?;
                if path.exists() {
                    return Ok(path);
                }
                first.get_or_insert(path);
            }
            Ok(first.unwrap_or_else(|| p.clone()))
        })
        .collect::<io::Result<_>>()?;

    let (dirs, cache) = open_dirs(args, s)?;
    let net = s.net_config();
    let http = PoliteHttp::new(UreqHttp::new(&net), &net);
    let base = args
        .database_url
        .clone()
        .unwrap_or_else(|| DATABASE_BASE.into());
    let store = DatStore::new(&http, &cache, base);
    let dats = (!opts.offline).then_some(&store);

    let tty = io::stderr().is_terminal();
    let progress = move |p: DedupeProgress| {
        if tty {
            progress_line(&p);
        }
    };
    let cancel = AtomicBool::new(false);
    let looks = ScanOptions {
        archive_notes: Some(dirs.cache.join(CACHE_FILE)),
        ..crate::settings::scan_options(s, args.data_dir.as_deref())
    };
    let scans: Vec<(Profile, LibraryScan)> = roots
        .iter()
        .map(|root| {
            // Each folder keeps its art in its own place, and a location
            // may hold the system folders itself.
            let here = match &whole {
                Some(_) => fit_to_root(profile, root, &db),
                None => fit_art(profile, root),
            };
            let scan = scan_library(root, &here, &db, &looks);
            (here, scan)
        })
        .collect();
    for w in scans.iter().flat_map(|(_, scan)| &scan.warnings) {
        eprintln!(
            "{}",
            table::terminal_safe(&format!("warning: {}: {}", w.path.display(), w.message))
        );
    }
    // External tools are found on first need, never inside the library
    // (which holds the default quarantine) or a custom quarantine.
    let limits = Limits {
        external_tools: !args.no_external_tools && s.organize.external_tools == ExternalTools::Auto,
        ..Limits::default()
    };
    let mut avoid: Vec<&Path> = roots.iter().map(PathBuf::as_path).collect();
    if let QuarantineChoice::Folder { path } = &opts.quarantine {
        avoid.push(path);
    }
    // One discovery for the entry listing and the disc probe.
    let tools = Arc::new(ToolsOnDemand::new(&avoid));
    let listing = ArchiveEntryListing::with_tools_on_demand(limits.clone(), Arc::clone(&tools));
    let discs = ReaderDiscProbe::new(ArchiveEntryListing::with_tools_on_demand(limits, tools));
    let env = DedupeEnv {
        cache: &cache,
        db: &db,
        profile,
        settings: s,
        listing: &listing,
        discs: &discs,
        dats,
        bytes: &DiskBytes,
        progress: &progress,
        cancel: &cancel,
    };
    let mut plan = match &whole {
        None => plan_dedupe(&scans[0].1, &opts, &env),
        Some(w) => {
            let parts: Vec<DedupePart> = w
                .online
                .iter()
                .zip(&scans)
                .map(|(l, (here, scan))| DedupePart {
                    root_id: l.id.clone(),
                    label: l.name.clone(),
                    scan,
                    profile: here,
                })
                .collect();
            plan_dedupe_locations(&parts, &opts, &env)
        }
    }
    .map_err(plan_failure)?;
    if args.no_external_tools {
        plan.tools_outside = None;
    }
    for path in &opts.forced_keepers {
        let found = plan
            .groups
            .iter()
            .flat_map(|g| &g.members)
            .any(|m| m.unit.primary == *path || m.unit.files.contains(path));
        if !found {
            eprintln!(
                "{}",
                table::terminal_safe(&format!(
                    "warning: --keep {} is in no duplicates group",
                    path.display()
                ))
            );
        }
    }

    if !args.apply {
        return emit(args, Mode::DryRun, &plan, None, &db);
    }
    std::fs::create_dir_all(&dirs.data).map_err(|e| {
        fail(format!(
            "cannot create the data folder {}: {e}",
            dirs.data.display()
        ))
    })?;
    let trash = process_trash();
    let apply_progress = move |done: usize, total: usize| {
        if tty {
            apply_progress_line(done, total);
        }
    };
    let env = DedupeApplyEnv {
        volume_lost: None,
        tag: Default::default(),
        data_dir: &dirs.data,
        trash: &*trash,
        cache: &cache,
        progress: &apply_progress,
        cancel: &cancel,
    };
    if let Some(whole) = whole {
        return apply_library(args, whole, &plan, &env, &db);
    }
    // It is undone and resumed with this disk only.
    let env = DedupeApplyEnv {
        tag: JournalTag {
            disks: dedupe_disks(&OsVolumeResolver, &plan, &plan),
            ..JournalTag::default()
        },
        ..env
    };
    // `--keep` is already in the plan: no other decision to pass.
    let report = apply_dedupe(&plan, &DedupeDecisions::default(), &env)
        .map_err(|e| apply_failure(e, Some(&plan)))?;
    finish(args, Mode::Apply, &plan, &report, &db)
}

/// `--library --apply`: one job per location that loses copies, in one
/// group (storage spec S30).
fn apply_library(
    args: &DedupeArgs,
    mut whole: crate::library::WholeLibrary,
    plan: &DedupePlan,
    env: &DedupeApplyEnv,
    db: &SystemDb,
) -> Result<(), Failure> {
    let split = split_by_location(plan);
    let group = (split.len() > 1).then(new_group_id);
    let mut text = render_table(plan, db, false);
    let mut jobs = Vec::new();
    let mut paused = None;
    for (root_id, part) in &split {
        whole.check_place(root_id, &part.root)?;
        whole.check_keepers(plan, part)?;
        let env = DedupeApplyEnv {
            tag: JournalTag {
                group: group.clone(),
                location: Some(LocationTag {
                    library_id: whole.library.id.clone(),
                    root_id: root_id.clone(),
                }),
                disks: dedupe_disks(&OsVolumeResolver, plan, part),
                held: None,
            },
            ..*env
        };
        let report = apply_dedupe(part, &DedupeDecisions::default(), &env)
            .map_err(|e| apply_failure(e, Some(part)))?;
        text.push_str(&render_report(part, &report));
        paused = paused_failure(&report);
        let aside = set_aside_rels(part, &report);
        jobs.push(report);
        whole.rescan(root_id, &aside, env.data_dir)?;
        if paused.is_some() {
            break;
        }
    }
    write_out(
        args,
        &match args.report {
            ReportArg::Table => table::terminal_safe(&text),
            ReportArg::Json => json_text(
                &serde_json::json!({ "mode": Mode::Apply.name(), "plan": plan, "jobs": jobs }),
            )?,
        },
    )?;
    paused.map_or(Ok(()), Err)
}

/// `--resume <job>`: continues the job from its saved plan, which must be
/// a plan of this library.
fn resume(
    args: &DedupeArgs,
    job: &str,
    root: Option<&Path>,
    s: &coverly_core::settings::Settings,
    db: &SystemDb,
) -> Result<(), Failure> {
    let (dirs, cache) = open_dirs(args, s)?;
    let plan = load_dedupe_plan(&dirs.data, job).map_err(|e| apply_failure(e, None))?;
    match root {
        Some(root) if plan.root != root => {
            return Err(Failure::usage(format!(
                "job {job} sets aside copies of {}, not {}",
                plan.root.display(),
                root.display()
            )))
        }
        None if plan.locations.is_empty() => {
            return Err(Failure::usage(format!(
                "job {job} sets aside copies of {}, not of the library",
                plan.root.display()
            )))
        }
        _ => {}
    }
    crate::library::check_resumed_dedupe(args.library_dir.as_deref(), &dirs.data, job, &plan)?;
    let tty = io::stderr().is_terminal();
    let progress = move |done: usize, total: usize| {
        if tty {
            apply_progress_line(done, total);
        }
    };
    let cancel = AtomicBool::new(false);
    let trash = process_trash();
    let env = DedupeApplyEnv {
        volume_lost: None,
        tag: Default::default(),
        data_dir: &dirs.data,
        trash: &*trash,
        cache: &cache,
        progress: &progress,
        cancel: &cancel,
    };
    let report = resume_dedupe(job, &env).map_err(|e| apply_failure(e, Some(&plan)))?;
    if let (None, Some(location)) = (root, plan.locations.first()) {
        crate::library::whole_library(args.library_dir.as_deref())?.rescan(
            &location.root_id,
            &set_aside_rels(&plan, &report),
            &dirs.data,
        )?;
    }
    finish(args, Mode::Resume, &plan, &report, db)
}

/// Prints the report of an apply or resume; a paused job is exit 5 with
/// the command that continues it.
fn finish(
    args: &DedupeArgs,
    mode: Mode,
    plan: &DedupePlan,
    report: &DedupeReport,
    db: &SystemDb,
) -> Result<(), Failure> {
    emit(args, mode, plan, Some(report), db)?;
    paused_failure(report).map_or(Ok(()), Err)
}

fn paused_failure(report: &DedupeReport) -> Option<Failure> {
    let kind = report.paused?;
    let message = match &report.job {
        Some(job) => format!(
            "paused: {}; resume with --resume {job} (or undo with `coverly undo --job {job}`)",
            kind.as_str()
        ),
        None => format!(
            "paused: {}; nothing was written. Run the same command later",
            kind.as_str()
        ),
    };
    Some(Failure { code: 5, message })
}

/// The dry run prints the plan (JSON: the plan itself, `version: 1`); an
/// apply or resume adds what it did (JSON: `{ mode, plan, job }`).
fn emit(
    args: &DedupeArgs,
    mode: Mode,
    plan: &DedupePlan,
    report: Option<&DedupeReport>,
    db: &SystemDb,
) -> Result<(), Failure> {
    let text = match (args.report, report) {
        (ReportArg::Table, report) => {
            let mut text = render_table(plan, db, report.is_none());
            if let Some(report) = report {
                text.push_str(&render_report(plan, report));
            }
            table::terminal_safe(&text)
        }
        (ReportArg::Json, None) => {
            let mut buf = serde_json::to_string_pretty(plan).map_err(io::Error::from)?;
            buf.push('\n');
            buf
        }
        (ReportArg::Json, Some(report)) => {
            json_text(&serde_json::json!({ "mode": mode.name(), "plan": plan, "job": report }))?
        }
    };
    write_out(args, &text)
}

fn json_text(v: &serde_json::Value) -> Result<String, Failure> {
    let mut buf = serde_json::to_string_pretty(v).map_err(io::Error::from)?;
    buf.push('\n');
    Ok(buf)
}

fn write_out(args: &DedupeArgs, text: &str) -> Result<(), Failure> {
    match &args.output {
        Some(path) => {
            let mut file = BufWriter::new(File::create(path).map_err(|e| Failure {
                code: 1,
                message: format!("cannot write {}: {e}", path.display()),
            })?);
            file.write_all(text.as_bytes())?;
            file.flush()?;
            Ok(())
        }
        None => print_stdout(text),
    }
}

// --- Table report ---

/// `1,529,567,750`.
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A value's wire name (`world`, `headerless`, `beta`), from
/// `serde_json::to_value`.
fn wire(value: serde_json::Result<serde_json::Value>) -> String {
    match value {
        Ok(serde_json::Value::String(s)) => s,
        Ok(other) => other.to_string(),
        Err(_) => String::from("?"),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

pub(crate) fn relation_text(r: Relation) -> &'static str {
    match r {
        Relation::Exact => "exact copy",
        Relation::Format => "other format",
        Relation::Version => "other version",
    }
}

/// Why the keeper stays, in one line.
pub(crate) fn reason_text(reason: &KeepReason) -> String {
    match reason {
        KeepReason::UserChoice => "your pick".into(),
        KeepReason::HasSave { path } => format!("has a save ({})", file_name(path)),
        KeepReason::Played { playcount } => {
            format!("played ({})", plural(*playcount as usize, "time", "times"))
        }
        KeepReason::InLibrary => "already in the library".into(),
        KeepReason::Verified { kept, other } => format!(
            "better dump ({}); the other is {}",
            wire(serde_json::to_value(kept)),
            wire(serde_json::to_value(other))
        ),
        KeepReason::Retail { other } => {
            format!("retail; the other is {}", wire(serde_json::to_value(other)))
        }
        KeepReason::Region { kept, other } => format!(
            "preferred region ({}); the other is {}",
            wire(serde_json::to_value(kept)),
            wire(serde_json::to_value(other))
        ),
        KeepReason::Revision { kept, other } => {
            format!("newer revision ({kept}); the other is {other}")
        }
        KeepReason::Container { kept, profile, .. } => format!(
            "preferred format on {profile} ({})",
            kept.to_ascii_uppercase()
        ),
        KeepReason::HasCover => "has a cover".into(),
        KeepReason::CatalogueName { name } => format!("catalogue name ({name})"),
        KeepReason::WuaOverFolder => {
            "a .wua can bundle the update and DLC the folder may lack".into()
        }
        KeepReason::RaCompatible => "the version RetroAchievements supports".into(),
        KeepReason::SameFolder => "in the folder where a game of almost its name stays".into(),
        KeepReason::Tie => "tie: the oldest file stays".into(),
        _ => "chosen by the rules".into(),
    }
}

/// Why a group only gets reported.
fn report_text(why: &ReportWhy) -> String {
    match why {
        ReportWhy::LevelTwoOff => {
            "report only: other versions (--one-game-one-rom sets them aside)".into()
        }
        ReportWhy::Unconfirmed => "report only: only a CRC matched".into(),
        ReportWhy::HeaderDiffers => "report only: the headers differ".into(),
        ReportWhy::BuildDiffers => "report only: same serial, another build".into(),
        ReportWhy::PartialSet => "report only: a disc set misses tracks or discs".into(),
        ReportWhy::SerialConflict => "report only: the serials disagree".into(),
        ReportWhy::Modified => "report only: a modified program (hack, translation)".into(),
        ReportWhy::ArcadeNoDat => "report only: arcade sets with no catalogue".into(),
        ReportWhy::BigGroup { members } => {
            format!("report only: too many copies to act on ({members})")
        }
        ReportWhy::UserSkipped => "report only: skipped".into(),
        ReportWhy::ChdMetadataDiffers => "report only: same CHD data, other metadata".into(),
        ReportWhy::TitleId => "report only: same title id, contents not compared".into(),
        ReportWhy::FolderGame => "report only: game folders are never set aside".into(),
        ReportWhy::SameFile => {
            "report only: one file seen in two places, there is no other copy".into()
        }
        ReportWhy::NotComparable => {
            "report only: the copy that stays can't be checked against it".into()
        }
        ReportWhy::OtherGame => {
            "report only: an update or DLC of another game's folder, each game keeps its own".into()
        }
        ReportWhy::SplitsSet => {
            "report only: it has, or may have, other discs or tracks, and the game would be split in two places"
                .into()
        }
        ReportWhy::HasChildren => {
            "report only: has updates or DLC that would stay without it, never removed".into()
        }
        _ => "report only".into(),
    }
}

/// The system folder of a group: the keeper's first folder below the ROMs
/// folder, else the system id in capitals.
fn group_folder(plan: &DedupePlan, g: &DupGroup) -> String {
    g.members
        .get(g.keeper)
        .and_then(|m| {
            let roms = place_of(plan, &m.unit.primary).map_or(&plan.roms_dir, |l| &l.roms_dir);
            m.unit.primary.strip_prefix(roms).ok()
        })
        .and_then(|rel| rel.components().next())
        .filter(|_| g.members.len() > 1)
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .unwrap_or_else(|| g.system.to_ascii_uppercase())
}

/// The location `path` is in, for a plan over the library.
fn place_of<'p>(plan: &'p DedupePlan, path: &Path) -> Option<&'p PlanLocation> {
    plan.locations.iter().find(|l| path.starts_with(&l.root))
}

/// Where a copy goes, relative to the quarantine's parent when it is
/// there (`_Duplicados/PS/Crash Bash.bin`).
fn dest_text(plan: &DedupePlan, dest: &Path) -> String {
    place_of(plan, dest)
        .map_or(&plan.quarantine, |l| &l.quarantine)
        .parent()
        .and_then(|parent| dest.strip_prefix(parent).ok())
        .unwrap_or(dest)
        .display()
        .to_string()
}

/// Member path as shown: relative to its system folder; in a plan over the
/// library, to its ROMs folder, after the name of its location.
fn member_name(plan: &DedupePlan, folder: &str, m: &Member) -> String {
    let p = &m.unit.primary;
    if let Some(l) = place_of(plan, p) {
        let below = p.strip_prefix(&l.roms_dir).unwrap_or(p);
        return format!("[{}] {}", table::one_line(&l.label), below.display());
    }
    p.strip_prefix(plan.roms_dir.join(folder))
        .unwrap_or(p)
        .display()
        .to_string()
}

fn render_group(out: &mut String, plan: &DedupePlan, folder: &str, g: &DupGroup) {
    let relation = Relation::weakest(
        g.members
            .iter()
            .filter(|m| m.id != g.keeper)
            .map(|m| m.relation),
    )
    .unwrap_or(Relation::Exact);
    let confidence = g
        .members
        .iter()
        .filter(|m| m.id != g.keeper)
        .map(|m| m.confidence)
        .fold(1.0f32, f32::min);
    let mut serials: Vec<&str> = g
        .members
        .iter()
        .flat_map(|m| m.serials.iter().map(String::as_str))
        .collect();
    serials.sort_unstable();
    serials.dedup();
    let mut head = format!("  {}", g.title);
    if !serials.is_empty() {
        let _ = write!(head, "  {}", serials.join(", "));
    }
    // What matched when no bytes were compared (spec D19).
    let matched = match g.basis {
        Some(GroupBasis::TitleId) => "same title id and version",
        Some(GroupBasis::FolderTree) => "same folder",
        _ => relation_text(relation),
    };
    let _ = write!(head, "  {matched}  {confidence:.2}");
    if g.tie {
        head.push_str("  (tie)");
    }
    let _ = writeln!(out, "{head}");
    if g.choice_dropped {
        let _ = writeln!(
            out,
            "    your earlier pick no longer holds: another copy has a save now"
        );
    }

    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    match &g.action {
        GroupAction::Conflict { saves } => {
            let _ = writeln!(
                out,
                "    conflict: the copies have different saves; nothing moves"
            );
            for m in &g.members {
                rows.push(vec![
                    "    ·".into(),
                    member_name(plan, folder, m),
                    table::human_bytes(m.size),
                    relation_text(m.relation).into(),
                ]);
            }
            for s in saves {
                notes.push(format!(
                    "           save {} ({})",
                    file_name(&s.path),
                    table::human_bytes(s.size)
                ));
            }
        }
        action => {
            if let GroupAction::ReportOnly { why } = action {
                let _ = writeln!(out, "    {}", report_text(why));
            }
            let acting = *action == GroupAction::Act;
            let keeper_name = g
                .members
                .get(g.keeper)
                .map(|m| member_name(plan, folder, m))
                .unwrap_or_default();
            for m in &g.members {
                let name = member_name(plan, folder, m);
                if m.id == g.keeper {
                    rows.push(vec![
                        "    stays".into(),
                        name,
                        table::human_bytes(m.size),
                        reason_text(&g.reason),
                    ]);
                    continue;
                }
                let mut what = relation_text(m.relation).to_string();
                if let Some(dest) = m.dest.as_ref().filter(|_| acting) {
                    let _ = write!(what, "  → {}", dest_text(plan, dest));
                }
                let mark = if acting { "    →" } else { "    ·" };
                rows.push(vec![mark.into(), name, table::human_bytes(m.size), what]);
                if acting {
                    for t in &m.travels {
                        let kind = match t.kind {
                            TravelKind::Save => "save",
                            TravelKind::State => "state",
                            TravelKind::Art(_) => "art",
                            _ => "file",
                        };
                        notes.push(format!(
                            "           {kind} {} goes with {}",
                            file_name(&t.from),
                            member_name(plan, folder, m)
                        ));
                    }
                    if !m.art_leaves.is_empty() {
                        notes.push(format!(
                            "           {keeper_name} is left without its {}",
                            m.art_leaves
                                .media
                                .iter()
                                .map(|x| crate::media_name(*x))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ));
                    }
                }
                for stay in &m.stays {
                    let with = g
                        .members
                        .get(stay.with)
                        .map(|w| member_name(plan, folder, w))
                        .unwrap_or_else(|| keeper_name.clone());
                    notes.push(format!(
                        "           save {} stays with {with}",
                        file_name(&stay.path)
                    ));
                }
            }
        }
    }
    out.push_str(&table::render(&rows));
    for n in notes {
        let _ = writeln!(out, "{n}");
    }
}

/// The plain-text report of spec §14: one block per system, one per
/// group, then the totals.
fn render_table(plan: &DedupePlan, db: &SystemDb, dry_run: bool) -> String {
    let mut out = String::new();
    if plan.locations.is_empty() {
        let _ = writeln!(out, "library: {}", plan.root.display());
        let _ = writeln!(out, "profile: {}", plan.profile_id);
        let _ = writeln!(out, "quarantine: {}", plan.quarantine.display());
    }
    for l in &plan.locations {
        let _ = writeln!(
            out,
            "location: {} ({}), quarantine: {}",
            table::one_line(&l.label),
            l.root.display(),
            l.quarantine.display()
        );
    }
    out.push('\n');

    // Folder → groups, in folder order.
    let mut by_folder: BTreeMap<String, Vec<&DupGroup>> = BTreeMap::new();
    for g in &plan.groups {
        by_folder.entry(group_folder(plan, g)).or_default().push(g);
    }
    for (folder, groups) in &by_folder {
        let system = &groups[0].system;
        let name = db.get(system).map_or(system.as_str(), |s| s.name.as_str());
        let (copies, bytes) = groups.iter().filter(|g| g.action == GroupAction::Act).fold(
            (0usize, 0u64),
            |(c, b), g| {
                let extras = g.members.iter().filter(|m| m.id != g.keeper);
                (
                    c + extras.clone().count(),
                    b + extras.map(|m| m.size).sum::<u64>(),
                )
            },
        );
        let rows = vec![vec![
            folder.clone(),
            name.to_string(),
            plural(groups.len(), "game", "games"),
            plural(copies, "copy", "copies"),
            table::human_bytes(bytes),
        ]];
        out.push_str(&table::render(&rows));
        for g in groups {
            render_group(&mut out, plan, folder, g);
        }
        out.push('\n');
    }

    let t = &plan.totals;
    let acting: usize = t.by_system.values().map(|(g, _, _)| *g).sum();
    let reported = plan
        .groups
        .iter()
        .filter(|g| matches!(g.action, GroupAction::ReportOnly { .. }))
        .count();
    let _ = writeln!(
        out,
        "{} across {}, {} bytes.{}",
        plural(t.extras, "extra copy", "extra copies"),
        plural(acting, "game", "games"),
        thousands(t.bytes),
        if dry_run {
            " Dry run: nothing moved."
        } else {
            ""
        }
    );
    if reported > 0 {
        let _ = writeln!(
            out,
            "{} only reported.",
            plural(reported, "group", "groups")
        );
    }
    if t.conflicts > 0 {
        let _ = writeln!(
            out,
            "{} with different saves: nothing moves until you choose.",
            plural(t.conflicts, "group", "groups")
        );
    }
    if dry_run && plan.same_volume && t.extras > 0 && !plan.trash {
        let _ = writeln!(
            out,
            "The quarantine is on the same volume: setting copies aside frees no space there."
        );
    }
    if !plan.no_catalogue.is_empty() {
        let _ = writeln!(
            out,
            "No catalogue (no other versions): {}.",
            plan.no_catalogue.join(", ")
        );
    }
    if plan.chd_unread > 0 {
        let _ = writeln!(
            out,
            "Other formats: {} not read inside.",
            plural(plan.chd_unread, "CHD", "CHDs")
        );
    }
    if !plan.off_card_saves.is_empty() {
        let _ = writeln!(
            out,
            "Saves may also live off the card for: {}.",
            plan.off_card_saves.join(", ")
        );
    }
    for p in &plan.unreadable {
        let _ = writeln!(out, "unreadable: {}", p.display());
    }
    out
}

// --- Apply report ---

/// Why a copy stayed where it was, in a few words.
fn skip_text(reason: &DedupeSkip) -> String {
    match reason {
        DedupeSkip::KeeperChanged => "the copy that stays changed since the plan".into(),
        DedupeSkip::SameFile => "it is the copy that stays, seen in another place".into(),
        DedupeSkip::MayBeSameFile => {
            "it may be the copy that stays, seen in another place, so it was left alone".into()
        }
        DedupeSkip::NotInKeeper => {
            "not everything in it is in the copy that stays, or it could not be read".into()
        }
        DedupeSkip::SetStays => {
            "another disc of its game, or its update, stays: they go together".into()
        }
        DedupeSkip::InUse => "a program has it open: close it and try again".into(),
        DedupeSkip::ChangedSincePlan => "changed since the plan".into(),
        DedupeSkip::SourceMissing => "no longer there".into(),
        DedupeSkip::DestinationLimit { why } => match why {
            DestLimit::Fat32Size => "4 GiB or more: too big for FAT32 there".into(),
            DestLimit::BadName => "a name the destination refuses".into(),
            DestLimit::PathTooLong => "the path is too long there".into(),
            DestLimit::CaseCollision => "a name that only differs by case is there".into(),
        },
        DedupeSkip::TrashUnavailable => "its volume has no Trash".into(),
        DedupeSkip::Conflict => "the copies have different saves".into(),
        DedupeSkip::ReportOnly => "only reported".into(),
        DedupeSkip::Excluded => "left out".into(),
        DedupeSkip::Cancelled => "cancelled".into(),
        DedupeSkip::Taken => "a file of the set is in the quarantine already".into(),
        _ => "left alone".into(),
    }
}

/// The copy `(group, member)` of the plan as the table names it, else the
/// first of its files.
fn outcome_name(plan: &DedupePlan, group: u64, member: usize, files: &[PathBuf]) -> String {
    plan.groups
        .iter()
        .find(|g| g.id == group)
        .and_then(|g| {
            let m = g.members.iter().find(|m| m.id == member)?;
            Some(member_name(plan, &group_folder(plan, g), m))
        })
        .or_else(|| files.first().map(|p| p.display().to_string()))
        .unwrap_or_else(|| format!("group {group}, copy {member}"))
}

/// What an apply or resume did: one row per copy it touched (the
/// conflicts, reported and left-out groups are in the table above), then
/// the totals, the job and how to undo it.
fn render_report(plan: &DedupePlan, report: &DedupeReport) -> String {
    let mut out = String::from("\n");
    let mut rows: Vec<Vec<String>> = Vec::new();
    let (mut quarantined, mut trashed) = (0usize, 0usize);
    for o in &report.outcomes {
        let name = outcome_name(plan, o.group, o.member, &o.files);
        match &o.status {
            DedupeItemStatus::Quarantined { to } => {
                quarantined += 1;
                rows.push(vec![
                    "set aside".into(),
                    name,
                    format!("→ {}", dest_text(plan, to)),
                ]);
            }
            DedupeItemStatus::Trashed { .. } => {
                trashed += 1;
                rows.push(vec!["to the Trash".into(), name, String::new()]);
            }
            DedupeItemStatus::Skipped {
                reason: DedupeSkip::Conflict | DedupeSkip::ReportOnly | DedupeSkip::Excluded,
            } => {}
            DedupeItemStatus::Skipped { reason } => {
                rows.push(vec!["left".into(), name, skip_text(reason)]);
            }
            DedupeItemStatus::Failed { kind, detail } => {
                rows.push(vec![
                    "failed".into(),
                    name,
                    format!("{}: {}", kind.as_str(), table::one_line(detail)),
                ]);
            }
        }
    }
    out.push_str(&table::render(&rows));
    for note in &report.notes {
        match note {
            DedupeApplyNote::GamelistNotUpdated { system } => {
                let _ = writeln!(
                    out,
                    "The game list of {system} was not updated: it is outside the folder Coverly writes into."
                );
            }
            DedupeApplyNote::ArtLeaves { keeper } => {
                let _ = writeln!(
                    out,
                    "{} is left without some art.",
                    table::one_line(&keeper.display().to_string())
                );
            }
            DedupeApplyNote::OriginalRenamed { to } => {
                let _ = writeln!(
                    out,
                    "Another file took the name of an original that was about to go; the original is now {}.",
                    table::one_line(&to.display().to_string())
                );
            }
            _ => {}
        }
    }
    let done = quarantined + trashed;
    if done == 0 {
        let _ = writeln!(out, "Nothing was set aside.");
    } else {
        let mut line = format!("Set aside {}", plural(done, "copy", "copies"));
        if quarantined > 0 && trashed > 0 {
            let _ = write!(
                line,
                " ({quarantined} in the quarantine, {trashed} in the Trash)"
            );
        } else if trashed > 0 {
            line.push_str(" in the Trash");
        } else {
            let _ = write!(line, " in {}", plan.quarantine.display());
        }
        let _ = writeln!(
            out,
            "{line}: {} bytes left the ROMs folder.",
            thousands(report.bytes_out)
        );
        if quarantined > 0 && plan.same_volume {
            let _ = writeln!(
                out,
                "The quarantine is on the same volume: the card is as full as before."
            );
        }
    }
    if let Some(job) = &report.job {
        if report.paused.is_some() && !report.resumable.is_empty() {
            let _ = writeln!(
                out,
                "{} not done yet: continue with --resume {job}.",
                plural(report.resumable.len(), "copy", "copies")
            );
        }
        let _ = writeln!(out, "Job {job}: undo with `coverly undo --job {job}`.");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_and_human_sizes() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(32_768), "32,768");
        assert_eq!(thousands(1_529_567_750), "1,529,567,750");
        assert_eq!(table::human_bytes(512), "512 B");
        assert_eq!(table::human_bytes(79_600_000), "79.6 MB");
        assert_eq!(table::human_bytes(1_900_000_000), "1.9 GB");
    }

    #[test]
    fn wua_reason_says_why_it_stays() {
        let text = reason_text(&KeepReason::WuaOverFolder);
        assert!(text.contains(".wua"), "{text}");
        assert!(text.contains("update") && text.contains("DLC"), "{text}");
    }

    #[test]
    fn keep_rules_listed_on_then_the_rest_off() {
        let rules = keep_rules(&["cover".into(), "has-save".into()]).unwrap();
        assert_eq!(rules.len(), KeepRule::ALL.len());
        assert_eq!(
            rules[0],
            RuleToggle {
                rule: KeepRule::Cover,
                on: true
            }
        );
        assert_eq!(
            rules[1],
            RuleToggle {
                rule: KeepRule::HasSave,
                on: true
            }
        );
        assert!(rules[2..].iter().all(|t| !t.on));
        assert_eq!(keep_rules(&["shiny".into()]).unwrap_err().code, 2);
        assert_eq!(
            keep_rules(&["cover".into(), "cover".into()])
                .unwrap_err()
                .code,
            2
        );
    }
}
