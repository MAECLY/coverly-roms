//! The collections a device follows (devices spec V21): their games go
//! without choosing them one by one. What each one holds is worked out
//! apart and kept by the caller: a rule about art looks at the disks of the
//! library, and no tick may wait for that.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use rusqlite::{params, TransactionBehavior};
use serde::Serialize;

use super::DeviceError;
use crate::library::collections::evaluate::{members_of, EvalCtx};
use crate::library::collections::{ArtFacts, Collection, Rule, SystemKey};
use crate::library::LibraryDb;
use crate::metadata::ResolvePrefs;

/// Which art the games of the library have, by their id, as
/// [`disk_art`](crate::library::collections::evaluate::disk_art) reads it.
pub type Art = HashMap<String, ArtFacts>;

/// A followed collection, with what it holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FollowedCollection {
    pub id: String,
    /// Empty for Favorites, which each language names.
    pub name: String,
    pub system_key: Option<SystemKey>,
    pub games: usize,
    /// How many games its rule could not decide: their disk is away.
    pub unknown: usize,
    /// Its rule is about art, and the disks were not looked at yet.
    pub pending: bool,
    #[serde(skip)]
    pub members: HashSet<String>,
    #[serde(skip)]
    pub undecided: HashSet<String>,
}

/// What a device follows, in the order of the library.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Followed(Arc<Vec<FollowedCollection>>);

impl Followed {
    pub fn of(collections: Vec<FollowedCollection>) -> Followed {
        Followed(Arc::new(collections))
    }

    pub fn collections(&self) -> &[FollowedCollection] {
        &self.0
    }

    /// The first collection that takes `game`.
    pub fn takes(&self, game: &str) -> Option<&str> {
        (self.0.iter().find(|c| c.members.contains(game))).map(|c| &*c.id)
    }

    /// One of them takes `game`, or may when more is known.
    pub fn may_take(&self, game: &str) -> bool {
        let of = |c: &FollowedCollection| {
            c.pending || c.members.contains(game) || c.undecided.contains(game)
        };
        self.0.iter().any(of)
    }

    /// Some game may be in one of them, and it is not known.
    pub fn is_unsure(&self) -> bool {
        self.0.iter().any(|c| c.pending || c.unknown > 0)
    }
}

impl Serialize for Followed {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

/// Follows these collections and no other.
pub fn follow(db: &mut LibraryDb, device: &str, collections: &[String]) -> Result<(), DeviceError> {
    db.device(device)?;
    let known: HashSet<String> = (db.collections()?.into_iter())
        // What the user hides is no list of games to take.
        .filter(|c| c.system_key != Some(SystemKey::Hidden))
        .map(|c| c.id)
        .collect();
    if !collections.iter().all(|c| known.contains(c)) {
        return Err(DeviceError::BadChoice);
    }
    let tx = db
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "DELETE FROM device_collections WHERE device_id = ?1",
        [device],
    )?;
    for c in collections {
        tx.execute(
            "INSERT OR IGNORE INTO device_collections (device_id, collection_id) VALUES (?1, ?2)",
            params![device, c],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// The collections that `device` follows, in the order of the library.
pub fn followed_collections(db: &LibraryDb, device: &str) -> Result<Vec<Collection>, DeviceError> {
    let ids: HashSet<String> = db
        .conn()
        .prepare_cached("SELECT collection_id FROM device_collections WHERE device_id = ?1")?
        .query_map([device], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let all = db.collections()?.into_iter();
    Ok(all.filter(|c| ids.contains(&c.id)).collect())
}

fn rule_of(c: &Collection) -> Option<Rule> {
    c.rule_json.as_deref().and_then(|r| Rule::parse(r).ok())
}

/// Whether one of these depends on the sheets of the games.
pub fn needs_facts(collections: &[Collection]) -> bool {
    (collections.iter()).any(|c| rule_of(c).is_some_and(|r| r.uses_facts()))
}

/// Whether one of these cannot be known without looking at the disks.
pub fn needs_art(collections: &[Collection]) -> bool {
    collections
        .iter()
        .any(|c| rule_of(c).is_some_and(|r| r.uses_art()))
}

/// What these collections hold now. `art`: what the disks have, or `None`
/// when nobody looked yet, and then a rule about art takes nothing.
pub fn evaluate(
    db: &LibraryDb,
    collections: &[Collection],
    art: Option<&Art>,
) -> Result<Followed, DeviceError> {
    let facts = match needs_facts(collections) {
        true => db.game_facts(&ResolvePrefs::default())?,
        false => BTreeMap::new(),
    };
    let lookup = |game: &str| art.and_then(|a| a.get(game)).cloned();
    let ctx = EvalCtx {
        roots: &[],
        facts: &facts,
        art: &lookup,
        include_hidden: false,
    };
    let mut out = Vec::with_capacity(collections.len());
    for c in collections {
        let pending = art.is_none() && needs_art(std::slice::from_ref(c));
        let (members, undecided) = match pending {
            true => Default::default(),
            false => {
                let found = members_of(db, c, &ctx)?;
                (found.members, found.unknown)
            }
        };
        out.push(FollowedCollection {
            id: c.id.clone(),
            name: c.name.clone(),
            system_key: c.system_key,
            games: members.len(),
            unknown: undecided.len(),
            pending,
            members: members.into_iter().collect(),
            undecided: undecided.into_iter().collect(),
        });
    }
    Ok(Followed::of(out))
}
