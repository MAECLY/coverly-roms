//! What goes with each game, for all or one by one (devices spec V48): the
//! games of the panel with what each one may bring, and what the user said
//! there, which is stored whole or not at all.

use std::collections::{BTreeSet, HashMap, HashSet};

use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use super::choice::{
    forget_item, item_goes, item_key, load_rules, pick_with, put_rule, resolve, rules_of,
    ChoicePart, GameAnswer, Goes, Of, Picked, Resolved, Rules, Take,
};
use super::held::held_rows;
use super::mods::{is_mod, Mods};
use super::parts::{game_parts, Fit, Item};
use super::space::{going, Space, Wanted};
use super::view::{left_there, matching, whole, DeviceRow, RowsQuery, Shown, Status, Will};
use super::{ArtPlace, Device, DeviceError};
use crate::library::snapshot::GameKind;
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
    /// What the systems of these games say of [`ASKED`], where they do.
    pub systems: Vec<(String, Vec<(ChoicePart, Take)>)>,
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

/// The space with a draft, and what its answer for all would change beyond
/// it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DraftSpace {
    #[serde(flatten)]
    pub space: Space,
    /// The games that go already, are not in the draft, and would change if
    /// the device said it from now on: they have no answer of their own.
    pub others: usize,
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
    /// It does not go as far as it is known: a collection may take it, and
    /// the disk that says so was not looked at or is away.
    pub unsure: bool,
    /// Another version or copy of it goes, or is there, instead.
    pub instead: Option<String>,
    /// When it was seen that the user had removed it there, or `instead`.
    pub held_since: Option<i64>,
    /// Something of it was answered apart: it can go back to what the
    /// device says.
    pub own: bool,
    pub system_id: String,
    /// Its system has an answer of its own: it goes back to that one.
    pub system_says: bool,
    /// An update or a DLC without its game: it goes whole, or not at all.
    pub alone: bool,
    /// Of [`ASKED`].
    pub parts: Vec<(ChoicePart, Resolved)>,
    /// All its updates, DLC and mods, also the ones that are there or stay in
    /// the library.
    pub items: Vec<ChoiceItem>,
    /// Answered by themselves, and no longer in the library.
    pub gone: Vec<String>,
    /// It has mods, in a location that is not connected: `items` has none.
    pub mods_away: bool,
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
    let kind: String =
        (db.conn()).query_row("SELECT kind FROM games WHERE id = ?1", [game], |r| r.get(0))?;
    let row = (rows.into_iter()).find(|r| r.library.as_ref().is_some_and(|l| l.id == game));
    let rules = load_rules(db, device_id)?.with_members(base.followed.clone());
    let there = row.as_ref().is_some_and(|r| r.device.is_some());
    let may_go = rules.may_go(&system, game, GameKind::parse(&kind), there);
    let mut parts = game_parts(db, &device, Some(&[game.to_string()]))?;
    let connected = |id: &str| {
        base.versions
            .root(id)
            .filter(|_| !offline.contains(id))
            .cloned()
    };
    let mods = Mods::of(db, &device, [game], connected)?;
    let mods_away = mods.away.contains(game);
    mods.join(&mut parts);
    let parts = parts.remove(game);
    let alone = parts.as_ref().is_some_and(|p| p.alone);
    let as_is = row.as_ref().filter(|r| r.goes == Goes::AsIs);
    // One that stays as it was gets a mod only if it is the same game.
    let not_same = match as_is.map(|r| r.status) {
        None | Some(Status::Same) => false,
        Some(Status::OtherFormat) => !left_there(db.conn(), device_id)?.contains(game),
        Some(_) => true,
    };
    let items: Vec<ChoiceItem> = (parts.into_iter().flat_map(|p| p.items))
        .map(|mut item| {
            let goes = item.fit == Fit::Goes && item.on_device != Some(true);
            if not_same && goes && item.part == ChoicePart::Mods {
                item.fit = Fit::NotSame;
            }
            ChoiceItem {
                take: item_goes(&rules, &system, game, &item.part, &item.rel, item.newest),
                item,
            }
        })
        .collect();
    let here: HashSet<String> = items.iter().map(|i| item_key(&i.item.rel)).collect();
    let mut gone: Vec<String> = (rules.items_of(game))
        .filter(|(rel, _)| !here.contains(&item_key(rel)) && !(mods_away && is_mod(rel)))
        .map(|(rel, _)| rel.to_string())
        .collect();
    gone.sort();
    Ok(GameOn {
        goes: row.as_ref().map(|r| r.goes),
        will: row.as_ref().map_or(Will::Nothing, |r| r.will),
        there,
        // A demo may go with its game.
        unsure: may_go && row.as_ref().is_some_and(|r| r.goes == Goes::No),
        instead: row.as_ref().and_then(|r| r.instead.clone()),
        held_since: row.as_ref().and_then(|r| r.held_since),
        collection: row.and_then(|r| r.collection),
        own: rules.is_exception(game),
        system_says: rules.system_says(&system),
        alone,
        parts: ASKED
            .map(|p| (p.clone(), resolve(&rules, &system, game, &p)))
            .into(),
        items,
        gone,
        mods_away,
        system_id: system,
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
                .filter(|r| shown.query.takes(r))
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
    let of: BTreeSet<&str> = games.iter().map(|g| &*g.system_id).collect();
    let systems = (of.into_iter())
        .map(|s| {
            let mut says = rules.parts_of_system(s);
            says.retain(|(p, _)| ASKED.contains(p));
            (s.to_string(), says)
        })
        .filter(|(_, says)| !says.is_empty())
        .collect();
    Ok(Choice {
        games,
        off,
        systems,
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
    let device = db.device(device_id)?;
    let tx = Transaction::new_unchecked(db.conn(), TransactionBehavior::Immediate)?;
    let out = apply(db, &tx, &device, base, draft)?;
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
) -> Result<DraftSpace, DeviceError> {
    let device = db.device(device_id)?;
    let tx = Transaction::new_unchecked(db.conn(), TransactionBehavior::Immediate)?;
    let before = rules_of(&tx, device_id)?;
    apply(db, &tx, &device, base, draft)?;
    let now = matching(db, &device, offline, &whole(base))?;
    let others = others(db, &device, &before, draft, &now.rows)?;
    tx.rollback()?;
    Ok(DraftSpace {
        space: now.space,
        others,
    })
}

/// [`DraftSpace::others`], by comparing what goes with each one.
fn others(
    db: &LibraryDb,
    device: &Device,
    before: &Rules,
    draft: &Draft,
    rows: &[DeviceRow],
) -> Result<usize, DeviceError> {
    if draft.all.is_empty() {
        return Ok(0);
    }
    let then = before.clone().with_device(&draft.all);
    let mine: HashSet<&str> = draft.games.iter().map(String::as_str).collect();
    let going_there = |r: &&DeviceRow| {
        matches!(r.goes, Goes::Picked | Goes::Collection | Goes::Everything)
            && !r.alone
            && r.instead.is_none()
            && (r.library.as_ref()).is_some_and(|l| !mine.contains(&*l.id))
    };
    let parts = game_parts(db, device, None)?;
    let mut changed = 0;
    let mut covers: Vec<Wanted> = Vec::new();
    let on_card = device.storages.first().and_then(|s| s.art_place) == Some(ArtPlace::Card);
    for r in rows.iter().filter(going_there) {
        let Some(lib) = &r.library else { continue };
        let (id, system, there) = (&*lib.id, &*r.system_id, r.device.is_some());
        let mut items = parts.get(id).into_iter().flat_map(|p| &p.items);
        let other = |i: &Item| {
            let takes = |rules| item_goes(rules, system, id, &i.part, &i.rel, i.newest);
            i.fit == Fit::Goes
                && !(there && i.on_device != Some(false))
                && takes(before) != takes(&then)
        };
        let art = |rules| resolve(rules, system, id, &ChoicePart::Art).take;
        if items.any(other) {
            changed += 1;
        } else if on_card && !there && art(before) != art(&then) {
            covers.push(Wanted {
                game: id,
                system,
                lacks: None,
                unsure: false,
            });
        }
    }
    let covers = going(db.conn(), &Rules::default(), &HashMap::new(), &covers)?;
    Ok(changed + covers.iter().filter(|g| g.image_bytes > 0).count())
}

fn apply(
    db: &LibraryDb,
    tx: &Transaction<'_>,
    device: &Device,
    base: &RowsQuery,
    draft: &Draft,
) -> Result<Picked, DeviceError> {
    let taken: HashSet<&str> = draft.games.iter().map(String::as_str).collect();
    let apart: HashMap<&str, &GameAnswer> = draft.own.iter().map(|(id, a)| (&**id, a)).collect();
    if apart.keys().any(|id| !taken.contains(id)) {
        return Err(DeviceError::BadChoice);
    }
    let device_id = &*device.id;
    let before = rules_of(tx, device_id)?;
    let held = held_rows(tx, device_id)?;
    if draft.next {
        for (part, take) in &draft.all {
            put_rule(tx, &before, device_id, Of::Device, part, Some(*take))?;
        }
    }
    let rules = rules_of(tx, device_id)?;
    let mut system_of = tx.prepare_cached("SELECT system_id FROM games WHERE id = ?1")?;
    let mut system = |id: &str| -> Result<String, DeviceError> {
        (system_of.query_row([id], |r| r.get(0)).optional()?).ok_or(DeviceError::ChoiceChanged)
    };
    let pick = |games: &[String], answer: &GameAnswer| {
        let done = pick_with(tx, &rules, device_id, games, true, answer, &base.followed);
        done.map_err(|e| match e {
            DeviceError::NotFound => DeviceError::ChoiceChanged,
            e => e,
        })
    };
    // One with its own answer, on whatever part, was shown as it is.
    let (kept, rest): (Vec<String>, Vec<String>) = (draft.games.iter())
        .filter(|id| !apart.contains_key(id.as_str()))
        .cloned()
        .partition(|id| before.has_own(id, &ASKED));
    let all = GameAnswer {
        parts: draft.all.clone(),
        ..GameAnswer::default()
    };
    let mut out = pick(&rest, &all)?;
    let as_shown = pick(&kept, &GameAnswer::default())?;
    out.games += as_shown.games;
    out.ids.extend(as_shown.ids);
    out.kept_own = kept.len();
    for id in kept.iter().filter(|_| draft.next) {
        // What it took from the device is said of it now.
        let system = system(id)?;
        for (part, _) in (draft.all.iter()).filter(|(part, _)| !before.says_part(id, part)) {
            let was = resolve(&before, &system, id, part).take;
            put_rule(
                tx,
                &rules,
                device_id,
                Of::Game(&system, id),
                part,
                Some(was),
            )?;
        }
    }
    let own: Vec<String> = draft.own.iter().map(|(id, _)| id.clone()).collect();
    let parts = match own.len() {
        0 => HashMap::new(),
        // Each game is looked for among these.
        1..=100 => game_parts(db, device, Some(&own))?,
        _ => game_parts(db, device, None)?,
    };
    let mut is_there = tx.prepare_cached(
        "SELECT 1 FROM device_games g JOIN device_storages s ON s.id = g.storage_id
          WHERE s.device_id = ?1 AND g.game_id = ?2 AND g.missing_since IS NULL",
    )?;
    for (id, answer) in &draft.own {
        let system = system(id)?;
        for (part, _) in &answer.parts {
            put_rule(tx, &rules, device_id, Of::Game(&system, id), part, None)?;
        }
        // Only of what the panel showed: what is on the device, or is not in
        // the library now, keeps what was said of it.
        let there = is_there.exists([device_id, id])?;
        let shown = (parts.get(id).into_iter().flat_map(|p| &p.items))
            .filter(|i| i.fit == Fit::Goes && !(there && i.on_device != Some(false)));
        for item in shown {
            forget_item(tx, &rules, device_id, id, &item.rel)?;
        }
        let answer = GameAnswer {
            over_own: false,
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
            forget.execute([device_id, id])?;
        }
        // Nor is one that was removed there asked for again.
        let mut hold =
            tx.prepare_cached("INSERT OR IGNORE INTO device_held VALUES (?1, ?2, ?3)")?;
        for (storage, id, since) in held.iter().filter(|(_, id, _)| taken.contains(&**id)) {
            hold.execute(params![storage, id, since])?;
        }
    }
    Ok(out)
}
