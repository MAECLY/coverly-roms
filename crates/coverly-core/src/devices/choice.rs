//! What goes on each device: which games, and which parts of them (devices
//! spec V21 to V23). No row is what is inherited, and nothing here looks at
//! a disk.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use super::bring::BesideGame;
use super::follow::Followed;
use super::held::let_go;
use super::mods::{excludes, is_mod};
use super::parts::{game_parts, Item};
use super::view::Tally;
use super::DeviceError;
use crate::library::snapshot::GameKind;
use crate::library::LibraryDb;
use crate::systems::SystemDb;

/// The answer of a system on whether its games go, kept beside its parts. It
/// is only ever a «no».
const GAMES: &str = "games";

/// A part of a game that goes or not. Its base always goes with it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChoicePart {
    Updates,
    Dlc,
    Demo,
    Mods,
    Cheats,
    Art,
    /// A category of its `Extras/`: `soundtrack`, `user:<name>`, `root`…
    Extras(String),
}

impl ChoicePart {
    pub fn key(&self) -> String {
        match self {
            ChoicePart::Updates => "updates".into(),
            ChoicePart::Dlc => "dlc".into(),
            ChoicePart::Demo => "demo".into(),
            ChoicePart::Mods => "mods".into(),
            ChoicePart::Cheats => "cheats".into(),
            ChoicePart::Art => "art".into(),
            ChoicePart::Extras(name) => format!("extras:{name}"),
        }
    }

    pub fn parse(key: &str) -> Option<ChoicePart> {
        Some(match key {
            "updates" => ChoicePart::Updates,
            "dlc" => ChoicePart::Dlc,
            "demo" => ChoicePart::Demo,
            "mods" => ChoicePart::Mods,
            "cheats" => ChoicePart::Cheats,
            "art" => ChoicePart::Art,
            _ => ChoicePart::Extras(key.strip_prefix("extras:")?.to_string()),
        })
        .filter(|p| *p != ChoicePart::Extras(String::new()))
    }

    /// What goes where nobody said anything (V22).
    pub fn normal(&self) -> Take {
        match self {
            ChoicePart::Updates => Take::Latest,
            ChoicePart::Dlc | ChoicePart::Art => Take::All,
            _ => Take::No,
        }
    }
}

impl Serialize for ChoicePart {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.key())
    }
}

impl<'de> Deserialize<'de> for ChoicePart {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<ChoicePart, D::Error> {
        let key = String::deserialize(d)?;
        ChoicePart::parse(&key).ok_or_else(|| serde::de::Error::custom("no such part"))
    }
}

/// How much of a part goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Take {
    No,
    /// Only of the updates: the newest.
    Latest,
    All,
}

impl Take {
    fn of(part: &ChoicePart, stored: i64) -> Take {
        match (part, stored) {
            (_, 0) => Take::No,
            (ChoicePart::Updates, 1) => Take::Latest,
            _ => Take::All,
        }
    }

    /// Whether an item goes when its part says this.
    fn takes(self, newest: bool) -> bool {
        match self {
            Take::No => false,
            Take::Latest => newest,
            Take::All => true,
        }
    }

    /// That part may have this answer.
    pub(super) fn fits(self, part: &ChoicePart) -> bool {
        self.stored(part).is_some()
    }

    /// `None`: that part has no such answer.
    fn stored(self, part: &ChoicePart) -> Option<i64> {
        match (self, part) {
            (Take::No, _) => Some(0),
            (Take::Latest, ChoicePart::Updates) => Some(1),
            (Take::All, ChoicePart::Updates) => Some(2),
            (Take::All, _) => Some(1),
            (Take::Latest, _) => None,
        }
    }
}

/// Who gave an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum From {
    Normal,
    Device,
    System,
    Game,
}

/// An answer and where it comes from: they are always shown together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Resolved {
    pub take: Take,
    pub from: From,
}

/// Why a game goes, or does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Goes {
    /// The user chose it.
    Picked,
    /// It was there already: it stays as it is until they say more.
    AsIs,
    /// A collection the device follows has it.
    Collection,
    /// The whole library goes.
    Everything,
    /// A demo, with the game it is of.
    WithItsGame,
    /// «No llevarlo más», of what would go by itself.
    Refused,
    /// The games of its system do not go.
    SystemNo,
    /// Nobody asked for it.
    No,
}

impl Goes {
    pub fn is_yes(self) -> bool {
        !matches!(self, Goes::Refused | Goes::SystemNo | Goes::No)
    }

    /// The user said no, of it or of its system.
    pub(super) fn is_said_no(self) -> bool {
        matches!(self, Goes::Refused | Goes::SystemNo)
    }
}

/// What the user said of one game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    pub take: bool,
    /// It goes because it was there.
    pub as_is: bool,
    /// It goes beside the other version that is there.
    pub beside: bool,
}

/// Everything the user said of a device.
#[derive(Clone, Debug, Default)]
pub struct Rules {
    pub take_all: bool,
    /// Of several versions, the one that is known to be compatible with
    /// RetroAchievements goes.
    pub prefer_ra: bool,
    picks: HashMap<String, Pick>,
    device: HashMap<ChoicePart, Take>,
    systems: HashMap<String, HashMap<ChoicePart, Take>>,
    /// The ones whose games do not go.
    off: HashSet<String>,
    games: HashMap<String, HashMap<ChoicePart, Take>>,
    /// By [`item_key`]: its path as it was kept, and the answer.
    items: HashMap<String, HashMap<String, (String, bool)>>,
    followed: Followed,
}

/// The first that says something: the game, its system, the device.
pub fn resolve(r: &Rules, system: &str, game: &str, part: &ChoicePart) -> Resolved {
    let said = (r.games.get(game).and_then(|p| p.get(part)))
        .map(|t| (t, From::Game))
        .or_else(|| (r.systems.get(system).and_then(|p| p.get(part))).map(|t| (t, From::System)))
        .or_else(|| r.device.get(part).map(|t| (t, From::Device)));
    match said {
        Some((take, from)) => Resolved { take: *take, from },
        None => Resolved {
            take: part.normal(),
            from: From::Normal,
        },
    }
}

/// Whether one update, DLC or mod goes, by its path inside the game.
/// `newest`: it is the update to take, or nobody knows which one is.
pub fn item_goes(
    r: &Rules,
    system: &str,
    game: &str,
    part: &ChoicePart,
    item: &str,
    newest: bool,
) -> bool {
    if let Some(take) = r.item_rule(game, item) {
        return take;
    }
    // Which mod is wanted, only the user knows.
    *part != ChoicePart::Mods && resolve(r, system, game, part).take.takes(newest)
}

/// The key of an item: names on a card ignore case, and macOS may split the
/// accents of a letter.
pub(crate) fn item_key(item: &str) -> String {
    crate::write::name_key(item)
}

impl Rules {
    pub(super) fn into_picks(self) -> HashMap<String, Pick> {
        self.picks
    }

    /// With what the followed collections hold, which is worked out apart.
    pub fn with_members(self, followed: Followed) -> Rules {
        Rules { followed, ..self }
    }

    /// As they would be if the device said `parts`.
    pub(super) fn with_device(mut self, parts: &[(ChoicePart, Take)]) -> Rules {
        self.device.extend(parts.iter().cloned());
        self
    }

    /// The user answered this part of `game`, not only an item of it.
    pub(super) fn says_part(&self, game: &str, part: &ChoicePart) -> bool {
        self.games
            .get(game)
            .is_some_and(|own| own.contains_key(part))
    }

    /// A game that does not go may do so when more is known: a collection
    /// that takes it, or not, is not known yet.
    pub(super) fn may_go(&self, system: &str, game: &str, kind: GameKind, there: bool) -> bool {
        self.goes(system, game, kind, there) == Goes::No
            && matches!(kind, GameKind::Base | GameKind::Folder)
            && self.followed.may_take(game)
    }

    /// The followed collection that has `game`.
    pub fn collection_of(&self, game: &str) -> Option<&str> {
        self.followed.takes(game)
    }

    /// Whether a game goes. `there`: the device has it.
    pub fn goes(&self, system: &str, game: &str, kind: GameKind, there: bool) -> Goes {
        match self.picks.get(game) {
            Some(Pick { take: false, .. }) => return Goes::Refused,
            Some(Pick { as_is: false, .. }) => return Goes::Picked,
            // It says nothing of a game that is no longer there.
            Some(_) if there => return Goes::AsIs,
            _ => {}
        }
        // A demo, and an update without its game, only by hand.
        if !matches!(kind, GameKind::Base | GameKind::Folder) {
            return Goes::No;
        }
        // Copying less is safer: a «no» beats a collection.
        if self.off.contains(system) {
            return Goes::SystemNo;
        }
        match self.collection_of(game) {
            Some(_) => Goes::Collection,
            None if self.take_all => Goes::Everything,
            None => Goes::No,
        }
    }

    /// The user said that the games of `system` do not go.
    pub fn system_says_no(&self, system: &str) -> bool {
        self.off.contains(system)
    }

    /// What the user answered of the parts of every game of `system`.
    pub fn parts_of_system(&self, system: &str) -> Vec<(ChoicePart, Take)> {
        said_in(self.systems.get(system))
    }

    /// `system` has an answer of its own, on whatever part.
    pub fn system_says(&self, system: &str) -> bool {
        self.off.contains(system) || self.systems.contains_key(system)
    }

    /// The systems with an answer of their own.
    pub fn systems(&self) -> BTreeSet<&str> {
        (self.systems.keys().chain(&self.off))
            .map(String::as_str)
            .collect()
    }

    pub fn item_rule(&self, game: &str, item: &str) -> Option<bool> {
        Some(self.items.get(game)?.get(&item_key(item))?.1)
    }

    /// The single items the user answered of a game, as they are kept.
    pub fn items_of(&self, game: &str) -> impl Iterator<Item = (&str, bool)> {
        (self.items.get(game).into_iter().flatten()).map(|(_, (item, take))| (item.as_str(), *take))
    }

    /// The games with an answer of their own: on a part, on an item, or a
    /// «no». Being chosen is none, and a mod that is ticked neither: the
    /// device says nothing of it.
    pub fn exceptions(&self) -> BTreeSet<&str> {
        let refused = (self.picks.iter()).filter(|(_, p)| !p.take).map(|(g, _)| g);
        let items = (self.items.keys()).filter(|g| self.answered_items(g).next().is_some());
        (self.games.keys().chain(items).chain(refused))
            .map(String::as_str)
            .collect()
    }

    /// The games with a mod that is ticked.
    pub(super) fn with_mods(&self) -> Vec<&str> {
        let ticked = |g: &str| self.items_of(g).any(|(rel, take)| take && is_mod(rel));
        (self.items.keys().map(String::as_str))
            .filter(|g| ticked(g))
            .collect()
    }

    /// The updates and DLC that were answered by themselves.
    pub(super) fn answered_items(&self, game: &str) -> impl Iterator<Item = &str> {
        (self.items_of(game).map(|(item, _)| item)).filter(|item| !is_mod(item))
    }

    pub fn is_exception(&self, game: &str) -> bool {
        self.games.contains_key(game)
            || self.answered_items(game).next().is_some()
            || self.picks.get(game).is_some_and(|p| !p.take)
    }

    pub fn is_refused(&self, game: &str) -> bool {
        self.picks.get(game).is_some_and(|p| !p.take)
    }

    /// What the user answered of the parts of a game.
    pub fn parts_of(&self, game: &str) -> Vec<(ChoicePart, Take)> {
        said_in(self.games.get(game))
    }

    /// The folders of extras that the device, `system` or `game` says
    /// something of.
    pub fn extras(&self, system: &str, game: &str) -> BTreeSet<ChoicePart> {
        let of_game = self.games.get(game).into_iter().flat_map(HashMap::keys);
        let of_system = self.systems.get(system).into_iter().flat_map(HashMap::keys);
        (self.device.keys().chain(of_system).chain(of_game))
            .filter(|p| matches!(p, ChoicePart::Extras(_)))
            .cloned()
            .collect()
    }

    /// The user wants it and the other version that is there.
    pub(super) fn is_beside(&self, game: &str) -> bool {
        self.picks.get(game).is_some_and(|p| p.take && p.beside)
    }

    /// The user said whether it goes, or it was there from the start.
    pub(super) fn is_picked(&self, game: &str) -> bool {
        self.picks.contains_key(game)
    }

    /// `part` of the game was answered apart, whole or by items. A mod that is
    /// ticked says nothing of the rest.
    pub(super) fn has_own(&self, game: &str, parts: &[ChoicePart]) -> bool {
        self.answered_items(game).next().is_some()
            || (self.games.get(game)).is_some_and(|own| parts.iter().any(|p| own.contains_key(p)))
    }
}

fn said_in(own: Option<&HashMap<ChoicePart, Take>>) -> Vec<(ChoicePart, Take)> {
    let own = own.into_iter().flatten();
    let mut own: Vec<(ChoicePart, Take)> = own.map(|(p, t)| (p.clone(), *t)).collect();
    own.sort_by_key(|(p, _)| p.key());
    own
}

pub fn is_in_library(db: &LibraryDb, game: &str) -> Result<bool, DeviceError> {
    let found = (db.conn())
        .query_row("SELECT 1 FROM games WHERE id = ?1", [game], |_| Ok(()))
        .optional()?;
    Ok(found.is_some())
}

/// What the user said of `device`, all of it.
pub fn load_rules(db: &LibraryDb, device: &str) -> Result<Rules, DeviceError> {
    rules_of(db.conn(), device)
}

pub(super) fn rules_of(conn: &Connection, device: &str) -> Result<Rules, DeviceError> {
    let (take_all, prefer_ra) = conn
        .query_row(
            "SELECT take_all, prefer_ra FROM devices WHERE id = ?1",
            [device],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or(DeviceError::NotFound)?;
    let mut out = Rules {
        take_all,
        prefer_ra,
        ..Rules::default()
    };
    let mut query = conn.prepare_cached(
        "SELECT game_id, take, as_is, beside FROM device_picks WHERE device_id = ?1",
    )?;
    let mut rows = query.query([device])?;
    while let Some(r) = rows.next()? {
        let pick = Pick {
            take: r.get(1)?,
            as_is: r.get(2)?,
            beside: r.get(3)?,
        };
        out.picks.insert(r.get(0)?, pick);
    }
    let mut query = conn.prepare_cached(
        "SELECT system_id, game_id, part, take FROM device_rules WHERE device_id = ?1",
    )?;
    let mut rows = query.query([device])?;
    while let Some(r) = rows.next()? {
        let part: String = r.get(2)?;
        let system: Option<String> = r.get(0)?;
        if part == GAMES {
            out.off.extend(system);
            continue;
        }
        // A part of a newer version is not this one's to read.
        let Some(part) = ChoicePart::parse(&part) else {
            continue;
        };
        let take = Take::of(&part, r.get(3)?);
        let of = match (system, r.get::<_, Option<String>>(1)?) {
            (_, Some(game)) => out.games.entry(game).or_default(),
            (Some(system), None) => out.systems.entry(system).or_default(),
            (None, None) => &mut out.device,
        };
        of.insert(part, take);
    }
    let mut query = conn
        .prepare_cached("SELECT game_id, item, take FROM device_item_rules WHERE device_id = ?1")?;
    let mut rows = query.query([device])?;
    while let Some(r) = rows.next()? {
        let items = out.items.entry(r.get(0)?).or_default();
        let item: String = r.get(1)?;
        items.insert(item_key(&item), (item, r.get(2)?));
    }
    Ok(out)
}

/// What goes with the games that are picked. Empty: what is normal.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameAnswer {
    pub parts: Vec<(ChoicePart, Take)>,
    /// Updates and DLC, by their path inside the game: of one game only.
    pub items: Vec<(String, bool)>,
    /// Over the games that were answered apart too.
    pub over_own: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Picked {
    /// The games that were taken; of a «no», only the ones that went.
    pub games: usize,
    /// Of a «no», the other ones: they did not go, and are no longer the ones
    /// that the user removed there (V29).
    pub freed: usize,
    /// Of a «no», the ones that did not go because of their system: now they
    /// do not when it goes either.
    pub refused: usize,
    /// They go, with the answer they had of their own.
    pub kept_own: usize,
    /// Of them, what [`super::view::outcome`] says: the ones to copy, the ones
    /// that get what they lack, and the ones with something to decide.
    pub to_copy: usize,
    pub to_update: usize,
    pub waiting: usize,
    /// Their updates and DLC that stay in the library, and how many of them
    /// take every update, as in [`super::view::DeviceRows`].
    pub stays: BTreeMap<&'static str, Tally>,
    pub all_updates: usize,
    /// As [`super::view::Decided::seen`].
    pub seen: Option<String>,
    #[serde(skip)]
    pub ids: Vec<String>,
}

/// Chooses `games`, or stops taking them, in one transaction. What is the
/// same as the normal of the device is not stored, and an answer for
/// several leaves the games that have their own.
pub fn pick_games(
    db: &mut LibraryDb,
    device: &str,
    games: &[String],
    take: bool,
    answer: &GameAnswer,
    followed: &Followed,
) -> Result<Picked, DeviceError> {
    let tx = db
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let out = pick_in(&tx, device, games, take, answer, followed)?;
    tx.commit()?;
    Ok(out)
}

pub(super) fn pick_in(
    tx: &Transaction<'_>,
    device: &str,
    games: &[String],
    take: bool,
    answer: &GameAnswer,
    followed: &Followed,
) -> Result<Picked, DeviceError> {
    let rules = rules_of(tx, device)?;
    pick_with(tx, &rules, device, games, take, answer, followed)
}

/// [`pick_in`] with the `rules` of the device, already read.
pub(super) fn pick_with(
    tx: &Transaction<'_>,
    rules: &Rules,
    device: &str,
    games: &[String],
    take: bool,
    answer: &GameAnswer,
    followed: &Followed,
) -> Result<Picked, DeviceError> {
    let parts: Vec<ChoicePart> = answer.parts.iter().map(|(p, _)| p.clone()).collect();
    let one = games.len() == 1;
    if !answer.items.is_empty() && !one {
        return Err(DeviceError::BadChoice);
    }
    let mut game_row = tx.prepare_cached("SELECT system_id, kind FROM games WHERE id = ?1")?;
    let mut pick = tx.prepare_cached(
        "INSERT INTO device_picks (device_id, game_id, take, as_is) VALUES (?1, ?2, ?3, 0)
         ON CONFLICT (device_id, game_id) DO UPDATE SET take = excluded.take, as_is = 0,
           beside = 0",
    )?;
    let mut forget = [
        tx.prepare_cached("DELETE FROM device_picks WHERE device_id = ?1 AND game_id = ?2")?,
        tx.prepare_cached("DELETE FROM device_rules WHERE device_id = ?1 AND game_id = ?2")?,
        tx.prepare_cached("DELETE FROM device_item_rules WHERE device_id = ?1 AND game_id = ?2")?,
    ];
    let mut unsay = tx.prepare_cached(
        "DELETE FROM device_item_rules WHERE device_id = ?1 AND game_id = ?2 AND item = ?3",
    )?;
    let mut item_row = tx.prepare_cached(
        "INSERT INTO device_item_rules (device_id, game_id, item, take) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (device_id, game_id, item) DO UPDATE SET take = excluded.take",
    )?;
    // It is on the device, whatever the user said of it since.
    let mut there = tx.prepare_cached(
        "SELECT EXISTS (SELECT 1 FROM device_games g JOIN device_storages s ON s.id = g.storage_id
          WHERE s.device_id = ?1 AND g.game_id = ?2 AND g.missing_since IS NULL
            AND g.relation IN ('same', 'other-format', 'other-version'))",
    )?;
    let mut as_is = tx.prepare_cached(
        "INSERT INTO device_picks (device_id, game_id, take, as_is) VALUES (?1, ?2, 1, 1)",
    )?;
    let mut out = Picked::default();
    for game in games {
        let row: Option<(String, String)> = game_row
            .query_row([game], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((system, kind)) = row else {
            return Err(DeviceError::NotFound);
        };
        let held = let_go(tx, device, game)?;
        if !take {
            let before = rules.picks.get(game).copied();
            for statement in &mut forget {
                statement.execute(params![device, game])?;
            }
            // A «no» only where something else would take it, now or when its
            // system goes again.
            let rest = Rules {
                take_all: rules.take_all,
                followed: followed.clone(),
                ..Rules::default()
            };
            let kind = GameKind::parse(&kind);
            let everything = rest.goes(&system, game, kind, false).is_yes();
            let went = match before {
                Some(p) if !p.take => false,
                Some(p) if !p.as_is => true,
                _ => everything && !rules.system_says_no(&system),
            };
            out.games += usize::from(went);
            let refused = before.is_some_and(|p| !p.take);
            out.refused += usize::from(everything && !went && !refused);
            out.freed += usize::from(held && !went);
            // Nor when nobody knows yet whether a collection has it.
            if everything || (followed.may_take(game) && !matches!(kind, GameKind::Unknown)) {
                pick.execute(params![device, game, false])?;
            } else if before.is_some_and(|p| p.as_is)
                || there.query_row([device, game], |r| r.get(0))?
            {
                // It was there before the user chose it, and still is.
                as_is.execute([device, game])?;
            }
            continue;
        }
        out.games += 1;
        out.ids.push(game.clone());
        pick.execute(params![device, game, true])?;
        if !one && !answer.over_own && rules.has_own(game, &parts) {
            out.kept_own += 1;
            continue;
        }
        if answer.over_own {
            for item in rules.answered_items(game) {
                forget_item(tx, rules, device, game, item)?;
            }
        }
        for (part, take) in &answer.parts {
            put_rule(
                tx,
                rules,
                device,
                Of::Game(&system, game),
                part,
                Some(*take),
            )?;
        }
        for (item, take) in &answer.items {
            if is_mod(item) {
                let before = rules.items_of(game).map(|(other, _)| other);
                let said = answer.items.iter().map(|(other, _)| other.as_str());
                for other in before
                    .chain(said)
                    .filter(|o| *o == item || (*take && excludes(o, item)))
                {
                    unsay.execute([device, game, other])?;
                }
                if !take {
                    continue;
                }
            }
            item_row.execute(params![device, game, item, take])?;
        }
    }
    Ok(out)
}

/// Whose answer it is.
#[derive(Clone, Copy, Debug)]
pub(super) enum Of<'a> {
    Device,
    System(&'a str),
    /// Its system, and its id.
    Game(&'a str, &'a str),
}

/// Writes one answer, or deletes it when it says what is inherited.
pub(super) fn put_rule(
    tx: &Transaction<'_>,
    rules: &Rules,
    device: &str,
    of: Of<'_>,
    part: &ChoicePart,
    take: Option<Take>,
) -> Result<(), DeviceError> {
    // No system and no game are named "": what is over it says.
    let (inherited, system, game) = match of {
        Of::Device => (part.normal(), None, None),
        Of::System(system) => (resolve(rules, "", "", part).take, Some(system), None),
        Of::Game(system, id) => (resolve(rules, system, "", part).take, None, Some(id)),
    };
    let key = part.key();
    tx.prepare_cached(
        "DELETE FROM device_rules
         WHERE device_id = ?1 AND system_id IS ?2 AND game_id IS ?3 AND part = ?4",
    )?
    .execute(params![device, system, game, key])?;
    let Some(take) = take.filter(|t| *t != inherited) else {
        return Ok(());
    };
    let stored = take.stored(part).ok_or(DeviceError::BadChoice)?;
    tx.prepare_cached(
        "INSERT INTO device_rules (device_id, system_id, game_id, part, take)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?
    .execute(params![device, system, game, key, stored])?;
    Ok(())
}

/// Answers one part of the device, or of a game. The last word is the one
/// that counts: a «no» for a part of a game takes the place of what was said
/// of its single items, and an item that says the same as its part says
/// nothing. `None`: as inherited; of a game, its single items of that part
/// too are the caller's to forget.
pub fn set_rule(
    db: &mut LibraryDb,
    device: &str,
    game: Option<&str>,
    part: &ChoicePart,
    take: Option<Take>,
) -> Result<(), DeviceError> {
    if take.is_some_and(|t| t.stored(part).is_none()) {
        return Err(DeviceError::BadChoice);
    }
    let items = match game {
        Some(game) => items_of(db, device, game)?,
        None => Vec::new(),
    };
    let tx = db
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rules = rules_of(&tx, device)?;
    let system: Option<String> = match game {
        Some(id) => Some(
            tx.query_row("SELECT system_id FROM games WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or(DeviceError::NotFound)?,
        ),
        None => None,
    };
    let of = match (system.as_deref(), game) {
        (Some(system), Some(game)) => Of::Game(system, game),
        _ => Of::Device,
    };
    put_rule(&tx, &rules, device, of, part, take)?;
    if let (Some(game), Some(take)) = (game, take) {
        for i in items.iter().filter(|i| i.part == *part) {
            let said = rules.item_rule(game, &i.rel);
            if said.is_some_and(|s| take == Take::No || s == take.takes(i.newest)) {
                forget_item(&tx, &rules, device, game, &i.rel)?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

/// The id that is kept of `system`, however it is written: one that Coverly
/// knows, or the one of a game of the library.
fn known_system(conn: &Connection, system: &str) -> Result<String, DeviceError> {
    if let Some(known) = SystemDb::builtin().get(system) {
        return Ok(known.id.clone());
    }
    let of_a_game: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM games WHERE system_id = ?1)",
        [system],
        |r| r.get(0),
    )?;
    match of_a_game {
        true => Ok(system.to_string()),
        false => Err(DeviceError::BadChoice),
    }
}

/// Answers one part of every game of `system`. What the device says already is
/// not stored. `None`: as the device says.
pub fn set_system_rule(
    db: &mut LibraryDb,
    device: &str,
    system: &str,
    part: &ChoicePart,
    take: Option<Take>,
) -> Result<(), DeviceError> {
    if take.is_some_and(|t| t.stored(part).is_none()) {
        return Err(DeviceError::BadChoice);
    }
    let tx = db
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rules = rules_of(&tx, device)?;
    let system = known_system(&tx, system)?;
    put_rule(&tx, &rules, device, Of::System(&system), part, take)?;
    tx.commit()?;
    Ok(())
}

/// Whether the games of `system` go: only the ones that are chosen one by one
/// do with a «no». `true` takes the «no» away.
pub fn set_system_goes(
    db: &mut LibraryDb,
    device: &str,
    system: &str,
    goes: bool,
) -> Result<(), DeviceError> {
    let tx = db
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    // A device that is not there has no rules.
    rules_of(&tx, device)?;
    let system = known_system(&tx, system)?;
    tx.execute(
        "DELETE FROM device_rules
         WHERE device_id = ?1 AND system_id = ?2 AND game_id IS NULL AND part = ?3",
        [device, &system, GAMES],
    )?;
    if !goes {
        tx.execute(
            "INSERT INTO device_rules (device_id, system_id, part, take) VALUES (?1, ?2, ?3, 0)",
            [device, &system, GAMES],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Every answer of `system` is as the device says. Its games keep theirs.
pub fn forget_system(db: &LibraryDb, device: &str, system: &str) -> Result<(), DeviceError> {
    db.device(device)?;
    db.conn().execute(
        "DELETE FROM device_rules WHERE device_id = ?1 AND system_id = ?2",
        [device, system],
    )?;
    Ok(())
}

fn items_of(db: &LibraryDb, device: &str, game: &str) -> Result<Vec<Item>, DeviceError> {
    let device = db.device(device)?;
    let parts = game_parts(db, &device, Some(&[game.to_string()]))?.remove(game);
    Ok(parts.map(|p| p.items).unwrap_or_default())
}

/// Takes away what was said of one item, however its path was written.
pub(super) fn forget_item(
    tx: &Transaction<'_>,
    rules: &Rules,
    device: &str,
    game: &str,
    item: &str,
) -> Result<(), DeviceError> {
    let kept = (rules.items.get(game)).and_then(|items| items.get(&item_key(item)));
    if let Some((kept, _)) = kept {
        tx.prepare_cached(
            "DELETE FROM device_item_rules WHERE device_id = ?1 AND game_id = ?2 AND item = ?3",
        )?
        .execute([device, game, kept])?;
    }
    Ok(())
}

/// Answers one update, DLC or mod of a game. What its part says already is not
/// stored. `None`: as its part says. Of the mods with the same place there,
/// only the last one that is ticked goes.
pub fn set_item(
    db: &mut LibraryDb,
    device: &str,
    game: &str,
    item: &str,
    take: Option<bool>,
) -> Result<(), DeviceError> {
    let items = items_of(db, device, game)?;
    let tx = db
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rules = rules_of(&tx, device)?;
    forget_item(&tx, &rules, device, game, item)?;
    let system: Option<String> =
        (tx.query_row("SELECT system_id FROM games WHERE id = ?1", [game], |r| {
            r.get(0)
        }))
        .optional()?;
    if is_mod(item) {
        for (other, _) in rules
            .items_of(game)
            .filter(|(o, _)| take == Some(true) && excludes(o, item))
        {
            forget_item(&tx, &rules, device, game, other)?;
        }
    }
    // One that is not in the library has no part to say it.
    let known = items.iter().find(|i| item_key(&i.rel) == item_key(item));
    let part_says = (known.zip(system))
        .map(|(i, system)| resolve(&rules, &system, game, &i.part).take.takes(i.newest))
        .or(is_mod(item).then_some(false));
    if let Some(take) = take.filter(|t| Some(*t) != part_says) {
        tx.execute(
            "INSERT INTO device_item_rules (device_id, game_id, item, take) VALUES (?1, ?2, ?3, ?4)",
            params![device, game, item, take],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// The whole library goes, or only what is chosen.
pub fn take_all(db: &mut LibraryDb, device: &str, on: bool) -> Result<(), DeviceError> {
    say(
        db,
        "UPDATE devices SET take_all = ?2 WHERE id = ?1",
        device,
        on,
    )
}

/// Of several versions of a game, the one that is known to be compatible with
/// RetroAchievements goes, or the one that goes without this.
pub fn prefer_ra(db: &mut LibraryDb, device: &str, on: bool) -> Result<(), DeviceError> {
    let sql = "UPDATE devices SET prefer_ra = ?2 WHERE id = ?1";
    say(db, sql, device, on)
}

fn say(db: &mut LibraryDb, sql: &str, device: &str, on: bool) -> Result<(), DeviceError> {
    let n = db.conn_mut().execute(sql, params![device, on])?;
    match n {
        0 => Err(DeviceError::NotFound),
        _ => Ok(()),
    }
}

/// The games that are on both sides stay as they are until the user says
/// something of them. Only what is stored counts, which is of a complete
/// read, and no read takes a pick away: what the user decides of a game
/// that left the card needs it (V29).
pub(super) fn pick_what_is_there(tx: &Transaction<'_>, storage: &str) -> Result<(), DeviceError> {
    tx.execute(
        "INSERT OR IGNORE INTO device_picks (device_id, game_id, take, as_is)
         SELECT s.device_id, g.game_id, 1, 1
         FROM device_games g JOIN device_storages s ON s.id = g.storage_id
         WHERE s.id = ?1 AND g.game_id IS NOT NULL AND g.missing_since IS NULL
           AND g.relation IN ('same', 'other-format', 'other-version')",
        [storage],
    )?;
    Ok(())
}

/// The user says that a game of the device is another, or none: it was
/// never the one that was taken for being there.
pub(super) fn unpick_what_was_there(
    tx: &Transaction<'_>,
    device_game: &str,
    now: Option<&str>,
) -> Result<(), DeviceError> {
    tx.execute(
        "DELETE FROM device_picks WHERE as_is = 1
           AND device_id = (SELECT s.device_id FROM device_games g
                            JOIN device_storages s ON s.id = g.storage_id WHERE g.id = ?1)
           AND game_id = (SELECT game_id FROM device_games WHERE id = ?1)
           AND game_id IS NOT ?2",
        params![device_game, now],
    )?;
    Ok(())
}

/// The game `beside` of the library is not what the card has any more: `new`
/// came from there and takes its place. It is not chosen any more, and nothing
/// else takes it. One that goes beside, and one of which the user said
/// something since, stay as they are.
pub(super) fn leave_its_place(
    tx: &Transaction<'_>,
    device: &str,
    beside: &BesideGame,
    new: &str,
) -> Result<(), DeviceError> {
    let game = &*beside.game;
    let elsewhere: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM device_games g JOIN device_storages s ON s.id = g.storage_id
                        WHERE s.device_id = ?1 AND g.game_id = ?2 AND g.missing_since IS NULL)",
        [device, game],
        |r| r.get(0),
    )?;
    let now = pick_of(tx, device, game)?;
    if !elsewhere && now == beside.pick && !now.is_some_and(|p| p.beside) {
        tx.execute(
            "DELETE FROM device_picks WHERE device_id = ?1 AND game_id = ?2",
            [device, game],
        )?;
        // A «no» only where something may take it.
        tx.execute(
            "INSERT INTO device_picks (device_id, game_id, take, as_is)
             SELECT id, ?2, 0, 0 FROM devices WHERE id = ?1
               AND (take_all = 1
                    OR EXISTS (SELECT 1 FROM device_collections WHERE device_id = ?1))",
            [device, game],
        )?;
    }
    tx.execute(
        "INSERT OR IGNORE INTO device_picks (device_id, game_id, take, as_is) VALUES (?1, ?2, 1, 1)",
        [device, new],
    )?;
    Ok(())
}

/// Undoes [`leave_its_place`], unless the user chose it since.
pub(super) fn take_its_place_again(
    tx: &Transaction<'_>,
    device: &str,
    beside: &BesideGame,
) -> Result<(), DeviceError> {
    let game = &*beside.game;
    if pick_of(tx, device, game)?.is_some_and(|p| p.take) {
        return Ok(());
    }
    tx.execute(
        "DELETE FROM device_picks WHERE device_id = ?1 AND game_id = ?2",
        [device, game],
    )?;
    if let Some(pick) = beside.pick {
        tx.execute(
            "INSERT INTO device_picks (device_id, game_id, take, as_is, beside)
             SELECT ?1, id, ?3, ?4, ?5 FROM games WHERE id = ?2",
            params![device, game, pick.take, pick.as_is, pick.beside],
        )?;
    }
    Ok(())
}

fn pick_of(tx: &Transaction<'_>, device: &str, game: &str) -> Result<Option<Pick>, DeviceError> {
    let sql = "SELECT take, as_is, beside FROM device_picks WHERE device_id = ?1 AND game_id = ?2";
    let pick = tx.query_row(sql, [device, game], |r| {
        Ok(Pick {
            take: r.get(0)?,
            as_is: r.get(1)?,
            beside: r.get(2)?,
        })
    });
    Ok(pick.optional()?)
}
