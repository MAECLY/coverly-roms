//! `coverly library play`: read play data from RetroArch runtime logs,
//! RetroArch's history or ES-DE gamelists (tanda C spec §7.3). A dry run
//! by default: it prints what would be imported and writes nothing; with
//! `--apply` it writes and prints the undo id. The files read are never
//! written. Also the helpers `library game` and `library tag` share.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use coverly_core::library::collections::exchange::MatchMethod;
use coverly_core::library::play::import::{read_play_import, PlayImportKind, PlayRecord};
use coverly_core::library::play::time::{civil_date, local_offset_secs, parse_utc_offset};
use coverly_core::library::play::{PlayError, PlayField, PlayerField};
use coverly_core::library::tags::TagError;
use coverly_core::profiles::builtin_profiles;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::OsVolumeResolver;

use crate::{print_stdout, Failure};

#[derive(Debug, Subcommand)]
pub(crate) enum PlayCommand {
    /// Read play time, last played and play count from RetroArch or ES-DE
    /// and show what would be imported (dry run unless --apply). The files
    /// read are never changed.
    Import(ImportArgs),
    /// Take back an import by the undo id it printed (the newest 50 are
    /// kept).
    Undo(UndoArgs),
}

#[derive(Debug, Args)]
pub(crate) struct ImportArgs {
    /// RetroArch's `playlists/logs` folder, its `content_history.lpl`, or
    /// an ES-DE gamelists folder or `gamelist.xml`.
    #[arg(value_name = "PATH")]
    path: PathBuf,
    /// retroarch-logs, retroarch-history or esde.
    #[arg(long = "from", value_name = "KIND")]
    from: String,
    /// The UTC offset the files' local times were written in (default:
    /// this computer's), as ±HH:MM.
    #[arg(long, value_name = "±HH:MM", allow_hyphen_values = true)]
    utc_offset: Option<String>,
    /// Also apply the games matched only by name (left out by default).
    #[arg(long)]
    include_name_matches: bool,
    /// Write the import (without it nothing is written).
    #[arg(long)]
    apply: bool,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
pub(crate) struct UndoArgs {
    /// The undo id an import printed.
    #[arg(value_name = "UNDO_ID")]
    id: i64,
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Exit 2 for what the person can fix, 1 for the database.
pub(crate) fn play_failure(e: PlayError) -> Failure {
    let code = match &e {
        PlayError::Db(_) => 1,
        _ => 2,
    };
    let message = match &e {
        PlayError::LocationOffline(label) => {
            format!("location-offline: {label} is not connected; connect it and try again")
        }
        PlayError::NoLibrary => {
            "no-library: no library yet; create one with `coverly library create`".into()
        }
        other => format!("{}: {other}", other.code()),
    };
    Failure { code, message }
}

/// Exit 2 for what the person can fix, 1 for the database.
pub(crate) fn tag_failure(e: TagError) -> Failure {
    let code = match &e {
        TagError::Db(_) => 1,
        _ => 2,
    };
    let message = match &e {
        TagError::LocationOffline(label) => {
            format!("location-offline: {label} is not connected; connect it and try again")
        }
        TagError::NoLibrary => {
            "no-library: no library yet; create one with `coverly library create`".into()
        }
        other => format!("{}: {other}", other.code()),
    };
    Failure { code, message }
}

/// `--utc-offset`, or this computer's offset, or UTC.
pub(crate) fn offset_of(flag: Option<&str>) -> Result<i32, Failure> {
    match flag {
        Some(s) => parse_utc_offset(s).ok_or_else(|| {
            Failure::usage(format!(
                "bad-play-value: --utc-offset takes ±HH:MM within ±14:00, not {s}"
            ))
        }),
        None => Ok(local_offset_secs().unwrap_or(0)),
    }
}

/// Where a value came from, for people.
pub(crate) fn source_label(source: &str) -> &'static str {
    match source {
        "user" => "edited",
        "retroarch" => "RetroArch",
        "retroarch-history" => "RetroArch history",
        "esde" => "ES-DE",
        "nointro" => "No-Intro",
        "screenscraper" => "ScreenScraper",
        "scan" => "file name",
        _ => "source",
    }
}

/// Seconds as `H:MM`.
pub(crate) fn hours_minutes(secs: u64) -> String {
    format!("{}:{:02}", secs / 3600, (secs % 3600) / 60)
}

pub(crate) fn date_text(t: i64, offset: i32) -> String {
    let (y, m, d) = civil_date(t, offset);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The player block of `game show` and `game state`.
pub(crate) fn player_text(fields: &[PlayerField], offset: i32) -> String {
    let mut out = String::new();
    for f in fields {
        let value = match (&f.field, &f.value) {
            (_, serde_json::Value::Null) => "(empty)".to_string(),
            (PlayField::Rating, v) => format!("{v}/5"),
            (PlayField::PlayTime, v) => v.as_u64().map_or_else(String::new, hours_minutes),
            (PlayField::LastPlayed, v) => v
                .as_i64()
                .map_or_else(String::new, |t| date_text(t, offset)),
            (_, serde_json::Value::String(s)) => s.clone(),
            (_, v) => v.to_string(),
        };
        if f.source.is_none() && f.value.is_null() {
            continue;
        }
        let source = f
            .source
            .map(|s| format!("  [{}]", source_label(s.as_str())))
            .unwrap_or_default();
        let name = f.field.as_str().replace('_', " ");
        let _ = writeln!(out, "  {name}: {value}{source}");
    }
    out
}

pub(crate) fn run(dir: &Path, cmd: &PlayCommand) -> Result<(), Failure> {
    match cmd {
        PlayCommand::Import(a) => import(dir, a),
        PlayCommand::Undo(a) => undo(dir, a),
    }
}

fn method_text(m: Option<MatchMethod>) -> &'static str {
    match m {
        Some(MatchMethod::Id) => "id",
        Some(MatchMethod::Hash) => "hash",
        Some(MatchMethod::Path) => "path",
        Some(MatchMethod::Name) => "name only",
        None => "-",
    }
}

fn record_text(r: &PlayRecord, offset: i32) -> String {
    let mut parts = Vec::new();
    if let Some(t) = r.play_time {
        parts.push(format!("time {}", hours_minutes(t)));
    }
    if let Some(t) = r.last_played {
        parts.push(format!("last {}", date_text(t, offset)));
    }
    if let Some(n) = r.play_count {
        parts.push(format!("{n}×"));
    }
    if let Some(n) = r.history_rank {
        parts.push(format!("history #{}", n + 1));
    }
    parts.join(", ")
}

fn import(dir: &Path, args: &ImportArgs) -> Result<(), Failure> {
    let kind = PlayImportKind::parse(&args.from).ok_or_else(|| {
        Failure::usage(format!(
            "--from takes retroarch-logs, retroarch-history or esde, not {}",
            args.from
        ))
    })?;
    let offset = offset_of(args.utc_offset.as_deref())?;
    let mut db = super::library::open_db(dir)?;
    let systems = SystemDb::builtin();
    let esde = builtin_profiles()
        .into_iter()
        .find(|p| p.id == "esde")
        .ok_or_else(|| Failure {
            code: 1,
            message: "the ES-DE profile is missing".into(),
        })?;
    let (records, skipped) =
        read_play_import(&args.path, kind, &systems, &esde, offset).map_err(play_failure)?;
    let roots = db
        .roots(&OsVolumeResolver)
        .map_err(super::library::library_failure)?;
    let items = db
        .preview_play_import(&records, &roots, &systems, now_unix())
        .map_err(play_failure)?;
    let chosen: Vec<(String, PlayRecord)> = items
        .iter()
        .filter(|i| i.ticked || (args.include_name_matches && i.game_id.is_some()))
        .filter_map(|i| i.game_id.clone().map(|g| (g, i.record.clone())))
        .collect();
    let unmatched = items.iter().filter(|i| i.game_id.is_none()).count();
    let offline = items
        .iter()
        .filter(|i| i.game_id.is_some() && i.offline)
        .count();
    let name_only = items
        .iter()
        .filter(|i| i.game_id.is_some() && !i.ticked)
        .count();
    let applied = if args.apply {
        Some(
            db.apply_play_import(kind, &chosen, &OsVolumeResolver, now_unix())
                .map_err(play_failure)?,
        )
    } else {
        None
    };
    if args.json {
        let v = serde_json::json!({
            "items": items.iter().map(|i| serde_json::json!({
                "label": i.record.label,
                "game_id": i.game_id,
                "title": i.title,
                "method": i.method,
                "ticked": i.ticked,
                "offline": i.offline,
                "play_time": i.record.play_time,
                "last_played": i.record.last_played,
                "play_count": i.record.play_count,
                "history_rank": i.record.history_rank,
            })).collect::<Vec<_>>(),
            "skipped": skipped,
            "unmatched": unmatched,
            "offline": offline,
            "applied": applied.map(|a| a.0),
            "offline_skipped": applied.map(|a| a.1),
            "undo": applied.map(|a| a.2),
        });
        let text = serde_json::to_string_pretty(&v).map_err(|e| Failure {
            code: 1,
            message: e.to_string(),
        })?;
        return print_stdout(&format!("{text}\n"));
    }
    let mut out = String::new();
    for i in items.iter().filter(|i| i.game_id.is_some()) {
        let mark = if i.ticked || args.include_name_matches {
            "+"
        } else {
            " "
        };
        let off = if i.offline { "  (not connected)" } else { "" };
        let _ = writeln!(
            out,
            "{mark} {}  [{}]  {}{off}",
            i.title.as_deref().unwrap_or(&i.record.label),
            method_text(i.method),
            record_text(&i.record, offset),
        );
    }
    let _ = writeln!(
        out,
        "{} matched, {unmatched} unmatched, {offline} on drives not connected, {skipped} unreadable",
        items.len() - unmatched
    );
    if name_only > 0 && !args.include_name_matches {
        let _ = writeln!(
            out,
            "{name_only} matched by name only are left out; pass --include-name-matches to add them"
        );
    }
    match applied {
        Some((n, off, undo)) => {
            let _ = writeln!(
                out,
                "imported {n} games ({off} skipped: drive not connected); undo id {undo} (`coverly library play undo {undo}`)"
            );
        }
        None => {
            let _ = writeln!(out, "dry run: nothing was written; pass --apply to import");
        }
    }
    print_stdout(&out)
}

fn undo(dir: &Path, args: &UndoArgs) -> Result<(), Failure> {
    let mut db = super::library::open_db(dir)?;
    db.undo_play_import(args.id).map_err(play_failure)?;
    print_stdout("undone: the imported play data is back as it was\n")
}
