//! What a device and the library do not agree on, what may be done with each
//! thing, and a preview of both directions (devices spec §9.2). The first
//! answer never changes anything, and nothing is deleted on one side for not
//! being on the other.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use rusqlite::{Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use super::bring::{plan_bring, BringPlan, BringQuery, NotBrought};
use super::choice::{pick_in, GameAnswer};
use super::copy::CopyReport;
use super::facts::stamp;
use super::follow::Followed;
use super::plan::{plan_sync, with_other_cover, DevicePlan, PlanQuery};
use super::view::{
    decide_one, matching, whole, Both as MayBoth, Decision, DeviceRow, Status, Will,
};
use super::{Device, DeviceError};
use crate::library::LibraryDb;

macro_rules! words {
    ($(#[$about:meta])* $name:ident { $($(#[$of:meta])* $variant:ident = $word:literal,)* }) => {
        $(#[$about])*
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(rename_all = "kebab-case")]
        pub enum $name { $($(#[$of])* $variant,)* }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant,)*];

            pub fn as_str(self) -> &'static str {
                match self { $($name::$variant => $word,)* }
            }

            pub fn parse(s: &str) -> Option<$name> {
                $name::ALL.iter().copied().find(|v| v.as_str() == s)
            }
        }
    };
}

words! {
    /// What both sides do not agree on.
    Conflict {
        OnlyDevice = "only-device",
        WasInLibrary = "was-in-library",
        Changed = "changed",
        ChangedBoth = "changed-both",
        OtherVersion = "other-version",
        OtherFormat = "other-format",
        /// The one of the card seems cut.
        Incomplete = "incomplete",
        /// The user removed it on the console.
        GoneFromDevice = "gone-from-device",
        Unsure = "unsure",
        /// It is only on the card, and the library has another one with its name.
        NameTaken = "name-taken",
    }
}

words! {
    /// What the user may say of one. `Leave` is what is done without an answer.
    Answer {
        Leave = "leave",
        Bring = "bring",
        BringOtherName = "bring-other-name",
        /// The library's takes its place on the card. It has its own preview.
        PutBack = "put-back",
        /// The one of the card stays there as it is.
        KeepTheirs = "keep-theirs",
        /// Both on the card.
        Both = "both",
        /// It leaves the card. It has its own preview.
        Remove = "remove",
        CopyAgain = "copy-again",
        StopPicking = "stop-picking",
        /// The user says which game it is.
        Pair = "pair",
    }
}

/// Whether a game of the card can come, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MayCome {
    Yes,
    /// Only with another name.
    OtherName,
    No(NotBrought),
}

/// A thing to answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Shown {
    /// Of the game of the card; of one that is gone, of the library.
    pub id: String,
    /// Of its game of the library.
    pub library: Option<String>,
    pub title: String,
    pub system: String,
    pub conflict: Conflict,
    /// The first one is always [`Answer::Leave`].
    pub offers: Vec<Answer>,
    /// The one that counts now.
    pub answer: Answer,
    /// Why it cannot come, when it could be expected to.
    pub not_brought: Option<NotBrought>,
}

/// What the user said. The one of a game counts more than the one of its kind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answers {
    pub of_kind: BTreeMap<Conflict, Answer>,
    /// By [`Shown::id`].
    pub of_game: HashMap<String, Answer>,
    /// The games that were on screen under each kind when it was answered.
    /// One that appears later, or that is of another kind now, has no answer.
    /// `None`: all there are.
    pub seen: Option<BTreeMap<Conflict, HashSet<String>>>,
}

impl Answers {
    /// The answer of its kind was said of `s` too.
    pub fn was_seen(&self, s: &Shown) -> bool {
        (self.seen.as_ref())
            .is_none_or(|seen| (seen.get(&s.conflict)).is_some_and(|ids| ids.contains(&s.id)))
    }
}

/// What the answers come to, by games of the card or of the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Resolved {
    /// Of the card.
    pub bring: Vec<String>,
    pub other_name: HashSet<String>,
    pub also_incomplete: HashSet<String>,
    /// Of the library.
    pub copy_again: Vec<String>,
    pub stop_picking: Vec<String>,
    pub keep_theirs: Vec<String>,
    pub both: Vec<String>,
    /// Of the card. These have their own preview, and nothing here does them.
    pub change: Vec<String>,
    pub remove: Vec<String>,
    pub pair: Vec<String>,
}

impl Resolved {
    /// Whether [`keep_answers`] has something to keep.
    fn are_kept(&self) -> bool {
        let all = [
            &self.copy_again,
            &self.stop_picking,
            &self.keep_theirs,
            &self.both,
        ];
        all.iter().any(|games| !games.is_empty())
    }
}

fn conflict_of(row: &DeviceRow) -> Option<Conflict> {
    let Some(there) = &row.device else {
        return (row.will == Will::Held && row.library.is_some())
            .then_some(Conflict::GoneFromDevice);
    };
    match row.status {
        Status::Incomplete if there.incomplete => Some(Conflict::Incomplete),
        Status::OnlyDevice if row.was_in_library => Some(Conflict::WasInLibrary),
        Status::OnlyDevice => Some(Conflict::OnlyDevice),
        Status::Changed if row.changed_both => Some(Conflict::ChangedBoth),
        Status::Changed => Some(Conflict::Changed),
        Status::OtherVersion => Some(Conflict::OtherVersion),
        Status::OtherFormat => Some(Conflict::OtherFormat),
        Status::Unsure => Some(Conflict::Unsure),
        _ => None,
    }
}

/// What may be answered of `row`. The first one changes nothing.
pub fn offered(conflict: Conflict, row: &DeviceRow, may: &MayCome) -> Vec<Answer> {
    let mut out = vec![Answer::Leave];
    let bring = match may {
        MayCome::Yes => Some(Answer::Bring),
        MayCome::OtherName => Some(Answer::BringOtherName),
        MayCome::No(_) => None,
    };
    let replaces = (row.library.as_ref()).is_some_and(|l| !l.incomplete) && !row.library_offline;
    // One that nobody chose stays as it is already.
    let decides = row.will == Will::Decide && row.both.is_some();
    let beside = decides && row.both == Some(MayBoth::Yes);
    match conflict {
        Conflict::OnlyDevice | Conflict::NameTaken | Conflict::Incomplete => out.extend(bring),
        Conflict::WasInLibrary => {
            out.extend(bring);
            out.push(Answer::Remove);
        }
        Conflict::Changed | Conflict::ChangedBoth => {
            // Its name is not said to be free: the library's has it, as a rule.
            out.extend(bring.map(|_| Answer::BringOtherName));
            out.extend(replaces.then_some(Answer::PutBack));
            out.extend(decides.then_some(Answer::KeepTheirs));
        }
        Conflict::OtherVersion | Conflict::OtherFormat => {
            out.extend(bring.filter(|_| conflict == Conflict::OtherVersion));
            out.extend(replaces.then_some(Answer::PutBack));
            out.extend(decides.then_some(Answer::KeepTheirs));
            out.extend(beside.then_some(Answer::Both));
        }
        Conflict::GoneFromDevice => out.extend([Answer::CopyAgain, Answer::StopPicking]),
        Conflict::Unsure => out.push(Answer::Pair),
    }
    out
}

/// What the answers `a` come to for what was `shown`, in any order. One that
/// is said of a game and not offered for it is an error, and not «leave it».
/// One of a kind is for the games that offer it, and the others stay; it is an
/// error when none of them does.
pub fn resolve_answers(shown: &mut [Shown], a: &Answers) -> Result<Resolved, DeviceError> {
    let ids: HashSet<&str> = shown.iter().map(|s| &*s.id).collect();
    if let Some(id) = a.of_game.keys().find(|id| !ids.contains(&***id)) {
        return Err(DeviceError::NotOffered { game: id.clone() });
    }
    let was_seen = |s: &Shown| a.was_seen(s);
    for (kind, answer) in &a.of_kind {
        let mut all = (shown.iter()).filter(|s| s.conflict == *kind && was_seen(s));
        let Some(first) = all.next() else {
            continue;
        };
        if !first.offers.contains(answer) && !all.any(|s| s.offers.contains(answer)) {
            return Err(DeviceError::NotOffered {
                game: first.title.clone(),
            });
        }
    }
    let mut out = Resolved::default();
    for s in shown {
        s.answer = match (a.of_game.get(&s.id), a.of_kind.get(&s.conflict)) {
            (Some(said), _) if s.offers.contains(said) => *said,
            (Some(_), _) => {
                return Err(DeviceError::NotOffered {
                    game: s.title.clone(),
                })
            }
            (None, Some(said)) if was_seen(s) && s.offers.contains(said) => *said,
            _ => Answer::Leave,
        };
        let (id, library) = (s.id.clone(), s.library.clone());
        match s.answer {
            Answer::Leave => {}
            Answer::Bring | Answer::BringOtherName => {
                if s.answer == Answer::BringOtherName {
                    out.other_name.insert(id.clone());
                }
                if s.conflict == Conflict::Incomplete {
                    out.also_incomplete.insert(id.clone());
                }
                out.bring.push(id);
            }
            Answer::PutBack => out.change.push(id),
            Answer::Remove => out.remove.push(id),
            Answer::Pair => out.pair.push(id),
            Answer::KeepTheirs => out.keep_theirs.extend(library),
            Answer::Both => out.both.extend(library),
            Answer::CopyAgain => out.copy_again.extend(library),
            Answer::StopPicking => out.stop_picking.extend(library),
        }
    }
    Ok(out)
}

/// What both plans need to know besides the database.
pub struct BothQuery<'a> {
    pub copy: PlanQuery<'a>,
    pub bring: BringQuery<'a>,
}

/// What would be copied to the device, and then what would be brought.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BothPlan {
    pub copy: DevicePlan,
    pub bring: BringPlan,
    pub conflicts: Vec<Shown>,
    /// What the answers come to.
    pub answers: Resolved,
    /// Games whose cover there is not one that Coverly left. They stay.
    pub other_covers: usize,
    /// Changes when one of the plans, what is asked or what was answered does.
    pub stamp: String,
}

/// What both directions would do with the answers `a`. It writes nothing in
/// the library: the answers are in tables of this connection, and only until
/// the plans are made. What
/// `q.bring` says of single games does not count.
pub fn plan_both(
    db: &LibraryDb,
    device: &Device,
    card: &Path,
    a: &Answers,
    q: &BothQuery,
) -> Result<BothPlan, DeviceError> {
    let tx = Transaction::new_unchecked(db.conn(), TransactionBehavior::Deferred)?;
    let offline: HashSet<String> = (tx.prepare_cached("SELECT id FROM roots")?)
        .query_map([], |r| r.get::<_, String>(0))?
        .filter(|id| !id.as_ref().is_ok_and(|id| q.copy.roots.contains_key(id)))
        .collect::<rusqlite::Result<_>>()?;
    let mut base = whole(q.copy.base);
    base.versions = base.versions.at(q.copy.roots);
    let rows = matching(db, device, &offline, &base)?.rows;
    let found: Vec<(Conflict, &DeviceRow)> = (rows.iter())
        .filter_map(|r| Some((conflict_of(r)?, r)))
        .collect();

    // How each one could come, if all of it was asked for.
    let comes = |c: Conflict| {
        !matches!(
            c,
            Conflict::GoneFromDevice | Conflict::Unsure | Conflict::OtherFormat
        )
    };
    let asked: Vec<String> = (found.iter())
        .filter(|(c, _)| comes(*c))
        .filter_map(|(_, r)| Some(r.device.as_ref()?.id.clone()))
        .collect();
    let all: HashSet<String> = asked.iter().cloned().collect();
    let probe = plan_bring(
        db,
        device,
        card,
        &asked,
        &BringQuery {
            also_incomplete: &all,
            other_name: &all,
            ..q.bring
        },
    )?;
    let may: HashMap<&str, MayCome> = (probe.games())
        .map(|g| match g.other_name {
            true => (&*g.id, MayCome::OtherName),
            false => (&*g.id, MayCome::Yes),
        })
        .chain((probe.left.iter()).map(|l| (&*l.id, MayCome::No(l.why.clone()))))
        .collect();

    let mut conflicts: Vec<Shown> = Vec::with_capacity(found.len());
    for (conflict, row) in found {
        let Some(side) = row.device.as_ref().or(row.library.as_ref()) else {
            continue;
        };
        let may = may.get(&*side.id);
        let taken = |m: &MayCome| {
            matches!(
                m,
                MayCome::OtherName | MayCome::No(NotBrought::NameTaken { .. })
            )
        };
        let conflict = match conflict {
            Conflict::OnlyDevice if may.is_some_and(taken) => Conflict::NameTaken,
            other => other,
        };
        let none = MayCome::No(NotBrought::NotThere);
        conflicts.push(Shown {
            id: side.id.clone(),
            library: row.library.as_ref().map(|l| l.id.clone()),
            title: side.title.clone(),
            system: row.system_id.clone(),
            conflict,
            offers: offered(conflict, row, may.unwrap_or(&none)),
            answer: Answer::Leave,
            not_brought: match may {
                Some(MayCome::No(why)) => Some(why.clone()),
                _ => None,
            },
        });
    }
    let answers = resolve_answers(&mut conflicts, a)?;
    let other_covers = with_other_cover(db, device, card, q.copy.systems, &rows)?;

    if answers.are_kept() {
        shadow_answers(&tx)?;
        write_answers(&tx, &device.id, &answers, &q.copy.base.followed)?;
    }
    let copy = plan_sync(db, device, card, &q.copy)?;
    let bring = plan_bring(
        db,
        device,
        card,
        &answers.bring,
        &BringQuery {
            also_incomplete: &answers.also_incomplete,
            other_name: &answers.other_name,
            ..q.bring
        },
    )?;
    tx.rollback()?;
    let said = (conflicts.iter())
        .map(|s| format!("{}|{:?}|{:?}|{:?}", s.id, s.conflict, s.offers, s.answer));
    let all: Vec<String> = [
        copy.stamp.clone(),
        bring.stamp.clone(),
        other_covers.to_string(),
    ]
    .into_iter()
    .chain(said)
    .collect();
    Ok(BothPlan {
        stamp: stamp(all.iter().map(String::as_str)),
        copy,
        bring,
        conflicts,
        answers,
        other_covers,
    })
}

/// Stores what the user said of the games of `plan` for that device, when
/// they say yes to it. Neither side changes.
pub fn keep_answers(
    db: &mut LibraryDb,
    device: &str,
    plan: &BothPlan,
    followed: &Followed,
) -> Result<(), DeviceError> {
    let tx = (db.conn_mut()).transaction_with_behavior(TransactionBehavior::Immediate)?;
    write_answers(&tx, device, &plan.answers, followed)?;
    tx.commit()?;
    Ok(())
}

/// The tables that [`write_answers`] writes in.
const ANSWERED: [&str; 4] = [
    "device_picks",
    "device_rules",
    "device_item_rules",
    "device_held",
];

/// Puts a copy of the tables of the answers before the ones of the library,
/// until `tx` is undone: what is written in them takes no lock, and waits for
/// nobody. They refer to no other table.
fn shadow_answers(tx: &Transaction<'_>) -> Result<(), DeviceError> {
    for table in ANSWERED {
        let mut keys: Vec<(i64, String)> = Vec::new();
        let mut columns: Vec<String> = Vec::new();
        let mut info = tx.prepare(&format!("PRAGMA main.table_info({table})"))?;
        let mut rows = info.query([])?;
        while let Some(r) = rows.next()? {
            let (name, kind): (String, String) = (r.get(1)?, r.get(2)?);
            let normal: Option<String> = r.get(4)?;
            let normal = normal.map_or(String::new(), |v| format!(" DEFAULT {v}"));
            let needed = if r.get(3)? { " NOT NULL" } else { "" };
            columns.push(format!("{name} {kind}{needed}{normal}"));
            let key: i64 = r.get(5)?;
            if key > 0 {
                keys.push((key, name));
            }
        }
        keys.sort();
        let keys: Vec<String> = keys.into_iter().map(|(_, name)| name).collect();
        tx.execute_batch(&format!(
            "CREATE TEMP TABLE {table} ({}, PRIMARY KEY ({}));
             INSERT INTO temp.{table} SELECT * FROM main.{table} ORDER BY rowid;",
            columns.join(", "),
            keys.join(", ")
        ))?;
    }
    Ok(())
}

fn write_answers(
    tx: &Transaction<'_>,
    device: &str,
    answers: &Resolved,
    followed: &Followed,
) -> Result<(), DeviceError> {
    for (games, take) in [(&answers.copy_again, true), (&answers.stop_picking, false)] {
        if !games.is_empty() {
            let normal = GameAnswer::default();
            pick_in(tx, device, games, take, &normal, followed)?;
        }
    }
    for game in &answers.keep_theirs {
        decide_one(tx, device, game, true, Decision::KeepTheirs)?;
    }
    for game in &answers.both {
        decide_one(tx, device, game, true, Decision::Both)?;
    }
    Ok(())
}

/// Whether what was going to be brought still can, after the copy.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ThenBring {
    /// It is the one that was shown.
    Go { plan: Box<BringPlan> },
    /// There was nothing to bring.
    Nothing,
    /// The copy did not get to its end: nothing is brought.
    CopyStopped,
    /// The card or the library is not as it was shown.
    Changed,
}

/// What to do with the second part of `plan` when the first one is over, and
/// has let go of the card. `copied`: `None` if there was nothing to copy.
pub fn then_bring(
    db: &LibraryDb,
    device: &Device,
    card: &Path,
    plan: &BothPlan,
    copied: Option<&CopyReport>,
    q: &BringQuery,
) -> Result<ThenBring, DeviceError> {
    if plan.bring.is_empty() {
        return Ok(ThenBring::Nothing);
    }
    if copied.is_some_and(|c| c.paused.is_some()) || (copied.is_none() && !plan.copy.is_empty()) {
        return Ok(ThenBring::CopyStopped);
    }
    let query = BringQuery {
        also_incomplete: &plan.answers.also_incomplete,
        other_name: &plan.answers.other_name,
        ..*q
    };
    let now = plan_bring(db, device, card, &plan.answers.bring, &query)?;
    Ok(match now.stamp == plan.bring.stamp {
        true => ThenBring::Go {
            plan: Box::new(now),
        },
        false => ThenBring::Changed,
    })
}
