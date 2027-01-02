//! `coverly covers`: pictures that are where the frontend does not look,
//! as an earlier version wrote them, and moving them to the folder it
//! reads (dry run unless `--apply`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use clap::Args;
use coverly_core::art::misplaced::{move_covers, plan_covers, Left, MovePlan, MovedCovers};
use coverly_core::art::{resolve_art, Misplaced};
use coverly_core::paths::AppDirs;
use coverly_core::profiles::{fit_to_root, Media, Profile};
use coverly_core::scan::scan_library;
use coverly_core::systems::SystemDb;
use coverly_core::write::{prune_jobs_at, JournalTag};
use serde_json::json;

use crate::profile::{check_root, choose_profile};
use crate::{print_stdout, table, Failure};

#[derive(Debug, Args)]
pub struct CoversArgs {
    /// Library root (e.g. the SD card), the folder holding `ROMS`, `Roms`…
    root: PathBuf,
    /// Layout profile id (see `coverly profiles`), or `auto` to detect it
    /// (default: the `default_profile` setting, else `auto`).
    #[arg(long, value_name = "ID|auto")]
    profile: Option<String>,
    /// Move them (one job, `coverly undo` puts them back).
    #[arg(long)]
    apply: bool,
    /// Print JSON.
    #[arg(long)]
    json: bool,
    /// Data folder (job journals for `coverly undo`; default: the backup
    /// location setting, else the app data folder).
    #[arg(long, value_name = "DIR")]
    data_dir: Option<PathBuf>,
}

pub fn run(args: &CoversArgs) -> Result<(), Failure> {
    check_root(&args.root)?;
    let root = std::path::absolute(&args.root)?;
    let cli = crate::settings::load_cli_settings();
    let s = &cli.settings;
    let db = SystemDb::builtin();
    let chosen = choose_profile(&root, args.profile.as_deref(), &cli)?;
    let profile = s.art_profile(&fit_to_root(&chosen.profile, &root, &db));
    let scan = scan_library(
        &root,
        &profile,
        &db,
        &crate::settings::scan_options(s, args.data_dir.as_deref()),
    );
    let plan = plan_covers(&root, &resolve_art(&scan, &profile, &db, &Media::ALL));
    let done = if args.apply && !plan.moves.is_empty() {
        let data = crate::settings::data_dir(args.data_dir.as_deref(), s);
        let dirs = AppDirs::resolve(None, data.as_deref())
            .ok_or_else(|| fail("cannot find the app data folder; pass --data-dir"))?;
        let done = move_covers(
            &root,
            &dirs.data,
            &plan,
            JournalTag::default(),
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .map_err(fail)?;
        let keep = s.apply_options(&root);
        // Pruning only frees space: failing to prune is not an error.
        let _ = prune_jobs_at(
            &dirs.data,
            keep.keep_jobs,
            keep.keep_organize_days,
            SystemTime::now(),
        );
        Some(done)
    } else {
        None
    };
    let text = if args.json {
        as_json(&root, &profile, &plan, done.as_ref())?
    } else {
        as_text(&root, &profile, &plan, done.as_ref())
    };
    print_stdout(&text)?;
    match done.and_then(|d| d.stopped) {
        Some(e) => Err(fail(format!(
            "{e}; the pictures already moved stay moved. Run the same command again to go on, or `coverly undo`."
        ))),
        None => Ok(()),
    }
}

fn fail(e: impl std::fmt::Display) -> Failure {
    Failure {
        code: 1,
        message: e.to_string(),
    }
}

fn why(left: Left) -> &'static str {
    match left {
        Left::Taken => "another picture is there already",
        Left::Shared => "two games want that name or that picture",
        Left::Link => "a link is on the way",
        Left::Gone => "it is not there any more",
        Left::Failed => "the disk refused",
    }
}

/// `1 picture`, `2 pictures`.
pub(crate) fn pictures(n: usize) -> String {
    format!("{n} picture{}", if n == 1 { "" } else { "s" })
}

fn rel(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let parts: Vec<_> = rel.iter().map(|c| c.to_string_lossy()).collect();
    parts.join("/")
}

fn folder(root: &Path, file: &Path) -> String {
    table::one_line(&rel(root, file.parent().unwrap_or(root)))
}

/// One row per pair of folders, then what stays and why.
fn as_text(root: &Path, profile: &Profile, plan: &MovePlan, done: Option<&MovedCovers>) -> String {
    let left = done.map_or(&plan.left, |d| &d.left);
    if plan.moves.is_empty() && left.is_empty() {
        return format!("Every picture is where {} looks.\n", profile.name);
    }
    let mut pairs: BTreeMap<(String, String), usize> = BTreeMap::new();
    for m in &plan.moves {
        let pair = (folder(root, &m.from), folder(root, &m.to));
        *pairs.entry(pair).or_default() += 1;
    }
    let mut rows = vec![vec!["PICTURES".into(), "FROM".into(), "TO".to_string()]];
    for ((from, to), n) in pairs {
        rows.push(vec![n.to_string(), from, to]);
    }
    let mut text = String::new();
    if !plan.moves.is_empty() {
        text = table::render(&rows);
        text.push('\n');
    }
    let _ = match done {
        Some(d) => writeln!(
            text,
            "Moved {}. `coverly undo` puts them back.",
            pictures(d.moved)
        ),
        None if plan.moves.is_empty() => Ok(()),
        None => writeln!(
            text,
            "{} ({}) not where {} looks. Nothing was written: add --apply to move.",
            pictures(plan.moves.len()),
            table::human_bytes(plan.bytes),
            profile.name
        ),
    };
    if let Some((w, h)) = plan.moves.iter().find_map(|m| m.fit) {
        let _ = writeln!(
            text,
            "{} shows covers at their own size: larger ones are reduced to {w}x{h}. Undo gives back the originals.",
            profile.name
        );
    }
    if !left.is_empty() {
        let verb = if left.len() == 1 { "stays" } else { "stay" };
        let _ = writeln!(text, "{} {verb}:", left.len());
        for (m, left) in left {
            let from = table::one_line(&rel(root, &m.from));
            let _ = writeln!(text, "  {from}: {}", why(*left));
        }
    }
    text
}

fn as_json(
    root: &Path,
    profile: &Profile,
    plan: &MovePlan,
    done: Option<&MovedCovers>,
) -> Result<String, Failure> {
    let one = |m: &Misplaced| {
        json!({
            "game": rel(root, &m.rom),
            "media": m.media.key(),
            "from": rel(root, &m.from),
            "to": rel(root, &m.to),
            "max_size": m.fit.map(|(w, h)| [w, h]),
        })
    };
    let left = done.map_or(&plan.left, |d| &d.left);
    let left: Vec<_> = left
        .iter()
        .map(|(m, left)| {
            let mut v = one(m);
            v["reason"] = why(*left).into();
            v
        })
        .collect();
    let v = json!({
        "profile": profile.id,
        "applied": done.is_some(),
        "bytes": plan.bytes,
        "moves": plan.moves.iter().map(one).collect::<Vec<_>>(),
        "left": left,
        "moved": done.map_or(0, |d| d.moved),
        "job": done.and_then(|d| d.job.clone()),
    });
    let mut text = serde_json::to_string_pretty(&v).map_err(fail)?;
    text.push('\n');
    Ok(text)
}
