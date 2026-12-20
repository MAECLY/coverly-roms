//! Play data read from RetroArch and ES-DE (tanda C spec C9–C11): runtime
//! logs (`.lrtl`), `content_history.lpl` and `gamelist.xml`, only from
//! what the person picks, always previewed, applied with undo. Nothing is
//! ever written to those files or next to them; key and licence files are
//! refused by name; symlinks are not followed out of the chosen folder.

use std::collections::{BTreeSet, HashMap};
use std::io::Read;
use std::path::Path;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::time::{parse_local, parse_runtime};
use super::{PlayError, PlayField, PlaySource, PlayStatus, MAX_PLAY_COUNT, MAX_PLAY_TIME};
use crate::dedupe::keeper::Played;
use crate::library::collections::exchange::{
    gamelist_label, gamelist_path, label, read_bounded, read_lpl, walk_gamelist, ImportedItem,
    MatchMethod,
};
use crate::library::{LibraryDb, RootState, RootStatus};
use crate::profiles::Profile;
use crate::systems::SystemDb;
use crate::volumes::VolumeResolver;

/// The largest runtime log read.
pub const MAX_LRTL_BYTES: u64 = 64 * 1024;
/// The most runtime logs read from one folder.
pub const MAX_LRTL_FILES: usize = 20_000;
/// The most `gamelist.xml` files read from one ES-DE folder.
pub const MAX_GAMELIST_FILES: usize = 300;
/// A last played later than now plus this is a wrong clock: dropped.
pub const FUTURE_SLACK: i64 = 86_400;
/// How many play-import undo rows a library keeps.
pub const KEEP_PLAY_UNDO: i64 = 50;

/// What a play import reads (C9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayImportKind {
    /// A folder of RetroArch runtime logs.
    RetroarchLogs,
    /// One RetroArch `content_history.lpl`.
    RetroarchHistory,
    /// One `gamelist.xml`, or a folder of system folders holding them.
    Esde,
}

impl PlayImportKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PlayImportKind::RetroarchLogs => "retroarch-logs",
            PlayImportKind::RetroarchHistory => "retroarch-history",
            PlayImportKind::Esde => "esde",
        }
    }

    pub fn parse(s: &str) -> Option<PlayImportKind> {
        Some(match s {
            "retroarch-logs" => PlayImportKind::RetroarchLogs,
            "retroarch-history" => PlayImportKind::RetroarchHistory,
            "esde" => PlayImportKind::Esde,
            _ => return None,
        })
    }

    /// The source its rows are kept under.
    pub fn source(self) -> PlaySource {
        match self {
            PlayImportKind::RetroarchLogs => PlaySource::Retroarch,
            PlayImportKind::RetroarchHistory => PlaySource::RetroarchHistory,
            PlayImportKind::Esde => PlaySource::Esde,
        }
    }
}

/// One entry of play data as read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayRecord {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub rel_in_system: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub crc32: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub system_id: Option<String>,
    /// The RetroArch core of a per-core log folder.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub core: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub play_time: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub last_played: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub play_count: Option<u32>,
    /// Position in the history, most recent first.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub history_rank: Option<u32>,
}

impl PlayRecord {
    fn has_data(&self) -> bool {
        self.play_time.is_some()
            || self.last_played.is_some()
            || self.play_count.is_some()
            || self.history_rank.is_some()
    }

    /// Two records of one game in one import: the largest time and count,
    /// the latest date, the best history rank (C8).
    fn merge(&mut self, other: &PlayRecord) {
        self.play_time = self.play_time.max(other.play_time);
        self.last_played = self.last_played.max(other.last_played);
        self.play_count = self.play_count.max(other.play_count);
        self.history_rank = match (self.history_rank, other.history_rank) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }
}

fn io(e: std::io::Error) -> PlayError {
    PlayError::Db(crate::library::LibraryDbError::Io(e.to_string()))
}

fn fmt(msg: &str) -> PlayError {
    PlayError::ImportFormat(msg.to_string())
}

/// A JSON value RetroArch writes as a string (or, leniently, a number).
fn str_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// One runtime log (C9). Each field is read on its own: a bad one is
/// dropped, the others kept; `None` when nothing valid is left.
pub fn read_lrtl(
    text: &str,
    stem: &str,
    core: Option<&str>,
    offset_secs: i32,
) -> Option<PlayRecord> {
    let doc: Value = serde_json::from_str(text).ok()?;
    let obj = doc.as_object()?;
    let play_time = obj
        .get("runtime")
        .and_then(str_of)
        .and_then(|s| parse_runtime(&s))
        .filter(|t| *t <= MAX_PLAY_TIME as u64);
    let last_played = obj
        .get("last_played")
        .and_then(str_of)
        .and_then(|s| parse_local(&s))
        .map(|t| t.to_unix(offset_secs));
    let play_count = obj
        .get("play_count")
        .and_then(str_of)
        .and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|n| i64::from(*n) <= MAX_PLAY_COUNT);
    let rec = PlayRecord {
        label: label(stem),
        core: core.and_then(|c| crate::sources::clean_text(c, 128)),
        play_time,
        last_played,
        play_count,
        ..PlayRecord::default()
    };
    (!rec.label.is_empty() && rec.has_data()).then_some(rec)
}

fn is_lrtl(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case("lrtl"))
}

/// Reads one file of at most `max` bytes as UTF-8; `None` when larger,
/// unreadable or not text.
fn read_small(path: &Path, max: u64) -> Option<String> {
    let f = std::fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    f.take(max + 1).read_to_end(&mut buf).ok()?;
    if buf.len() as u64 > max {
        return None;
    }
    let text = String::from_utf8(buf).ok()?;
    Some(
        text.strip_prefix('\u{feff}')
            .map(str::to_string)
            .unwrap_or(text),
    )
}

/// The entries of `dir`, as `(name, is_dir, is_file)`, symlinks left out.
fn plain_entries(dir: &Path) -> Result<Vec<(String, bool, bool)>, PlayError> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).map_err(io)?.flatten() {
        let Ok(meta) = std::fs::symlink_metadata(e.path()) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        out.push((
            e.file_name().to_string_lossy().into_owned(),
            meta.is_dir(),
            meta.is_file(),
        ));
    }
    out.sort();
    Ok(out)
}

/// The runtime logs of a folder (C9): `.lrtl` files in it (aggregate
/// logging) and in its subfolders (per-core logging, the subfolder names
/// the core), no deeper; at most [`MAX_LRTL_FILES`], each at most
/// [`MAX_LRTL_BYTES`]. Returns the records and how many files were
/// skipped (too large, unreadable, nothing valid, over the cap).
pub fn scan_lrtl_folder(
    dir: &Path,
    offset_secs: i32,
) -> Result<(Vec<PlayRecord>, usize), PlayError> {
    let meta = std::fs::symlink_metadata(dir).map_err(io)?;
    if !meta.is_dir() {
        return Err(fmt("not a folder"));
    }
    let mut files: Vec<(std::path::PathBuf, String, Option<String>)> = Vec::new();
    let mut unread = 0usize;
    for (name, is_dir, is_file) in plain_entries(dir)? {
        if is_file && is_lrtl(&name) {
            files.push((dir.join(&name), name, None));
        } else if is_dir {
            // An unreadable subfolder is skipped, not the whole import.
            let Ok(inner_entries) = plain_entries(&dir.join(&name)) else {
                unread += 1;
                continue;
            };
            for (inner, _, inner_file) in inner_entries {
                if inner_file && is_lrtl(&inner) {
                    files.push((dir.join(&name).join(&inner), inner, Some(name.clone())));
                }
            }
        }
    }
    let mut skipped = files.len().saturating_sub(MAX_LRTL_FILES) + unread;
    let mut out = Vec::new();
    for (path, name, core) in files.into_iter().take(MAX_LRTL_FILES) {
        if crate::consoles::is_key_material(&name) {
            skipped += 1;
            continue;
        }
        let stem = name
            .rsplit_once('.')
            .map(|(s, _)| s.to_string())
            .unwrap_or_default();
        match read_small(&path, MAX_LRTL_BYTES)
            .and_then(|t| read_lrtl(&t, &stem, core.as_deref(), offset_secs))
        {
            Some(r) => out.push(r),
            None => skipped += 1,
        }
    }
    Ok((out, skipped))
}

/// `content_history.lpl` (C9): played, in order (most recent first), no
/// times.
pub fn read_history(text: &str, systems: &SystemDb) -> Result<Vec<PlayRecord>, PlayError> {
    let list = read_lpl(text, systems)?;
    Ok(list
        .items
        .into_iter()
        .enumerate()
        .map(|(i, it)| PlayRecord {
            label: it.label,
            path: it.path,
            crc32: it.crc32,
            system_id: it.system_id,
            history_rank: u32::try_from(i).ok(),
            ..PlayRecord::default()
        })
        .collect())
}

/// The play data of one `gamelist.xml` of system folder `folder` (C9):
/// `playcount`, `lastplayed` (local time) and, when present, `gametime`
/// (seconds). Bad values are dropped one by one; a game with nothing valid
/// is left out.
pub fn read_gamelist_play(
    text: &str,
    folder: &str,
    systems: &SystemDb,
    esde: &Profile,
    offset_secs: i32,
) -> Result<Vec<PlayRecord>, PlayError> {
    let system_id = systems
        .resolve_folder_in(Some(esde), folder)
        .map(|s| s.id.clone());
    let mut out = Vec::new();
    walk_gamelist(
        text,
        &["path", "name", "playcount", "lastplayed", "gametime"],
        |g| {
            let get = |k: &str| g.get(k).map(|v| v.trim()).filter(|v| !v.is_empty());
            let Some((p, rel)) = gamelist_path(g.get("path").map(String::as_str).unwrap_or(""))
            else {
                return;
            };
            let played = Played::from_fields(get);
            let rec = PlayRecord {
                label: gamelist_label(g.get("name").map(String::as_str).unwrap_or(""), &rel),
                path: Some(p),
                rel_in_system: Some(rel),
                system_id: system_id.clone(),
                play_count: Some(played.playcount)
                    .filter(|n| *n > 0 && i64::from(*n) <= MAX_PLAY_COUNT),
                last_played: played
                    .lastplayed
                    .as_deref()
                    .and_then(parse_local)
                    .map(|t| t.to_unix(offset_secs)),
                play_time: get("gametime")
                    .filter(|v| v.chars().all(|c| c.is_ascii_digit()) && v.len() <= 12)
                    .and_then(|v| v.parse::<u64>().ok())
                    .filter(|t| *t > 0 && *t <= MAX_PLAY_TIME as u64),
                ..PlayRecord::default()
            };
            if rec.has_data() {
                out.push(rec);
            }
        },
    )?;
    Ok(out)
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// One `gamelist.xml`, or a folder: its own `gamelist.xml` and those of
/// its system subfolders (at most [`MAX_GAMELIST_FILES`]). In a folder, a
/// file that cannot be read is counted as skipped.
pub fn scan_esde(
    path: &Path,
    systems: &SystemDb,
    esde: &Profile,
    offset_secs: i32,
) -> Result<(Vec<PlayRecord>, usize), PlayError> {
    if crate::consoles::is_key_material(&file_name_of(path)) {
        return Err(fmt("key or licence file"));
    }
    let meta = std::fs::symlink_metadata(path).map_err(io)?;
    let folder_of = |p: &Path| {
        p.parent()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    if meta.is_file() {
        let text = read_bounded(path)?;
        return Ok((
            read_gamelist_play(&text, &folder_of(path), systems, esde, offset_secs)?,
            0,
        ));
    }
    if !meta.is_dir() {
        return Err(fmt("not a file or folder"));
    }
    let mut files = Vec::new();
    let mut unread = 0usize;
    for (name, is_dir, is_file) in plain_entries(path)? {
        if is_file && name.eq_ignore_ascii_case("gamelist.xml") {
            files.push(path.join(&name));
        } else if is_dir {
            let sub = path.join(&name);
            // An unreadable system folder is skipped, not the whole import.
            let Ok(inner_entries) = plain_entries(&sub) else {
                unread += 1;
                continue;
            };
            for (inner, _, inner_file) in inner_entries {
                if inner_file && inner.eq_ignore_ascii_case("gamelist.xml") {
                    files.push(sub.join(inner));
                }
            }
        }
    }
    let mut skipped = files.len().saturating_sub(MAX_GAMELIST_FILES) + unread;
    let mut out = Vec::new();
    for f in files.into_iter().take(MAX_GAMELIST_FILES) {
        match read_bounded(&f)
            .map_err(PlayError::from)
            .and_then(|t| read_gamelist_play(&t, &folder_of(&f), systems, esde, offset_secs))
        {
            Ok(mut r) => out.append(&mut r),
            Err(_) => skipped += 1,
        }
    }
    Ok((out, skipped))
}

/// Reads what the person picked for `kind` (C9).
pub fn read_play_import(
    path: &Path,
    kind: PlayImportKind,
    systems: &SystemDb,
    esde: &Profile,
    offset_secs: i32,
) -> Result<(Vec<PlayRecord>, usize), PlayError> {
    if crate::consoles::is_key_material(&file_name_of(path)) {
        return Err(fmt("key or licence file"));
    }
    match kind {
        PlayImportKind::RetroarchLogs => scan_lrtl_folder(path, offset_secs),
        PlayImportKind::RetroarchHistory => {
            let text = read_bounded(path)?;
            Ok((read_history(&text, systems)?, 0))
        }
        PlayImportKind::Esde => scan_esde(path, systems, esde, offset_secs),
    }
}

/// One line of a play-import preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlayPreviewItem {
    pub record: PlayRecord,
    pub game_id: Option<String>,
    pub method: Option<MatchMethod>,
    /// Applied by default: every match but a name-only one (C10).
    pub ticked: bool,
    pub title: Option<String>,
    /// The game's location is not connected: skipped on apply (C13).
    pub offline: bool,
}

/// What an undo row keeps: the games touched and their previous rows of
/// that source.
#[derive(Serialize, Deserialize)]
struct PlayBefore {
    games: Vec<String>,
    rows: Vec<(String, String, Option<String>, i64)>,
}

impl LibraryDb {
    /// Matches records to games with the 3.3 matcher (C10), merges the
    /// records of one game, drops last-played dates in the future (a wrong
    /// clock), and marks games of locations not connected.
    pub fn preview_play_import(
        &self,
        records: &[PlayRecord],
        roots: &[RootStatus],
        systems: &SystemDb,
        now: i64,
    ) -> Result<Vec<PlayPreviewItem>, PlayError> {
        let items: Vec<ImportedItem> = records
            .iter()
            .map(|r| ImportedItem {
                label: r.label.clone(),
                // A runtime log only has a name: matched by its stem.
                path: r.path.clone().or_else(|| Some(format!("{}.lrtl", r.label))),
                rel_in_system: r.rel_in_system.clone(),
                crc32: r.crc32.clone(),
                system_id: r.system_id.clone(),
                ..ImportedItem::default()
            })
            .collect();
        let matched = self.match_items(&items, roots, systems)?;
        let root_of: HashMap<String, String> = {
            let mut st = self.conn.prepare_cached("SELECT id, root_id FROM games")?;
            let rows = st
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<HashMap<String, String>>>()?;
            rows
        };
        let online: BTreeSet<&str> = roots
            .iter()
            .filter(|r| r.state == RootState::Online)
            .map(|r| r.id.as_str())
            .collect();
        let mut out: Vec<PlayPreviewItem> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        for (rec, m) in records.iter().zip(matched) {
            let mut rec = rec.clone();
            rec.last_played = rec
                .last_played
                .filter(|t| *t <= now + FUTURE_SLACK && *t >= 0);
            if !rec.has_data() {
                continue;
            }
            match &m.game_id {
                Some(g) if at.contains_key(g) => {
                    let i = at[g];
                    out[i].record.merge(&rec);
                    out[i].ticked |= m.ticked;
                    out[i].method = out[i].method.min(m.method);
                }
                _ => {
                    let offline = m
                        .game_id
                        .as_ref()
                        .and_then(|g| root_of.get(g))
                        .is_some_and(|r| !online.contains(r.as_str()));
                    if let Some(g) = &m.game_id {
                        at.insert(g.clone(), out.len());
                    }
                    out.push(PlayPreviewItem {
                        record: rec,
                        game_id: m.game_id,
                        method: m.method,
                        ticked: m.ticked,
                        title: m.title,
                        offline,
                    });
                }
            }
        }
        Ok(out)
    }

    /// Applies a reviewed import (C11): for each game, that source's rows
    /// are replaced by the record's values, in one transaction after the
    /// daily backup; games of locations not connected (or no longer in
    /// the library) are skipped and counted; the person's rows are never
    /// touched. Returns `(applied, skipped, undo id)`.
    pub fn apply_play_import(
        &mut self,
        kind: PlayImportKind,
        items: &[(String, PlayRecord)],
        r: &dyn VolumeResolver,
        now: i64,
    ) -> Result<(usize, usize, i64), PlayError> {
        let library_id = self.library()?.map(|l| l.id).ok_or(PlayError::NoLibrary)?;
        let source = kind.source().as_str();
        let roots = self.roots(r)?;
        let online: BTreeSet<String> = roots
            .iter()
            .filter(|s| s.state == RootState::Online)
            .map(|s| s.id.clone())
            .collect();
        let mut keep: Vec<&(String, PlayRecord)> = Vec::new();
        let mut offline = 0usize;
        let mut seen = BTreeSet::new();
        {
            let mut st = self
                .conn
                .prepare_cached("SELECT root_id FROM games WHERE id = ?1")?;
            for it in items {
                if !seen.insert(it.0.as_str()) {
                    continue;
                }
                let root: Option<String> = st.query_row([&it.0], |r| r.get(0)).optional()?;
                match root {
                    // Gone since the preview (its location was removed):
                    // skipped and counted like an offline one, so the rest
                    // still applies and a retry does not fail the same way.
                    None => offline += 1,
                    Some(root) if !online.contains(&root) => offline += 1,
                    Some(_) => keep.push(it),
                }
            }
        }
        self.backup_daily()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut before = PlayBefore {
            games: keep.iter().map(|(g, _)| g.clone()).collect(),
            rows: Vec::new(),
        };
        {
            let mut old = tx.prepare_cached(
                "SELECT field, value, updated_at FROM game_play WHERE game_id = ?1 AND source = ?2",
            )?;
            let mut del =
                tx.prepare_cached("DELETE FROM game_play WHERE game_id = ?1 AND source = ?2")?;
            let mut ins = tx.prepare_cached(
                "INSERT INTO game_play (game_id, field, source, value, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for (g, rec) in &keep {
                for row in old.query_map(params![g, source], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                })? {
                    let (f, v, at) = row?;
                    before.rows.push((g.clone(), f, v, at));
                }
                del.execute(params![g, source])?;
                let mut put = |field: PlayField, json: String| {
                    ins.execute(params![g, field.as_str(), source, json, now])
                };
                if let Some(t) = rec.play_time {
                    put(PlayField::PlayTime, t.to_string())?;
                }
                if let Some(t) = rec.last_played {
                    put(PlayField::LastPlayed, t.to_string())?;
                }
                if let Some(n) = rec.play_count {
                    put(PlayField::PlayCount, n.to_string())?;
                }
                if rec.history_rank.is_some() {
                    put(
                        PlayField::Status,
                        serde_json::to_string(&PlayStatus::Played)?,
                    )?;
                }
            }
        }
        tx.execute(
            "INSERT INTO play_import_undo (library_id, at, source, before_json)
             VALUES (?1, ?2, ?3, ?4)",
            params![library_id, now, source, serde_json::to_string(&before)?],
        )?;
        let undo = tx.last_insert_rowid();
        tx.execute(
            "DELETE FROM play_import_undo WHERE library_id = ?1 AND id NOT IN
               (SELECT id FROM play_import_undo WHERE library_id = ?1 ORDER BY id DESC LIMIT ?2)",
            params![library_id, KEEP_PLAY_UNDO],
        )?;
        tx.commit()?;
        Ok((keep.len(), offline, undo))
    }

    /// Takes back one play import: that source's rows of the games it
    /// touched go back to what they were. Games that no longer exist are
    /// skipped. The row is used once.
    pub fn undo_play_import(&mut self, undo: i64) -> Result<(), PlayError> {
        let library_id = self.library()?.map(|l| l.id).ok_or(PlayError::NoLibrary)?;
        let row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT source, before_json FROM play_import_undo WHERE id = ?1 AND library_id = ?2",
                params![undo, library_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((source, json)) = row else {
            return Err(PlayError::UndoExpired);
        };
        if PlaySource::parse(&source).is_none_or(|s| s == PlaySource::User) {
            return Err(PlayError::UndoExpired);
        }
        let before: PlayBefore = serde_json::from_str(&json)?;
        self.backup_daily()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        {
            let mut del =
                tx.prepare_cached("DELETE FROM game_play WHERE game_id = ?1 AND source = ?2")?;
            for g in &before.games {
                del.execute(params![g, source])?;
            }
            let mut ins = tx.prepare_cached(
                "INSERT OR REPLACE INTO game_play (game_id, field, source, value, updated_at)
                 SELECT ?1, ?2, ?3, ?4, ?5 WHERE EXISTS (SELECT 1 FROM games WHERE id = ?1)",
            )?;
            for (g, f, v, at) in &before.rows {
                ins.execute(params![g, f, source, v, at])?;
            }
        }
        tx.execute("DELETE FROM play_import_undo WHERE id = ?1", [undo])?;
        tx.commit()?;
        Ok(())
    }
}
