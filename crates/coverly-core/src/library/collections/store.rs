//! Collections, members, Vitrina shelves and the collection undo log in the
//! library database (tanda 3.3 spec §6.1, K2, K9, K10, K13, K15). Every
//! write takes the daily backup first, runs in one transaction and records
//! one undo row (the newest 50 are kept).

use std::collections::{HashMap, HashSet};

use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use super::model::{
    check_color, check_icon, name_norm, validate_collection_name, Collection, CollectionKind,
    CollectionSort, SortDir, SortField, SystemKey,
};
use super::rule::Rule;
use super::CollectionError;
use crate::library::roots::location_label;
use crate::library::{LibraryDb, RootState};
use crate::volumes::VolumeResolver;

/// How many undo rows a library keeps (K9).
pub const KEEP_UNDO: i64 = 50;

/// The built-in Vitrina shelves (K15), in their default order. «Seguir
/// jugando» (`continue`, tanda C C18) comes first.
pub const BUILTIN_SHELVES: [&str; 4] = ["continue", "recent", "favorites", "missing-cover"];

/// The meta key that remembers «Seguir jugando» was added once (C18).
const CONTINUE_ADDED: &str = "continue_shelf_added_at";

/// What a new collection is.
#[derive(Clone, Debug, Default)]
pub struct NewCollection {
    pub name: String,
    /// `Manual` or `Smart`; a system collection cannot be created.
    pub kind: Option<CollectionKind>,
    pub rule_json: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    /// Games to put in a new manual collection.
    pub games: Vec<String>,
}

/// A change to a collection; `None` leaves a field as it is, and
/// `Some(None)` clears a clearable one.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct CollectionPatch {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, with = "double_option")]
    pub icon: Option<Option<String>>,
    #[serde(default, with = "double_option")]
    pub color: Option<Option<String>>,
    #[serde(default, with = "double_option")]
    pub cover_game_id: Option<Option<String>>,
    #[serde(default)]
    pub rule_json: Option<String>,
    #[serde(default)]
    pub sort: Option<CollectionSort>,
    #[serde(default)]
    pub pinned: Option<bool>,
}

/// `null` → `Some(None)`, absent → `None` (serde's default).
mod double_option {
    use serde::{Deserialize, Deserializer};

    pub fn deserialize<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de>,
    {
        Option::<T>::deserialize(d).map(Some)
    }
}

/// One Vitrina shelf.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShelfRow {
    /// `recent`, `favorites`, `missing-cover` or `c:<collection id>`.
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub collection_id: Option<String>,
    pub sort: CollectionSort,
    #[serde(default)]
    pub position: i64,
}

/// What a `shelves` undo row keeps.
#[derive(Serialize, Deserialize)]
struct ShelvesBefore {
    shelves: Vec<ShelfRow>,
    pinned: Vec<String>,
}

const COLUMNS: &str = "id, kind, system_key, name, icon, color, cover_game_id, sort_field, \
     sort_dir, rule_json, pinned, position, created_at, updated_at";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Collection> {
    let kind: String = r.get(1)?;
    let key: Option<String> = r.get(2)?;
    let field: String = r.get(7)?;
    let dir: String = r.get(8)?;
    Ok(Collection {
        id: r.get(0)?,
        kind: CollectionKind::parse(&kind).unwrap_or(CollectionKind::Manual),
        system_key: key.as_deref().and_then(SystemKey::parse),
        name: r.get(3)?,
        icon: r.get(4)?,
        color: r.get(5)?,
        cover_game_id: r.get(6)?,
        sort: CollectionSort {
            field: SortField::parse(&field).unwrap_or(SortField::Name),
            dir: SortDir::parse(&dir).unwrap_or(SortDir::Asc),
        },
        rule_json: r.get(9)?,
        pinned: r.get::<_, i64>(10)? != 0,
        position: r.get(11)?,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
        members: Vec::new(),
    })
}

fn members_of(conn: &rusqlite::Connection, id: &str) -> rusqlite::Result<Vec<String>> {
    let mut st = conn.prepare_cached(
        "SELECT game_id FROM collection_members WHERE collection_id = ?1
         ORDER BY position IS NULL, position, added_at, game_id",
    )?;
    let ids = st
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(ids)
}

fn load(conn: &rusqlite::Connection, id: &str) -> Result<Option<Collection>, CollectionError> {
    let c = conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM collections WHERE id = ?1"),
            [id],
            row,
        )
        .optional()?;
    match c {
        None => Ok(None),
        Some(mut c) => {
            if c.has_members() {
                c.members = members_of(conn, &c.id)?;
            }
            Ok(Some(c))
        }
    }
}

fn require(conn: &rusqlite::Connection, id: &str) -> Result<Collection, CollectionError> {
    load(conn, id)?.ok_or(CollectionError::UnknownCollection)
}

/// Fails with `UnknownGame` for the first id that is not a game.
fn check_games(conn: &rusqlite::Connection, ids: &[String]) -> Result<(), CollectionError> {
    let mut st = conn.prepare_cached("SELECT 1 FROM games WHERE id = ?1")?;
    for id in ids {
        if !st.exists([id])? {
            return Err(CollectionError::UnknownGame(id.clone()));
        }
    }
    Ok(())
}

fn record_undo(
    tx: &Transaction<'_>,
    library_id: &str,
    op: &str,
    collection_id: Option<&str>,
    before: Option<String>,
    now: i64,
) -> Result<i64, CollectionError> {
    tx.execute(
        "INSERT INTO collection_undo (library_id, at, op, collection_id, before_json)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![library_id, now, op, collection_id, before],
    )?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "DELETE FROM collection_undo WHERE library_id = ?1 AND id NOT IN
           (SELECT id FROM collection_undo WHERE library_id = ?1 ORDER BY id DESC LIMIT ?2)",
        params![library_id, KEEP_UNDO],
    )?;
    Ok(id)
}

/// When each member of `id` joined it.
fn added_at_of(conn: &rusqlite::Connection, id: &str) -> rusqlite::Result<HashMap<String, i64>> {
    let mut st = conn.prepare_cached(
        "SELECT game_id, added_at FROM collection_members WHERE collection_id = ?1",
    )?;
    let rows = st
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<HashMap<String, i64>>>()?;
    Ok(rows)
}

/// What an undo row keeps of a collection: the collection, plus when each
/// member joined (`member_added`), so an undo gives back the «added» dates.
fn snapshot(conn: &rusqlite::Connection, c: &Collection) -> Result<String, CollectionError> {
    let mut v = serde_json::to_value(c)?;
    if c.has_members() {
        v["member_added"] = serde_json::to_value(added_at_of(conn, &c.id)?)?;
    }
    Ok(serde_json::to_string(&v)?)
}

/// Reads [`snapshot`]; rows written before `member_added` give no dates.
fn read_snapshot(json: &str) -> Result<(Collection, HashMap<String, i64>), CollectionError> {
    let mut v: serde_json::Value = serde_json::from_str(json)?;
    let added = match v.as_object_mut().and_then(|o| o.remove("member_added")) {
        Some(a) => serde_json::from_value(a).unwrap_or_default(),
        None => HashMap::new(),
    };
    Ok((serde_json::from_value(v)?, added))
}

/// Adds `games` to `id` after its current members (manual position order).
fn insert_members(
    tx: &Transaction<'_>,
    id: &str,
    games: &[String],
    now: i64,
) -> Result<usize, CollectionError> {
    let mut next: i64 = tx.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM collection_members WHERE collection_id = ?1",
        [id],
        |r| r.get(0),
    )?;
    let mut added = 0;
    let mut st = tx.prepare_cached(
        "INSERT OR IGNORE INTO collection_members (collection_id, game_id, position, added_at)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    for g in games {
        let n = st.execute(params![id, g, next, now])?;
        if n > 0 {
            next += 1;
            added += 1;
        }
    }
    Ok(added)
}

/// Puts the `c:<id>` shelf in place when the collection is a pinned user
/// collection, or removes it (K13).
fn sync_shelf(tx: &Transaction<'_>, library_id: &str, c: &Collection) -> rusqlite::Result<()> {
    let key = format!("c:{}", c.id);
    if c.pinned && c.kind != CollectionKind::System {
        let next: i64 = tx.query_row(
            "SELECT COALESCE(MAX(position) + 1, 0) FROM showcase_shelves WHERE library_id = ?1",
            [library_id],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO showcase_shelves (library_id, key, collection_id, sort_field, sort_dir, position)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![library_id, key, c.id, c.sort.field.as_str(), c.sort.dir.as_str(), next],
        )?;
    } else {
        tx.execute(
            "DELETE FROM showcase_shelves WHERE library_id = ?1 AND key = ?2",
            params![library_id, key],
        )?;
    }
    Ok(())
}

/// Writes `c` (row and members) over whatever has its id now. A member
/// keeps the date it joined: from `added` (an undo snapshot), else from its
/// row now, else `c.updated_at`.
fn restore(
    tx: &Transaction<'_>,
    library_id: &str,
    c: &Collection,
    added: &HashMap<String, i64>,
) -> Result<(), CollectionError> {
    let norm = match c.system_key {
        Some(k) => format!("\u{1}{}", k.as_str()),
        None => name_norm(&c.name),
    };
    let clash: Option<String> = tx
        .query_row(
            "SELECT id FROM collections WHERE library_id = ?1 AND name_norm = ?2 AND id <> ?3",
            params![library_id, norm, c.id],
            |r| r.get(0),
        )
        .optional()?;
    if clash.is_some() {
        return Err(CollectionError::Exists);
    }
    tx.execute(
        "INSERT INTO collections (id, library_id, kind, system_key, name, name_norm, icon, color,
           cover_game_id, sort_field, sort_dir, rule_json, pinned, position, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
           (SELECT id FROM games WHERE id = ?9), ?10, ?11, ?12, ?13, ?14, ?15, ?16)
         ON CONFLICT (id) DO UPDATE SET kind = excluded.kind, name = excluded.name,
           name_norm = excluded.name_norm, icon = excluded.icon, color = excluded.color,
           cover_game_id = excluded.cover_game_id, sort_field = excluded.sort_field,
           sort_dir = excluded.sort_dir, rule_json = excluded.rule_json,
           pinned = excluded.pinned, position = excluded.position,
           updated_at = excluded.updated_at",
        params![
            c.id,
            library_id,
            c.kind.as_str(),
            c.system_key.map(SystemKey::as_str),
            c.name,
            norm,
            c.icon,
            c.color,
            c.cover_game_id,
            c.sort.field.as_str(),
            c.sort.dir.as_str(),
            c.rule_json,
            i64::from(c.pinned),
            c.position,
            c.created_at,
            c.updated_at,
        ],
    )?;
    let now_added = added_at_of(tx, &c.id)?;
    tx.execute(
        "DELETE FROM collection_members WHERE collection_id = ?1",
        [&c.id],
    )?;
    let mut st = tx.prepare_cached(
        "INSERT INTO collection_members (collection_id, game_id, position, added_at)
         SELECT ?1, id, ?2, ?3 FROM games WHERE id = ?4",
    )?;
    for (i, g) in c.members.iter().enumerate() {
        let at = added
            .get(g)
            .or_else(|| now_added.get(g))
            .copied()
            .unwrap_or(c.updated_at);
        st.execute(params![c.id, i as i64, at, g])?;
    }
    sync_shelf(tx, library_id, c)?;
    Ok(())
}

/// One undo row: what [`apply_undo`] needs.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct UndoStep {
    op: String,
    #[serde(default)]
    collection_id: Option<String>,
    #[serde(default)]
    before: Option<String>,
}

fn undo_row(
    conn: &rusqlite::Connection,
    library_id: &str,
    id: i64,
) -> rusqlite::Result<Option<UndoStep>> {
    conn.query_row(
        "SELECT op, collection_id, before_json FROM collection_undo WHERE id = ?1 AND library_id = ?2",
        params![id, library_id],
        |r| {
            Ok(UndoStep {
                op: r.get(0)?,
                collection_id: r.get(1)?,
                before: r.get(2)?,
            })
        },
    )
    .optional()
}

/// Puts back what `step` kept; returns the collection it touched.
fn apply_undo(
    tx: &Transaction<'_>,
    library_id: &str,
    step: &UndoStep,
) -> Result<Option<String>, CollectionError> {
    match (step.op.as_str(), step.before.as_deref()) {
        ("create", _) => {
            if let Some(id) = &step.collection_id {
                tx.execute(
                    "DELETE FROM collections WHERE id = ?1 AND kind <> 'system'",
                    [id],
                )?;
            }
        }
        ("group", Some(json)) => {
            let steps: Vec<UndoStep> = serde_json::from_str(json)?;
            for s in steps.iter().rev() {
                apply_undo(tx, library_id, s)?;
            }
        }
        ("shelves", Some(json)) => {
            let before: ShelvesBefore = serde_json::from_str(json)?;
            tx.execute(
                "UPDATE collections SET pinned = 0 WHERE library_id = ?1",
                [library_id],
            )?;
            for id in &before.pinned {
                tx.execute("UPDATE collections SET pinned = 1 WHERE id = ?1", [id])?;
            }
            write_shelves(tx, library_id, &before.shelves)?;
        }
        ("order-collections", Some(json)) => {
            let positions: Vec<(String, i64)> = serde_json::from_str(json)?;
            for (id, p) in positions {
                tx.execute(
                    "UPDATE collections SET position = ?2 WHERE id = ?1",
                    params![id, p],
                )?;
            }
        }
        (_, Some(json)) => {
            let (c, added) = read_snapshot(json)?;
            restore(tx, library_id, &c, &added)?;
        }
        (_, None) => return Err(CollectionError::UndoExpired),
    }
    Ok(step.collection_id.clone())
}

impl LibraryDb {
    fn library_id(&self) -> Result<String, CollectionError> {
        self.library()?
            .map(|l| l.id)
            .ok_or(CollectionError::NoLibrary)
    }

    /// Every collection: Favoritos, Ocultos, then the user's in their order.
    pub fn collections(&self) -> Result<Vec<Collection>, CollectionError> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM collections
             ORDER BY kind <> 'system', CASE system_key WHEN 'favorites' THEN 0 ELSE 1 END,
                      position, created_at, id"
        ))?;
        let mut out = st
            .query_map([], row)?
            .collect::<rusqlite::Result<Vec<Collection>>>()?;
        for c in &mut out {
            if c.has_members() {
                c.members = members_of(&self.conn, &c.id)?;
            }
        }
        Ok(out)
    }

    /// One collection by id.
    pub fn collection(&self, id: &str) -> Result<Collection, CollectionError> {
        require(&self.conn, id)
    }

    /// A collection by name (case and Unicode form ignored), by
    /// `@favorites`/`@hidden`, or by id.
    pub fn collection_by_name(&self, name: &str) -> Result<Collection, CollectionError> {
        let t = name.trim();
        if let Some(key) = t.strip_prefix('@').and_then(SystemKey::parse) {
            return self.system_collection(key);
        }
        let by_name: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM collections WHERE name_norm = ?1 AND kind <> 'system'",
                [name_norm(t)],
                |r| r.get(0),
            )
            .optional()?;
        match by_name {
            Some(id) => self.collection(&id),
            None => self.collection(t),
        }
    }

    /// Favoritos or Ocultos.
    pub fn system_collection(&self, key: SystemKey) -> Result<Collection, CollectionError> {
        let id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM collections WHERE system_key = ?1",
                [key.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        match id {
            Some(id) => self.collection(&id),
            None => Err(CollectionError::UnknownCollection),
        }
    }

    /// Creates a manual or smart collection (K10 names, K3 rules).
    pub fn create_collection(
        &mut self,
        new: NewCollection,
        now: i64,
    ) -> Result<(Collection, i64), CollectionError> {
        let library_id = self.library_id()?;
        let name = validate_collection_name(&new.name)?;
        let kind = new.kind.unwrap_or(if new.rule_json.is_some() {
            CollectionKind::Smart
        } else {
            CollectionKind::Manual
        });
        let rule_json = match kind {
            CollectionKind::System => return Err(CollectionError::SystemCollection),
            CollectionKind::Smart => {
                let json = new.rule_json.as_deref().ok_or_else(|| {
                    CollectionError::BadRule("a smart collection needs a rule".into())
                })?;
                if !new.games.is_empty() {
                    return Err(CollectionError::NotManual);
                }
                Some(Rule::parse(json)?.to_json())
            }
            CollectionKind::Manual => {
                if new.rule_json.is_some() {
                    return Err(CollectionError::NotSmart);
                }
                None
            }
        };
        let icon = check_icon(new.icon.as_deref())?;
        let color = check_color(new.color.as_deref())?;
        check_games(&self.conn, &new.games)?;
        self.backup_daily()?;
        let id = crate::library::new_id();
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let norm = name_norm(&name);
        let clash: bool = tx
            .prepare_cached("SELECT 1 FROM collections WHERE library_id = ?1 AND name_norm = ?2")?
            .exists(params![library_id, norm])?;
        if clash {
            return Err(CollectionError::Exists);
        }
        let position: i64 = tx.query_row(
            "SELECT COALESCE(MAX(position) + 1, 2) FROM collections WHERE library_id = ?1 AND kind <> 'system'",
            [&library_id],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO collections (id, library_id, kind, name, name_norm, icon, color, rule_json,
               position, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
            params![id, library_id, kind.as_str(), name, norm, icon, color, rule_json, position, now],
        )?;
        insert_members(&tx, &id, &new.games, now)?;
        let undo = record_undo(&tx, &library_id, "create", Some(&id), None, now)?;
        tx.commit()?;
        Ok((self.collection(&id)?, undo))
    }

    /// Renames, restyles, re-rules, re-sorts or (un)pins a collection.
    pub fn update_collection(
        &mut self,
        id: &str,
        patch: CollectionPatch,
        now: i64,
    ) -> Result<(Collection, i64), CollectionError> {
        let library_id = self.library_id()?;
        let before = self.collection(id)?;
        let mut after = before.clone();
        let system = before.kind == CollectionKind::System;
        let mut op = None;
        if let Some(name) = &patch.name {
            if system {
                return Err(CollectionError::SystemCollection);
            }
            after.name = validate_collection_name(name)?;
            op.get_or_insert("rename");
        }
        if let Some(icon) = &patch.icon {
            after.icon = check_icon(icon.as_deref())?;
            op.get_or_insert("style");
        }
        if let Some(color) = &patch.color {
            after.color = check_color(color.as_deref())?;
            op.get_or_insert("style");
        }
        if let Some(cover) = &patch.cover_game_id {
            if let Some(g) = cover {
                check_games(&self.conn, std::slice::from_ref(g))?;
            }
            after.cover_game_id = cover.clone();
            op.get_or_insert("style");
        }
        if let Some(rule) = &patch.rule_json {
            if system {
                return Err(CollectionError::SystemCollection);
            }
            if before.kind != CollectionKind::Smart {
                return Err(CollectionError::NotSmart);
            }
            after.rule_json = Some(Rule::parse(rule)?.to_json());
            op.get_or_insert("rule");
        }
        if let Some(sort) = patch.sort {
            if sort.field == SortField::Manual && before.kind != CollectionKind::Manual {
                return Err(CollectionError::NotManual);
            }
            after.sort = sort;
            op.get_or_insert("sort");
        }
        if let Some(pinned) = patch.pinned {
            after.pinned = pinned;
            op.get_or_insert("pin");
        }
        let Some(op) = op else {
            return Ok((before, 0));
        };
        after.updated_at = now;
        self.backup_daily()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let before_json = snapshot(&tx, &before)?;
        restore(&tx, &library_id, &after, &HashMap::new())?;
        if let Some(sort) = patch.sort {
            tx.execute(
                "UPDATE showcase_shelves SET sort_field = ?2, sort_dir = ?3 WHERE key = ?1",
                params![format!("c:{id}"), sort.field.as_str(), sort.dir.as_str()],
            )?;
        }
        let undo = record_undo(&tx, &library_id, op, Some(id), Some(before_json), now)?;
        tx.commit()?;
        Ok((self.collection(id)?, undo))
    }

    /// Deletes a user collection; undo brings it back with its members.
    pub fn delete_collection(&mut self, id: &str, now: i64) -> Result<i64, CollectionError> {
        let library_id = self.library_id()?;
        let before = self.collection(id)?;
        if before.kind == CollectionKind::System {
            return Err(CollectionError::SystemCollection);
        }
        self.backup_daily()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let before_json = snapshot(&tx, &before)?;
        tx.execute("DELETE FROM collections WHERE id = ?1", [id])?;
        let undo = record_undo(&tx, &library_id, "delete", Some(id), Some(before_json), now)?;
        tx.commit()?;
        Ok(undo)
    }

    fn change_members(
        &mut self,
        id: &str,
        now: i64,
        op: &str,
        f: impl FnOnce(&Transaction<'_>, &Collection) -> Result<(), CollectionError>,
    ) -> Result<i64, CollectionError> {
        let library_id = self.library_id()?;
        let before = self.collection(id)?;
        self.backup_daily()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let before_json = snapshot(&tx, &before)?;
        f(&tx, &before)?;
        tx.execute(
            "UPDATE collections SET updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        let undo = record_undo(&tx, &library_id, op, Some(id), Some(before_json), now)?;
        tx.commit()?;
        Ok(undo)
    }

    /// Adds games to a manual or system collection.
    pub fn add_members(
        &mut self,
        id: &str,
        games: &[String],
        now: i64,
    ) -> Result<i64, CollectionError> {
        let c = self.collection(id)?;
        if !c.has_members() {
            return Err(CollectionError::NotManual);
        }
        check_games(&self.conn, games)?;
        self.change_members(id, now, "members", |tx, _| {
            insert_members(tx, id, games, now).map(|_| ())
        })
    }

    /// Removes games from a manual or system collection.
    pub fn remove_members(
        &mut self,
        id: &str,
        games: &[String],
        now: i64,
    ) -> Result<i64, CollectionError> {
        let c = self.collection(id)?;
        if !c.has_members() {
            return Err(CollectionError::NotManual);
        }
        self.change_members(id, now, "members", |tx, _| {
            let mut st = tx.prepare_cached(
                "DELETE FROM collection_members WHERE collection_id = ?1 AND game_id = ?2",
            )?;
            for g in games {
                st.execute(params![id, g])?;
            }
            Ok(())
        })
    }

    /// The hand order of a manual collection: `games` first in this order,
    /// any member not listed after them.
    pub fn order_members(
        &mut self,
        id: &str,
        games: &[String],
        now: i64,
    ) -> Result<i64, CollectionError> {
        let c = self.collection(id)?;
        if c.kind != CollectionKind::Manual {
            return Err(CollectionError::NotManual);
        }
        self.change_members(id, now, "order", |tx, before| {
            let listed: HashSet<&String> = games.iter().collect();
            let mut order: Vec<&String> = games.iter().filter(|g| before.members.contains(g)).collect();
            order.extend(before.members.iter().filter(|g| !listed.contains(g)));
            let mut st = tx.prepare_cached(
                "UPDATE collection_members SET position = ?3 WHERE collection_id = ?1 AND game_id = ?2",
            )?;
            for (i, g) in order.into_iter().enumerate() {
                st.execute(params![id, g, i as i64])?;
            }
            Ok(())
        })
    }

    /// «Convertir en manual»: the smart collection keeps `games` (what the
    /// person sees now) as members and drops its rule (decision 2).
    pub fn convert_to_manual(
        &mut self,
        id: &str,
        games: &[String],
        now: i64,
    ) -> Result<i64, CollectionError> {
        let c = self.collection(id)?;
        if c.kind != CollectionKind::Smart {
            return Err(CollectionError::NotSmart);
        }
        check_games(&self.conn, games)?;
        self.change_members(id, now, "convert", |tx, _| {
            tx.execute(
                "UPDATE collections SET kind = 'manual', rule_json = NULL WHERE id = ?1",
                [id],
            )?;
            insert_members(tx, id, games, now).map(|_| ())
        })
    }

    /// The user collections' order in the sidebar; system ones stay first.
    pub fn reorder_collections(
        &mut self,
        ids: &[String],
        now: i64,
    ) -> Result<i64, CollectionError> {
        let library_id = self.library_id()?;
        let all = self.collections()?;
        let before: Vec<Collection> = all
            .iter()
            .filter(|c| c.kind != CollectionKind::System)
            .cloned()
            .collect();
        let listed: HashSet<&String> = ids.iter().collect();
        let mut order: Vec<&Collection> = ids
            .iter()
            .filter_map(|id| before.iter().find(|c| &c.id == id))
            .collect();
        order.extend(before.iter().filter(|c| !listed.contains(&c.id)));
        self.backup_daily()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for (i, c) in order.iter().enumerate() {
            tx.execute(
                "UPDATE collections SET position = ?2 WHERE id = ?1",
                params![c.id, i as i64 + 2],
            )?;
        }
        let positions: Vec<(String, i64)> =
            before.iter().map(|c| (c.id.clone(), c.position)).collect();
        let undo = record_undo(
            &tx,
            &library_id,
            "order-collections",
            None,
            Some(serde_json::to_string(&positions)?),
            now,
        )?;
        tx.commit()?;
        Ok(undo)
    }

    /// Restores the state an undo row kept; returns the collection it
    /// touched. The row is used once. A group row (one import of several
    /// lists) undoes all of its steps, newest first, in one transaction.
    pub fn undo_collection(&mut self, undo: i64) -> Result<Option<String>, CollectionError> {
        let library_id = self.library_id()?;
        let Some(step) = undo_row(&self.conn, &library_id, undo)? else {
            return Err(CollectionError::UndoExpired);
        };
        self.backup_daily()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let touched = apply_undo(&tx, &library_id, &step)?;
        tx.execute("DELETE FROM collection_undo WHERE id = ?1", [undo])?;
        tx.commit()?;
        Ok(touched)
    }

    /// Folds undo row `next` into `group` (made a group row when it is a
    /// plain one), so one undo takes back both; returns the group's id.
    /// `group = None` returns `next` as it is.
    pub fn merge_undo(&mut self, group: Option<i64>, next: i64) -> Result<i64, CollectionError> {
        let Some(group) = group else {
            return Ok(next);
        };
        if group == next {
            return Ok(group);
        }
        let library_id = self.library_id()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let (Some(first), Some(second)) = (
            undo_row(&tx, &library_id, group)?,
            undo_row(&tx, &library_id, next)?,
        ) else {
            return Err(CollectionError::UndoExpired);
        };
        let mut steps = match first.op.as_str() {
            "group" => {
                serde_json::from_str::<Vec<UndoStep>>(first.before.as_deref().unwrap_or("[]"))?
            }
            _ => vec![first],
        };
        match second.op.as_str() {
            "group" => steps.extend(serde_json::from_str::<Vec<UndoStep>>(
                second.before.as_deref().unwrap_or("[]"),
            )?),
            _ => steps.push(second),
        }
        let collection_id = steps.last().and_then(|s| s.collection_id.clone());
        tx.execute(
            "UPDATE collection_undo SET op = 'group', collection_id = ?2, before_json = ?3
             WHERE id = ?1",
            params![group, collection_id, serde_json::to_string(&steps)?],
        )?;
        tx.execute("DELETE FROM collection_undo WHERE id = ?1", [next])?;
        tx.commit()?;
        Ok(group)
    }

    /// `rel_path → (game id, first seen)` of every game of location `root_id`.
    pub fn game_ids_by_path(
        &self,
        root_id: &str,
    ) -> Result<HashMap<String, (String, i64)>, CollectionError> {
        let mut st = self
            .conn
            .prepare_cached("SELECT rel_path, id, first_seen_at FROM games WHERE root_id = ?1")?;
        let out = st
            .query_map([root_id], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
            .collect::<rusqlite::Result<HashMap<String, (String, i64)>>>()?;
        Ok(out)
    }

    /// Refuses a membership change for a game whose location is not
    /// connected (K8): `LocationOffline` names the drive to connect.
    pub fn check_games_online(
        &self,
        games: &[String],
        r: &dyn VolumeResolver,
    ) -> Result<(), CollectionError> {
        if games.is_empty() {
            return Ok(());
        }
        let roots = self.roots(r)?;
        let mut st = self
            .conn
            .prepare_cached("SELECT root_id FROM games WHERE id = ?1")?;
        for g in games {
            let root: Option<String> = st.query_row([g], |r| r.get(0)).optional()?;
            let Some(root) = root else {
                return Err(CollectionError::UnknownGame(g.clone()));
            };
            if let Some(status) = roots.iter().find(|s| s.id == root) {
                if status.state != RootState::Online {
                    return Err(CollectionError::LocationOffline(location_label(status)));
                }
            }
        }
        Ok(())
    }

    /// How many collections hold games of location `root_id` (the
    /// location-removal note, Q-K4).
    pub fn location_collection_count(&self, root_id: &str) -> Result<usize, CollectionError> {
        let n: i64 = self.conn.query_row(
            "SELECT count(DISTINCT m.collection_id) FROM collection_members m
             JOIN games g ON g.id = m.game_id WHERE g.root_id = ?1",
            [root_id],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }

    /// The Vitrina shelves in order; the built-in ones are seeded the
    /// first time (K15).
    pub fn shelves(&self) -> Result<Vec<ShelfRow>, CollectionError> {
        let library_id = self.library_id()?;
        if self.meta("showcase_seeded")?.is_none() {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute(
                "UPDATE showcase_shelves SET position = position + 4 WHERE library_id = ?1",
                [&library_id],
            )?;
            for (i, (key, field, dir)) in [
                ("continue", "last-played", "desc"),
                ("recent", "added", "desc"),
                ("favorites", "name", "asc"),
                ("missing-cover", "name", "asc"),
            ]
            .into_iter()
            .enumerate()
            {
                tx.execute(
                    "INSERT OR IGNORE INTO showcase_shelves (library_id, key, sort_field, sort_dir, position)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![library_id, key, field, dir, i as i64],
                )?;
            }
            tx.execute(
                "INSERT INTO meta (key, value) VALUES ('showcase_seeded', '1')
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                [],
            )?;
            tx.execute(
                "INSERT INTO meta (key, value) VALUES (?1, strftime('%s','now'))
                 ON CONFLICT (key) DO NOTHING",
                [CONTINUE_ADDED],
            )?;
            tx.commit()?;
        }
        let mut st = self.conn.prepare(
            "SELECT key, collection_id, sort_field, sort_dir, position FROM showcase_shelves
             WHERE library_id = ?1 ORDER BY position, key",
        )?;
        let rows = st
            .query_map([&library_id], |r| {
                let field: String = r.get(2)?;
                let dir: String = r.get(3)?;
                Ok(ShelfRow {
                    key: r.get(0)?,
                    collection_id: r.get(1)?,
                    sort: CollectionSort {
                        field: SortField::parse(&field).unwrap_or(SortField::Name),
                        dir: SortDir::parse(&dir).unwrap_or(SortDir::Asc),
                    },
                    position: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Puts «Seguir jugando» first on a library whose Vitrina was set up
    /// before tanda C, once (C18, Q-C10): `true` when it was added now.
    /// After that, removing it is remembered like any shelf.
    pub fn ensure_continue_shelf(&mut self, now: i64) -> Result<bool, CollectionError> {
        if self.meta(CONTINUE_ADDED)?.is_some() {
            return Ok(false);
        }
        if self.meta("showcase_seeded")?.is_none() {
            // A new Vitrina seeds it first by itself.
            self.shelves()?;
            return Ok(false);
        }
        let library_id = self.library_id()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let has: bool = tx
            .prepare_cached(
                "SELECT 1 FROM showcase_shelves WHERE library_id = ?1 AND key = 'continue'",
            )?
            .exists([&library_id])?;
        if !has {
            tx.execute(
                "UPDATE showcase_shelves SET position = position + 1 WHERE library_id = ?1",
                [&library_id],
            )?;
            tx.execute(
                "INSERT INTO showcase_shelves (library_id, key, sort_field, sort_dir, position)
                 VALUES (?1, 'continue', 'last-played', 'desc', 0)",
                [&library_id],
            )?;
        }
        tx.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO NOTHING",
            params![CONTINUE_ADDED, now.to_string()],
        )?;
        tx.commit()?;
        Ok(!has)
    }

    /// Replaces the Vitrina shelves (order, sort, which are shown). A
    /// `c:<id>` shelf pins its collection; removing one unpins it (K13).
    pub fn set_shelves(&mut self, rows: &[ShelfRow], now: i64) -> Result<i64, CollectionError> {
        let library_id = self.library_id()?;
        let before_shelves = self.shelves()?;
        let all = self.collections()?;
        let mut seen: HashSet<&str> = HashSet::new();
        let mut wanted: Vec<ShelfRow> = Vec::with_capacity(rows.len());
        let mut pin: Vec<String> = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            if !seen.insert(r.key.as_str()) {
                return Err(CollectionError::BadShelf);
            }
            let collection_id = if BUILTIN_SHELVES.contains(&r.key.as_str()) {
                if r.sort.field == SortField::Manual {
                    return Err(CollectionError::BadShelf);
                }
                None
            } else {
                let id = r.key.strip_prefix("c:").ok_or(CollectionError::BadShelf)?;
                let c = all
                    .iter()
                    .find(|c| c.id == id && c.kind != CollectionKind::System)
                    .ok_or(CollectionError::BadShelf)?;
                if r.sort.field == SortField::Manual && c.kind != CollectionKind::Manual {
                    return Err(CollectionError::BadShelf);
                }
                pin.push(c.id.clone());
                Some(c.id.clone())
            };
            wanted.push(ShelfRow {
                key: r.key.clone(),
                collection_id,
                sort: r.sort,
                position: i as i64,
            });
        }
        let before = ShelvesBefore {
            shelves: before_shelves,
            pinned: all
                .iter()
                .filter(|c| c.pinned)
                .map(|c| c.id.clone())
                .collect(),
        };
        self.backup_daily()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE collections SET pinned = 0 WHERE library_id = ?1 AND kind <> 'system'",
            [&library_id],
        )?;
        for id in &pin {
            tx.execute("UPDATE collections SET pinned = 1 WHERE id = ?1", [id])?;
        }
        write_shelves(&tx, &library_id, &wanted)?;
        let undo = record_undo(
            &tx,
            &library_id,
            "shelves",
            None,
            Some(serde_json::to_string(&before)?),
            now,
        )?;
        tx.commit()?;
        Ok(undo)
    }
}

fn write_shelves(
    tx: &Transaction<'_>,
    library_id: &str,
    rows: &[ShelfRow],
) -> rusqlite::Result<()> {
    tx.execute(
        "DELETE FROM showcase_shelves WHERE library_id = ?1",
        [library_id],
    )?;
    let mut st = tx.prepare_cached(
        "INSERT INTO showcase_shelves (library_id, key, collection_id, sort_field, sort_dir, position)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6
         WHERE ?3 IS NULL OR EXISTS (SELECT 1 FROM collections WHERE id = ?3)",
    )?;
    for (i, r) in rows.iter().enumerate() {
        st.execute(params![
            library_id,
            r.key,
            r.collection_id,
            r.sort.field.as_str(),
            r.sort.dir.as_str(),
            i as i64
        ])?;
    }
    Ok(())
}
