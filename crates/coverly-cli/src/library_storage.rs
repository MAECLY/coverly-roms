//! `coverly library storage`, `location main|rule|verify` and `reclaim`
//! (storage spec §8): what takes space, where new games go, whether a
//! location still holds what the library knows, and what can go.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use clap::{Args, Subcommand, ValueEnum};
use coverly_core::library::import::{resumable_job, ImportCounts, ImportStatus};
use coverly_core::library::job_disks::confirm_claimed;
use coverly_core::library::moves::{
    check_leg_places, check_place, job_disks, plan_move, MoveLeg, MovePreview, MoveRefusal,
    MoveRequest, RefusedGame,
};
use coverly_core::library::reclaim::{
    reclaim_plans, set_aside_rels, suggest, ReclaimItem, ReclaimKind,
};
use coverly_core::library::sizes::PartSize;
use coverly_core::library::snapshot::SyncOutcome;
use coverly_core::library::storage::{GameStorage, LocationStorage, StorageView, SystemStorage};
use coverly_core::library::{Library, LibraryDb, LibraryDbError, RootStatus};
use coverly_core::organize::{
    apply_organize, large_transfer, load_plan, resume_organize, ApplyEnv, ApplyError, Decision,
    ImportTag, ItemStatus, LeftReason, OrganizeAction, OrganizeReport,
};
use coverly_core::systems::SystemDb;
use coverly_core::utc_date;
use coverly_core::volumes::OsVolumeResolver;
use coverly_core::write::trash::process_trash;
use coverly_core::write::{new_group_id, HeldDisks, JournalTag, LocationTag};
use serde_json::json;

use crate::library::{
    games_text, import_status, layout_of, library_failure, location_in, location_name, now_unix,
    open_db, require_library, settle, state_name, sync_root,
};
use crate::table::{human_bytes, one_line};
use crate::{print_stdout, table, Failure};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum By {
    Location,
    System,
    Game,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum Sort {
    Size,
    Title,
}

#[derive(Debug, Args)]
pub(crate) struct StorageArgs {
    /// One line per location, per system or per game.
    #[arg(long, value_enum, default_value_t = By::Location)]
    by: By,
    /// Only the games of this system (repeatable).
    #[arg(long = "system", value_name = "SYSTEM_ID")]
    systems: Vec<String>,
    /// Only this location.
    #[arg(long, value_name = "LOCATION_ID")]
    location: Option<String>,
    /// The biggest first, or by title (system for `--by system`).
    #[arg(long, value_enum, default_value_t = Sort::Size)]
    sort: Sort,
    /// At most this many games or systems.
    #[arg(long, value_name = "N")]
    limit: Option<usize>,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
pub(crate) struct LocationIdArgs {
    /// The location id (see `coverly library list`).
    id: String,
}

#[derive(Debug, Args)]
pub(crate) struct VerifyArgs {
    /// The location id (see `coverly library list`).
    id: String,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Subcommand)]
pub(crate) enum RuleCommand {
    /// The systems with a location of their own.
    List,
    /// New games of a system go to a location. Games already in the
    /// library stay where they are.
    Set {
        /// The system id (see `coverly systems`).
        system: String,
        /// The location id (see `coverly library list`).
        id: String,
    },
    /// New games of a system go to the main location again.
    Remove {
        /// The system id.
        system: String,
    },
}

#[derive(Debug, Args)]
pub(crate) struct ReclaimArgs {
    /// Only old updates (default: old updates and demos).
    #[arg(long)]
    updates: bool,
    /// Only demos of games that are here (default: old updates and demos).
    #[arg(long)]
    demos: bool,
    /// Only this location.
    #[arg(long, value_name = "LOCATION_ID")]
    location: Option<String>,
    /// Send the files to the Trash instead of the location's folder for
    /// files set aside. A demo that is a folder is always set aside.
    #[arg(long)]
    trash: bool,
    /// Do it (default: only say what would go).
    #[arg(long)]
    apply: bool,
    /// Print JSON (the suggestions only).
    #[arg(long, conflicts_with = "apply")]
    json: bool,
    /// Data folder (job journals for `coverly undo`; default: the backup
    /// location setting, else the app data folder).
    #[arg(long, value_name = "DIR")]
    data_dir: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub(crate) struct MoveArgs {
    /// A game to move (repeatable; ids as in `library storage --by game`).
    #[arg(long = "game", value_name = "GAME_ID")]
    games: Vec<String>,
    /// Every game of this location (of --system only, when given).
    #[arg(long, value_name = "LOCATION_ID", conflicts_with = "games")]
    from: Option<String>,
    /// With --from: only this system (repeatable).
    #[arg(long = "system", value_name = "SYSTEM_ID", requires = "from")]
    systems: Vec<String>,
    /// The location they go to.
    #[arg(long, value_name = "LOCATION_ID", required_unless_present = "resume")]
    to: Option<String>,
    /// Do it (default: only say what would move).
    #[arg(long)]
    apply: bool,
    /// Move without asking although 10 GB or more would be copied.
    #[arg(long, requires = "apply")]
    yes_large: bool,
    /// Leave the games of 10 GB or more where they are, without asking.
    #[arg(long, requires = "apply", conflicts_with = "yes_large")]
    skip_large: bool,
    /// Continue a paused or interrupted move.
    #[arg(long, value_name = "JOB_ID", conflicts_with_all = ["games", "from", "to", "apply"])]
    resume: Option<String>,
    /// Print JSON.
    #[arg(long)]
    json: bool,
    /// Data folder (job journals for `coverly undo`; default: the backup
    /// location setting, else the app data folder).
    #[arg(long, value_name = "DIR")]
    data_dir: Option<PathBuf>,
}

fn fail(e: impl std::fmt::Display) -> Failure {
    Failure {
        code: 1,
        message: e.to_string(),
    }
}

fn print_json(v: &serde_json::Value) -> Result<(), Failure> {
    let mut s = serde_json::to_string_pretty(v).map_err(fail)?;
    s.push('\n');
    print_stdout(&s)
}

/// `base 3.4 GB, updates 200.0 MB`: the parts that hold anything.
fn parts_text(parts: &[PartSize]) -> String {
    parts
        .iter()
        .filter(|p| p.bytes > 0)
        .map(|p| format!("{} {}", p.part.as_str(), human_bytes(p.bytes)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Keeps the first `limit`; how many were left out.
fn cut<T>(rows: &mut Vec<T>, limit: Option<usize>) -> usize {
    let left = limit.map_or(0, |n| rows.len().saturating_sub(n));
    rows.truncate(rows.len() - left);
    left
}

pub(crate) fn storage(dir: &Path, args: &StorageArgs) -> Result<(), Failure> {
    let mut db = open_db(dir)?;
    db.refresh_roots(&OsVolumeResolver)
        .map_err(library_failure)?;
    let StorageView {
        mut locations,
        mut games,
        mut systems,
        notices,
    } = db
        .storage_view(&OsVolumeResolver)
        .map_err(library_failure)?;
    let names: BTreeMap<String, String> = locations
        .iter()
        .map(|l| (l.root.id.clone(), l.label.clone()))
        .collect();
    if let Some(id) = &args.location {
        if !names.contains_key(id) {
            return Err(Failure::usage(
                "no such location (see `coverly library list`)",
            ));
        }
        locations.retain(|l| &l.root.id == id);
    }
    let shown = |system: &str, root: &str| {
        (args.systems.is_empty() || args.systems.iter().any(|s| s == system))
            && args.location.as_deref().is_none_or(|id| id == root)
    };
    games.retain(|g| shown(&g.system_id, &g.root_id));
    systems.retain(|s| shown(&s.system_id, &s.root_id));
    match args.sort {
        Sort::Size => {
            games.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.title.cmp(&b.title)));
            systems.sort_by(|a, b| {
                b.bytes
                    .cmp(&a.bytes)
                    .then_with(|| a.system_id.cmp(&b.system_id))
            });
        }
        Sort::Title => {
            games.sort_by_cached_key(|g| (g.title.to_lowercase(), g.id.clone()));
            systems.sort_by(|a, b| a.system_id.cmp(&b.system_id));
        }
    }
    let left = match args.by {
        By::Location => 0,
        By::System => cut(&mut systems, args.limit),
        By::Game => cut(&mut games, args.limit),
    };
    if args.json {
        return print_json(&json!({
            "locations": locations,
            "games": games,
            "systems": systems,
            "notices": notices,
        }));
    }
    let mut text = match args.by {
        By::Location => locations_text(&locations),
        By::System => systems_text(&systems, &names),
        By::Game => games_table(&games, &names),
    };
    if left > 0 {
        let _ = writeln!(text, "… and {left} more (see --limit)");
    }
    for notice in &notices {
        let both: Vec<String> = notice
            .roots
            .iter()
            .filter_map(|id| names.get(id))
            .map(|n| one_line(n))
            .collect();
        let _ = writeln!(
            text,
            "note: {} are on one disk; they stay as they are",
            both.join(" and ")
        );
    }
    print_stdout(&text)
}

fn locations_text(locations: &[LocationStorage]) -> String {
    let mut rows: Vec<Vec<String>> = vec![[
        "ID", "STATE", "LOCATION", "GAMES", "SIZE", "OTHER", "FREE", "DISK", "SEEN", "",
    ]
    .map(String::from)
    .to_vec()];
    let size = |n: Option<u64>| n.map_or("-".into(), human_bytes);
    for l in locations {
        rows.push(vec![
            l.root.id.clone(),
            state_name(l.root.state).into(),
            one_line(&l.label),
            l.games.to_string(),
            human_bytes(l.games_bytes),
            size(l.other_bytes),
            size(l.disk.map(|d| d.free)),
            size(l.disk.map(|d| d.total)),
            l.disk_seen_at.map(utc_date).unwrap_or_default(),
            if l.root.main {
                "main".into()
            } else {
                String::new()
            },
        ]);
    }
    let mut out = table::render(&rows);
    out.push('\n');
    for l in locations {
        let parts = parts_text(&l.parts);
        if !parts.is_empty() {
            let _ = writeln!(out, "{}: {parts}", one_line(&l.label));
        }
        if l.unmeasured > 0 {
            let _ = writeln!(
                out,
                "{}: {} not split into parts yet; run `coverly library scan`",
                one_line(&l.label),
                games_text(l.unmeasured)
            );
        }
    }
    out
}

fn name_in(names: &BTreeMap<String, String>, id: &str) -> String {
    names.get(id).map_or_else(|| id.into(), |n| one_line(n))
}

fn systems_text(systems: &[SystemStorage], names: &BTreeMap<String, String>) -> String {
    let mut rows = vec![["SYSTEM", "LOCATION", "GAMES", "SIZE", "PARTS"]
        .map(String::from)
        .to_vec()];
    for s in systems {
        rows.push(vec![
            s.system_id.clone(),
            name_in(names, &s.root_id),
            s.games.to_string(),
            human_bytes(s.bytes),
            parts_text(&s.parts),
        ]);
    }
    table::render(&rows)
}

fn games_table(games: &[GameStorage], names: &BTreeMap<String, String>) -> String {
    let mut rows = vec![["SIZE", "SYSTEM", "LOCATION", "ID", "TITLE", "PARTS"]
        .map(String::from)
        .to_vec()];
    for g in games {
        rows.push(vec![
            human_bytes(g.bytes),
            g.system_id.clone(),
            name_in(names, &g.root_id),
            g.id.clone(),
            one_line(&g.title),
            if g.measured {
                parts_text(&g.parts)
            } else {
                "-".into()
            },
        ]);
    }
    table::render(&rows)
}

pub(crate) fn set_main(dir: &Path, args: &LocationIdArgs) -> Result<(), Failure> {
    let mut db = open_db(dir)?;
    let roots = db.roots(&OsVolumeResolver).map_err(library_failure)?;
    let label = location_name(&roots, &args.id)?;
    db.set_main(&args.id).map_err(library_failure)?;
    print_stdout(&format!(
        "{} is the main location: new games go there when no rule says otherwise\n",
        one_line(&label)
    ))
}

pub(crate) fn rule(dir: &Path, command: &RuleCommand) -> Result<(), Failure> {
    let mut db = open_db(dir)?;
    let roots = db.roots(&OsVolumeResolver).map_err(library_failure)?;
    match command {
        RuleCommand::List => {
            let rules = db.rules().map_err(library_failure)?;
            if rules.is_empty() {
                return print_stdout("No rules: every new game goes to the main location\n");
            }
            let mut rows = vec![["SYSTEM", "LOCATION", "ID"].map(String::from).to_vec()];
            for r in &rules {
                rows.push(vec![
                    r.system_id.clone(),
                    one_line(&location_name(&roots, &r.root_id)?),
                    r.root_id.clone(),
                ]);
            }
            print_stdout(&table::render(&rows))
        }
        RuleCommand::Set { system, id } => {
            let label = location_name(&roots, id)?;
            db.set_rule(system, id).map_err(|e| match e {
                LibraryDbError::NotFound => {
                    Failure::usage(format!("no such system: {system} (see `coverly systems`)"))
                }
                e => library_failure(e),
            })?;
            let mut text = format!("New {system} games go to {}\n", one_line(&label));
            // What is elsewhere stays there; the move is offered.
            let games = db
                .storage_view(&OsVolumeResolver)
                .map_err(library_failure)?
                .games;
            for root in roots.iter().filter(|r| &r.id != id) {
                let n = games
                    .iter()
                    .filter(|g| &g.system_id == system && g.root_id == root.id)
                    .count() as u64;
                if n > 0 {
                    let _ = writeln!(
                        text,
                        "{} already in {} stay there; to move them: coverly library move --from {} --system {system} --to {id}",
                        games_text(n),
                        one_line(&location_name(&roots, &root.id)?),
                        root.id
                    );
                }
            }
            print_stdout(&text)
        }
        RuleCommand::Remove { system } => {
            db.clear_rule(system).map_err(library_failure)?;
            print_stdout(&format!("New {system} games go to the main location\n"))
        }
    }
}

pub(crate) fn verify(dir: &Path, args: &VerifyArgs) -> Result<(), Failure> {
    let mut db = open_db(dir)?;
    let library = require_library(&db)?;
    let roots = db
        .refresh_roots(&OsVolumeResolver)
        .map_err(library_failure)?;
    let root = location_in(&roots, &args.id)?;
    let label = one_line(&location_name(&roots, &args.id)?);
    let layout = layout_of(&library)?;
    let cli = crate::settings::load_cli_settings();
    let data = crate::settings::data_dir(None, &cli.settings);
    match sync_root(
        &mut db,
        root,
        &layout,
        &SystemDb::builtin(),
        data.as_deref(),
    )? {
        SyncOutcome::Synced { .. } => {}
        SyncOutcome::Skipped => {
            return Err(Failure {
                code: 3,
                message: format!("{label} is not connected ({})", state_name(root.state)),
            })
        }
    }
    let problems = db.location_problems(&args.id).map_err(library_failure)?;
    if args.json {
        print_json(&json!(problems))?;
    } else if problems.is_empty() {
        return print_stdout(&format!(
            "{label}: every file is as the library knows them\n"
        ));
    } else {
        let mut text = format!(
            "{label}: {} missing, {} changed\n",
            problems.missing.len(),
            problems.changed.len()
        );
        for (word, files) in [
            ("missing", &problems.missing),
            ("changed", &problems.changed),
        ] {
            for f in files {
                let _ = writeln!(
                    text,
                    "  {word} since {}: {} ({})",
                    utc_date(f.since),
                    one_line(&f.rel_path),
                    one_line(&f.title)
                );
            }
        }
        print_stdout(&text)?;
    }
    if problems.is_empty() {
        return Ok(());
    }
    Err(Failure {
        code: 1,
        message: format!(
            "{label} is not as the library knows it; to check the content of the games: \
             coverly library check --location {}",
            args.id
        ),
    })
}

/// The name of the folder for files set aside (`dedupe.quarantine_name`).
fn quarantine_name(s: &coverly_core::settings::Settings) -> &str {
    s.dedupe
        .quarantine_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(coverly_core::dedupe::DEFAULT_QUARANTINE_NAME)
}

pub(crate) fn reclaim(dir: &Path, args: &ReclaimArgs) -> Result<(), Failure> {
    let mut db = open_db(dir)?;
    let library = require_library(&db)?;
    let roots = db
        .refresh_roots(&OsVolumeResolver)
        .map_err(library_failure)?;
    if let Some(id) = &args.location {
        location_in(&roots, id)?;
    }
    let both = args.updates == args.demos;
    let items: Vec<ReclaimItem> = suggest(&db, &OsVolumeResolver)
        .map_err(library_failure)?
        .into_iter()
        .filter(|i| args.location.as_ref().is_none_or(|id| id == &i.root_id))
        .filter(|i| match i.kind {
            ReclaimKind::OldUpdate => both || args.updates,
            ReclaimKind::Demo => both || args.demos,
        })
        .collect();
    // What holds a licence stays where it is.
    let goes: Vec<&ReclaimItem> = items.iter().filter(|i| i.licences.is_empty()).collect();
    let bytes: u64 = goes.iter().map(|i| i.bytes).sum();
    if args.json {
        return print_json(&json!({ "items": items, "bytes": bytes }));
    }
    if items.is_empty() {
        return print_stdout("Nothing to free: no old updates or demos of games that are here\n");
    }
    let mut text = String::new();
    for i in &items {
        let _ = writeln!(
            text,
            "{:>9}  {}  {}\n           {} ({})",
            human_bytes(i.bytes),
            one_line(&i.title),
            i.files
                .iter()
                .map(|f| one_line(f))
                .collect::<Vec<_>>()
                .join(", "),
            match i.kind {
                ReclaimKind::OldUpdate => format!("old update; {} stays", one_line(&i.kept)),
                ReclaimKind::Demo => format!("demo; {} stays", one_line(&i.kept)),
            },
            i.root_id
        );
        if !i.licences.is_empty() {
            let names: Vec<String> = i.licences.iter().map(|l| one_line(l)).collect();
            let _ = writeln!(
                text,
                "           stays: it holds licence or key files Coverly never moves: {}",
                names.join(", ")
            );
        }
    }
    let _ = writeln!(text, "{} in {} item(s)", human_bytes(bytes), goes.len());
    if !args.apply {
        text.push_str("Nothing was touched; set them aside with --apply\n");
        return print_stdout(&text);
    }

    let cli = crate::settings::load_cli_settings();
    let data = data_folder(args.data_dir.as_deref(), &cli.settings)?;
    let ids: Vec<String> = goes.iter().map(|i| i.id.clone()).collect();
    let plans = reclaim_plans(
        &db,
        &OsVolumeResolver,
        &ids,
        args.trash,
        quarantine_name(&cli.settings),
    )
    .map_err(library_failure)?;
    let layout = layout_of(&library)?;
    let mut paused = false;
    for (root_id, plan) in &plans {
        let tag = JournalTag {
            group: None,
            location: Some(LocationTag {
                library_id: library.id.clone(),
                root_id: root_id.clone(),
            }),
            disks: job_disks(&OsVolumeResolver, &plan.target_root, None),
            held: None,
        };
        check_place(&db, &OsVolumeResolver, root_id, &plan.target_root).map_err(library_failure)?;
        let report = with_env(&data, tag, |env| apply_organize(plan, env))
            .map_err(|e| crate::organize::apply_failure(e, Some(&plan.target_root)))?;
        text.push_str(&crate::organize::render_report(plan, &report));
        if let Some(job) = &report.job {
            let _ = writeln!(text, "Undo with `coverly undo --job {job}`");
        }
        paused |= report.paused.is_some();
        let fresh = db
            .resolve_root(root_id, &OsVolumeResolver)
            .map_err(library_failure)?;
        sync_root(&mut db, &fresh, &layout, &SystemDb::builtin(), Some(&data))?;
        // Set aside by the user: not missing files.
        db.forget_set_aside(root_id, &set_aside_rels(plan, &report))
            .map_err(library_failure)?;
    }
    text.push_str(if args.trash {
        "The space comes back when the Trash is emptied\n"
    } else {
        "They are still on the same disk: the space comes back when you delete the folder they were set aside in\n"
    });
    print_stdout(&text)?;
    if paused {
        return Err(Failure {
            code: 5,
            message: "paused: it stopped before the end; the rest was not touched".into(),
        });
    }
    Ok(())
}

/// The job data folder, created when it is not there.
fn data_folder(
    flag: Option<&Path>,
    s: &coverly_core::settings::Settings,
) -> Result<PathBuf, Failure> {
    let data = crate::settings::data_dir(flag, s)
        .ok_or_else(|| fail("cannot find the app data folder; pass --data-dir"))?;
    let data = std::path::absolute(data)?;
    std::fs::create_dir_all(&data)?;
    Ok(data)
}

fn with_env<T>(data: &Path, tag: JournalTag, run: impl FnOnce(&ApplyEnv) -> T) -> T {
    let (cancel, trash) = (AtomicBool::new(false), process_trash());
    run(&ApplyEnv {
        volume_lost: None,
        tag,
        overrides_dir: None,
        data_dir: data,
        progress: &|_| {},
        cancel: &cancel,
        trash: &*trash,
        tools: None,
    })
}

/// Why a game stays, in a few words.
fn refusal_text(why: &MoveRefusal) -> String {
    match why {
        MoveRefusal::Taken { path } => {
            format!("something is already at {} there", one_line(path))
        }
        MoveRefusal::Changed => "it changed since the last scan; scan again".into(),
        MoveRefusal::Missing => "it is not on the disk; scan again".into(),
        MoveRefusal::Offline { label } => format!("{} is not connected", one_line(label)),
        MoveRefusal::ReadOnly { label } => format!("{} takes no changes", one_line(label)),
        MoveRefusal::SameLocation => "it is already there".into(),
        MoveRefusal::Halfway => {
            "an earlier move of it stopped halfway; resume or undo that one first".into()
        }
        MoveRefusal::Symlink => "there is a symbolic link in it".into(),
        MoveRefusal::TooBigFat32 { file } => {
            format!("{} is too big for a FAT32 disk", one_line(file))
        }
        MoveRefusal::Licence { files } => format!(
            "it holds licence or key files Coverly never reads: {}",
            files
                .iter()
                .map(|f| one_line(f))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn refused_text(refused: &[RefusedGame]) -> String {
    let mut out = String::new();
    for r in refused {
        let _ = writeln!(
            out,
            "  stays  {}: {}",
            one_line(&r.title),
            refusal_text(&r.why)
        );
    }
    out
}

fn preview_text(preview: &MovePreview, roots: &[RootStatus]) -> String {
    let label = |id: &str| location_name(roots, id).map_or_else(|_| id.into(), |n| one_line(&n));
    let mut out = String::new();
    for leg in &preview.legs {
        let _ = writeln!(
            out,
            "{} → {}: {}",
            label(&leg.from),
            label(&leg.to),
            games_text(leg.games.len() as u64)
        );
        for g in &leg.games {
            let _ = writeln!(
                out,
                "  {:>9}  {} → {}",
                human_bytes(g.size),
                one_line(&g.unit_from),
                one_line(&g.unit_to)
            );
        }
    }
    out.push_str(&refused_text(&preview.refused));
    for title in &preview.along {
        let _ = writeln!(
            out,
            "note: {} shares a folder with one of them and goes too",
            one_line(title)
        );
    }
    if !preview.gamelist_systems.is_empty() {
        let _ = writeln!(
            out,
            "note: the gamelist.xml of {} keeps its entries where they are",
            preview.gamelist_systems.join(", ")
        );
    }
    let _ = write!(out, "{} to move", human_bytes(preview.bytes));
    if preview.needed > 0 {
        let _ = write!(out, ", {} needed there", human_bytes(preview.needed));
    }
    if let Some(free) = preview.free {
        let _ = write!(out, ", {} free", human_bytes(free));
    }
    out.push('\n');
    out
}

/// `leg` without the big games the user leaves out.
fn confirmed(
    leg: &MoveLeg,
    args: &MoveArgs,
    prompt: Option<Box<dyn crate::organize::Prompt>>,
) -> Result<MoveLeg, Failure> {
    let Some(large) = large_transfer(&leg.plan) else {
        return Ok(leg.clone());
    };
    let replan = |declined: &[Decision]| {
        let mut plan = leg.plan.clone();
        for item in &mut plan.items {
            if declined.iter().any(|d| d.item == item.id) {
                item.action = OrganizeAction::Left {
                    reason: LeftReason::NotConfirmed,
                };
            }
        }
        Ok(plan)
    };
    let all = if args.yes_large {
        Some(crate::organize::Answer::All)
    } else if args.skip_large {
        Some(crate::organize::Answer::No)
    } else {
        None
    };
    let plan = crate::organize::confirm_large(leg.plan.clone(), large, all, prompt, &replan)?;
    let goes = |item: usize| plan.items.iter().any(|i| i.id == item && i.moves_in());
    Ok(MoveLeg {
        games: leg.games.iter().filter(|g| goes(g.item)).cloned().collect(),
        plan,
        ..leg.clone()
    })
}

/// Records how a run of a move ended, makes the library follow the files
/// and reads both locations again.
fn record_move(
    db: &mut LibraryDb,
    dir: &Path,
    data: &Path,
    library: &Library,
    import: &str,
    outcome: &Result<OrganizeReport, ApplyError>,
) -> Result<(), Failure> {
    let (status, counts) = match outcome {
        Ok(report) => {
            if let Some(job) = &report.job {
                db.set_import_job(import, job).map_err(library_failure)?;
            }
            (import_status(report), ImportCounts::from_report(report, 0))
        }
        Err(_) => (ImportStatus::Failed, ImportCounts::default()),
    };
    db.finish_import(import, status, &counts, now_unix())
        .map_err(library_failure)?;
    settle(db, dir, data)?;
    let row = db.import(import).map_err(library_failure)?;
    let layout = layout_of(library)?;
    for id in [row.from_root, row.root_id].into_iter().flatten() {
        if let Ok(fresh) = db.resolve_root(&id, &OsVolumeResolver) {
            sync_root(db, &fresh, &layout, &SystemDb::builtin(), Some(data))?;
        }
    }
    Ok(())
}

/// What a run did, in words, and whether it stopped before the end.
fn move_report_text(report: &OrganizeReport, games: usize) -> String {
    let stay = report.failed + report.skipped;
    let mut out = format!(
        "Moved {} of {}{}\n",
        report.moved + report.copied,
        games_text(games as u64),
        if stay > 0 {
            format!("; {stay} could not move")
        } else {
            String::new()
        }
    );
    for o in &report.items {
        match &o.status {
            ItemStatus::Failed { kind, detail } => {
                let _ = writeln!(out, "  failed: {}: {}", kind.as_str(), one_line(detail));
            }
            ItemStatus::CopiedNotRemoved if o.in_use.is_empty() => out.push_str(
                "  one was copied, but the original could not be removed: it is in both places\n",
            ),
            _ => {}
        }
        for left in &o.companions_left {
            let _ = writeln!(
                out,
                "  left behind: {}",
                one_line(&left.display().to_string())
            );
        }
        for open in &o.in_use {
            let _ = writeln!(
                out,
                "  open in a program, so its game is in both places: {} \
                 (what is saved now is only in the original)",
                one_line(&open.display().to_string())
            );
        }
    }
    for to in &report.originals_renamed {
        let _ = writeln!(
            out,
            "  another file took the name of an original that was about to go; the original is now {}",
            one_line(&to.display().to_string())
        );
    }
    if let Some(job) = &report.job {
        let _ = writeln!(out, "Undo with `coverly undo --job {job}`");
    }
    out
}

fn paused_failure(report: &OrganizeReport) -> Option<Failure> {
    report.paused.as_ref()?;
    let why = report.pause_reason.map_or("volume", |k| k.as_str());
    Some(Failure {
        code: 5,
        message: match &report.job {
            Some(job) => format!(
                "paused: {why}; continue with `coverly library move --resume {job}` \
                 (or undo with `coverly undo --job {job}`)"
            ),
            None => format!("paused: {why}; nothing was moved. Run the same command later"),
        },
    })
}

pub(crate) fn move_games(dir: &Path, args: &MoveArgs) -> Result<(), Failure> {
    let mut db = open_db(dir)?;
    let library = require_library(&db)?;
    let cli = crate::settings::load_cli_settings();
    let data = data_folder(args.data_dir.as_deref(), &cli.settings)?;
    if let Some(job) = &args.resume {
        return resume_move(&mut db, dir, &data, &library, job, args.json);
    }
    let roots = db
        .refresh_roots(&OsVolumeResolver)
        .map_err(library_failure)?;
    let resumable = |import: &str, job: Option<&str>| resumable_job(&data, import, job);
    db.settle_interrupted(&resumable).map_err(library_failure)?;
    settle(&mut db, dir, &data)?;
    let to = args.to.clone().unwrap_or_default();
    location_in(&roots, &to)?;
    let games = match &args.from {
        None if args.games.is_empty() => {
            return Err(Failure::usage(
                "say what to move: --game GAME_ID or --from LOCATION_ID",
            ))
        }
        None => args.games.clone(),
        Some(from) => {
            location_in(&roots, from)?;
            let view = db
                .storage_view(&OsVolumeResolver)
                .map_err(library_failure)?;
            let wanted = |s: &String| args.systems.is_empty() || args.systems.contains(s);
            view.games
                .into_iter()
                .filter(|g| &g.root_id == from && wanted(&g.system_id))
                .map(|g| g.id)
                .collect()
        }
    };
    if games.is_empty() {
        return print_stdout("Nothing to move: no game there matches\n");
    }
    let layout = layout_of(&library)?;
    let mut preview = plan_move(
        &db,
        &OsVolumeResolver,
        &layout,
        &SystemDb::builtin(),
        &cli.settings.organize.companion_exts,
        &data,
        &MoveRequest { games, to },
    )
    .map_err(|e| match e {
        LibraryDbError::NotFound => {
            Failure::usage("no such game (see `coverly library storage --by game`)")
        }
        e => library_failure(e),
    })?;
    if !args.apply {
        if args.json {
            return print_json(&json!(preview));
        }
        let mut text = preview_text(&preview, &roots);
        if !preview.enough {
            text.push_str("There is not enough space there\n");
        }
        text.push_str("Nothing was touched; move them with --apply\n");
        return print_stdout(&text);
    }
    if !preview.enough {
        return Err(fail(format!(
            "not enough space: {} needed, {} free; nothing was moved",
            human_bytes(preview.needed),
            human_bytes(preview.free.unwrap_or(0))
        )));
    }
    preview.legs = preview
        .legs
        .iter()
        .map(|leg| confirmed(leg, args, crate::organize::terminal_prompt()))
        .collect::<Result<_, _>>()?;
    preview.legs.retain(|leg| !leg.games.is_empty());

    let mut text = preview_text(&preview, &roots);
    let group = (preview.legs.len() > 1).then(new_group_id);
    let (mut moved, mut failed, mut jobs) = (0, 0, Vec::new());
    let mut paused = None;
    for leg in &preview.legs {
        // The question about a large move may have waited a long time.
        let (from, to) = (&leg.plan.source_root, &leg.plan.target_root);
        let held = Some(HeldDisks::of(to, from));
        let disks = job_disks(&OsVolumeResolver, to, Some(from));
        check_leg_places(&db, &OsVolumeResolver, leg).map_err(library_failure)?;
        let (row, lease) = db.claim_move(leg, now_unix()).map_err(library_failure)?;
        let mut plan = leg.plan.clone();
        plan.import = Some(ImportTag {
            library_id: library.id.clone(),
            import_id: row.id.clone(),
        });
        confirm_claimed(&mut db, &OsVolumeResolver, &row.id, disks.as_ref(), &plan)
            .map_err(library_failure)?;
        let tag = JournalTag {
            group: group.clone(),
            location: Some(LocationTag {
                library_id: library.id.clone(),
                root_id: leg.to.clone(),
            }),
            disks,
            held,
        };
        let outcome = with_env(&data, tag, |env| apply_organize(&plan, env));
        record_move(&mut db, dir, &data, &library, &row.id, &outcome)?;
        drop(lease);
        let report =
            outcome.map_err(|e| crate::organize::apply_failure(e, Some(&plan.target_root)))?;
        moved += report.moved + report.copied;
        failed += report.failed + report.skipped;
        jobs.extend(report.job.clone());
        text.push_str(&move_report_text(&report, leg.games.len()));
        paused = paused_failure(&report);
        if paused.is_some() {
            break;
        }
    }
    if args.json {
        print_json(&json!({
            "moved": moved,
            "failed": failed,
            "refused": preview.refused,
            "jobs": jobs,
        }))?;
    } else {
        print_stdout(&text)?;
    }
    if let Some(paused) = paused {
        return Err(paused);
    }
    let stay = failed + preview.refused.len();
    if stay > 0 {
        return Err(fail(format!(
            "{} could not move and stay where they were",
            games_text(stay as u64)
        )));
    }
    Ok(())
}

fn resume_move(
    db: &mut LibraryDb,
    dir: &Path,
    data: &Path,
    library: &Library,
    job: &str,
    as_json: bool,
) -> Result<(), Failure> {
    let plan = load_plan(data, job).map_err(|e| crate::organize::apply_failure(e, None))?;
    let row = plan
        .import
        .as_ref()
        .filter(|tag| tag.library_id == library.id)
        .and_then(|tag| db.import(&tag.import_id).ok())
        .filter(|row| row.from_root.is_some())
        .ok_or_else(|| Failure::usage(format!("job {job} is not a move of this library")))?;
    // The disks as they are now: another one may be mounted where a
    // location was.
    crate::library::check_resumed_places(Some(dir), data, job)?;
    let lease = db.reclaim_import(&row.id).map_err(library_failure)?;
    let outcome = with_env(data, JournalTag::default(), |env| resume_organize(job, env));
    record_move(db, dir, data, library, &row.id, &outcome)?;
    drop(lease);
    let report = outcome.map_err(|e| crate::organize::apply_failure(e, None))?;
    if as_json {
        print_json(
            &json!({ "moved": report.moved + report.copied, "failed": report.failed + report.skipped, "jobs": [job] }),
        )?;
    } else {
        print_stdout(&move_report_text(&report, plan.items.len()))?;
    }
    paused_failure(&report).map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use coverly_core::organize::{ItemKind, OrganizeItem, OrganizePlan, TransferMode};

    #[test]
    fn a_move_names_the_originals_that_were_renamed() {
        let report = OrganizeReport {
            copied: 1,
            originals_renamed: vec![PathBuf::from("Boy (1).gb")],
            ..OrganizeReport::default()
        };
        let text = move_report_text(&report, 1);
        assert!(text.contains("the original is now Boy (1).gb"), "{text}");
    }

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: MoveArgs,
    }

    fn args(extra: &[&str]) -> MoveArgs {
        let mut all = vec!["x", "--game", "g", "--to", "b", "--apply"];
        all.extend(extra);
        Cli::parse_from(all).args
    }

    /// Two games of 10 GB and 10 bytes between two disks.
    fn leg() -> MoveLeg {
        let mut plan = OrganizePlan::new(Path::new("/a"), Path::new("/b"), TransferMode::Copy);
        let mut games = Vec::new();
        for (id, size) in [(0, 10_000_000_000), (1, 10)] {
            let rel = format!("GB/{id}.gb");
            plan.items.push(OrganizeItem {
                size,
                sources: vec![rel.clone().into()],
                target: Some(rel.clone().into()),
                action: OrganizeAction::Auto,
                ..OrganizeItem::new(id, ItemKind::File)
            });
            games.push(coverly_core::library::moves::MovedUnit {
                game_id: id.to_string(),
                item: id,
                from_rel: rel.clone(),
                to_rel: rel.clone(),
                unit_from: rel.clone(),
                unit_to: rel,
                size,
            });
        }
        MoveLeg {
            from: "a".into(),
            to: "b".into(),
            plan,
            games,
        }
    }

    #[test]
    fn a_large_move_asks_as_organize_does() {
        let refused = confirmed(&leg(), &args(&[]), None).unwrap_err();
        assert!(
            refused.message.contains("--yes-large"),
            "{}",
            refused.message
        );
        assert_eq!(
            confirmed(&leg(), &args(&["--yes-large"]), None)
                .unwrap()
                .games
                .len(),
            2
        );
        let small = confirmed(&leg(), &args(&["--skip-large"]), None).unwrap();
        assert_eq!(small.games.len(), 1);
        assert_eq!(small.games[0].game_id, "1");
    }
}
