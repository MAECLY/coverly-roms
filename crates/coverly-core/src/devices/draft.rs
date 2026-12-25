//! What goes with each game, for all or one by one (devices spec V48): the
//! games of the panel with what each one may bring, and what the user said
//! there, which is stored whole or not at all.

use std::collections::{HashMap, HashSet};

use rusqlite::{OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use super::choice::{
    item_goes, item_key, load_rules, pick_with, put_rule, resolve, rules_of, ChoicePart,
    GameAnswer, Goes, Picked, Resolved, Rules, Take,
};
use super::parts::{game_parts, Fit, Item};
use super::space::{going, Space, Wanted};
use super::view::{matching, whole, RowsQuery, Shown, Will};
use super::{ArtPlace, DeviceError};
use crate::library::LibraryDb;

/// The parts that the panel asks.
pub const ASKED: [ChoicePart; 3] = [ChoicePart::Updates, ChoicePart::Dlc, ChoicePart::Art];

/// An update or a DLC that may go, and whether it does as things are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChoiceItem {
    #[serde(flatten)]
    pub item: Item,
    pub take: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChoiceGame {
    pub id: String,
    pub title: String,
    pub system_id: String,
    /// Of the game itself; 0 when it is on the device.
    pub bytes: u64,
    pub there: bool,
    pub goes: Goes,
    /// It was answered apart, on one of [`ASKED`] or on an item.
    pub own: bool,
    pub art: Take,
    /// The covers of it in the library; 0 when it is on the device, which
    /// gets none.
    pub art_bytes: u64,
    /// The ones that may go. What the device has already is not one.
    pub items: Vec<ChoiceItem>,
    /// The ones that stay in the library, and why.
    pub stays: Vec<Item>,
    /// Which of its updates is the newest is known.
    pub sure_newest: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub games: Vec<ChoiceGame>,
    /// Of the ones that were asked for, how many are of a system that the
    /// device does not take.
    pub off: usize,
    /// What the device says of [`ASKED`].
    pub normal: Vec<(ChoicePart, Resolved)>,
    pub art_place: Option<ArtPlace>,
}

/// The games that a panel is of.
#[derive(Clone, Copy, Debug)]
pub enum Which<'a> {
    Games(&'a [String]),
    /// Every one of a filter, as the user saw it.
    Filter(Shown<'a>),
}

/// What the user said in the panel.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Draft {
    /// The ones that are taken; a game left out is not here.
    pub games: Vec<String>,
    /// What goes with them. The ones answered apart before keep theirs.
    pub all: Vec<(ChoicePart, Take)>,
    /// What was said of one alone. It takes the place of what was said of
    /// it before.
    pub own: Vec<(String, GameAnswer)>,
    /// `all` is what the device says from now on.
    pub next: bool,
    /// Only what goes with them is answered: one that a collection or the
    /// whole library takes is not chosen by hand.
    pub keep: bool,
}

/// One game of the library on a device, for its sheet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GameOn {
    /// `None`: the device does not take its system.
    pub goes: Option<Goes>,
    pub will: Will,
    pub there: bool,
    /// The collection that takes it.
    pub collection: Option<String>,
    /// Something of it was answered apart: it can go back to what the
    /// device says.
    pub own: bool,
    /// An update or a DLC without its game: it goes whole, or not at all.
    pub alone: bool,
    /// Of [`ASKED`].
    pub parts: Vec<(ChoicePart, Resolved)>,
    /// All its updates and DLC, also the ones that are there or stay in
    /// the library.
    pub items: Vec<ChoiceItem>,
    /// Answered by themselves, and no longer in the library.
    pub gone: Vec<String>,
    pub art_place: Option<ArtPlace>,
}

/// `game` on a device: whether it goes, why, and what goes with it.
pub fn on_device(
    db: &LibraryDb,
    device_id: &str,
    offline: &HashSet<String>,
    base: &RowsQuery,
    game: &str,
) -> Result<GameOn, DeviceError> {
    let device = db.device(device_id)?;
    let _snapshot = db.conn().unchecked_transaction()?;
    let system: String = (db.conn())
        .query_row("SELECT system_id FROM games WHERE id = ?1", [game], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or(DeviceError::ChoiceChanged)?;
    let rows = matching(db, &device, offline, &whole(base))?.rows;
    let row = (rows.into_iter()).find(|r| r.library.as_ref().is_some_and(|l| l.id == game));
    let rules = load_rules(db, device_id)?;
    let parts = game_parts(db, &device, Some(&[game.to_string()]))?.remove(game);
    let alone = parts.as_ref().is_some_and(|p| p.alone);
    let items: Vec<ChoiceItem> = (parts.into_iter().flat_map(|p| p.items))
        .map(|item| ChoiceItem {
            take: item_goes(&rules, &system, game, &item.part, &item.rel, item.newest),
            item,
        })
        .collect();
    let here: HashSet<String> = items.iter().map(|i| item_key(&i.item.rel)).collect();
    let mut gone: Vec<String> = (rules.items_of(game))
        .filter(|(rel, _)| !here.contains(&item_key(rel)))
        .map(|(rel, _)| rel.to_string())
        .collect();
    gone.sort();
    Ok(GameOn {
        goes: row.as_ref().map(|r| r.goes),
        will: row.as_ref().map_or(Will::Nothing, |r| r.will),
        there: row.as_ref().is_some_and(|r| r.device.is_some()),
        collection: row.and_then(|r| r.collection),
        own: rules.is_exception(game),
        alone,
        parts: ASKED
            .map(|p| (p.clone(), resolve(&rules, &system, game, &p)))
            .into(),
        items,
        gone,
        art_place: device.storages.first().and_then(|s| s.art_place),
    })
}

/// The games of the panel, in the order of the table. Of `base`, only what
/// is not in the database counts.
pub fn choice(
    db: &LibraryDb,
    device_id: &str,
    offline: &HashSet<String>,
    base: &RowsQuery,
    which: Which<'_>,
) -> Result<Choice, DeviceError> {
    let device = db.device(device_id)?;
    let _snapshot = db.conn().unchecked_transaction()?;
    let (rows, off) = match which {
        Which::Filter(shown) => {
            let found = matching(db, &device, offline, shown.query)?;
            if found.stamp != shown.stamp {
                return Err(DeviceError::ChoiceChanged);
            }
            let except: HashSet<&str> = shown.except.iter().map(String::as_str).collect();
            let left = |id: &str| except.contains(id);
            let rows = (found.rows.into_iter())
                .filter(|r| !r.alone)
                .filter(|r| r.library.as_ref().is_some_and(|l| !left(&l.id)));
            (rows.collect::<Vec<_>>(), 0)
        }
        Which::Games(games) => {
            let mut is_there = (db.conn()).prepare_cached("SELECT 1 FROM games WHERE id = ?1")?;
            for id in games {
                if !is_there.exists([id])? {
                    return Err(DeviceError::ChoiceChanged);
                }
            }
            let ids: HashSet<&str> = games.iter().map(String::as_str).collect();
            let mut rows = matching(db, &device, offline, &whole(base))?.rows;
            rows.retain(|r| r.library.as_ref().is_some_and(|l| ids.contains(&*l.id)));
            let off = ids.len() - rows.len();
            (rows, off)
        }
    };
    let rules = load_rules(db, device_id)?;
    let mut parts = game_parts(db, &device, None)?;
    // Without parts: only the game and its covers.
    let wanted: Vec<Wanted> = (rows.iter())
        .filter(|r| r.device.is_none())
        .filter_map(|r| {
            Some(Wanted {
                game: &r.library.as_ref()?.id,
                system: &r.system_id,
                lacks: None,
                unsure: false,
            })
        })
        .collect();
    let sizes: HashMap<String, (u64, u64)> =
        (going(db.conn(), &Rules::default(), &HashMap::new(), &wanted)?.into_iter())
            .map(|g| {
                (
                    g.game,
                    (g.files.iter().map(|(_, n)| n).sum(), g.image_bytes),
                )
            })
            .collect();
    let mut games = Vec::with_capacity(rows.len());
    for r in &rows {
        let Some(lib) = &r.library else { continue };
        let (id, system) = (&*lib.id, &*r.system_id);
        let there = r.device.is_some();
        let (mut bytes, art_bytes) = sizes.get(id).copied().unwrap_or_default();
        let own = parts.remove(id);
        let sure_newest = own.as_ref().is_none_or(|p| p.sure_newest);
        let alone = own.as_ref().is_some_and(|p| p.alone);
        let (mut items, mut stays) = (Vec::new(), Vec::new());
        for item in own.into_iter().flat_map(|p| p.items) {
            match item.fit {
                _ if there && item.on_device != Some(false) => {}
                // It is all there is of it: it goes, or nothing does.
                Fit::Goes if alone => bytes += item.bytes,
                Fit::Goes => items.push(ChoiceItem {
                    take: item_goes(&rules, system, id, &item.part, &item.rel, item.newest),
                    item,
                }),
                _ => stays.push(item),
            }
        }
        games.push(ChoiceGame {
            id: id.into(),
            title: lib.title.clone(),
            system_id: system.into(),
            bytes,
            there,
            goes: r.goes,
            own: rules.has_own(id, &ASKED),
            art: resolve(&rules, system, id, &ChoicePart::Art).take,
            art_bytes,
            items,
            stays,
            sure_newest,
        });
    }
    Ok(Choice {
        games,
        off,
        // No system and no game are named "": what the device says.
        normal: ASKED
            .map(|p| (p.clone(), resolve(&rules, "", "", &p)))
            .into(),
        art_place: device.storages.first().and_then(|s| s.art_place),
    })
}

/// Stores it, all or nothing.
pub fn take_draft(
    db: &LibraryDb,
    device_id: &str,
    base: &RowsQuery,
    draft: &Draft,
) -> Result<Picked, DeviceError> {
    db.device(device_id)?;
    let tx = Transaction::new_unchecked(db.conn(), TransactionBehavior::Immediate)?;
    let out = apply(&tx, device_id, base, draft)?;
    tx.commit()?;
    Ok(out)
}

/// The space that everything would take with it. Nothing is stored: it is
/// worked out as if it were, by the same way, and taken back.
pub fn draft_space(
    db: &LibraryDb,
    device_id: &str,
    offline: &HashSet<String>,
    base: &RowsQuery,
    draft: &Draft,
) -> Result<Space, DeviceError> {
    let device = db.device(device_id)?;
    let tx = Transaction::new_unchecked(db.conn(), TransactionBehavior::Immediate)?;
    apply(&tx, device_id, base, draft)?;
    let space = matching(db, &device, offline, &whole(base))?.space;
    tx.rollback()?;
    Ok(space)
}

fn apply(
    tx: &Transaction<'_>,
    device: &str,
    base: &RowsQuery,
    draft: &Draft,
) -> Result<Picked, DeviceError> {
    let taken: HashSet<&str> = draft.games.iter().map(String::as_str).collect();
    let apart: HashMap<&str, &GameAnswer> = draft.own.iter().map(|(id, a)| (&**id, a)).collect();
    if apart.keys().any(|id| !taken.contains(id)) {
        return Err(DeviceError::BadChoice);
    }
    if draft.next {
        let rules = rules_of(tx, device)?;
        for (part, take) in &draft.all {
            put_rule(tx, &rules, device, None, part, Some(*take))?;
        }
    }
    let rules = rules_of(tx, device)?;
    let pick = |games: &[String], answer: &GameAnswer| {
        let done = pick_with(tx, &rules, device, games, true, answer, &base.followed);
        done.map_err(|e| match e {
            DeviceError::NotFound => DeviceError::ChoiceChanged,
            e => e,
        })
    };
    let rest: Vec<String> = (draft.games.iter())
        .filter(|id| !apart.contains_key(id.as_str()))
        .cloned()
        .collect();
    // An answer for one alone is over its own, and this one is for all.
    let kept = matches!(&rest[..], [one] if rules.has_own(one, &ASKED));
    let all = GameAnswer {
        parts: if kept { Vec::new() } else { draft.all.clone() },
        ..GameAnswer::default()
    };
    let mut out = pick(&rest, &all)?;
    out.kept_own += usize::from(kept);
    let mut system_of = tx.prepare_cached("SELECT system_id FROM games WHERE id = ?1")?;
    for (id, answer) in &draft.own {
        let system: String = (system_of.query_row([id], |r| r.get(0)))
            .optional()?
            .ok_or(DeviceError::ChoiceChanged)?;
        for part in &ASKED {
            put_rule(tx, &rules, device, Some((&system, id)), part, None)?;
        }
        let answer = GameAnswer {
            over_own: true,
            ..answer.clone()
        };
        let one = pick(std::slice::from_ref(id), &answer)?;
        out.games += one.games;
        out.ids.extend(one.ids);
    }
    if draft.keep {
        let mut forget =
            tx.prepare_cached("DELETE FROM device_picks WHERE device_id = ?1 AND game_id = ?2")?;
        for id in draft.games.iter().filter(|id| !rules.is_picked(id)) {
            forget.execute([device, id])?;
        }
    }
    Ok(out)
}
