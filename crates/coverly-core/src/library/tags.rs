//! Free tags per game (tanda C spec C1–C4): words the person types,
//! unique per library ignoring case and Unicode form, kept by stable game
//! id so a rescan, a rename or a move keeps them. Every change takes the
//! daily backup first, runs in one transaction and records one undo row
//! (the newest 50 are kept, like collections).

use std::collections::{BTreeSet, HashMap};

use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use super::collections::{name_norm, CollectionError};
use super::{new_id, LibraryDb, LibraryDbError};
use crate::volumes::VolumeResolver;

/// The longest tag name, in characters (C2).
pub const MAX_TAG_CHARS: usize = 40;
/// The most tags one game can carry (C2, the extras' `MAX_TAGS`).
pub const MAX_TAGS_PER_GAME: usize = 32;
/// The most tags one library can hold (C2).
pub const MAX_TAGS: usize = 2000;
/// How many tag undo rows a library keeps (C4).
pub const KEEP_TAG_UNDO: i64 = 50;

/// One tag of the library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Why a tag operation failed. No user-facing text: the app and the CLI
/// render [`TagError::code`].
#[derive(Debug, thiserror::Error)]
pub enum TagError {
    #[error("invalid tag name")]
    BadName,
    #[error("a tag with that name already exists")]
    Exists,
    #[error("no such tag")]
    Unknown,
    #[error("too many tags")]
    TooMany,
    #[error("unknown game {0}")]
    UnknownGame(String),
    #[error("{0} is not connected")]
    LocationOffline(String),
    #[error("that change can no longer be undone")]
    UndoExpired,
    #[error("there is no library")]
    NoLibrary,
    #[error(transparent)]
    Db(#[from] LibraryDbError),
}

impl TagError {
    /// The stable error code shared by the app and the CLI.
    pub fn code(&self) -> &'static str {
        match self {
            TagError::BadName => "bad-tag-name",
            TagError::Exists => "tag-exists",
            TagError::Unknown => "unknown-tag",
            TagError::TooMany => "too-many-tags",
            TagError::UnknownGame(_) => "unknown-game",
            TagError::LocationOffline(_) => "location-offline",
            TagError::UndoExpired => "undo-expired",
            TagError::NoLibrary => "no-library",
            TagError::Db(LibraryDbError::Busy) => "library-busy",
            TagError::Db(_) => "io",
        }
    }
}

impl From<rusqlite::Error> for TagError {
    fn from(e: rusqlite::Error) -> Self {
        TagError::Db(e.into())
    }
}

impl From<serde_json::Error> for TagError {
    fn from(e: serde_json::Error) -> Self {
        TagError::Db(e.into())
    }
}

impl From<CollectionError> for TagError {
    fn from(e: CollectionError) -> Self {
        match e {
            CollectionError::LocationOffline(v) => TagError::LocationOffline(v),
            CollectionError::UnknownGame(g) => TagError::UnknownGame(g),
            CollectionError::NoLibrary => TagError::NoLibrary,
            CollectionError::Db(d) => TagError::Db(d),
            other => TagError::Db(LibraryDbError::Io(other.to_string())),
        }
    }
}

/// A tag name trimmed, in NFC and checked (C2): 1–40 characters, no
/// control character. Counted in chars, never sliced.
pub fn validate_tag_name(name: &str) -> Result<String, TagError> {
    let t: String = name.trim().nfc().collect();
    let n = t.chars().count();
    if n == 0 || n > MAX_TAG_CHARS || t.chars().any(char::is_control) {
        return Err(TagError::BadName);
    }
    Ok(t)
}

/// What an undo row keeps.
#[derive(Serialize, Deserialize, Default)]
struct TagBefore {
    /// The tag as it was (rename, delete) or as it was created (create).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tag: Option<Tag>,
    /// Memberships to put back: `(game, tag, added_at)`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    members: Vec<(String, String, i64)>,
    /// Memberships the change added: `(game, tag)`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    added: Vec<(String, String)>,
    /// Tags the change created.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    created: Vec<String>,
}

fn tag_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Tag> {
    Ok(Tag {
        id: r.get(0)?,
        name: r.get(1)?,
        created_at: r.get(2)?,
        updated_at: r.get(3)?,
    })
}

fn load_tag(conn: &rusqlite::Connection, id: &str) -> Result<Option<Tag>, TagError> {
    Ok(conn
        .query_row(
            "SELECT id, name, created_at, updated_at FROM tags WHERE id = ?1",
            [id],
            tag_row,
        )
        .optional()?)
}

fn by_norm(
    conn: &rusqlite::Connection,
    library_id: &str,
    norm: &str,
) -> Result<Option<Tag>, TagError> {
    Ok(conn
        .query_row(
            "SELECT id, name, created_at, updated_at FROM tags
             WHERE library_id = ?1 AND name_norm = ?2",
            params![library_id, norm],
            tag_row,
        )
        .optional()?)
}

fn record(
    tx: &Transaction<'_>,
    library_id: &str,
    op: &str,
    before: &TagBefore,
    now: i64,
) -> Result<i64, TagError> {
    tx.execute(
        "INSERT INTO tag_undo (library_id, at, op, before_json) VALUES (?1, ?2, ?3, ?4)",
        params![library_id, now, op, serde_json::to_string(before)?],
    )?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "DELETE FROM tag_undo WHERE library_id = ?1 AND id NOT IN
           (SELECT id FROM tag_undo WHERE library_id = ?1 ORDER BY id DESC LIMIT ?2)",
        params![library_id, KEEP_TAG_UNDO],
    )?;
    Ok(id)
}

fn tag_count(conn: &rusqlite::Connection, library_id: &str) -> Result<usize, TagError> {
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM tags WHERE library_id = ?1",
        [library_id],
        |r| r.get(0),
    )?;
    Ok(n as usize)
}

fn insert_tag(
    tx: &Transaction<'_>,
    library_id: &str,
    name: &str,
    now: i64,
) -> Result<Tag, TagError> {
    let tag = Tag {
        id: new_id(),
        name: name.to_string(),
        created_at: now,
        updated_at: now,
    };
    tx.execute(
        "INSERT INTO tags (id, library_id, name, name_norm, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![tag.id, library_id, tag.name, name_norm(name), now],
    )?;
    Ok(tag)
}

impl LibraryDb {
    fn tag_library_id(&self) -> Result<String, TagError> {
        self.library()?.map(|l| l.id).ok_or(TagError::NoLibrary)
    }

    /// Every tag of the library, by name (case and accents folded).
    pub fn tags(&self) -> Result<Vec<Tag>, TagError> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, name, created_at, updated_at FROM tags ORDER BY name_norm, id",
        )?;
        let out = st
            .query_map([], tag_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    /// Game id → its tag ids (only games with tags).
    pub fn game_tags(&self) -> Result<HashMap<String, Vec<String>>, TagError> {
        let mut st = self.conn.prepare_cached(
            "SELECT gt.game_id, gt.tag_id FROM game_tags gt JOIN tags t ON t.id = gt.tag_id
             ORDER BY gt.game_id, t.name_norm",
        )?;
        let mut out: HashMap<String, Vec<String>> = HashMap::new();
        for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))? {
            let (g, t) = row?;
            out.entry(g).or_default().push(t);
        }
        Ok(out)
    }

    /// The tags of one game, by name.
    pub fn tags_of(&self, game_id: &str) -> Result<Vec<Tag>, TagError> {
        let mut st = self.conn.prepare_cached(
            "SELECT t.id, t.name, t.created_at, t.updated_at FROM game_tags gt
             JOIN tags t ON t.id = gt.tag_id WHERE gt.game_id = ?1 ORDER BY t.name_norm",
        )?;
        let out = st
            .query_map([game_id], tag_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    /// A tag by name (case and Unicode form ignored).
    pub fn tag_by_name(&self, name: &str) -> Result<Option<Tag>, TagError> {
        let library_id = self.tag_library_id()?;
        by_norm(&self.conn, &library_id, &name_norm(name))
    }

    /// A tag by id.
    pub fn tag(&self, id: &str) -> Result<Tag, TagError> {
        load_tag(&self.conn, id)?.ok_or(TagError::Unknown)
    }

    /// How many games carry each tag.
    pub fn tag_counts(&self) -> Result<HashMap<String, usize>, TagError> {
        let mut st = self
            .conn
            .prepare_cached("SELECT tag_id, count(*) FROM game_tags GROUP BY tag_id")?;
        let out = st
            .query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize))
            })?
            .collect::<rusqlite::Result<HashMap<_, _>>>()?;
        Ok(out)
    }

    /// Creates a tag. A name that already exists returns that tag, its
    /// spelling kept, and undo id `0` (nothing changed).
    pub fn create_tag(&mut self, name: &str, now: i64) -> Result<(Tag, i64), TagError> {
        let library_id = self.tag_library_id()?;
        let name = validate_tag_name(name)?;
        if let Some(t) = by_norm(&self.conn, &library_id, &name_norm(&name))? {
            return Ok((t, 0));
        }
        if tag_count(&self.conn, &library_id)? >= MAX_TAGS {
            return Err(TagError::TooMany);
        }
        self.backup_daily()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let tag = insert_tag(&tx, &library_id, &name, now)?;
        let before = TagBefore {
            created: vec![tag.id.clone()],
            ..TagBefore::default()
        };
        let undo = record(&tx, &library_id, "create", &before, now)?;
        tx.commit()?;
        Ok((tag, undo))
    }

    /// Renames a tag. Another tag with that name refuses (`Exists`, Q-C1);
    /// a change of case or accents of the same tag is allowed.
    pub fn rename_tag(&mut self, id: &str, name: &str, now: i64) -> Result<i64, TagError> {
        let library_id = self.tag_library_id()?;
        let before = self.tag(id)?;
        let name = validate_tag_name(name)?;
        if let Some(other) = by_norm(&self.conn, &library_id, &name_norm(&name))? {
            if other.id != id {
                return Err(TagError::Exists);
            }
        }
        self.backup_daily()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE tags SET name = ?2, name_norm = ?3, updated_at = ?4 WHERE id = ?1",
            params![id, name, name_norm(&name), now],
        )?;
        let undo = record(
            &tx,
            &library_id,
            "rename",
            &TagBefore {
                tag: Some(before),
                ..TagBefore::default()
            },
            now,
        )?;
        tx.commit()?;
        Ok(undo)
    }

    /// Deletes a tag and takes it off every game; undoable (C4).
    pub fn delete_tag(&mut self, id: &str, now: i64) -> Result<i64, TagError> {
        let library_id = self.tag_library_id()?;
        let tag = self.tag(id)?;
        let members: Vec<(String, String, i64)> = {
            let mut st = self
                .conn
                .prepare_cached("SELECT game_id, added_at FROM game_tags WHERE tag_id = ?1")?;
            let rows = st
                .query_map([id], |r| Ok((r.get(0)?, id.to_string(), r.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        self.backup_daily()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM tags WHERE id = ?1", [id])?;
        let undo = record(
            &tx,
            &library_id,
            "delete",
            &TagBefore {
                tag: Some(tag),
                members,
                ..TagBefore::default()
            },
            now,
        )?;
        tx.commit()?;
        Ok(undo)
    }

    /// Adds tags by name (missing names are created) and removes tags by id
    /// on every game of `games`, as one undoable change (C4, C19). Games
    /// whose location is not connected refuse the whole change (C13).
    /// Returns the tags added (existing or new) and the undo id.
    pub fn tag_games(
        &mut self,
        games: &[String],
        add: &[String],
        remove: &[String],
        r: &dyn VolumeResolver,
        now: i64,
    ) -> Result<(Vec<Tag>, i64), TagError> {
        let library_id = self.tag_library_id()?;
        let games: Vec<String> = {
            let mut seen = BTreeSet::new();
            games
                .iter()
                .filter(|g| seen.insert(g.as_str()))
                .cloned()
                .collect()
        };
        self.check_games_online(&games, r)?;
        // Names: validated, folded, one per clash key.
        let mut names: Vec<String> = Vec::new();
        let mut norms = BTreeSet::new();
        for n in add {
            let v = validate_tag_name(n)?;
            if norms.insert(name_norm(&v)) {
                names.push(v);
            }
        }
        for id in remove {
            if load_tag(&self.conn, id)?.is_none() {
                return Err(TagError::Unknown);
            }
        }
        let existing: Vec<Option<Tag>> = names
            .iter()
            .map(|n| by_norm(&self.conn, &library_id, &name_norm(n)))
            .collect::<Result<_, _>>()?;
        let new_count = existing.iter().filter(|e| e.is_none()).count();
        if new_count > 0 && tag_count(&self.conn, &library_id)? + new_count > MAX_TAGS {
            return Err(TagError::TooMany);
        }
        // Per-game limit, counted on the result.
        let current = self.game_tags()?;
        let add_ids: BTreeSet<String> = existing.iter().flatten().map(|t| t.id.clone()).collect();
        for g in &games {
            let mut set: BTreeSet<String> = current
                .get(g)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .collect();
            for id in remove {
                set.remove(id);
            }
            let total =
                set.len() + add_ids.iter().filter(|id| !set.contains(*id)).count() + new_count;
            if total > MAX_TAGS_PER_GAME {
                return Err(TagError::TooMany);
            }
        }
        self.backup_daily()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut before = TagBefore::default();
        let mut tags = Vec::with_capacity(names.len());
        for (name, found) in names.iter().zip(existing) {
            let tag = match found {
                Some(t) => t,
                None => {
                    let t = insert_tag(&tx, &library_id, name, now)?;
                    before.created.push(t.id.clone());
                    t
                }
            };
            tags.push(tag);
        }
        {
            let mut gone = tx.prepare_cached(
                "SELECT added_at FROM game_tags WHERE game_id = ?1 AND tag_id = ?2",
            )?;
            let mut del =
                tx.prepare_cached("DELETE FROM game_tags WHERE game_id = ?1 AND tag_id = ?2")?;
            let mut ins = tx.prepare_cached(
                "INSERT OR IGNORE INTO game_tags (game_id, tag_id, added_at) VALUES (?1, ?2, ?3)",
            )?;
            for g in &games {
                for id in remove {
                    let at: Option<i64> =
                        gone.query_row(params![g, id], |r| r.get(0)).optional()?;
                    if let Some(at) = at {
                        del.execute(params![g, id])?;
                        before.members.push((g.clone(), id.clone(), at));
                    }
                }
                for t in &tags {
                    if ins.execute(params![g, t.id, now])? > 0 {
                        before.added.push((g.clone(), t.id.clone()));
                    }
                }
            }
        }
        let undo = record(&tx, &library_id, "members", &before, now)?;
        tx.commit()?;
        Ok((tags, undo))
    }

    /// Takes back one tag change. Memberships of games that no longer exist
    /// are skipped; returns how many games were skipped. The row is used
    /// once.
    pub fn undo_tag(&mut self, undo: i64) -> Result<usize, TagError> {
        let library_id = self.tag_library_id()?;
        let row: Option<(String, Option<String>)> = self
            .conn
            .query_row(
                "SELECT op, before_json FROM tag_undo WHERE id = ?1 AND library_id = ?2",
                params![undo, library_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((op, json)) = row else {
            return Err(TagError::UndoExpired);
        };
        let before: TagBefore = match json.as_deref() {
            Some(j) => serde_json::from_str(j)?,
            None => TagBefore::default(),
        };
        self.backup_daily()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut skipped = BTreeSet::new();
        match op.as_str() {
            "rename" => {
                if let Some(t) = &before.tag {
                    let clash: Option<String> = tx
                        .query_row(
                            "SELECT id FROM tags WHERE library_id = ?1 AND name_norm = ?2 AND id <> ?3",
                            params![library_id, name_norm(&t.name), t.id],
                            |r| r.get(0),
                        )
                        .optional()?;
                    if clash.is_some() {
                        return Err(TagError::Exists);
                    }
                    tx.execute(
                        "UPDATE tags SET name = ?2, name_norm = ?3, updated_at = ?4 WHERE id = ?1",
                        params![t.id, t.name, name_norm(&t.name), t.updated_at],
                    )?;
                }
            }
            "delete" => {
                if let Some(t) = &before.tag {
                    let clash: Option<String> = tx
                        .query_row(
                            "SELECT id FROM tags WHERE library_id = ?1 AND name_norm = ?2",
                            params![library_id, name_norm(&t.name)],
                            |r| r.get(0),
                        )
                        .optional()?;
                    if clash.is_some() {
                        return Err(TagError::Exists);
                    }
                    tx.execute(
                        "INSERT INTO tags (id, library_id, name, name_norm, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![
                            t.id,
                            library_id,
                            t.name,
                            name_norm(&t.name),
                            t.created_at,
                            t.updated_at
                        ],
                    )?;
                }
            }
            _ => {}
        }
        {
            let mut del =
                tx.prepare_cached("DELETE FROM game_tags WHERE game_id = ?1 AND tag_id = ?2")?;
            for (g, t) in &before.added {
                del.execute(params![g, t])?;
            }
            let mut exists = tx.prepare_cached("SELECT 1 FROM games WHERE id = ?1")?;
            let mut tag_exists = tx.prepare_cached("SELECT 1 FROM tags WHERE id = ?1")?;
            let mut ins = tx.prepare_cached(
                "INSERT OR IGNORE INTO game_tags (game_id, tag_id, added_at) VALUES (?1, ?2, ?3)",
            )?;
            for (g, t, at) in &before.members {
                if !exists.exists([g])? {
                    skipped.insert(g.clone());
                    continue;
                }
                if tag_exists.exists([t])? {
                    ins.execute(params![g, t, at])?;
                }
            }
        }
        // Undoing a create removes the tag; tags a membership change
        // created go away when nothing else uses them.
        for id in &before.created {
            if op == "create" {
                tx.execute("DELETE FROM tags WHERE id = ?1", [id])?;
            } else {
                tx.execute(
                    "DELETE FROM tags WHERE id = ?1
                     AND NOT EXISTS (SELECT 1 FROM game_tags WHERE tag_id = ?1)",
                    [id],
                )?;
            }
        }
        tx.execute("DELETE FROM tag_undo WHERE id = ?1", [undo])?;
        tx.commit()?;
        Ok(skipped.len())
    }
}
