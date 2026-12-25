//! What the collections a device follows hold, kept while the app is open
//! (devices spec V21). A rule about art looks at the disks of the library,
//! which takes a while: it is done apart, after a read, when the table is
//! opened and when a collection is followed, and never at a tick.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use coverly_core::devices::follow::{
    evaluate, follow, followed_collections, needs_art, needs_facts, Art, Followed,
};
use coverly_core::library::collections::evaluate::disk_art;
use coverly_core::library::collections::{Collection, SystemKey};
use coverly_core::library::LibraryDb;
use coverly_core::systems::SystemDb;

use crate::devices::{code, tell, DeviceEvents};
use crate::error::IpcError;
use crate::locations::StateHost;
use crate::state::AppState;

/// What was worked out for a device, and what from.
struct Held {
    from: From,
    followed: Followed,
}

#[derive(PartialEq)]
struct From {
    collections: Vec<Collection>,
    favorites: Vec<String>,
    hidden: Vec<String>,
    /// When each location was last read, and what it has.
    scans: Vec<(String, Option<i64>, u64, u64)>,
    /// Which look at the disks.
    look: u64,
    /// Of the tags, states and sheets, when a rule asks for them.
    facts: Option<u64>,
}

#[derive(Default)]
struct Inner {
    /// `None`: nobody looked yet.
    art: Option<Arc<Art>>,
    /// How many looks ended.
    look: u64,
    looking: bool,
    /// Asked for during one that had begun.
    again: bool,
    held: HashMap<String, Held>,
}

#[derive(Default)]
pub(crate) struct Following(Mutex<Inner>);

impl Following {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// It changes when what a rule about art holds may have changed.
    pub fn looks(&self) -> u64 {
        self.lock().look
    }

    /// Whether the caller is the one that looks at the disks: only one
    /// does, and it looks again if it had begun already.
    fn begin(&self) -> bool {
        let mut inner = self.lock();
        if inner.looking {
            inner.again = true;
            return false;
        }
        inner.looking = true;
        true
    }

    /// Whether the look that ends is the last one that was asked for.
    fn end(&self, art: Option<Art>) -> bool {
        let mut inner = self.lock();
        // What cannot be read is not known, and is said so.
        inner.art = Some(art.map(Arc::new).unwrap_or_default());
        inner.look += 1;
        inner.held.clear();
        inner.looking = std::mem::take(&mut inner.again);
        !inner.looking
    }
}

fn members(db: &LibraryDb, key: SystemKey) -> Result<Vec<String>, IpcError> {
    Ok(db.system_collection(key)?.members)
}

impl AppState {
    /// What `id` follows holds. It is worked out again when a collection
    /// changed or a location was read; the art is the one of the last look.
    pub(crate) fn followed(&self, db: &LibraryDb, id: &str) -> Result<Followed, IpcError> {
        let collections = followed_collections(db, id)?;
        if collections.is_empty() {
            return Ok(Followed::default());
        }
        let (art, look) = {
            let inner = self.devices.following.lock();
            (inner.art.clone(), inner.look)
        };
        let scans = db.roots(&*self.resolver())?.into_iter();
        let facts = match needs_facts(&collections) {
            true => Some(db.facts_mark()?),
            false => None,
        };
        let from = From {
            facts,
            collections,
            favorites: members(db, SystemKey::Favorites)?,
            hidden: members(db, SystemKey::Hidden)?,
            scans: scans
                .map(|r| (r.id, r.last_scan_at, r.games, r.bytes))
                .collect(),
            look,
        };
        let held = &self.devices.following;
        if let Some(h) = held.lock().held.get(id).filter(|h| h.from == from) {
            return Ok(h.followed.clone());
        }
        let followed = evaluate(db, &from.collections, art.as_deref())?;
        let now = Held {
            from,
            followed: followed.clone(),
        };
        held.lock().held.insert(id.to_string(), now);
        Ok(followed)
    }

    /// Whether `id` follows a rule about art.
    fn follows_art(&self, id: &str) -> Result<bool, IpcError> {
        let (db, _) = self.require_library_db()?;
        Ok(needs_art(&followed_collections(&db, id)?))
    }

    fn art_of_library(&self) -> Result<Art, IpcError> {
        let (db, library) = self.require_library_db()?;
        let layout = self.library_layout(&library)?;
        let roots = db.roots(&*self.resolver())?;
        Ok(disk_art(&db, &roots, &layout, &SystemDb::builtin())?)
    }

    fn look(&self, events: &dyn DeviceEvents) {
        loop {
            let art = self.art_of_library();
            if let Err(e) = &art {
                log::warn!("the art of the library was not read: {}", code(e));
            }
            if self.devices.following.end(art.ok()) {
                break;
            }
        }
        tell(self, events);
    }

    /// After a read of `id`, in its own thread.
    pub(crate) fn look_after_read(&self, id: &str, events: &dyn DeviceEvents) {
        self.devices.following.lock().held.remove(id);
        if matches!(self.follows_art(id), Ok(true)) && self.devices.following.begin() {
            self.look(events);
        }
    }
}

/// Follows these collections and no other.
pub fn follow_collections<H: StateHost + Clone>(
    host: &H,
    id: &str,
    collections: &[String],
    events: &Arc<dyn DeviceEvents>,
) -> Result<(), IpcError> {
    let (mut db, _) = host.state().require_library_db()?;
    follow(&mut db, id, collections)?;
    look_again(host, id, events)
}

/// Works out again what `id` follows, as the library may have changed in
/// what nothing tells: a tag, the state of a game, a cover.
pub fn look_again<H: StateHost + Clone>(
    host: &H,
    id: &str,
    events: &Arc<dyn DeviceEvents>,
) -> Result<(), IpcError> {
    let state = host.state();
    let following = &state.devices.following;
    following.lock().held.remove(id);
    if !state.follows_art(id)? || !following.begin() {
        return Ok(());
    }
    let (host, events) = (host.clone(), Arc::clone(events));
    let spawned = std::thread::Builder::new()
        .name("coverly-collections".into())
        .spawn(move || host.state().look(&*events));
    if spawned.is_err() {
        following.end(None);
    }
    Ok(())
}
