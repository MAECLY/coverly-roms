//! What a device says of all that goes on it, and who says another thing
//! (devices spec V21, V22 and §11.5).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rusqlite::{params, Row, Transaction, TransactionBehavior};
use serde::Serialize;

use super::choice::{
    forget_item, load_rules, resolve, rules_of, ChoicePart, Resolved, Rules, Take,
};
use super::parts::{game_parts, Fit};
use super::space::Space;
use super::view::{matching, whole, RowsQuery};
use super::DeviceError;
use crate::library::LibraryDb;
use crate::translate::EmulatorId;

/// A game with an answer of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OwnAnswer {
    pub id: String,
    pub title: String,
    pub system_id: String,
    /// The user said that it does not go.
    pub refused: bool,
    pub parts: Vec<(ChoicePart, Take)>,
    /// How many updates and DLC were answered by themselves.
    pub items: usize,
}

/// A system whose emulator has to be said, or was said by the user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SystemEmulator {
    pub system_id: String,
    pub said: Option<String>,
    /// The ones that run it, by id and name.
    pub may_be: Vec<(&'static str, &'static str)>,
    /// How many games have an update or a DLC that waits for it.
    pub games: usize,
}

/// One part of a system.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SystemPart {
    pub part: ChoicePart,
    #[serde(flatten)]
    pub says: Resolved,
    /// How many of its games have something of it.
    pub games: usize,
    /// Nothing of it fits the device, and why, as [`Fit::key`].
    pub why: Option<&'static str>,
}

/// What a system answers of its games.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SystemAnswers {
    pub system_id: String,
    /// The ones of the library.
    pub games: usize,
    /// `false`: only the ones that are chosen one by one go.
    pub goes: bool,
    pub parts: Vec<SystemPart>,
    /// What it answers by itself, also of the parts that are not in `parts`.
    pub own: Vec<(ChoicePart, Take)>,
}

/// The parts that a system is asked about, and that a template says: the ones
/// that are copied.
pub(super) const OF_SYSTEM: [ChoicePart; 4] = [
    ChoicePart::Updates,
    ChoicePart::Dlc,
    ChoicePart::Art,
    ChoicePart::Demo,
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Answers {
    pub take_all: bool,
    pub prefer_ra: bool,
    pub parts: Vec<(ChoicePart, Resolved)>,
    pub systems: Vec<SystemAnswers>,
    pub own: Vec<OwnAnswer>,
    pub emulators: Vec<SystemEmulator>,
}

/// The parts that a device answers, but for the user's own extras. The mods
/// are ticked one by one, in each game.
fn asked() -> Vec<ChoicePart> {
    let extras = [
        "soundtrack",
        "manuals",
        "artwork",
        "videos",
        "themes",
        "guides",
        "root",
    ];
    let first = [
        ChoicePart::Updates,
        ChoicePart::Dlc,
        ChoicePart::Art,
        ChoicePart::Demo,
        ChoicePart::Cheats,
    ];
    let extras = extras.map(|name| ChoicePart::Extras(name.into()));
    first.into_iter().chain(extras).collect()
}

pub fn answers(db: &LibraryDb, device_id: &str) -> Result<Answers, DeviceError> {
    let device = db.device(device_id)?;
    let _snapshot = db.conn().unchecked_transaction()?;
    let rules = load_rules(db, device_id)?;
    let mut parts = asked();
    let more = (rules.extras("", "").into_iter()).filter(|p| !parts.contains(p));
    let more: Vec<ChoicePart> = more.collect();
    parts.extend(more);

    let mut own = Vec::new();
    let mut query = (db.conn()).prepare_cached(
        "SELECT title, system_id FROM games WHERE id = ?1 AND missing_since IS NULL",
    )?;
    for id in rules.exceptions() {
        let mut rows = query.query([id])?;
        // One that left the library keeps its answer, and is not listed.
        let Some(r) = rows.next()? else { continue };
        own.push(OwnAnswer {
            id: id.into(),
            title: r.get(0)?,
            system_id: r.get(1)?,
            refused: rules.is_refused(id),
            parts: rules.parts_of(id),
            items: rules.answered_items(id).count(),
        });
    }
    own.sort_by_cached_key(|o| (o.title.to_lowercase(), o.id.clone()));

    let mut waiting: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut has: HashMap<(String, ChoicePart), Has> = HashMap::new();
    let mut system_of = (db.conn()).prepare_cached("SELECT system_id FROM games WHERE id = ?1")?;
    for (id, of) in game_parts(db, &device, None)? {
        let system: String = system_of.query_row([&id], |r| r.get(0))?;
        for part in [ChoicePart::Updates, ChoicePart::Dlc] {
            let fits: Vec<Fit> = (of.items.iter())
                .filter(|i| i.part == part)
                .map(|i| i.fit)
                .collect();
            let Some(first) = fits.first() else { continue };
            let has = has.entry((system.clone(), part)).or_default();
            has.games += 1;
            has.fits |= fits.contains(&Fit::Goes);
            has.why.get_or_insert(first.key());
        }
        if of.items.iter().any(|i| i.fit == Fit::NoEmulator) {
            waiting.entry(system).or_default().insert(id);
        }
    }
    let patches = db.device_systems(device_id)?;
    let off: HashSet<&str> = (patches.iter())
        .filter(|s| s.accepted == Some(false))
        .map(|s| s.system_id.as_str())
        .collect();
    let mut told: BTreeMap<&str, Option<String>> =
        waiting.keys().map(|s| (s.as_str(), None)).collect();
    for s in patches.iter().filter(|s| s.emulator.is_some()) {
        told.insert(&s.system_id, s.emulator.clone());
    }
    let emulators = (told.into_iter())
        .filter(|(id, _)| !off.contains(id))
        .map(|(id, said)| SystemEmulator {
            system_id: id.into(),
            said,
            may_be: (EmulatorId::ALL.into_iter())
                .filter(|e| e.systems().contains(&id))
                .map(|e| (e.id(), e.display_name()))
                .collect(),
            games: waiting.get(id).map_or(0, BTreeSet::len),
        })
        // One that no known emulator runs cannot be told.
        .filter(|s| !s.may_be.is_empty())
        .collect();
    let systems = systems(db, &rules, &off, &has)?;
    Ok(Answers {
        systems,
        take_all: rules.take_all,
        prefer_ra: rules.prefer_ra,
        // No system and no game are named "": what the device says.
        parts: (parts.into_iter())
            .map(|p| {
                let says = resolve(&rules, "", "", &p);
                (p, says)
            })
            .collect(),
        own,
        emulators,
    })
}

/// What the games of a system have of a part.
#[derive(Default)]
struct Has {
    games: usize,
    fits: bool,
    /// Why the first one that was seen stays, if it does.
    why: Option<&'static str>,
}

/// The systems of the library, and the ones that the user said something of.
fn systems(
    db: &LibraryDb,
    rules: &Rules,
    off: &HashSet<&str>,
    has: &HashMap<(String, ChoicePart), Has>,
) -> Result<Vec<SystemAnswers>, DeviceError> {
    // The games, and the demos that go with them.
    let mut count: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut query = (db.conn()).prepare_cached(
        "SELECT system_id, SUM(kind IN ('base', 'folder')), SUM(demo_of IS NOT NULL)
         FROM games WHERE missing_since IS NULL GROUP BY system_id",
    )?;
    let n = |r: &Row<'_>, i: usize| r.get::<_, u32>(i).map(|n| n as usize);
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        count.insert(r.get(0)?, (n(r, 1)?, n(r, 2)?));
    }
    for s in rules.systems() {
        count.entry(s.to_string()).or_default();
    }
    let all = (count.into_iter()).filter(|(s, _)| !off.contains(s.as_str()));
    Ok(all
        .map(|(system, (games, demos))| {
            let parts = OF_SYSTEM.map(|part| {
                let of = has.get(&(system.clone(), part.clone()));
                SystemPart {
                    says: resolve(rules, &system, "", &part),
                    games: match part {
                        ChoicePart::Art => games,
                        ChoicePart::Demo => demos,
                        _ => of.map_or(0, |h| h.games),
                    },
                    why: of.filter(|h| !h.fits).and_then(|h| h.why),
                    part,
                }
            });
            SystemAnswers {
                games,
                goes: !rules.system_says_no(&system),
                parts: parts.into(),
                own: rules.parts_of_system(&system),
                system_id: system,
            }
        })
        .collect())
}

/// Everything that was answered of `game` alone is as the device says. A
/// game that was chosen still is.
pub fn forget_answers(db: &LibraryDb, device: &str, game: &str) -> Result<(), DeviceError> {
    db.device(device)?;
    let tx = Transaction::new_unchecked(db.conn(), TransactionBehavior::Immediate)?;
    let sql = "DELETE FROM device_rules WHERE device_id = ?1 AND game_id = ?2";
    tx.execute(sql, [device, game])?;
    // The device says nothing of the mods: they stay.
    let rules = rules_of(&tx, device)?;
    for item in rules.answered_items(game) {
        forget_item(&tx, &rules, device, game, item)?;
    }
    let refused = tx.execute(
        "DELETE FROM device_picks WHERE device_id = ?1 AND game_id = ?2 AND take = 0",
        [device, game],
    )?;
    if refused > 0 {
        // The one that is there stays as it is until the user says more.
        tx.execute(
            "INSERT INTO device_picks (device_id, game_id, take, as_is)
             SELECT ?1, ?2, 1, 1 WHERE EXISTS (
               SELECT 1 FROM device_games g JOIN device_storages s ON s.id = g.storage_id
               WHERE s.device_id = ?1 AND g.game_id = ?2 AND g.missing_since IS NULL
                 AND g.relation IN ('same', 'other-format', 'other-version'))",
            params![device, game],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// The space that everything would take with the whole library. Nothing is
/// stored: it is worked out as if it were, and taken back.
pub fn whole_space(
    db: &LibraryDb,
    device_id: &str,
    offline: &HashSet<String>,
    base: &RowsQuery,
) -> Result<Space, DeviceError> {
    let device = db.device(device_id)?;
    let tx = Transaction::new_unchecked(db.conn(), TransactionBehavior::Immediate)?;
    tx.execute("UPDATE devices SET take_all = 1 WHERE id = ?1", [device_id])?;
    let space = matching(db, &device, offline, &whole(base))?.space;
    tx.rollback()?;
    Ok(space)
}
