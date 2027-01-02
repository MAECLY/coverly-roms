//! Every device in one table: a line for each game, a column for each device
//! (devices spec §9.3). It is what was last read and compared: it looks at no
//! card, and what is not known is never told as «not there».

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::view::{compared, fold, sides, DeviceRow, Library, Status};
use super::DeviceError;
use crate::library::LibraryDb;

/// What a device has of a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cell {
    // What it has, the best first: of two copies, the first one is told.
    Same,
    Changed,
    OtherFormat,
    OtherVersion,
    /// The user said that it is that game; whether its bytes are the same
    /// is not known.
    ByUser,
    Incomplete,
    /// It is there, and is no game of the library.
    OnlyDevice,
    // It may have it.
    Unsure,
    CompareAgain,
    // It does not, or nobody knows.
    NotThere,
    /// The user does not take that system there.
    SystemOff,
    NeverRead,
    /// Of a line that is about the game of another device.
    Blank,
}

impl Cell {
    pub const ALL: [Cell; 13] = [
        Cell::Same,
        Cell::Changed,
        Cell::OtherFormat,
        Cell::OtherVersion,
        Cell::ByUser,
        Cell::Incomplete,
        Cell::OnlyDevice,
        Cell::Unsure,
        Cell::CompareAgain,
        Cell::NotThere,
        Cell::SystemOff,
        Cell::NeverRead,
        Cell::Blank,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Cell::Same => "same",
            Cell::Changed => "changed",
            Cell::OtherFormat => "other-format",
            Cell::OtherVersion => "other-version",
            Cell::ByUser => "by-user",
            Cell::Incomplete => "incomplete",
            Cell::OnlyDevice => "only-device",
            Cell::Unsure => "unsure",
            Cell::CompareAgain => "compare-again",
            Cell::NotThere => "not-there",
            Cell::SystemOff => "system-off",
            Cell::NeverRead => "never-read",
            Cell::Blank => "blank",
        }
    }

    /// Of a row with something on the device. Its cut counts when it is
    /// known to be that game, and the one of the library is not told here.
    fn there(row: &DeviceRow) -> Cell {
        let known = row.by_user || !matches!(row.told, Status::Unsure | Status::Unchecked);
        if known && row.device.as_ref().is_some_and(|d| d.incomplete) {
            return Cell::Incomplete;
        }
        match row.told {
            Status::Unsure | Status::Unchecked if row.by_user => Cell::ByUser,
            Status::Same => Cell::Same,
            Status::Changed => Cell::Changed,
            Status::OtherFormat => Cell::OtherFormat,
            Status::OtherVersion => Cell::OtherVersion,
            Status::Incomplete => Cell::Incomplete,
            Status::OnlyDevice => Cell::OnlyDevice,
            Status::Unsure => Cell::Unsure,
            Status::Unchecked | Status::OnlyLibrary => Cell::CompareAgain,
        }
    }

    /// The game is there, in some version.
    pub fn is_there(self) -> bool {
        self <= Cell::OnlyDevice
    }

    pub fn may_be_there(self) -> bool {
        matches!(self, Cell::Unsure | Cell::CompareAgain)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Column {
    pub id: String,
    pub nickname: String,
    pub icon: String,
    /// The last complete read, the oldest of its cards. `None`: one of them
    /// was never read whole.
    pub last_read_at: Option<i64>,
    /// The games of the library that it has, and the ones that it may have.
    #[serde(skip)]
    pub on: Vec<String>,
    #[serde(skip)]
    pub maybe: Vec<String>,
    /// How many of its games have no pair, and may be of the library.
    pub unsettled: usize,
    /// The links that were not followed: what is in them is not known.
    pub skipped_links: Vec<String>,
    /// The folders that no system claims: nor is what is in these.
    pub unknown_folders: Vec<String>,
    /// The systems that the user does not take there.
    pub off: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Line {
    /// Of the library; `None`: it is only on a device.
    pub game: Option<String>,
    /// Without one, the game of the device: its title may be of two.
    pub device_game: Option<String>,
    pub system_id: String,
    pub title: String,
    /// One for each column.
    pub cells: Vec<Cell>,
    /// The title to look for and to sort by.
    #[serde(skip)]
    key: String,
}

impl Line {
    pub fn new(game: Option<String>, system_id: String, title: String, cells: Vec<Cell>) -> Line {
        Line {
            key: fold(&title),
            game,
            device_game: None,
            system_id,
            title,
            cells,
        }
    }
}

/// Which games are shown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Only {
    #[default]
    All,
    /// On the device of that id, for certain; the library may have it or not.
    In(String),
    /// Of the library, and on no device that was read. One that may be on
    /// some device is not.
    Nowhere,
    /// For certain: one that the library may have is not.
    OnlyOnDevices,
    /// Not the same on every device where it is known.
    Different,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct OverviewQuery {
    pub system: Option<String>,
    /// Part of a title, in any case and without accents.
    pub text: String,
    pub only: Only,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Overview {
    pub devices: Vec<Column>,
    /// The games of the library by title, and then the ones of the devices.
    pub rows: Vec<Line>,
    /// The devices to pair again ([`super::pairs::pair_games`]). Until then
    /// no cell says more than what still holds.
    pub outdated: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OverviewPage {
    pub rows: Vec<Line>,
    /// The lines that match, in every page.
    pub total: usize,
    /// Of the lines that match but for their system.
    pub systems: Vec<(String, usize)>,
}

/// The whole table.
pub fn overview(db: &LibraryDb) -> Result<Overview, DeviceError> {
    // One moment for all the devices, whoever writes now.
    let _snapshot = db.conn().unchecked_transaction()?;
    let devices = db.devices()?;
    let library = Library::of(db)?;
    let mut lines: HashMap<&str, Line> = (library.games.iter())
        .map(|(id, side)| {
            let line = Line::new(
                Some(id.clone()),
                side.system.clone(),
                side.side.title.clone(),
                Vec::with_capacity(devices.len()),
            );
            (id.as_str(), line)
        })
        .collect();
    let mut alone: Vec<Line> = Vec::new();
    let (mut columns, mut outdated) = (Vec::new(), Vec::new());
    for (i, device) in devices.iter().enumerate() {
        let sides = sides(db, device, &library)?;
        let read = device.storages.iter().map(|s| s.last_read_at);
        let last_read_at = match device.storages.is_empty() {
            true => None,
            false => read.min().flatten(),
        };
        if sides.outdated && last_read_at.is_some() {
            outdated.push(device.id.clone());
        }
        let off: HashSet<String> = (db.device_systems(&device.id)?.into_iter())
            .filter(|s| s.accepted == Some(false))
            .map(|s| s.system_id)
            .collect();
        // A read from before Coverly kept them: a game may be in one.
        let folders_known = (device.storages.iter()).all(|s| s.unknown_folders.is_some());
        // Of a game without a copy there.
        let away = |system: &str| match last_read_at {
            None => Cell::NeverRead,
            Some(_) if off.contains(system) => Cell::SystemOff,
            Some(_) if !folders_known => Cell::CompareAgain,
            Some(_) => Cell::NotThere,
        };
        for line in lines.values_mut() {
            line.cells.push(away(&line.system_id));
        }
        let mut unsettled = 0;
        let rows = compared(db, device, &sides, &library, &HashSet::new())?;
        let on_device: HashSet<String> = (rows.iter())
            .filter(|r| r.device.is_some())
            .map(|r| r.system_id.clone())
            .collect();
        for row in rows {
            let there = Cell::there(&row);
            let Some(game) = row.library else {
                let Some(side) = row.device else { continue };
                let mut cells = vec![Cell::Blank; devices.len()];
                cells[i] = there;
                unsettled += usize::from(there.may_be_there());
                alone.push(Line {
                    device_game: Some(side.id),
                    ..Line::new(None, row.system_id, side.title, cells)
                });
                continue;
            };
            let Some(cell) = (lines.get_mut(&*game.id)).and_then(|l| l.cells.last_mut()) else {
                continue;
            };
            if row.device.is_some() {
                *cell = (*cell).min(there);
                continue;
            }
            // An update or a DLC without its game: on the device it may be
            // beside the game, and that is not compared.
            let doubt = row.in_doubt || (row.alone && on_device.contains(&row.system_id));
            if doubt && matches!(*cell, Cell::NotThere | Cell::SystemOff) {
                *cell = Cell::CompareAgain;
            }
        }
        let with = |is: fn(Cell) -> bool| -> Vec<String> {
            (lines.values())
                .filter(|l| l.cells.last().is_some_and(|c| is(*c)))
                .filter_map(|l| l.game.clone())
                .collect()
        };
        columns.push(Column {
            id: device.id.clone(),
            nickname: device.nickname.clone(),
            icon: device.icon.clone(),
            last_read_at,
            on: with(Cell::is_there),
            maybe: with(Cell::may_be_there),
            unsettled,
            skipped_links: (device.storages.iter())
                .flat_map(|s| s.skipped_links.iter().cloned())
                .collect(),
            unknown_folders: (device.storages.iter())
                .flat_map(|s| s.unknown_folders.iter().flatten().cloned())
                .collect(),
            off: off
                .into_iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
        });
    }
    let mut rows: Vec<Line> = lines.into_values().collect();
    let order =
        |a: &Line, b: &Line| (&a.key, &a.system_id, &a.game).cmp(&(&b.key, &b.system_id, &b.game));
    rows.sort_unstable_by(order);
    // The ones of the first device come first.
    alone.sort_by(order);
    rows.append(&mut alone);
    Ok(Overview {
        devices: columns,
        rows,
        outdated,
    })
}

impl Overview {
    /// The lines of `q`, `limit` of them from `offset` on.
    pub fn page(&self, q: &OverviewQuery, offset: usize, limit: usize) -> OverviewPage {
        let text = fold(q.text.trim());
        let column = match &q.only {
            Only::In(id) => self.devices.iter().position(|d| d.id == *id),
            _ => None,
        };
        let any_read = self.devices.iter().any(|d| d.last_read_at.is_some());
        let shown = |l: &Line| match &q.only {
            Only::All => true,
            Only::In(_) => column.is_some_and(|i| match l.game {
                Some(_) => l.cells[i].is_there(),
                None => l.cells[i] != Cell::Blank,
            }),
            Only::Nowhere => {
                let free = |c: &Cell| !c.is_there() && !c.may_be_there();
                any_read && l.game.is_some() && l.cells.iter().all(free)
            }
            Only::OnlyOnDevices => l.game.is_none() && l.cells.iter().any(|c| c.is_there()),
            Only::Different => {
                let mut there = (l.cells.iter()).filter(|c| c.is_there());
                let lacks = l.cells.contains(&Cell::NotThere) && there.clone().next().is_some();
                // Of one paired by hand nobody knows whether it is another.
                let first = there.find(|c| **c != Cell::ByUser);
                let other = there.any(|c| *c != Cell::ByUser && Some(c) != first);
                l.game.is_some() && (lacks || other)
            }
        };
        let mut systems: BTreeMap<&str, usize> = BTreeMap::new();
        let mut found: Vec<&Line> = Vec::new();
        for line in &self.rows {
            if !line.key.contains(&text) || !shown(line) {
                continue;
            }
            *systems.entry(&line.system_id).or_default() += 1;
            if q.system.as_ref().is_none_or(|s| *s == line.system_id) {
                found.push(line);
            }
        }
        OverviewPage {
            total: found.len(),
            systems: (systems.into_iter())
                .map(|(s, n)| (s.to_string(), n))
                .collect(),
            rows: (found.into_iter().skip(offset).take(limit))
                .cloned()
                .collect(),
        }
    }
}
