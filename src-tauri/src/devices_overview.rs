//! Every device in one table, and which devices have each game (devices spec
//! §9.3). The table is built once and kept: its pages, its filters and the
//! library's filter come from it, until the library or a device changes.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use coverly_core::devices::overview::{overview, Column, Line, Overview, OverviewQuery};
use coverly_core::devices::pairs::pair_games;
use coverly_core::library::LibraryDb;
use serde::Serialize;

use crate::devices::{code, PAGE};
use crate::error::IpcError;
use crate::state::AppState;

/// When the database was last written, and how long it was: of its file and
/// of its journal. Opening it checks it whole, which a page cannot wait for.
type Mark = [Option<(u64, SystemTime)>; 2];

struct Built {
    from: PathBuf,
    mark: Mark,
    /// `None`: it is only for its own pages, as some device is not compared
    /// with the library as it is now.
    awaits: Option<Vec<String>>,
    token: u64,
    table: Arc<Overview>,
}

#[derive(Default)]
struct State(u64, Option<Built>);

#[derive(Default)]
pub(crate) struct Kept(Mutex<State>);

/// A device at the head of its column.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OverviewDevice {
    pub id: String,
    pub nickname: String,
    pub icon: String,
    /// `None`: it was never read whole.
    pub last_read_at: Option<i64>,
    /// How many games of the library it may have.
    pub maybe: usize,
    /// How many of its games have no pair, and may be of the library.
    pub unsettled: usize,
    /// The links that were not followed: what is in them is not known.
    pub skipped_links: Vec<String>,
    /// The folders that no system claims: nor is what is in these.
    pub unknown_folders: Vec<String>,
    /// The systems that the user does not take there.
    pub off: Vec<String>,
}

impl From<&Column> for OverviewDevice {
    fn from(c: &Column) -> OverviewDevice {
        OverviewDevice {
            id: c.id.clone(),
            nickname: c.nickname.clone(),
            icon: c.icon.clone(),
            last_read_at: c.last_read_at,
            maybe: c.maybe.len(),
            unsettled: c.unsettled,
            skipped_links: c.skipped_links.clone(),
            unknown_folders: c.unknown_folders.clone(),
            off: c.off.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OverviewView {
    /// Of the table that this page is from. Pages of two do not go together.
    pub token: u64,
    pub devices: Vec<OverviewDevice>,
    pub rows: Vec<Line>,
    pub total: usize,
    /// Of the lines that match but for their system.
    pub systems: Vec<(String, usize)>,
}

/// The games of the library on a device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OnDevice {
    pub id: String,
    pub nickname: String,
    pub icon: String,
    /// It was read whole once: what is not here is not there.
    pub read: bool,
    pub on: Vec<String>,
    /// The ones that it may have.
    pub maybe: Vec<String>,
    /// The links that were not followed: what is in them is not known.
    pub skipped_links: Vec<String>,
    /// The folders that no system claims: nor is what is in these.
    pub unknown_folders: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct OnDevicesView {
    pub devices: Vec<OnDevice>,
}

fn mark(library_dir: &Path) -> Mark {
    let file = LibraryDb::path_in(library_dir);
    let mut journal = file.clone().into_os_string();
    journal.push("-wal");
    [file, journal.into()].map(|f| {
        let m = std::fs::metadata(f).ok().filter(|m| m.len() > 0)?;
        Some((m.len(), m.modified().ok()?))
    })
}

impl State {
    /// The kept table of the library of `dir`: the one of `token`, or the
    /// last one if nothing changed since.
    fn of(
        &self,
        dir: &Path,
        token: Option<u64>,
        reading: impl Fn(&str) -> bool,
    ) -> Option<(u64, Arc<Overview>)> {
        let b = self.1.as_ref().filter(|b| b.from == dir)?;
        let holds = || {
            let awaits = b.awaits.as_ref();
            awaits.is_some_and(|ids| ids.iter().all(|id| reading(id))) && b.mark == mark(dir)
        };
        (token == Some(b.token) || holds()).then(|| (b.token, b.table.clone()))
    }
}

/// The devices whose read will compare them, of the ones that are still
/// `outdated`. `None`: another one is, as its comparison failed or somebody
/// wrote after it, and has to be tried again.
fn awaits(outdated: &[String], reading: impl Fn(&str) -> bool) -> Option<Vec<String>> {
    (outdated.iter().all(|id| reading(id))).then(|| outdated.to_vec())
}

impl AppState {
    fn kept_overview(&self) -> MutexGuard<'_, State> {
        (self.devices.overview.0.lock()).unwrap_or_else(PoisonError::into_inner)
    }

    /// The table as the library and the devices are now. With `token`, the
    /// one of that number if it is still the last.
    fn overview_table(&self, token: Option<u64>) -> Result<(u64, Arc<Overview>), IpcError> {
        let dir = self.library_dir().to_path_buf();
        let mut kept = self.kept_overview();
        // A read pairs by itself as it learns.
        let reading = |id: &str| self.devices.lock().is_reading(id);
        if let Some(known) = kept.of(&dir, token, reading) {
            return Ok(known);
        }
        let (mut db, _) = self.require_library_db()?;
        let mut from = mark(&dir);
        let mut table = overview(&db)?;
        let old: Vec<String> = (table.outdated.iter())
            .filter(|id| !reading(id))
            .cloned()
            .collect();
        if !old.is_empty() {
            self.with_dats(|dats| {
                for id in &old {
                    if let Err(e) = pair_games(&mut db, id, dats) {
                        // Its cells say only what still holds.
                        log::warn!("device {id} not compared again: {}", code(&e.into()));
                    }
                }
            });
            // Closed first: what it wrote goes into the file then.
            drop(db);
            let (db, _) = self.require_library_db()?;
            from = mark(&dir);
            table = overview(&db)?;
        }
        kept.0 += 1;
        let built = Built {
            from: dir,
            mark: from,
            awaits: awaits(&table.outdated, reading),
            token: kept.0,
            table: Arc::new(table),
        };
        let out = (built.token, built.table.clone());
        kept.1 = Some(built);
        Ok(out)
    }

    /// A page of the table of all the devices, as they were last read. With
    /// the `token` of another page it is of the same table, if it can be.
    pub fn devices_overview(
        &self,
        query: &OverviewQuery,
        offset: usize,
        limit: usize,
        token: Option<u64>,
    ) -> Result<OverviewView, IpcError> {
        let (token, table) = self.overview_table(token)?;
        let page = table.page(query, offset, limit.min(PAGE));
        Ok(OverviewView {
            token,
            devices: table.devices.iter().map(OverviewDevice::from).collect(),
            rows: page.rows,
            total: page.total,
            systems: page.systems,
        })
    }

    /// Which games of the library each device has, for its filter and its
    /// sheets. Without a library, no device.
    pub fn games_on_devices(&self) -> Result<OnDevicesView, IpcError> {
        let reading = |id: &str| self.devices.lock().is_reading(id);
        let known = (self.kept_overview()).of(self.library_dir(), None, reading);
        let (_, table) = match known {
            Some(known) => known,
            None => {
                let none = match self.library_db()? {
                    Some(db) => db.library()?.is_none() || db.devices()?.is_empty(),
                    None => true,
                };
                if none {
                    return Ok(OnDevicesView::default());
                }
                self.overview_table(None)?
            }
        };
        let of = |c: &Column| OnDevice {
            id: c.id.clone(),
            nickname: c.nickname.clone(),
            icon: c.icon.clone(),
            read: c.last_read_at.is_some(),
            on: c.on.clone(),
            maybe: c.maybe.clone(),
            skipped_links: c.skipped_links.clone(),
            unknown_folders: c.unknown_folders.clone(),
        };
        Ok(OnDevicesView {
            devices: table.devices.iter().map(of).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::awaits;

    /// Another program may write between the comparison and the mark.
    #[test]
    fn a_table_with_an_old_device_is_not_up_to_date() {
        let ids = |list: &[&str]| -> Vec<String> { list.iter().map(|s| s.to_string()).collect() };
        let reading = |id: &str| id == "read";
        assert_eq!(awaits(&[], reading), Some(vec![]));
        assert_eq!(awaits(&ids(&["read"]), reading), Some(ids(&["read"])));
        assert_eq!(awaits(&ids(&["read", "old"]), reading), None);
    }
}
