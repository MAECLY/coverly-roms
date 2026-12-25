//! Exchange of collections (tanda 3.3 spec K20, K21, §8): Coverly JSON,
//! ES-DE custom collections, RetroArch playlists, and favourites from
//! RetroArch and ES-DE. Writers never write inside a location; readers are
//! bounded and only compare paths as text, never open them.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use quick_xml::events::Event;
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::model::{name_norm, Collection, CollectionKind, SystemKey, MAX_NAME_CHARS};
use super::rule::{ClauseValues, Rule, RuleField};
use super::CollectionError;
use crate::library::roots::is_within;
use crate::library::tags::TagError;
use crate::library::{ForbiddenDirs, LibraryDb, RootState, RootStatus};
use crate::profiles::naming::system_folder;
use crate::profiles::Profile;
use crate::sources::clean_text;
use crate::systems::SystemDb;

/// The largest import file read (§6.2).
pub const MAX_IMPORT_BYTES: u64 = 8 * 1024 * 1024;
/// The most items an import may hold.
pub const MAX_IMPORT_ITEMS: usize = 50_000;
/// The longest path kept from an import, in bytes.
pub const MAX_IMPORT_PATH: usize = 4 * 1024;
/// The `format` of a Coverly collections file.
pub const JSON_FORMAT: &str = "coverly-collections";

/// One game as an export writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportGame {
    pub game_id: String,
    pub system_id: String,
    pub title: String,
    /// Relative to its location.
    pub rel_path: String,
    /// Relative to its system folder.
    pub rel_in_system: String,
    /// The file now; `None` when its location is not connected.
    pub abs_path: Option<PathBuf>,
    pub content_key: Option<String>,
    pub crc32: Option<String>,
    pub size: Option<u64>,
}

/// What an ES-DE or RetroArch export wrote and left out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ExportCounts {
    pub games: usize,
    pub skipped_offline: usize,
    pub skipped_no_folder: usize,
    /// Left out because a path held a control character (a newline would
    /// split the line in a line-based file such as an ES-DE `.cfg`).
    pub skipped_bad_path: usize,
}

/// `rel_path` relative to the folder of its system: the part after the
/// first folder that names `system_id` (or, failing that, after the first
/// folder).
pub fn rel_in_system(rel_path: &str, system_id: &str, systems: &SystemDb) -> String {
    let parts: Vec<&str> = rel_path.split('/').filter(|p| !p.is_empty()).collect();
    let at = parts.iter().position(|p| {
        systems
            .resolve_folder_in(None, p)
            .is_some_and(|s| s.id == system_id)
    });
    match at {
        Some(i) if i + 1 < parts.len() => parts[i + 1..].join("/"),
        _ if parts.len() >= 2 => parts[1..].join("/"),
        _ => parts.join("/"),
    }
}

/// Every library game as `(row, primary file crc32 and size)`.
struct GameInfo {
    id: String,
    root_id: String,
    system_id: String,
    title: String,
    rel_path: String,
    content_key: Option<String>,
    crc32: Option<String>,
    size: Option<u64>,
}

impl LibraryDb {
    fn game_infos(&self) -> Result<Vec<GameInfo>, CollectionError> {
        let mut st = self.conn.prepare(
            "SELECT g.id, g.root_id, g.system_id, g.title, g.rel_path, g.content_key, f.crc32, f.size
             FROM games g LEFT JOIN files f ON f.root_id = g.root_id AND f.rel_path = g.rel_path",
        )?;
        let rows = st
            .query_map([], |r| {
                Ok(GameInfo {
                    id: r.get(0)?,
                    root_id: r.get(1)?,
                    system_id: r.get(2)?,
                    title: r.get(3)?,
                    rel_path: r.get(4)?,
                    content_key: r.get(5)?,
                    crc32: r.get::<_, Option<String>>(6)?.map(|c| c.to_lowercase()),
                    size: r.get::<_, Option<i64>>(7)?.map(|s| s.max(0) as u64),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// The games `ids` (in that order) as an export writes them. Unknown
    /// ids are left out.
    pub fn export_games(
        &self,
        ids: &[String],
        roots: &[RootStatus],
        systems: &SystemDb,
    ) -> Result<Vec<ExportGame>, CollectionError> {
        let infos = self.game_infos()?;
        let by_id: HashMap<&str, &GameInfo> = infos.iter().map(|g| (g.id.as_str(), g)).collect();
        Ok(ids
            .iter()
            .filter_map(|id| by_id.get(id.as_str()))
            .map(|g| {
                let root = roots.iter().find(|r| r.id == g.root_id);
                let abs_path = root
                    .filter(|r| r.state == RootState::Online)
                    .and_then(|r| r.path.as_ref())
                    .map(|p| join_rel(p, &g.rel_path));
                ExportGame {
                    game_id: g.id.clone(),
                    system_id: g.system_id.clone(),
                    title: g.title.clone(),
                    rel_path: g.rel_path.clone(),
                    rel_in_system: rel_in_system(&g.rel_path, &g.system_id, systems),
                    abs_path,
                    content_key: g.content_key.clone(),
                    crc32: g.crc32.clone(),
                    size: g.size,
                }
            })
            .collect())
    }
}

fn join_rel(base: &Path, rel: &str) -> PathBuf {
    let mut p = base.to_path_buf();
    for part in rel.split('/').filter(|s| !s.is_empty()) {
        p.push(part);
    }
    p
}

/// A Coverly collections file (§8.1).
pub fn write_json(
    library: (&str, &str),
    items: &[(Collection, Vec<ExportGame>)],
    tag_names: &HashMap<String, String>,
    now: i64,
) -> String {
    let collections: Vec<Value> = items
        .iter()
        .map(|(c, games)| {
            let rule: Value = c
                .rule_json
                .as_deref()
                .and_then(|r| serde_json::from_str(r).ok())
                .unwrap_or(Value::Null);
            let games: Vec<Value> = games
                .iter()
                .map(|g| {
                    json!({
                        "game_id": g.game_id,
                        "system": g.system_id,
                        "title": g.title,
                        "path": g.rel_path,
                        "content_key": g.content_key,
                        "crc32": g.crc32,
                        "size": g.size,
                    })
                })
                .collect();
            let mut obj = json!({
                "name": c.name,
                "kind": c.kind.as_str(),
                "icon": c.icon,
                "color": c.color,
                "sort": { "field": c.sort.field.as_str(), "dir": c.sort.dir.as_str() },
                "rule": rule,
                "games": games,
            });
            if let Some(k) = c.system_key {
                obj["system_key"] = Value::from(k.as_str());
            }
            let names = rule_tag_names(&rule, tag_names);
            if !names.is_empty() {
                // Tag ids are local to a library: the names let another
                // library (or this one, after a tag was recreated) find them.
                obj["tag_names"] = json!(names);
            }
            obj
        })
        .collect();
    let doc = json!({
        "format": JSON_FORMAT,
        "version": 1,
        "exported_at": now,
        "library": { "id": library.0, "name": library.1 },
        "collections": collections,
    });
    serde_json::to_string_pretty(&doc).unwrap_or_default() + "\n"
}

/// The tag ids a stored rule's `tag` clauses name.
fn rule_tag_ids(rule: &Rule) -> impl Iterator<Item = &String> {
    rule.all
        .iter()
        .filter(|c| c.field == RuleField::Tag)
        .flat_map(|c| match &c.values {
            ClauseValues::Ids(ids) => ids.as_slice(),
            _ => &[],
        })
}

/// `{tag id: name}` for every tag a rule names that `tag_names` knows.
fn rule_tag_names(rule: &Value, tag_names: &HashMap<String, String>) -> BTreeMap<String, String> {
    let Ok(rule) = Rule::from_value(rule) else {
        return BTreeMap::new();
    };
    rule_tag_ids(&rule)
        .filter_map(|id| tag_names.get(id).map(|n| (id.clone(), n.clone())))
        .collect()
}

impl LibraryDb {
    /// `{tag id: name}` of this library's tags, for [`write_json`].
    pub fn tag_name_map(&self) -> Result<HashMap<String, String>, CollectionError> {
        Ok(self
            .tags()
            .map_err(tag_err)?
            .into_iter()
            .map(|t| (t.id, t.name))
            .collect())
    }

    /// Rewrites the `tag` clauses of an imported rule to this library's
    /// tags: an id this library has stays; otherwise the name the file
    /// carried finds the tag (case ignored) or creates it, so the rule
    /// works once games carry it. An id with no name stays as it is (the
    /// rule editor shows it as a tag that no longer exists).
    pub fn localize_rule_tags(
        &mut self,
        rule_json: &str,
        tag_names: &BTreeMap<String, String>,
        now: i64,
    ) -> Result<String, CollectionError> {
        let mut rule = Rule::parse(rule_json)?;
        if rule_tag_ids(&rule).next().is_none() {
            return Ok(rule_json.to_string());
        }
        let mine: HashMap<String, String> = self.tag_name_map()?;
        for clause in rule.all.iter_mut().filter(|c| c.field == RuleField::Tag) {
            let ClauseValues::Ids(ids) = &mut clause.values else {
                continue;
            };
            let mut out: Vec<String> = Vec::with_capacity(ids.len());
            for id in ids.iter() {
                let local = if mine.contains_key(id) {
                    id.clone()
                } else if let Some(name) = tag_names.get(id) {
                    match self.create_tag(name, now) {
                        Ok((tag, _)) => tag.id,
                        Err(TagError::Db(e)) => return Err(CollectionError::Db(e)),
                        Err(_) => id.clone(),
                    }
                } else {
                    id.clone()
                };
                if !out.contains(&local) {
                    out.push(local);
                }
            }
            *ids = out;
        }
        Ok(rule.to_json())
    }
}

fn tag_err(e: TagError) -> CollectionError {
    match e {
        TagError::Db(e) => CollectionError::Db(e),
        TagError::NoLibrary => CollectionError::NoLibrary,
        other => CollectionError::ImportFormat(other.to_string()),
    }
}

/// `custom-<Name>.cfg` with ES-DE's forbidden characters left out;
/// `None` when nothing is left.
pub fn esde_file_name(name: &str) -> Option<String> {
    let clean: String = name
        .chars()
        .filter(|c| !"*\",./:;<>\\|".contains(*c) && !c.is_control())
        .collect();
    let clean = clean.trim();
    (!clean.is_empty()).then(|| format!("custom-{clean}.cfg"))
}

/// An ES-DE custom collection (§8.2): one `%ROMPATH%/<folder>/<path>` per
/// line, or `rom_path` in place of `%ROMPATH%`.
pub fn write_esde(
    games: &[ExportGame],
    esde: &Profile,
    systems: &SystemDb,
    overrides: &BTreeMap<String, String>,
    rom_path: Option<&str>,
) -> (String, ExportCounts) {
    let prefix = rom_path
        .map(|p| p.trim_end_matches(['/', '\\']).to_string())
        .unwrap_or_else(|| "%ROMPATH%".to_string());
    let mut counts = ExportCounts::default();
    let mut out = String::new();
    let has_control = |s: &str| s.chars().any(char::is_control);
    for g in games {
        if has_control(&prefix) {
            counts.skipped_bad_path += 1;
            continue;
        }
        if g.abs_path.is_none() {
            counts.skipped_offline += 1;
            continue;
        }
        let Some(system) = systems.get(&g.system_id) else {
            counts.skipped_no_folder += 1;
            continue;
        };
        let folder = system_folder(esde, system, systems, overrides);
        // The user may have added a folder of their own to ES-DE.
        let theirs = overrides.get(&g.system_id) == Some(&folder.folder);
        if folder.folder.is_empty() || (folder.on_device == Some(false) && !theirs) {
            counts.skipped_no_folder += 1;
            continue;
        }
        if has_control(&folder.folder) || has_control(&g.rel_in_system) {
            counts.skipped_bad_path += 1;
            continue;
        }
        out.push_str(&format!("{prefix}/{}/{}\n", folder.folder, g.rel_in_system));
        counts.games += 1;
    }
    (out, counts)
}

/// A RetroArch playlist (§8.3).
pub fn write_lpl(
    games: &[ExportGame],
    systems: &SystemDb,
    rom_path: Option<&str>,
) -> (String, ExportCounts) {
    let mut counts = ExportCounts::default();
    let mut items = Vec::new();
    for g in games {
        let Some(abs) = &g.abs_path else {
            counts.skipped_offline += 1;
            continue;
        };
        let path = match rom_path {
            Some(p) => format!("{}/{}", p.trim_end_matches(['/', '\\']), g.rel_path),
            None => abs.to_string_lossy().into_owned(),
        };
        let crc = g
            .crc32
            .as_deref()
            .filter(|c| c.len() == 8 && c.chars().all(|ch| ch.is_ascii_hexdigit()))
            .map(|c| format!("{}|crc", c.to_uppercase()))
            .unwrap_or_else(|| "DETECT".to_string());
        let mut item = json!({
            "path": path,
            "label": g.title,
            "core_path": "DETECT",
            "core_name": "DETECT",
            "crc32": crc,
        });
        if let Some(name) = systems
            .get(&g.system_id)
            .and_then(|s| s.libretro.as_deref())
        {
            item["db_name"] = Value::from(format!("{name}.lpl"));
        }
        items.push(item);
        counts.games += 1;
    }
    let doc = json!({
        "version": "1.5",
        "default_core_path": "",
        "default_core_name": "",
        "label_display_mode": 0,
        "right_thumbnail_mode": 0,
        "left_thumbnail_mode": 0,
        "sort_mode": 0,
        "items": items,
    });
    (
        serde_json::to_string_pretty(&doc).unwrap_or_default() + "\n",
        counts,
    )
}

/// `name` with « (n)» before its extension: `custom-RPG.cfg` →
/// `custom-RPG (2).cfg`. Splits at a char boundary (`rfind` of an ASCII
/// dot), never at a fixed byte offset.
fn numbered_name(name: &str, n: usize) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => format!("{} ({n}){}", &name[..i], &name[i..]),
        _ => format!("{name} ({n})"),
    }
}

/// Writes `text` to `dest` through a temp file and a rename. Refuses a
/// destination inside a location (`locations`) or the app's folders.
/// An existing file is never replaced unless `overwrite`: the text goes to
/// the first free `name (n).ext` instead. Returns the path written.
pub fn write_atomic(
    dest: &Path,
    text: &str,
    forbidden: &ForbiddenDirs,
    locations: &[PathBuf],
    overwrite: bool,
) -> Result<PathBuf, CollectionError> {
    write_atomic_with(dest, forbidden, locations, overwrite, |f| {
        f.write_all(text.as_bytes())
    })
    .map_err(|e| match e {
        AtomicWriteError::ForbiddenDir => CollectionError::ForbiddenDir,
        AtomicWriteError::Io(e) => CollectionError::Db(crate::library::LibraryDbError::Io(e)),
    })
}

/// Why [`write_atomic_with`] wrote nothing.
#[derive(Debug, PartialEq, Eq)]
pub enum AtomicWriteError {
    /// Inside a location or an app folder, or no file name.
    ForbiddenDir,
    Io(String),
}

/// [`write_atomic`] with the bytes written by `write` (a library export
/// streams a zip): the same folder rules, the same `name (n).ext` choice
/// and the same temp file beside the destination, removed on every
/// failure, synced before the rename.
pub fn write_atomic_with(
    dest: &Path,
    forbidden: &ForbiddenDirs,
    locations: &[PathBuf],
    overwrite: bool,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> Result<PathBuf, AtomicWriteError> {
    let parent = dest.parent().ok_or(AtomicWriteError::ForbiddenDir)?;
    let real_parent =
        std::fs::canonicalize(parent).map_err(|e| AtomicWriteError::Io(e.to_string()))?;
    let blocked = locations.iter().chain(forbidden.app.iter()).any(|l| {
        let real = std::fs::canonicalize(l).unwrap_or_else(|_| l.clone());
        is_within(&real_parent, &real)
    });
    if blocked {
        return Err(AtomicWriteError::ForbiddenDir);
    }
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or(AtomicWriteError::ForbiddenDir)?;
    let tmp = real_parent.join(format!(".{name}.coverly-tmp-{}", std::process::id()));
    let mut final_path = real_parent.join(&name);
    if !overwrite {
        let mut n = 2;
        while final_path.symlink_metadata().is_ok() {
            if n > 999 {
                return Err(AtomicWriteError::Io(format!(
                    "{name}: too many files with that name"
                )));
            }
            final_path = real_parent.join(numbered_name(&name, n));
            n += 1;
        }
    }
    let result = (|| {
        let mut f = std::fs::OpenOptions::new()
            // `write` may read back what it wrote (an archive's check).
            .read(true)
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        write(&mut f)?;
        f.sync_all()?;
        drop(f);
        if !overwrite && final_path.symlink_metadata().is_ok() {
            // Appeared since the check: never replace it.
            return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists));
        }
        std::fs::rename(&tmp, &final_path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map_err(|e| AtomicWriteError::Io(e.to_string()))?;
    Ok(final_path)
}

// ---------------------------------------------------------------- import

/// What an import file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ImportFormat {
    Json,
    Esde,
    Retroarch,
    RetroarchFavorites,
    EsdeFavorites,
}

impl ImportFormat {
    pub fn parse(s: &str) -> Option<ImportFormat> {
        Some(match s {
            "json" => ImportFormat::Json,
            "esde" => ImportFormat::Esde,
            "retroarch" => ImportFormat::Retroarch,
            "retroarch-favorites" => ImportFormat::RetroarchFavorites,
            "esde-favorites" => ImportFormat::EsdeFavorites,
            _ => return None,
        })
    }
}

/// One entry of an imported list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedItem {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub path: Option<String>,
    /// The path inside its system folder (ES-DE, gamelist).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub rel_in_system: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub game_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub content_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub crc32: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub system_id: Option<String>,
}

/// One list an import file holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportedList {
    pub name: String,
    pub kind: CollectionKind,
    pub system_key: Option<SystemKey>,
    pub rule_json: Option<String>,
    /// `{tag id: name}` of the tags the rule names, as the file carried
    /// them; see [`LibraryDb::localize_rule_tags`].
    #[serde(skip)]
    pub tag_names: BTreeMap<String, String>,
    pub items: Vec<ImportedItem>,
    /// Entries dropped as unreadable (too long, empty, not a path).
    pub skipped: usize,
}

fn fmt_err(msg: impl Into<String>) -> CollectionError {
    CollectionError::ImportFormat(msg.into())
}

/// Reads the bounded text of `path`, refusing key and licence files by
/// name without opening them.
pub(crate) fn read_bounded(path: &Path) -> Result<String, CollectionError> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if crate::consoles::is_key_material(&name) {
        return Err(fmt_err("key or licence file"));
    }
    let meta = std::fs::metadata(path)
        .map_err(|e| CollectionError::Db(crate::library::LibraryDbError::Io(e.to_string())))?;
    if !meta.is_file() {
        return Err(fmt_err("not a file"));
    }
    if meta.len() > MAX_IMPORT_BYTES {
        return Err(fmt_err("file too large"));
    }
    let bytes = std::fs::read(path)
        .map_err(|e| CollectionError::Db(crate::library::LibraryDbError::Io(e.to_string())))?;
    if bytes.len() as u64 > MAX_IMPORT_BYTES {
        return Err(fmt_err("file too large"));
    }
    let text = String::from_utf8(bytes).map_err(|_| fmt_err("not UTF-8"))?;
    Ok(text
        .strip_prefix('\u{feff}')
        .map(str::to_string)
        .unwrap_or(text))
}

pub(crate) fn label(s: &str) -> String {
    clean_text(s, 256).unwrap_or_default()
}

/// A path from a file, or `None` when it is too long or has a control.
fn clean_path(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty() && t.len() <= MAX_IMPORT_PATH && !t.chars().any(char::is_control))
        .then(|| t.to_string())
}

/// A list name from a file: cleaned, at most 64 characters.
fn list_name(raw: &str, fallback: &str) -> String {
    clean_text(raw, MAX_NAME_CHARS).unwrap_or_else(|| fallback.to_string())
}

fn stem_of(path: &str) -> String {
    let last = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match last.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_string(),
        _ => last.to_string(),
    }
}

/// Reads an import file (§8). Never follows a path inside it.
pub fn read_import(
    path: &Path,
    format: ImportFormat,
    systems: &SystemDb,
    esde: &Profile,
) -> Result<Vec<ImportedList>, CollectionError> {
    let text = read_bounded(path)?;
    let file_stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    match format {
        ImportFormat::Json => read_json(&text),
        ImportFormat::Esde => {
            let name = file_stem.strip_prefix("custom-").unwrap_or(&file_stem);
            Ok(vec![read_esde_cfg(
                &text,
                &list_name(name, "ES-DE"),
                systems,
                esde,
            )?])
        }
        ImportFormat::Retroarch => {
            let mut list = read_lpl(&text, systems)?;
            list.name = list_name(&file_stem, "RetroArch");
            Ok(vec![list])
        }
        ImportFormat::RetroarchFavorites => {
            let mut list = read_lpl(&text, systems)?;
            list.kind = CollectionKind::System;
            list.system_key = Some(SystemKey::Favorites);
            Ok(vec![list])
        }
        ImportFormat::EsdeFavorites => {
            let folder = path
                .parent()
                .and_then(Path::file_name)
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            Ok(vec![read_gamelist_favorites(
                &text, &folder, systems, esde,
            )?])
        }
    }
}

fn read_json(text: &str) -> Result<Vec<ImportedList>, CollectionError> {
    let doc: Value = serde_json::from_str(text).map_err(|e| fmt_err(e.to_string()))?;
    if doc["format"].as_str() != Some(JSON_FORMAT) || doc["version"].as_u64() != Some(1) {
        return Err(fmt_err("not a Coverly collections file"));
    }
    let lists = doc["collections"]
        .as_array()
        .ok_or_else(|| fmt_err("no collections"))?;
    let mut total = 0usize;
    let mut out = Vec::new();
    for c in lists {
        let system_key = c["system_key"].as_str().and_then(SystemKey::parse);
        let kind = match (system_key, c["kind"].as_str()) {
            (Some(_), _) => CollectionKind::System,
            (None, Some("smart")) => CollectionKind::Smart,
            _ => CollectionKind::Manual,
        };
        let rule_json = match (&kind, &c["rule"]) {
            (CollectionKind::Smart, r) if !r.is_null() => Some(
                Rule::from_value(r)
                    .map(|r| r.to_json())
                    .map_err(|_| fmt_err("rule"))?,
            ),
            _ => None,
        };
        let games = c["games"].as_array().cloned().unwrap_or_default();
        total += games.len();
        if total > MAX_IMPORT_ITEMS {
            return Err(fmt_err("too many games"));
        }
        let mut skipped = 0;
        let mut items = Vec::new();
        for g in &games {
            let s = |k: &str| {
                g[k].as_str()
                    .map(str::trim)
                    .filter(|v| !v.is_empty() && v.len() <= MAX_IMPORT_PATH)
            };
            let path = match s("path") {
                Some(p) => match clean_path(p) {
                    Some(p) => Some(p),
                    None => {
                        skipped += 1;
                        continue;
                    }
                },
                None => None,
            };
            items.push(ImportedItem {
                label: label(s("title").unwrap_or_default()),
                path,
                rel_in_system: None,
                game_id: s("game_id").map(str::to_string),
                content_key: s("content_key").map(str::to_string),
                crc32: s("crc32").map(str::to_lowercase),
                size: g["size"].as_u64(),
                system_id: s("system").map(str::to_string),
            });
        }
        let tag_names: BTreeMap<String, String> = c["tag_names"]
            .as_object()
            .map(|m| {
                m.iter()
                    .filter_map(|(id, n)| {
                        let n = clean_text(n.as_str()?, MAX_NAME_CHARS)?;
                        (id.len() <= 128).then(|| (id.clone(), n))
                    })
                    .take(1024)
                    .collect()
            })
            .unwrap_or_default();
        out.push(ImportedList {
            name: list_name(c["name"].as_str().unwrap_or_default(), "Coverly"),
            kind,
            system_key,
            rule_json,
            tag_names,
            items,
            skipped,
        });
    }
    Ok(out)
}

fn read_esde_cfg(
    text: &str,
    name: &str,
    systems: &SystemDb,
    esde: &Profile,
) -> Result<ImportedList, CollectionError> {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() > MAX_IMPORT_ITEMS {
        return Err(fmt_err("too many games"));
    }
    let mut items = Vec::new();
    let mut skipped = 0;
    for line in lines {
        let Some(p) = clean_path(line) else {
            skipped += 1;
            continue;
        };
        let rest = p
            .strip_prefix("%ROMPATH%")
            .map(|r| r.trim_start_matches(['/', '\\']).to_string());
        let (system_id, rel) = match &rest {
            Some(r) => {
                let norm = r.replace('\\', "/");
                match norm.split_once('/') {
                    Some((folder, inner)) => (
                        systems
                            .resolve_folder_in(Some(esde), folder)
                            .map(|s| s.id.clone()),
                        Some(inner.to_string()),
                    ),
                    None => (None, None),
                }
            }
            None => (None, None),
        };
        items.push(ImportedItem {
            label: label(&stem_of(&p)),
            path: Some(p),
            rel_in_system: rel,
            system_id,
            ..ImportedItem::default()
        });
    }
    Ok(ImportedList {
        name: name.to_string(),
        kind: CollectionKind::Manual,
        system_key: None,
        rule_json: None,
        tag_names: BTreeMap::new(),
        items,
        skipped,
    })
}

pub(crate) fn read_lpl(text: &str, systems: &SystemDb) -> Result<ImportedList, CollectionError> {
    let doc: Value = serde_json::from_str(text).map_err(|e| fmt_err(e.to_string()))?;
    let items_v = doc["items"]
        .as_array()
        .ok_or_else(|| fmt_err("not a RetroArch playlist"))?;
    if items_v.len() > MAX_IMPORT_ITEMS {
        return Err(fmt_err("too many games"));
    }
    let mut items = Vec::new();
    let mut skipped = 0;
    for it in items_v {
        let Some(raw) = it["path"].as_str().and_then(clean_path) else {
            skipped += 1;
            continue;
        };
        // `…/Game.zip#Game.sfc`: the archive is the game.
        let outer = raw.split('#').next().unwrap_or(&raw).to_string();
        let crc32 = it["crc32"]
            .as_str()
            .and_then(|c| c.strip_suffix("|crc"))
            .filter(|c| c.len() == 8 && c.chars().all(|ch| ch.is_ascii_hexdigit()))
            .map(str::to_lowercase);
        let system_id = it["db_name"].as_str().and_then(|db| {
            let name = db.strip_suffix(".lpl").unwrap_or(db);
            systems
                .all()
                .iter()
                .find(|s| s.libretro.as_deref() == Some(name))
                .map(|s| s.id.clone())
        });
        let lab = it["label"]
            .as_str()
            .map(label)
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| label(&stem_of(&outer)));
        items.push(ImportedItem {
            label: lab,
            path: Some(outer),
            crc32,
            system_id,
            ..ImportedItem::default()
        });
    }
    Ok(ImportedList {
        name: String::new(),
        kind: CollectionKind::Manual,
        system_key: None,
        rule_json: None,
        tag_names: BTreeMap::new(),
        items,
        skipped,
    })
}

/// The text of an XML entity reference.
fn entity(name: &str) -> Option<String> {
    Some(match name {
        "amp" => "&".into(),
        "lt" => "<".into(),
        "gt" => ">".into(),
        "quot" => "\"".into(),
        "apos" => "'".into(),
        _ => {
            let code = name.strip_prefix('#')?;
            let n = match code.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => code.parse().ok()?,
            };
            char::from_u32(n)?.to_string()
        }
    })
}

/// Walks the `<game>` entries of a `gamelist.xml` (tanda C spec §6.4),
/// handing `on_game` the text of each of `fields` it holds (absent fields
/// are left out; an over-long value is poisoned with a control character).
/// Refuses a DOCTYPE, a root other than `gameList`, nesting deeper than 16
/// and more than [`MAX_IMPORT_ITEMS`] games. Returns how many games it saw.
pub(crate) fn walk_gamelist(
    text: &str,
    fields: &[&str],
    mut on_game: impl FnMut(&HashMap<String, String>),
) -> Result<usize, CollectionError> {
    let mut reader = Reader::from_str(text);
    reader.config_mut().check_end_names = true;
    let mut stack: Vec<String> = Vec::new();
    let mut values: HashMap<String, String> = HashMap::new();
    let mut games = 0usize;
    let mut rooted = false;
    loop {
        let ev = reader.read_event().map_err(|e| fmt_err(e.to_string()))?;
        match ev {
            Event::DocType(_) => return Err(fmt_err("doctype")),
            Event::Start(e) => {
                if stack.len() >= 16 {
                    return Err(fmt_err("nested too deeply"));
                }
                let n = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                if stack.is_empty() {
                    if !n.eq_ignore_ascii_case("gamelist") {
                        return Err(fmt_err("not a gamelist.xml"));
                    }
                    rooted = true;
                }
                if stack.len() == 1 && n == "game" {
                    values.clear();
                }
                stack.push(n);
            }
            Event::Text(t) => {
                let s = String::from_utf8_lossy(t.as_ref()).into_owned();
                push_text(&stack, fields, &mut values, &s);
            }
            Event::GeneralRef(r) => {
                let n = String::from_utf8_lossy(r.as_ref()).into_owned();
                if let Some(s) = entity(&n) {
                    push_text(&stack, fields, &mut values, &s);
                }
            }
            Event::CData(t) => {
                let s = String::from_utf8_lossy(t.as_ref()).into_owned();
                push_text(&stack, fields, &mut values, &s);
            }
            Event::End(_) => {
                let n = stack.pop().unwrap_or_default();
                if stack.len() == 1 && n == "game" {
                    games += 1;
                    if games > MAX_IMPORT_ITEMS {
                        return Err(fmt_err("too many games"));
                    }
                    on_game(&values);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !stack.is_empty() {
        return Err(fmt_err("unclosed element"));
    }
    if !rooted {
        return Err(fmt_err("not a gamelist.xml"));
    }
    Ok(games)
}

/// A `<game>`'s `path`, cleaned, as the readers keep it: `(as written,
/// relative to its system folder)`; `None` when unreadable.
pub(crate) fn gamelist_path(raw: &str) -> Option<(String, String)> {
    let p = clean_path(raw)?;
    let rel = p.trim_start_matches("./").replace('\\', "/");
    Some((p, rel))
}

/// A `<game>`'s label: its `name`, or the stem of its path.
pub(crate) fn gamelist_label(name: &str, rel: &str) -> String {
    let lab = label(name);
    if lab.is_empty() {
        label(&stem_of(rel))
    } else {
        lab
    }
}

fn read_gamelist_favorites(
    text: &str,
    folder: &str,
    systems: &SystemDb,
    esde: &Profile,
) -> Result<ImportedList, CollectionError> {
    let system_id = systems
        .resolve_folder_in(Some(esde), folder)
        .map(|s| s.id.clone());
    let mut items = Vec::new();
    let mut skipped = 0;
    walk_gamelist(text, &["path", "name", "favorite"], |g| {
        let get = |k: &str| g.get(k).map(String::as_str).unwrap_or_default();
        if !get("favorite").trim().eq_ignore_ascii_case("true") {
            return;
        }
        match gamelist_path(get("path")) {
            Some((p, rel)) => items.push(ImportedItem {
                label: gamelist_label(get("name"), &rel),
                path: Some(p),
                rel_in_system: Some(rel),
                system_id: system_id.clone(),
                ..ImportedItem::default()
            }),
            None => skipped += 1,
        }
    })?;
    Ok(ImportedList {
        name: String::new(),
        kind: CollectionKind::System,
        system_key: Some(SystemKey::Favorites),
        rule_json: None,
        tag_names: BTreeMap::new(),
        items,
        skipped,
    })
}

fn push_text(stack: &[String], fields: &[&str], values: &mut HashMap<String, String>, s: &str) {
    if stack.len() != 3 || stack[1] != "game" || !fields.contains(&stack[2].as_str()) {
        return;
    }
    let target = values.entry(stack[2].clone()).or_default();
    if target.len() + s.len() <= MAX_IMPORT_PATH + 1 {
        target.push_str(s);
    } else {
        // Too long: poisoned with a control so `clean_path` drops it.
        target.push('\u{0}');
    }
}

/// How an imported item was found (§8.4), best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MatchMethod {
    Id,
    Hash,
    Path,
    Name,
}

/// An imported item and the library game it matched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MatchedItem {
    pub item: ImportedItem,
    pub game_id: Option<String>,
    pub method: Option<MatchMethod>,
    /// Applied by default: every match but a name-only one.
    pub ticked: bool,
    /// The library game's title.
    pub title: Option<String>,
}

fn has_parent_dir(p: &str) -> bool {
    p.split(['/', '\\']).any(|c| c == "..")
}

impl LibraryDb {
    /// Matches imported items to library games (§8.4): id, then content
    /// hash, then path, then name (unticked). Ambiguous names stay
    /// unmatched. Paths are compared as text, never opened.
    pub fn match_items(
        &self,
        items: &[ImportedItem],
        roots: &[RootStatus],
        systems: &SystemDb,
    ) -> Result<Vec<MatchedItem>, CollectionError> {
        let infos = self.game_infos()?;
        let mut by_id: HashMap<&str, usize> = HashMap::new();
        let mut by_key: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut by_crc: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut by_path: HashMap<(&str, &str), usize> = HashMap::new();
        let mut by_sys_rel: HashMap<(String, String), Vec<usize>> = HashMap::new();
        let mut by_stem: HashMap<(String, String), Vec<usize>> = HashMap::new();
        let mut by_title: HashMap<(String, String), Vec<usize>> = HashMap::new();
        for (i, g) in infos.iter().enumerate() {
            by_id.insert(&g.id, i);
            if let Some(k) = &g.content_key {
                by_key.entry(k).or_default().push(i);
            }
            if let Some(c) = &g.crc32 {
                by_crc.entry(c).or_default().push(i);
            }
            by_path.insert((&g.root_id, &g.rel_path), i);
            by_sys_rel
                .entry((
                    g.system_id.clone(),
                    rel_in_system(&g.rel_path, &g.system_id, systems).to_lowercase(),
                ))
                .or_default()
                .push(i);
            by_stem
                .entry((g.system_id.clone(), name_norm(&stem_of(&g.rel_path))))
                .or_default()
                .push(i);
            by_title
                .entry((g.system_id.clone(), name_norm(&g.title)))
                .or_default()
                .push(i);
        }
        let online: Vec<(&str, &PathBuf)> = roots
            .iter()
            .filter(|r| r.state == RootState::Online)
            .filter_map(|r| r.path.as_ref().map(|p| (r.id.as_str(), p)))
            .collect();
        let unique = |v: Option<&Vec<usize>>| v.filter(|v| v.len() == 1).map(|v| v[0]);
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            let mut found: Option<(usize, MatchMethod)> = None;
            if let Some(i) = item.game_id.as_deref().and_then(|id| by_id.get(id)) {
                found = Some((*i, MatchMethod::Id));
            }
            if found.is_none() {
                let hit = item
                    .content_key
                    .as_deref()
                    .and_then(|k| unique(by_key.get(k)))
                    .or_else(|| {
                        let crc = item.crc32.as_deref()?;
                        let cands = by_crc.get(crc)?;
                        let sized: Vec<usize> = cands
                            .iter()
                            .copied()
                            .filter(|i| item.size.is_none_or(|s| infos[*i].size == Some(s)))
                            .collect();
                        (sized.len() == 1).then(|| sized[0])
                    });
                found = hit.map(|i| (i, MatchMethod::Hash));
            }
            if found.is_none() {
                if let Some(p) = item.path.as_deref().filter(|p| !has_parent_dir(p)) {
                    let pb = Path::new(p);
                    if pb.is_absolute() {
                        for (root_id, base) in &online {
                            if is_within(pb, base) {
                                let rel: Vec<String> = pb
                                    .components()
                                    .skip(base.components().count())
                                    .filter_map(|c| match c {
                                        Component::Normal(n) => {
                                            Some(n.to_string_lossy().into_owned())
                                        }
                                        _ => None,
                                    })
                                    .collect();
                                let rel = rel.join("/");
                                if let Some(i) = by_path.get(&(*root_id, rel.as_str())) {
                                    found = Some((*i, MatchMethod::Path));
                                    break;
                                }
                            }
                        }
                    }
                    if found.is_none() {
                        if let (Some(sys), Some(rel)) = (&item.system_id, &item.rel_in_system) {
                            if !has_parent_dir(rel) {
                                found = unique(by_sys_rel.get(&(sys.clone(), rel.to_lowercase())))
                                    .map(|i| (i, MatchMethod::Path));
                            }
                        }
                    }
                    if found.is_none() && item.system_id.is_some() && !pb.is_absolute() {
                        // A JSON path relative to its location.
                        let sys = item.system_id.as_deref().unwrap_or_default();
                        let hits: Vec<usize> = infos
                            .iter()
                            .enumerate()
                            .filter(|(_, g)| g.system_id == sys && g.rel_path == p)
                            .map(|(i, _)| i)
                            .collect();
                        if hits.len() == 1 {
                            found = Some((hits[0], MatchMethod::Path));
                        }
                    }
                }
            }
            if found.is_none() {
                let stem = item
                    .path
                    .as_deref()
                    .or(item.rel_in_system.as_deref())
                    .map(stem_of)
                    .map(|s| name_norm(&s));
                let candidates = |sys: &str| -> Option<usize> {
                    stem.as_ref()
                        .and_then(|s| unique(by_stem.get(&(sys.to_string(), s.clone()))))
                        .or_else(|| {
                            unique(by_title.get(&(sys.to_string(), name_norm(&item.label))))
                        })
                };
                found = match &item.system_id {
                    Some(sys) => candidates(sys),
                    None => {
                        // No system known: a unique stem across the library.
                        let hits: Vec<usize> = match &stem {
                            Some(s) => by_stem
                                .iter()
                                .filter(|((_, st), _)| st == s)
                                .flat_map(|(_, v)| v.iter().copied())
                                .collect(),
                            None => Vec::new(),
                        };
                        (hits.len() == 1).then(|| hits[0])
                    }
                }
                .map(|i| (i, MatchMethod::Name));
            }
            out.push(MatchedItem {
                item: item.clone(),
                game_id: found.map(|(i, _)| infos[i].id.clone()),
                method: found.map(|(_, m)| m),
                ticked: found.is_some_and(|(_, m)| m != MatchMethod::Name),
                title: found.map(|(i, _)| infos[i].title.clone()),
            });
        }
        Ok(out)
    }

    /// `name`, or `name (2)`, `name (3)`… when a user collection has it.
    pub fn free_name(&self, name: &str) -> Result<String, CollectionError> {
        let taken = |n: &str| -> Result<bool, CollectionError> {
            Ok(self
                .conn
                .prepare_cached("SELECT 1 FROM collections WHERE name_norm = ?1")?
                .exists([name_norm(n)])?)
        };
        let base: String = name.trim().chars().take(MAX_NAME_CHARS).collect();
        if !taken(&base)? {
            return Ok(base);
        }
        for n in 2..10_000 {
            let suffix = format!(" ({n})");
            let keep = MAX_NAME_CHARS.saturating_sub(suffix.chars().count());
            let candidate: String = base.chars().take(keep).collect::<String>() + &suffix;
            if !taken(&candidate)? {
                return Ok(candidate);
            }
        }
        Err(CollectionError::Exists)
    }
}

/// What an export writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportFormat {
    Json,
    Esde,
    Retroarch,
}

impl ExportFormat {
    pub fn parse(s: &str) -> Option<ExportFormat> {
        match s {
            "json" => Some(ExportFormat::Json),
            "esde" => Some(ExportFormat::Esde),
            "retroarch" => Some(ExportFormat::Retroarch),
            _ => None,
        }
    }
}

/// The files an export wrote and what it left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ExportReport {
    pub files: Vec<PathBuf>,
    pub games: usize,
    pub skipped_offline: usize,
    pub skipped_no_folder: usize,
    pub skipped_bad_path: usize,
    /// Files written under a numbered name because one with the plain
    /// name was already there (kept as it was).
    pub renamed: usize,
}

impl ExportReport {
    fn note(&mut self, asked: &Path, written: PathBuf) {
        if asked.file_name() != written.file_name() {
            self.renamed += 1;
        }
        self.files.push(written);
    }
}

/// Where and how an export writes.
pub struct ExportTarget<'a> {
    pub format: ExportFormat,
    /// A file for one collection (or any JSON export), or an existing
    /// folder that takes the default file names.
    pub dest: &'a Path,
    pub rom_path: Option<&'a str>,
    /// The library (id, name), for JSON.
    pub library: (&'a str, &'a str),
    /// `{tag id: name}` of the library, for JSON smart rules.
    pub tag_names: &'a HashMap<String, String>,
    /// ES-DE folder names the user changed (system id → folder).
    pub esde_overrides: &'a BTreeMap<String, String>,
    pub esde: &'a Profile,
    pub systems: &'a SystemDb,
    pub forbidden: &'a ForbiddenDirs,
    /// Every location (now and last seen): never written into.
    pub locations: &'a [PathBuf],
    pub now: i64,
    /// Replace files that exist; otherwise they are kept and the export
    /// takes a free `name (n).ext`.
    pub overwrite: bool,
}

/// A RetroArch playlist name for `name`: path characters removed.
pub fn lpl_file_name(name: &str) -> Option<String> {
    let clean: String = name
        .chars()
        .filter(|c| !"*\"/:<>?\\|".contains(*c) && !c.is_control())
        .collect();
    let clean = clean.trim().trim_start_matches('.');
    (!clean.is_empty()).then(|| format!("{clean}.lpl"))
}

/// The files an export of `items` as `t.format` asks for, before any
/// free `name (n).ext` is picked: one per collection, one for JSON.
pub fn export_paths(
    items: &[(Collection, String, Vec<ExportGame>)],
    t: &ExportTarget<'_>,
) -> Result<Vec<PathBuf>, CollectionError> {
    let into_dir = t.dest.is_dir();
    let target = |file: String| -> Result<PathBuf, CollectionError> {
        if into_dir {
            Ok(t.dest.join(file))
        } else if items.len() > 1 {
            Err(CollectionError::ForbiddenDir)
        } else {
            Ok(t.dest.to_path_buf())
        }
    };
    match t.format {
        ExportFormat::Json => Ok(vec![if into_dir {
            t.dest.join("coverly-collections.json")
        } else {
            t.dest.to_path_buf()
        }]),
        ExportFormat::Esde => items
            .iter()
            .map(|(_, name, _)| target(esde_file_name(name).ok_or(CollectionError::BadName)?))
            .collect(),
        ExportFormat::Retroarch => items
            .iter()
            .map(|(_, name, _)| target(lpl_file_name(name).ok_or(CollectionError::BadName)?))
            .collect(),
    }
}

/// Writes `items` (each collection with its games, in order, and the name
/// its files take) as `t.format`, atomically, never inside a location.
pub fn export_files(
    items: &[(Collection, String, Vec<ExportGame>)],
    t: &ExportTarget<'_>,
) -> Result<ExportReport, CollectionError> {
    let into_dir = t.dest.is_dir();
    let mut report = ExportReport::default();
    let target = |file: String| -> Result<PathBuf, CollectionError> {
        if into_dir {
            Ok(t.dest.join(file))
        } else if items.len() > 1 {
            Err(CollectionError::ForbiddenDir)
        } else {
            Ok(t.dest.to_path_buf())
        }
    };
    match t.format {
        ExportFormat::Json => {
            let plain: Vec<(Collection, Vec<ExportGame>)> = items
                .iter()
                .map(|(c, _, g)| (c.clone(), g.clone()))
                .collect();
            let text = write_json(t.library, &plain, t.tag_names, t.now);
            let dest = if into_dir {
                t.dest.join("coverly-collections.json")
            } else {
                t.dest.to_path_buf()
            };
            let written = write_atomic(&dest, &text, t.forbidden, t.locations, t.overwrite)?;
            report.games = plain.iter().map(|(_, g)| g.len()).sum();
            report.note(&dest, written);
        }
        ExportFormat::Esde => {
            for (_, name, games) in items {
                let file = esde_file_name(name).ok_or(CollectionError::BadName)?;
                let (text, counts) =
                    write_esde(games, t.esde, t.systems, t.esde_overrides, t.rom_path);
                let dest = target(file)?;
                let written = write_atomic(&dest, &text, t.forbidden, t.locations, t.overwrite)?;
                report.games += counts.games;
                report.skipped_offline += counts.skipped_offline;
                report.skipped_no_folder += counts.skipped_no_folder;
                report.skipped_bad_path += counts.skipped_bad_path;
                report.note(&dest, written);
            }
        }
        ExportFormat::Retroarch => {
            for (_, name, games) in items {
                let file = lpl_file_name(name).ok_or(CollectionError::BadName)?;
                let (text, counts) = write_lpl(games, t.systems, t.rom_path);
                let dest = target(file)?;
                let written = write_atomic(&dest, &text, t.forbidden, t.locations, t.overwrite)?;
                report.games += counts.games;
                report.skipped_offline += counts.skipped_offline;
                report.note(&dest, written);
            }
        }
    }
    Ok(report)
}
