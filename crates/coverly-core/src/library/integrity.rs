//! Dump status against the DAT (tanda D spec T14–T17): `good` / `bad` /
//! `unknown` with a reason, judged from hashes a check read, plus the files
//! missing or changed since the last scan (from the scan itself).
//!
//! [`judge`] is pure over the cache's DAT rows: it never reads a file.
//! Console keys and licences are never part of a verdict (skipped by name).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::snapshot::FileRole;
use super::{LibraryDb, LibraryDbError};
use crate::cache::{Cache, DatRow};
use crate::identify::dat::dat_sources;
use crate::identify::hash::{Digests, NAME_ONLY_EXTS};
use crate::identify::names::{parse_tags, ModClass};
use crate::systems::System;

/// Largest file a check reads (spec T13).
pub const INTEGRITY_MAX_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// Per-file lines kept in a verdict.
pub const MAX_DETAIL: usize = 64;
/// Sheets and playlists: read by name, never compared with the DAT.
const SHEET_EXTS: [&str; 4] = ["cue", "gdi", "m3u", "ccd"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IntegrityStatus {
    Good,
    Bad,
    Unknown,
}

impl IntegrityStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            IntegrityStatus::Good => "good",
            IntegrityStatus::Bad => "bad",
            IntegrityStatus::Unknown => "unknown",
        }
    }
    pub fn parse(s: &str) -> Option<IntegrityStatus> {
        [
            IntegrityStatus::Good,
            IntegrityStatus::Bad,
            IntegrityStatus::Unknown,
        ]
        .into_iter()
        .find(|v| v.as_str() == s)
    }
}

/// Why (spec T15 keys).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IntegrityReason {
    DatMatch,
    /// The files the DAT lists match; it does not list the others (a DAT
    /// with only the first track of each disc).
    DatPartial,
    DatMismatch,
    NameFlag,
    MissingFile,
    NoDat,
    NotInDat,
    TooLarge,
    NameOnly,
    Arcade,
    Folder,
    Unreadable,
}

impl IntegrityReason {
    pub const ALL: [IntegrityReason; 12] = [
        IntegrityReason::DatMatch,
        IntegrityReason::DatPartial,
        IntegrityReason::DatMismatch,
        IntegrityReason::NameFlag,
        IntegrityReason::MissingFile,
        IntegrityReason::NoDat,
        IntegrityReason::NotInDat,
        IntegrityReason::TooLarge,
        IntegrityReason::NameOnly,
        IntegrityReason::Arcade,
        IntegrityReason::Folder,
        IntegrityReason::Unreadable,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            IntegrityReason::DatMatch => "dat-match",
            IntegrityReason::DatPartial => "dat-partial",
            IntegrityReason::DatMismatch => "dat-mismatch",
            IntegrityReason::NameFlag => "name-flag",
            IntegrityReason::MissingFile => "missing-file",
            IntegrityReason::NoDat => "no-dat",
            IntegrityReason::NotInDat => "not-in-dat",
            IntegrityReason::TooLarge => "too-large",
            IntegrityReason::NameOnly => "name-only",
            IntegrityReason::Arcade => "arcade",
            IntegrityReason::Folder => "folder",
            IntegrityReason::Unreadable => "unreadable",
        }
    }

    pub fn parse(s: &str) -> Option<IntegrityReason> {
        IntegrityReason::ALL.into_iter().find(|v| v.as_str() == s)
    }
}

/// What a check could do with one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FileState {
    Read,
    Missing,
    TooLarge,
    NameOnly,
    Unreadable,
}

/// One file of a game as a check saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileCheck {
    pub rel_path: String,
    pub role: FileRole,
    pub size: u64,
    pub mtime_ns: i64,
    pub full: Option<Digests>,
    pub headerless: Option<Digests>,
    /// SHA1 of the content in big-endian N64 order
    /// ([`crate::identify::hash::RomHashes::payload_sha1`]).
    pub payload_sha1: Option<String>,
    pub state: FileState,
}

impl FileCheck {
    /// The SHA1 and size of a byte-swapped N64 image put in the DAT's
    /// order; `None` when the digests as stored already are it.
    fn swapped(&self) -> Option<(&str, u64)> {
        let full = self.full.as_ref()?;
        let sha1 = self.payload_sha1.as_deref()?;
        let same = [Some(full), self.headerless.as_ref()]
            .into_iter()
            .flatten()
            .any(|d| d.sha1.eq_ignore_ascii_case(sha1));
        (!same).then_some((sha1, full.size))
    }
}

/// A per-file line of a bad or missing verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DetailState {
    Missing,
    Mismatch,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDetail {
    pub rel_path: String,
    pub state: DetailState,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crc32: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_crc32: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    pub status: IntegrityStatus,
    pub reason: IntegrityReason,
    /// The DAT file used.
    pub dat: Option<String>,
    /// The DAT game matched or named.
    pub dat_game: Option<String>,
    pub detail: Vec<FileDetail>,
}

impl Verdict {
    fn new(status: IntegrityStatus, reason: IntegrityReason) -> Verdict {
        Verdict {
            status,
            reason,
            dat: None,
            dat_game: None,
            detail: Vec::new(),
        }
    }
}

fn file_name(rel: &str) -> &str {
    rel.rsplit(['/', '\\']).next().unwrap_or(rel)
}

fn ext_of(rel: &str) -> String {
    let name = file_name(rel);
    name.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

fn stem_of(rel: &str) -> &str {
    let name = file_name(rel);
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

fn same_size(row: &DatRow, d: &Digests) -> bool {
    row.size.is_none_or(|s| s == d.size)
}

/// DAT games whose rows hold this file (full or headerless digests).
fn games_of(cache: &Cache, dat: &str, f: &FileCheck) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for d in [f.full.as_ref(), f.headerless.as_ref()]
        .into_iter()
        .flatten()
    {
        for row in cache.dat_by_crc(dat, &d.crc32).unwrap_or_default() {
            if same_size(&row, d) {
                out.insert(row.game);
            }
        }
    }
    if let Some((sha1, size)) = f.swapped() {
        for row in cache.dat_by_sha1(dat, sha1).unwrap_or_default() {
            if row.size.is_none_or(|s| s == size) {
                out.insert(row.game);
            }
        }
    }
    out
}

/// The dump status of one game (spec T15).
pub fn judge(
    system: &System,
    game_title_stem: &str,
    is_folder: bool,
    files: &[FileCheck],
    cache: &Cache,
) -> Verdict {
    use IntegrityReason as R;
    use IntegrityStatus as S;
    if system.arcade {
        return Verdict::new(S::Unknown, R::Arcade);
    }
    if is_folder {
        return Verdict::new(S::Unknown, R::Folder);
    }
    // Only the program files count; keys and licences are never looked at.
    let files: Vec<&FileCheck> = files
        .iter()
        .filter(|f| matches!(f.role, FileRole::Rom | FileRole::DiscMember))
        .filter(|f| !crate::consoles::is_key_material(file_name(&f.rel_path)))
        .collect();
    let missing: Vec<FileDetail> = files
        .iter()
        .filter(|f| f.state == FileState::Missing)
        .map(|f| FileDetail {
            rel_path: f.rel_path.clone(),
            state: DetailState::Missing,
            size: f.size,
            crc32: None,
            expected_crc32: None,
        })
        .take(MAX_DETAIL)
        .collect();
    if !missing.is_empty() {
        let mut v = Verdict::new(S::Bad, R::MissingFile);
        v.detail = missing;
        return v;
    }
    let cached: HashSet<String> = cache
        .cached_dats()
        .unwrap_or_default()
        .into_iter()
        .collect();
    let dats: Vec<String> = dat_sources(system)
        .into_iter()
        .filter(|d| cached.contains(d))
        .collect();
    let discs = files
        .iter()
        .any(|f| ext_of(&f.rel_path) == "m3u")
        .then(|| DiscSheets::of(&files));
    // A sheet beside its read tracks is a pointer, not a dump.
    let any_read = files.iter().any(|f| f.state == FileState::Read);
    let files: Vec<&FileCheck> = files
        .into_iter()
        .filter(|f| {
            !(any_read
                && f.state == FileState::NameOnly
                && SHEET_EXTS.contains(&ext_of(&f.rel_path).as_str()))
        })
        .collect();
    if let Some(sheets) = discs {
        return judge_playlist(game_title_stem, &files, &sheets, &dats, cache);
    }
    judge_set(game_title_stem, false, &files, &dats, cache)
}

/// The sheets of a playlist's discs: `(folder, stem)`.
struct DiscSheets(Vec<(String, String)>);

fn parent_of(rel: &str) -> &str {
    rel.rsplit_once(['/', '\\']).map_or("", |(p, _)| p)
}

impl DiscSheets {
    fn of(files: &[&FileCheck]) -> DiscSheets {
        DiscSheets(
            files
                .iter()
                .filter(|f| {
                    let ext = ext_of(&f.rel_path);
                    ext != "m3u" && SHEET_EXTS.contains(&ext.as_str())
                })
                .map(|f| {
                    (
                        parent_of(&f.rel_path).to_string(),
                        stem_of(&f.rel_path).to_string(),
                    )
                })
                .collect(),
        )
    }

    /// The disc a file belongs to, `(folder, name)`: the sheet its name
    /// starts with, the only sheet of its folder, or its own name without
    /// the track number.
    fn disc_of(&self, f: &FileCheck) -> (String, String) {
        let dir = parent_of(&f.rel_path);
        let stem = stem_of(&f.rel_path);
        let low = stem.to_lowercase();
        let here: Vec<&(String, String)> = self.0.iter().filter(|(d, _)| d == dir).collect();
        let by_name = here
            .iter()
            .filter(|(_, s)| low.starts_with(&s.to_lowercase()))
            .max_by_key(|(_, s)| s.len());
        if let Some(s) = by_name {
            return (*s).clone();
        }
        let ext = ext_of(&f.rel_path);
        if here.len() == 1 && !NAME_ONLY_EXTS.contains(&ext.as_str()) {
            return here[0].clone();
        }
        let name = match stem.rsplit_once('(') {
            Some((disc, tag)) if tag.to_lowercase().starts_with("track") => disc.trim_end(),
            _ => stem,
        };
        (dir.to_string(), name.to_string())
    }
}

/// A multi-disc game (`.m3u`): the DAT has one game per disc, so each disc
/// is judged on its own. Good when every disc is, bad when any is.
fn judge_playlist(
    title_stem: &str,
    files: &[&FileCheck],
    sheets: &DiscSheets,
    dats: &[String],
    cache: &Cache,
) -> Verdict {
    use IntegrityReason as R;
    use IntegrityStatus as S;
    let modified = parse_tags(title_stem).modification != ModClass::Original;
    let mut discs: BTreeMap<(String, String), Vec<&FileCheck>> = BTreeMap::new();
    for f in files {
        discs.entry(sheets.disc_of(f)).or_default().push(f);
    }
    let mut verdicts: Vec<Verdict> = Vec::new();
    for ((_, stem), members) in &discs {
        let mut v = judge_set(stem, modified, members, dats, cache);
        // A copy of another disc under this one's name.
        let repeated = v.status == S::Good
            && verdicts
                .iter()
                .any(|o| o.status == S::Good && o.dat == v.dat && o.dat_game == v.dat_game);
        if repeated {
            if let Some((dat, (game, rows))) = dats
                .iter()
                .find_map(|d| Some((d, named_game(cache, d, stem, members)?)))
                .filter(|(_, (g, _))| Some(g) != v.dat_game.as_ref())
            {
                v = Verdict::new(S::Bad, R::DatMismatch);
                v.dat = Some(dat.clone());
                v.dat_game = Some(game);
                v.detail = mismatches(members, &rows);
            }
        }
        verdicts.push(v);
    }
    // A disc whose sheet names no file Coverly saw proves nothing.
    if sheets.0.iter().any(|s| !discs.contains_key(s)) {
        verdicts.push(Verdict::new(S::Unknown, R::NameOnly));
    }
    if verdicts.iter().any(|v| v.status == S::Bad) {
        let mut bad = verdicts.into_iter().filter(|v| v.status == S::Bad);
        let mut first = bad
            .next()
            .unwrap_or_else(|| Verdict::new(S::Bad, R::DatMismatch));
        first.detail.extend(bad.flat_map(|v| v.detail));
        first.detail.truncate(MAX_DETAIL);
        return first;
    }
    if let Some(v) = verdicts.iter().find(|v| v.status != S::Good) {
        return v.clone();
    }
    let Some(first) = verdicts.first() else {
        return Verdict::new(S::Unknown, R::NotInDat);
    };
    let names: Vec<&str> = verdicts
        .iter()
        .filter_map(|v| v.dat_game.as_deref())
        .collect();
    let mut v = first.clone();
    v.dat_game = Some(names.join(" + "));
    v
}

/// The verdict of the files of one DAT game (one disc, one cartridge).
/// `modified`: the game as a whole is a hack or a translation, so its
/// names prove nothing.
fn judge_set(
    stem: &str,
    modified: bool,
    files: &[&FileCheck],
    dats: &[String],
    cache: &Cache,
) -> Verdict {
    use IntegrityReason as R;
    use IntegrityStatus as S;
    for (state, reason) in [
        (FileState::Unreadable, R::Unreadable),
        (FileState::TooLarge, R::TooLarge),
        (FileState::NameOnly, R::NameOnly),
    ] {
        if files.iter().any(|f| f.state == state) {
            return Verdict::new(S::Unknown, reason);
        }
    }
    if files.is_empty() {
        return Verdict::new(S::Unknown, R::NotInDat);
    }
    if dats.is_empty() {
        return Verdict::new(S::Unknown, R::NoDat);
    }
    // Good: every file is a row of one and the same DAT game.
    for dat in dats {
        let mut common: Option<BTreeSet<String>> = None;
        for f in files {
            let g = games_of(cache, dat, f);
            common = Some(match common {
                None => g,
                Some(c) => c.intersection(&g).cloned().collect(),
            });
            if common.as_ref().is_some_and(BTreeSet::is_empty) {
                break;
            }
        }
        if let Some(game) = common.and_then(|c| c.into_iter().next()) {
            let mut v = Verdict::new(S::Good, R::DatMatch);
            v.dat = Some(dat.clone());
            v.dat_game = Some(game);
            return v;
        }
    }
    // The DAT lists fewer files than the game has, and those match: true as
    // far as it goes, but the rest is not proved.
    for dat in dats {
        if let Some(game) = partial_game(cache, dat, files) {
            let mut v = Verdict::new(S::Unknown, R::DatPartial);
            v.dat = Some(dat.clone());
            v.dat_game = Some(game);
            return v;
        }
    }
    // A modified program (hack, translation…) names no retail game.
    let tags = parse_tags(stem);
    if !modified && tags.modification == ModClass::Original {
        for dat in dats {
            if let Some((game, rows)) = named_game(cache, dat, stem, files) {
                let mut v = Verdict::new(S::Bad, R::DatMismatch);
                v.dat = Some(dat.clone());
                v.dat_game = Some(game);
                v.detail = mismatches(files, &rows);
                return v;
            }
        }
    }
    if tags.flags.bad || tags.flags.overdump {
        return Verdict::new(S::Bad, R::NameFlag);
    }
    Verdict::new(S::Unknown, R::NotInDat)
}

/// Whether the name of `f` is a ROM of exactly one DAT game: generic
/// names (`track02.bin`) point nowhere.
fn listed_elsewhere(cache: &Cache, dat: &str, f: &FileCheck) -> bool {
    let games: BTreeSet<String> = cache
        .dat_by_rom_stem(dat, stem_of(&f.rel_path))
        .unwrap_or_default()
        .into_iter()
        .map(|r| r.game)
        .collect();
    games.len() == 1
}

/// Whether one of `rows` is this file's: by its name, whatever its content.
fn listed(f: &FileCheck, rows: &[DatRow]) -> bool {
    let (name, stem) = (file_name(&f.rel_path), stem_of(&f.rel_path));
    rows.iter().any(|r| {
        r.rom_name.eq_ignore_ascii_case(name) || stem_of(&r.rom_name).eq_ignore_ascii_case(stem)
    })
}

/// Whether `row` is the content of this file.
fn is_row(f: &FileCheck, row: &DatRow) -> bool {
    [f.full.as_ref(), f.headerless.as_ref()]
        .into_iter()
        .flatten()
        .any(|d| {
            same_size(row, d)
                && row
                    .crc32
                    .as_ref()
                    .is_some_and(|c| c.eq_ignore_ascii_case(&d.crc32))
        })
        || f.swapped().is_some_and(|(sha1, size)| {
            row.size.is_none_or(|s| s == size)
                && row
                    .sha1
                    .as_ref()
                    .is_some_and(|s| s.eq_ignore_ascii_case(sha1))
        })
}

/// The DAT game every one of whose rows is one of `files`, when the other
/// files are not in it at all.
fn partial_game(cache: &Cache, dat: &str, files: &[&FileCheck]) -> Option<String> {
    let games: BTreeSet<String> = files.iter().flat_map(|f| games_of(cache, dat, f)).collect();
    games.into_iter().find(|game| {
        let rows = cache.dat_rows_of_game(dat, game).unwrap_or_default();
        // The sheet of a disc is a text file Coverly does not compare.
        let rows: Vec<DatRow> = rows
            .into_iter()
            .filter(|r| !SHEET_EXTS.contains(&ext_of(&r.rom_name).as_str()))
            .collect();
        !rows.is_empty()
            && rows.iter().all(|r| files.iter().any(|f| is_row(f, r)))
            && files.iter().all(|f| {
                rows.iter().any(|r| is_row(f, r))
                    || !(listed(f, &rows) || listed_elsewhere(cache, dat, f))
            })
    })
}

/// The DAT game the name points at: the game named like the title stem,
/// or the game of a ROM named like one of the files.
fn named_game(
    cache: &Cache,
    dat: &str,
    stem: &str,
    files: &[&FileCheck],
) -> Option<(String, Vec<DatRow>)> {
    let rows = cache.dat_rows_of_game(dat, stem).unwrap_or_default();
    if !rows.is_empty() {
        return Some((stem.to_string(), rows));
    }
    for f in files {
        let s = stem_of(&f.rel_path);
        if parse_tags(s).modification != ModClass::Original {
            continue;
        }
        if let Some(row) = cache
            .dat_by_rom_stem(dat, s)
            .unwrap_or_default()
            .into_iter()
            .next()
        {
            let rows = cache.dat_rows_of_game(dat, &row.game).unwrap_or_default();
            return Some((row.game, rows));
        }
    }
    None
}

fn mismatches(files: &[&FileCheck], rows: &[DatRow]) -> Vec<FileDetail> {
    let crcs: HashSet<String> = rows
        .iter()
        .filter_map(|r| r.crc32.as_ref().map(|c| c.to_ascii_uppercase()))
        .collect();
    let mut out: Vec<FileDetail> = files
        .iter()
        .filter_map(|f| {
            let full = f.full.as_ref()?;
            let matches = [Some(full), f.headerless.as_ref()]
                .into_iter()
                .flatten()
                .any(|d| crcs.contains(&d.crc32.to_ascii_uppercase()))
                || rows.iter().any(|r| is_row(f, r));
            if matches {
                return None;
            }
            let name = file_name(&f.rel_path);
            let stem = stem_of(&f.rel_path);
            let expected = rows
                .iter()
                .find(|r| r.rom_name.eq_ignore_ascii_case(name))
                .or_else(|| {
                    rows.iter()
                        .find(|r| stem_of(&r.rom_name).eq_ignore_ascii_case(stem))
                })
                .or(if rows.len() == 1 && files.len() == 1 {
                    rows.first()
                } else {
                    None
                })
                .and_then(|r| r.crc32.clone());
            Some(FileDetail {
                rel_path: f.rel_path.clone(),
                state: DetailState::Mismatch,
                size: f.size,
                crc32: Some(f.headerless.as_ref().unwrap_or(full).crc32.clone()),
                expected_crc32: expected,
            })
        })
        .collect();
    // A file the DAT does not list is not known to differ.
    if out.iter().any(|d| d.expected_crc32.is_some()) {
        out.retain(|d| d.expected_crc32.is_some());
    }
    out.truncate(MAX_DETAIL);
    out
}

/// `(rel_path, size, mtime_ns)` of the files a check saw.
pub type Stamp = Vec<(String, u64, i64)>;

/// One stored check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrityRow {
    pub verdict: Verdict,
    pub stamp: Stamp,
    pub checked_at: i64,
}

/// A file line: path, size, mtime, changed at, missing.
pub type FileLine = (String, u64, i64, Option<i64>, bool);

/// Whether `rel` is a file the system leaves in folders, not a game's.
pub(super) fn is_litter(rel: &str) -> bool {
    crate::write::is_junk_name(rel.rsplit('/').next().unwrap_or(rel))
}

/// Whether a stored check no longer speaks for the files (spec T16): a
/// file's size or mtime differ from the stamp, a file came or went, or a
/// scan marked one changed after the check. The system's own files
/// (`.DS_Store`) say nothing.
pub fn is_stale(row: &IntegrityRow, files: &[(String, u64, i64, Option<i64>)]) -> bool {
    if files
        .iter()
        .any(|(p, _, _, changed)| !is_litter(p) && changed.is_some_and(|c| c > row.checked_at))
    {
        return true;
    }
    let now: HashMap<&str, (u64, i64)> = files
        .iter()
        .filter(|(p, ..)| !is_litter(p))
        .map(|(p, s, m, _)| (p.as_str(), (*s, *m)))
        .collect();
    let then: HashMap<&str, (u64, i64)> = row
        .stamp
        .iter()
        .filter(|(p, ..)| !is_litter(p))
        .map(|(p, s, m)| (p.as_str(), (*s, *m)))
        .collect();
    now != then
}

/// The place, size and time of a checked file after its game moved.
type NewPlace<'a> = dyn Fn(&str, u64, i64) -> Option<(String, u64, i64)> + 'a;

/// A stored check follows its game to another location (storage spec S16):
/// `place` tells where each stamped file is now. The bytes were verified
/// by the copy, so what was good stays good.
pub(super) fn follow_move(
    tx: &rusqlite::Transaction<'_>,
    game_id: &str,
    place: &NewPlace<'_>,
) -> Result<(), LibraryDbError> {
    let row: Option<(Option<String>, String)> = tx
        .query_row(
            "SELECT detail, stamp FROM game_integrity WHERE game_id = ?1",
            [game_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((detail, stamp)) = row else {
        return Ok(());
    };
    let stamp: Stamp = serde_json::from_str(&stamp).unwrap_or_default();
    let stamp: Stamp = stamp
        .into_iter()
        .map(|(rel, size, mtime)| place(&rel, size, mtime).unwrap_or((rel, size, mtime)))
        .collect();
    let detail: Option<Vec<FileDetail>> = detail.and_then(|d| serde_json::from_str(&d).ok());
    let detail = detail.map(|mut lines| {
        for line in &mut lines {
            if let Some((rel, ..)) = place(&line.rel_path, 0, 0) {
                line.rel_path = rel;
            }
        }
        lines
    });
    tx.execute(
        "UPDATE game_integrity SET stamp = ?2, detail = COALESCE(?3, detail) WHERE game_id = ?1",
        params![
            game_id,
            serde_json::to_string(&stamp)?,
            detail.map(|d| serde_json::to_string(&d)).transpose()?
        ],
    )?;
    Ok(())
}

fn row_of(
    detail: Option<String>,
    stamp: String,
    status: String,
    reason: String,
    dat: Option<String>,
    dat_game: Option<String>,
    checked_at: i64,
) -> Option<IntegrityRow> {
    Some(IntegrityRow {
        verdict: Verdict {
            status: IntegrityStatus::parse(&status)?,
            reason: IntegrityReason::parse(&reason)?,
            dat,
            dat_game,
            detail: detail
                .and_then(|d| serde_json::from_str(&d).ok())
                .unwrap_or_default(),
        },
        stamp: serde_json::from_str(&stamp).unwrap_or_default(),
        checked_at,
    })
}

type RawRow = (
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    i64,
);

fn raw(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawRow> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
    ))
}

const SELECT: &str =
    "SELECT game_id, status, reason, dat, dat_game, detail, stamp, checked_at FROM game_integrity";

impl LibraryDb {
    /// The stored check of `game_id`.
    pub fn integrity(&self, game_id: &str) -> Result<Option<IntegrityRow>, LibraryDbError> {
        let r = self
            .conn()
            .query_row(&format!("{SELECT} WHERE game_id = ?1"), [game_id], raw)
            .optional()?;
        Ok(r.and_then(|(_, st, re, dat, dg, detail, stamp, at)| {
            row_of(detail, stamp, st, re, dat, dg, at)
        }))
    }

    /// Every stored check, by game id.
    pub fn all_integrity(&self) -> Result<HashMap<String, IntegrityRow>, LibraryDbError> {
        let mut stmt = self.conn().prepare(SELECT)?;
        let rows = stmt
            .query_map([], raw)?
            .filter_map(Result::ok)
            .filter_map(|(id, st, re, dat, dg, detail, stamp, at)| {
                row_of(detail, stamp, st, re, dat, dg, at).map(|r| (id, r))
            })
            .collect();
        Ok(rows)
    }

    /// Stores a check of `game_id`.
    pub fn put_integrity(
        &mut self,
        game_id: &str,
        v: &Verdict,
        stamp: &[(String, u64, i64)],
        now: i64,
    ) -> Result<(), LibraryDbError> {
        self.backup_daily()?;
        let detail: Vec<&FileDetail> = v.detail.iter().take(MAX_DETAIL).collect();
        self.conn().execute(
            "INSERT OR REPLACE INTO game_integrity
                 (game_id, status, reason, dat, dat_game, detail, stamp, checked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                game_id,
                v.status.as_str(),
                v.reason.as_str(),
                v.dat,
                v.dat_game,
                (!detail.is_empty()).then(|| serde_json::to_string(&detail).unwrap_or_default()),
                serde_json::to_string(stamp).unwrap_or_default(),
                now
            ],
        )?;
        Ok(())
    }

    /// The files of `game_id` as the library knows them: path, size,
    /// mtime, when a scan saw it change, whether it is missing.
    pub fn file_lines(&self, game_id: &str) -> Result<Vec<FileLine>, LibraryDbError> {
        let mut st = self.conn().prepare(
            "SELECT rel_path, size, mtime_ns, changed_at, missing_since IS NOT NULL
             FROM files WHERE game_id = ?1 ORDER BY rel_path",
        )?;
        let rows = st
            .query_map([game_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?.max(0) as u64,
                    r.get::<_, i64>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, bool>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Per game, how many files the scans found missing and changed
    /// (games with neither are left out).
    pub fn file_marks(&self) -> Result<HashMap<String, (usize, usize)>, LibraryDbError> {
        let mut stmt = self.conn().prepare(
            "SELECT game_id,
                    SUM(missing_since IS NOT NULL),
                    SUM(missing_since IS NULL AND changed_at IS NOT NULL)
             FROM files GROUP BY game_id
             HAVING SUM(missing_since IS NOT NULL) > 0 OR SUM(changed_at IS NOT NULL) > 0",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?
            .filter_map(Result::ok)
            .map(|(g, m, c)| {
                (
                    g,
                    (
                        usize::try_from(m).unwrap_or(0),
                        usize::try_from(c).unwrap_or(0),
                    ),
                )
            })
            .collect();
        Ok(rows)
    }
}
