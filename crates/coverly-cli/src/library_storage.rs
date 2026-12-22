//! `coverly library storage`, `location main|rule|verify` and `reclaim`
//! (storage spec §8): what takes space, where new games go, whether a
//! location still holds what the library knows, and what can go.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use clap::{Args, Subcommand, ValueEnum};
use coverly_core::library::reclaim::{reclaim_plans, suggest, ReclaimItem, ReclaimKind};
use coverly_core::library::sizes::PartSize;
use coverly_core::library::snapshot::SyncOutcome;
use coverly_core::library::storage::{GameStorage, LocationStorage, StorageView, SystemStorage};
use coverly_core::library::{location_label, LibraryDbError};
use coverly_core::organize::{apply_organize, ApplyEnv, OrganizeReport};
use coverly_core::systems::SystemDb;
use coverly_core::utc_date;
use coverly_core::volumes::OsVolumeResolver;
use coverly_core::write::trash::process_trash;
use coverly_core::write::{JournalTag, LocationTag};
use serde_json::json;

use crate::library::{
    games_text, layout_of, library_failure, location_in, open_db, require_library, state_name,
    sync_root,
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
    let label = location_label(location_in(&roots, &args.id)?);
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
                    one_line(&location_label(location_in(&roots, &r.root_id)?)),
                    r.root_id.clone(),
                ]);
            }
            print_stdout(&table::render(&rows))
        }
        RuleCommand::Set { system, id } => {
            let label = location_label(location_in(&roots, id)?);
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
                        one_line(&location_label(root)),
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
    let label = one_line(&location_label(root));
    let layout = layout_of(&library)?;
    match sync_root(&mut db, root, &layout, &SystemDb::builtin())? {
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
    let bytes: u64 = items.iter().map(|i| i.bytes).sum();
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
    }
    let _ = writeln!(text, "{} in {} item(s)", human_bytes(bytes), items.len());
    if !args.apply {
        text.push_str("Nothing was touched; set them aside with --apply\n");
        return print_stdout(&text);
    }

    let cli = crate::settings::load_cli_settings();
    let data = data_folder(args.data_dir.as_deref(), &cli.settings)?;
    let ids: Vec<String> = items.into_iter().map(|i| i.id).collect();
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
        };
        let report = run_plan(plan, &data, tag)?;
        text.push_str(&crate::organize::render_report(plan, &report));
        if let Some(job) = &report.job {
            let _ = writeln!(text, "Undo with `coverly undo --job {job}`");
        }
        paused |= report.paused.is_some();
        let fresh = db
            .resolve_root(root_id, &OsVolumeResolver)
            .map_err(library_failure)?;
        sync_root(&mut db, &fresh, &layout, &SystemDb::builtin())?;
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

fn run_plan(
    plan: &coverly_core::organize::OrganizePlan,
    data: &Path,
    tag: JournalTag,
) -> Result<OrganizeReport, Failure> {
    let (cancel, trash) = (AtomicBool::new(false), process_trash());
    let env = ApplyEnv {
        volume_lost: None,
        tag,
        overrides_dir: None,
        data_dir: data,
        progress: &|_| {},
        cancel: &cancel,
        trash: &*trash,
        tools: None,
    };
    apply_organize(plan, &env)
        .map_err(|e| crate::organize::apply_failure(e, Some(&plan.target_root)))
}
