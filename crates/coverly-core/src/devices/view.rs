//! The table of a device: its games beside the library's (devices spec
//! §11.3). It reads the database and no disk.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::types::ValueRef;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use super::changed::tell_what_was_left;
use super::choice::{
    load_rules, pick_in, resolve, ChoicePart, GameAnswer, Goes, Picked, Rules, Take,
};
use super::compare::Proof;
use super::detect::device_profiles;
use super::doubt::{Content, Doubts, Holds, Twins};
use super::evidence::{Evidence, FileEvidence, Gist};
use super::facts::{stamp, Facts, LibraryFacts, Seen};
use super::follow::Followed;
use super::gather::is_learned;
use super::held::held_of;
use super::listing::is_below;
use super::mods::Mods;
use super::parts::{game_parts, going_with, missing, stays, GameParts, Item};
use super::space::{
    device_space_needed, going, one_of_each, Now, OneOfEach, Space, Versions, Wanted,
};
use super::whole::extension;
use super::{is_left_out, Device, DeviceError};
use crate::library::snapshot::{FileRole, GameKind};
use crate::library::LibraryDb;
use crate::systems::SystemDb;
use crate::write::{name_key, safe_file_name};

/// What a row of the table is (spec V13): the first that applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Incomplete,
    Same,
    OtherFormat,
    OtherVersion,
    /// Coverly left it there, and its bytes are others now: they were read.
    Changed,
    Unsure,
    OnlyLibrary,
    OnlyDevice,
    /// Something of one of its sides was not read yet; or it is on one side,
    /// and a file of the other that was not read may be it.
    Unchecked,
}

impl Status {
    pub const ALL: [Status; 9] = [
        Status::Incomplete,
        Status::Same,
        Status::OtherFormat,
        Status::OtherVersion,
        Status::Changed,
        Status::Unsure,
        Status::OnlyLibrary,
        Status::OnlyDevice,
        Status::Unchecked,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Status::Incomplete => "incomplete",
            Status::Same => "same",
            Status::OtherFormat => "other-format",
            Status::OtherVersion => "other-version",
            Status::Changed => "changed",
            Status::Unsure => "unsure",
            Status::OnlyLibrary => "only-library",
            Status::OnlyDevice => "only-device",
            Status::Unchecked => "unchecked",
        }
    }

    pub fn parse(s: &str) -> Option<Status> {
        Status::ALL.into_iter().find(|v| v.as_str() == s)
    }
}

/// What the next copy does with a game (spec §11.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Will {
    Copy,
    /// It is there, and an update or a DLC of it is not.
    Complete,
    Nothing,
    /// The user wants it, and what the card has is not the same, or not all
    /// of it is known.
    Decide,
    /// The user removed it there: it goes only if they say so (V29).
    Held,
}

/// Whether a game to decide may live beside what is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Both {
    Yes,
    /// A file of that system has one of its names there.
    SameName,
    /// They may be the same game: «Comprobar del todo» says it.
    CheckFirst,
    /// The one of the library is cut.
    Broken,
}

/// What the user says of a game to decide. Neither removes anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Decision {
    KeepTheirs,
    Both,
    /// Of one that seems cut in the library: it is copied as it is (V51).
    Anyway,
}

/// The rows with something to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Todo {
    ToCopy,
    ToUpdate,
    /// What was there already lacks something, and nobody asked for it.
    Lacking,
    /// It is chosen, and what is there is not the same or not known.
    ToDecide,
    /// The user removed it on the device.
    Held,
}

/// A number of updates and of DLC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Tally {
    pub updates: usize,
    pub dlc: usize,
    pub mods: usize,
}

impl Tally {
    fn add<'a>(&mut self, items: impl IntoIterator<Item = &'a Item>) {
        for i in items {
            match i.part {
                ChoicePart::Updates => self.updates += 1,
                ChoicePart::Mods => self.mods += 1,
                _ => self.dlc += 1,
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RowsQuery {
    pub status: Option<Status>,
    pub todo: Option<Todo>,
    /// Only the ones that go.
    pub chosen: bool,
    /// Only the ones that are on the device.
    pub there: bool,
    pub system: Option<String>,
    /// Part of a title, in any case and without accents.
    pub text: String,
    /// The biggest first; by title without it.
    pub by_size: bool,
    pub offset: usize,
    pub limit: usize,
    /// They are in the settings, not in the database.
    #[serde(skip)]
    pub versions: Versions,
    /// Worked out apart: see [`super::follow::evaluate`].
    #[serde(skip)]
    pub followed: Followed,
}

impl RowsQuery {
    /// Taking the whole filter takes this row of it.
    pub(super) fn takes(&self, r: &DeviceRow) -> bool {
        !r.alone && (r.will != Will::Held || self.todo == Some(Todo::Held))
    }
}

/// A game as one side has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RowSide {
    pub id: String,
    pub title: String,
    pub rel_path: String,
    /// Its extension; `""` for a folder.
    pub format: String,
    pub files: usize,
    pub bytes: u64,
    pub incomplete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeviceRow {
    pub status: Status,
    /// `status` without looking at whether a side is cut: what is known of
    /// the pair.
    #[serde(skip)]
    pub told: Status,
    pub proof: Option<Proof>,
    /// Both sides are known to be whole.
    pub whole: bool,
    /// The device may have it: something that would say so was not read.
    #[serde(skip)]
    pub in_doubt: bool,
    /// Every file of both sides was read to its end: checking them again
    /// says nothing new.
    #[serde(skip)]
    pub all_read: bool,
    /// When the files of the device were read (Unix seconds).
    pub read_at: Option<i64>,
    /// Another computer read one of them, and wrote it on the card.
    pub from_card: bool,
    pub system_id: String,
    pub library: Option<RowSide>,
    pub device: Option<RowSide>,
    pub odd_sheet: bool,
    pub by_user: bool,
    pub library_offline: bool,
    /// Of an unchecked one, the file of each side that is still to be read:
    /// of the game, or one that may be it.
    pub unread_library: Option<String>,
    pub unread_device: Option<String>,
    /// Other devices of the same profile that have it.
    pub also_on: Vec<String>,
    /// Whether it goes on the device, and why.
    pub goes: Goes,
    pub will: Will,
    /// Of one to decide that has something there.
    pub both: Option<Both>,
    /// What it lacks of what the user wants there.
    pub missing: Vec<Item>,
    /// What goes with it, of one that is not there.
    #[serde(skip)]
    pub going: Vec<Item>,
    /// What the user wants there and stays in the library, as the emulator
    /// of the device does not take it from a folder.
    pub stays: Vec<Item>,
    /// What goes with it, or is added to it, when it is taken.
    pub brings: Tally,
    /// All its updates go: which one is the newest is not known.
    pub all_updates: bool,
    /// Updates or DLC without their game: only by hand.
    pub alone: bool,
    /// The followed collection that takes it, by its id.
    pub collection: Option<String>,
    /// Another version or copy of it goes, or is there, instead.
    pub instead: Option<String>,
    /// It goes for being compatible with RetroAchievements: the version that
    /// would go without that.
    pub for_ra: Option<String>,
    /// When it was seen that the user had removed it there, or `instead`.
    pub held_since: Option<i64>,
    /// Of a changed one: the library's is not what was left there either.
    pub changed_both: bool,
    /// Only there: Coverly left it, and the library has it no more.
    pub was_in_library: bool,
}

impl DeviceRow {
    /// What is copied of what it lacks. One that stays as it was gets only
    /// the mods that were ticked.
    pub(super) fn lacks(&self) -> impl Iterator<Item = &Item> {
        let as_is = self.goes == Goes::AsIs;
        (self.missing.iter()).filter(move |i| !as_is || i.part == ChoicePart::Mods)
    }

    fn todo(&self) -> Option<Todo> {
        match self.will {
            Will::Copy => Some(Todo::ToCopy),
            Will::Complete => Some(Todo::ToUpdate),
            Will::Decide => Some(Todo::ToDecide),
            Will::Held => Some(Todo::Held),
            _ if self.goes == Goes::AsIs && !self.missing.is_empty() => Some(Todo::Lacking),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeviceRows {
    pub rows: Vec<DeviceRow>,
    /// The rows that match, in every page.
    pub total: usize,
    /// Of the rows of that system and text, by state.
    pub counts: BTreeMap<Status, usize>,
    /// Of the rows with that text, by system.
    pub systems: Vec<(String, usize)>,
    /// Of the rows of that system and text.
    pub to_copy: usize,
    pub to_update: usize,
    pub lacking: usize,
    pub to_decide: usize,
    pub held: usize,
    /// Of the rows that match, the games of the library: a whole filter
    /// takes those, and no update or DLC without its game, nor what was
    /// removed there unless that is the filter.
    pub takeable: usize,
    /// Of those, what they would bring, and what would stay in the library
    /// by [`super::parts::Fit::key`].
    pub brings: Tally,
    pub stays: BTreeMap<&'static str, Tally>,
    /// The ones whose updates all go, as the newest is not known.
    pub all_updates: usize,
    /// How many games the user chose, whatever is shown, by themselves or
    /// with the whole library.
    pub chosen: usize,
    /// What goes with a game that has no answer of its own, and that is not
    /// «no».
    pub with_each: Vec<(ChoicePart, Take)>,
    /// Of all that goes on the device, whatever is shown.
    pub space: Space,
    /// The collections the device follows, with what they hold.
    pub followed: Followed,
    /// Which games of the library match, in every page: [`pick_filter`]
    /// takes those and no other.
    pub stamp: String,
    /// The library or the device is not as it was when they were compared:
    /// [`super::pairs::pair_games`] is due. Until then no row says more
    /// than what still holds.
    #[serde(skip)]
    pub outdated: bool,
}

/// The games of each side that have no pair, and may still have one.
pub(super) fn alone<'a>(
    kept: &'a [Kept],
    library: &'a HashMap<String, Side>,
) -> (Vec<&'a Side>, Vec<&'a Side>) {
    let pair = |k: &'a Kept| k.game_id.as_deref().filter(|id| library.contains_key(*id));
    let taken: HashSet<&str> = kept.iter().filter_map(pair).collect();
    let device = (kept.iter())
        .filter(|k| pair(k).is_none() && !k.by_user)
        .map(|k| &k.side);
    let library = (library.values()).filter(|l| !taken.contains(l.side.id.as_str()));
    (device.collect(), library.collect())
}

/// One side of a row, before it is known whether it is shown.
pub(super) struct Side {
    pub side: RowSide,
    pub system: String,
    root: String,
    kind: GameKind,
    /// The first file of it that was not read yet.
    pending: Option<String>,
    pub content: Content,
    cut: bool,
    /// A file of it was not read whole.
    in_part: bool,
}

impl Side {
    /// Notes it when it may still be a game of the other side; `new`: it was
    /// not compared as it is.
    fn doubt<'a>(&'a self, doubts: &mut Doubts<'a>, new: bool) {
        let file = (self.content.unread.as_deref()).or(new.then_some(self.side.rel_path.as_str()));
        if let Some(file) = file {
            doubts.add(&self.system, &self.content, file);
        }
    }
}

/// A row of `device_games`.
pub(super) struct Kept {
    pub side: Side,
    /// What it says was said of the games as they are now.
    holds: bool,
    pub game_id: Option<String>,
    pub relation: Option<String>,
    proof: Option<String>,
    whole: Option<String>,
    odd_sheet: bool,
    by_user: bool,
}

/// A page of the table of a device. `offline` are the locations of the
/// library that are not connected.
pub fn device_rows(
    db: &LibraryDb,
    device_id: &str,
    offline: &HashSet<String>,
    q: &RowsQuery,
) -> Result<DeviceRows, DeviceError> {
    let device = db.device(device_id)?;
    // The facts are the ones of the rows, whoever writes now.
    let _snapshot = db.conn().unchecked_transaction()?;
    let mut out = matching(db, &device, offline, q)?;
    let page = std::mem::take(&mut out.rows).into_iter();
    out.rows = page.skip(q.offset).take(q.limit).collect();
    for r in &mut out.rows {
        if let Some(device) = &r.device {
            (r.read_at, r.from_card) = read_at(db, &device.id, r.proof == Some(Proof::Full))?;
        }
        if let Some(library) = &r.library {
            r.also_on = also_on(db, device_id, &library.id)?;
        }
    }
    Ok(out)
}

/// A filter as the user saw it.
#[derive(Clone, Copy, Debug)]
pub struct Shown<'a> {
    pub query: &'a RowsQuery,
    /// [`DeviceRows::stamp`] of it.
    pub stamp: &'a str,
    /// The games of the library that were left out by hand.
    pub except: &'a [String],
}

/// Chooses every game of a filter, or stops taking them. It refuses when
/// they are not the ones that were on screen: a read may have changed them,
/// even if there are as many.
pub fn pick_filter(
    db: &LibraryDb,
    device_id: &str,
    offline: &HashSet<String>,
    shown: Shown<'_>,
    take: bool,
    answer: &GameAnswer,
) -> Result<Picked, DeviceError> {
    let device = db.device(device_id)?;
    let tx = Transaction::new_unchecked(db.conn(), TransactionBehavior::Immediate)?;
    let found = matching(db, &device, offline, shown.query)?;
    if found.stamp != shown.stamp {
        return Err(DeviceError::ChoiceChanged);
    }
    let except: HashSet<&str> = shown.except.iter().map(String::as_str).collect();
    let games: Vec<String> = (found.rows.into_iter())
        .filter(|r| shown.query.takes(r))
        .filter_map(|r| Some(r.library?.id))
        .filter(|id| !except.contains(id.as_str()))
        .collect();
    let out = pick_in(&tx, device_id, &games, take, answer, &shown.query.followed)?;
    tx.commit()?;
    Ok(out)
}

/// Chooses `games`, or stops taking them, while all of the filter `shown` is
/// ticked. What it leaves out says nothing here.
pub fn pick_seen(
    db: &LibraryDb,
    device_id: &str,
    offline: &HashSet<String>,
    shown: Shown<'_>,
    games: &[String],
    take: bool,
    answer: &GameAnswer,
) -> Result<Picked, DeviceError> {
    let device = db.device(device_id)?;
    let tx = Transaction::new_unchecked(db.conn(), TransactionBehavior::Immediate)?;
    let now = || Ok::<_, DeviceError>(matching(db, &device, offline, shown.query)?.stamp);
    let same = now()? == shown.stamp;
    let followed = &shown.query.followed;
    let mut out = pick_in(&tx, device_id, games, take, answer, followed)?;
    if same {
        out.seen = Some(now()?);
    }
    tx.commit()?;
    Ok(out)
}

/// Adds what stays in the library, by its reason.
fn tally(left: &mut BTreeMap<&'static str, Tally>, stays: &[Item]) {
    for i in stays {
        left.entry(i.fit.key()).or_default().add([i]);
    }
}

/// Every row, with what `base` knows that is not in the database.
pub(super) fn whole(base: &RowsQuery) -> RowsQuery {
    RowsQuery {
        versions: base.versions.clone(),
        followed: base.followed.clone(),
        ..RowsQuery::default()
    }
}

/// Notes in `picked` what will happen to the games that were just taken.
/// Of `base`, only what is not in the database counts.
pub fn outcome(
    db: &LibraryDb,
    device_id: &str,
    offline: &HashSet<String>,
    base: &RowsQuery,
    picked: &mut Picked,
) -> Result<(), DeviceError> {
    if picked.ids.is_empty() {
        return Ok(());
    }
    let device = db.device(device_id)?;
    let _snapshot = db.conn().unchecked_transaction()?;
    let rows = matching(db, &device, offline, &whole(base))?.rows;
    let ids: HashSet<&str> = picked.ids.iter().map(String::as_str).collect();
    let taken = |r: &&DeviceRow| (r.library.as_ref()).is_some_and(|l| ids.contains(&*l.id));
    for r in rows.iter().filter(taken) {
        match r.will {
            Will::Copy => picked.to_copy += 1,
            Will::Complete => picked.to_update += 1,
            Will::Decide => picked.waiting += 1,
            Will::Nothing | Will::Held => {}
        }
        picked.all_updates += usize::from(r.all_updates);
        tally(&mut picked.stays, &r.stays);
    }
    Ok(())
}

/// A row for each game of the device, and one for each of the library that it
/// does not have: what each one is, and not yet what will be done with it.
pub(super) fn compared(
    db: &LibraryDb,
    device: &Device,
    sides: &Sides,
    library: &Library,
    offline: &HashSet<String>,
) -> Result<Vec<DeviceRow>, DeviceError> {
    let (kept, outdated) = (&sides.kept, sides.outdated);
    let library = &library.games;
    let on_device: HashSet<&str> = kept.iter().map(|k| k.side.system.as_str()).collect();
    let in_library: HashSet<&str> = library.values().map(|s| s.system.as_str()).collect();

    // What each side has that may still be a game of the other: what was
    // not read, and what was not compared as it is now. What the user paired
    // is settled.
    let mut by_hand: HashSet<&str> = HashSet::new();
    let mut settled: HashSet<&str> = HashSet::new();
    let mut of_device = Doubts::default();
    for k in kept {
        let id = k.game_id.as_deref();
        if k.by_user {
            by_hand.extend(id);
            continue;
        }
        settled.extend(id.filter(|_| k.holds));
        let new = !k.holds || (outdated && id.is_none());
        k.side.doubt(&mut of_device, new);
    }
    let mut of_library = Doubts::default();
    for lib in library.values() {
        let id = lib.side.id.as_str();
        if !by_hand.contains(id) {
            lib.doubt(&mut of_library, outdated && !settled.contains(id));
        }
    }

    // A loose file and an archive are told to be the same only when the
    // loose one was read whole.
    let (mut own_twins, mut library_twins) = (Twins::default(), Twins::default());
    let (alone, library_alone) = alone(kept, library);
    for side in &alone {
        own_twins.add(&side.system, &side.content);
    }
    for side in &library_alone {
        library_twins.add(&side.system, &side.content);
    }

    let mut taken: HashSet<&str> = HashSet::new();
    let mut rows: Vec<DeviceRow> = Vec::with_capacity(kept.len() + library.len());
    for k in kept {
        let lib = (k.game_id.as_deref()).and_then(|id| library.get(id));
        if let Some(lib) = lib {
            taken.insert(&lib.side.id);
        }
        let whole = (k.whole.as_deref()).filter(|_| k.holds).unwrap_or_default();
        let cut = |who: &str| whole == who || whole == "no-both";
        let mut device = k.side.side.clone();
        device.incomplete = cut("no-device");
        let mut other = lib.map(|l| l.side.clone());
        if let Some(other) = &mut other {
            other.incomplete = cut("no-library");
        }
        let alone = lib.is_none() && !k.by_user;
        let (system, content) = (&*k.side.system, &k.side.content);
        let own = (k.side.pending.as_deref()).or_else(|| {
            let waits = alone && library_twins.may_hold(system, content);
            waits.then_some(&*content.path)
        });
        let theirs = match lib {
            Some(lib) => lib.pending.as_deref(),
            None if k.by_user => None,
            None => {
                (of_library.of(system, content)).or_else(|| library_twins.held_by(system, content))
            }
        };
        let pending = !k.holds || own.is_some() || theirs.is_some();
        let told = match (lib, k.relation.as_deref().filter(|_| k.holds)) {
            (Some(_), Some("same")) => Status::Same,
            (Some(_), Some("other-format")) => Status::OtherFormat,
            (Some(_), Some("other-version")) => Status::OtherVersion,
            (Some(_), _) if pending => Status::Unchecked,
            (Some(_), _) => Status::Unsure,
            // Where the library has nothing there is nothing to read.
            (None, _) if pending && !k.by_user && in_library.contains(&*k.side.system) => {
                Status::Unchecked
            }
            (None, _) => Status::OnlyDevice,
        };
        let is_cut = device.incomplete || other.as_ref().is_some_and(|o| o.incomplete);
        let status = if is_cut { Status::Incomplete } else { told };
        let unread = |file: Option<&str>| {
            file.filter(|_| status == Status::Unchecked)
                .map(str::to_string)
        };
        rows.push(DeviceRow {
            status,
            told,
            unread_library: unread(theirs),
            unread_device: unread(own),
            proof: (k.proof.as_deref().filter(|_| k.holds)).and_then(Proof::parse),
            whole: whole == "yes",
            in_doubt: false,
            all_read: lib.is_some_and(|l| !l.in_part) && !k.side.in_part,
            read_at: None,
            from_card: false,
            system_id: k.side.system.clone(),
            library: other,
            device: Some(device),
            odd_sheet: k.odd_sheet,
            by_user: k.by_user,
            library_offline: lib.is_some_and(|l| offline.contains(&l.root)),
            also_on: Vec::new(),
            goes: Goes::No,
            will: Will::Nothing,
            both: None,
            missing: Vec::new(),
            going: Vec::new(),
            stays: Vec::new(),
            brings: Tally::default(),
            all_updates: false,
            alone: lib.is_some_and(|l| l.kind == GameKind::Unknown),
            collection: None,
            instead: None,
            for_ra: None,
            held_since: None,
            changed_both: false,
            was_in_library: false,
        });
    }
    for lib in library.values() {
        if taken.contains(lib.side.id.as_str()) {
            continue;
        }
        let (system, content) = (&*lib.system, &lib.content);
        let own = (lib.pending.as_deref()).or_else(|| {
            own_twins
                .may_hold(system, content)
                .then_some(&*content.path)
        });
        // The user said that a game is none of the library's, and not which
        // ones the device does not have.
        let theirs = (of_device.of(system, content)).or_else(|| own_twins.held_by(system, content));
        let in_doubt =
            (own.is_some() || theirs.is_some()) && on_device.contains(lib.system.as_str());
        let told = match in_doubt {
            true => Status::Unchecked,
            false => Status::OnlyLibrary,
        };
        let status = if lib.cut { Status::Incomplete } else { told };
        let unread = |file: Option<&str>| {
            file.filter(|_| status == Status::Unchecked)
                .map(str::to_string)
        };
        rows.push(DeviceRow {
            status,
            told,
            unread_library: unread(own),
            unread_device: unread(theirs),
            proof: None,
            whole: false,
            in_doubt,
            all_read: false,
            read_at: None,
            from_card: false,
            system_id: lib.system.clone(),
            library: Some(RowSide {
                incomplete: lib.cut,
                ..lib.side.clone()
            }),
            device: None,
            odd_sheet: false,
            by_user: false,
            library_offline: offline.contains(&lib.root),
            also_on: Vec::new(),
            goes: Goes::No,
            will: Will::Nothing,
            both: None,
            missing: Vec::new(),
            going: Vec::new(),
            stays: Vec::new(),
            brings: Tally::default(),
            all_updates: false,
            alone: lib.kind == GameKind::Unknown,
            collection: None,
            instead: None,
            for_ra: None,
            held_since: None,
            changed_both: false,
            was_in_library: false,
        });
    }

    tell_what_was_left(db.conn(), &device.id, &mut rows)?;
    Ok(rows)
}

/// Every row that matches, in its order, without what only a shown one
/// needs. It is called inside a transaction.
pub(super) fn matching(
    db: &LibraryDb,
    device: &Device,
    offline: &HashSet<String>,
    q: &RowsQuery,
) -> Result<DeviceRows, DeviceError> {
    let device_id = &*device.id;
    let library = Library::of(db)?;
    let sides = sides(db, device, &library)?;
    let mut rows = compared(db, device, &sides, &library, offline)?;
    let Sides { kept, outdated } = sides;
    let library = library.games;

    // The systems the user turned off are not compared.
    let off: HashSet<String> = (db.device_systems(device_id)?.into_iter())
        .filter(|s| s.accepted == Some(false))
        .map(|s| s.system_id)
        .collect();
    let rules = load_rules(db, device_id)?.with_members(q.followed.clone());
    let mut parts = game_parts(db, device, None)?;
    let connected = |id: &str| {
        q.versions
            .root(id)
            .filter(|_| !offline.contains(id))
            .cloned()
    };
    let mods = Mods::of(db, device, rules.with_mods(), connected)?;
    let away = mods.away.clone();
    mods.join(&mut parts);
    let whole_read: HashSet<String> = (kept.iter())
        .filter(|k| !k.side.in_part)
        .map(|k| k.side.side.id.clone())
        .collect();
    let space = decide(
        db,
        device,
        &rules,
        &parts,
        &away,
        &off,
        &library,
        offline,
        &whole_read,
        q,
        &mut rows,
    )?;
    let text = fold(q.text.trim());
    let (mut to_copy, mut to_update, mut lacking, mut to_decide, mut held) = (0, 0, 0, 0, 0);
    let mut chosen = 0;
    let mut counts = BTreeMap::new();
    let mut systems: BTreeMap<String, usize> = BTreeMap::new();
    rows.retain(|r| {
        if off.contains(&r.system_id) || (q.there && r.device.is_none()) {
            return false;
        }
        let goes = matches!(r.goes, Goes::Picked | Goes::Collection | Goes::Everything);
        chosen += usize::from(goes);
        let has = |s: &Option<RowSide>| s.as_ref().is_some_and(|s| fold(&s.title).contains(&text));
        if !text.is_empty() && !has(&r.library) && !has(&r.device) {
            return false;
        }
        *systems.entry(r.system_id.clone()).or_default() += 1;
        if q.system.as_ref().is_some_and(|s| *s != r.system_id) {
            return false;
        }
        *counts.entry(r.status).or_default() += 1;
        let todo = r.todo();
        match todo {
            Some(Todo::ToCopy) => to_copy += 1,
            Some(Todo::ToUpdate) => to_update += 1,
            Some(Todo::Lacking) => lacking += 1,
            Some(Todo::ToDecide) => to_decide += 1,
            Some(Todo::Held) => held += 1,
            None => {}
        }
        q.status.is_none_or(|s| s == r.status)
            && (q.todo.is_none() || q.todo == todo)
            && (!q.chosen || r.goes.is_yes())
    });
    let shown = |r: &DeviceRow| -> Option<(String, String, u64)> {
        let side = r.library.as_ref().or(r.device.as_ref())?;
        let bytes = r.device.as_ref().unwrap_or(side).bytes;
        Some((fold(&side.title), side.rel_path.clone(), bytes))
    };
    rows.sort_by_cached_key(|r| {
        let (title, path, bytes) = shown(r).unwrap_or_default();
        let size = if q.by_size { u64::MAX - bytes } else { 0 };
        (size, title, r.system_id.clone(), path)
    });
    let games = || (rows.iter()).filter(|r| r.library.is_some() && q.takes(r));
    let of_library = (rows.iter())
        .filter(|r| !r.alone)
        .filter_map(|r| Some(&*r.library.as_ref()?.id));
    let mut brings = Tally::default();
    let mut left: BTreeMap<&'static str, Tally> = BTreeMap::new();
    for r in games() {
        brings.updates += r.brings.updates;
        brings.dlc += r.brings.dlc;
        brings.mods += r.brings.mods;
        tally(&mut left, &r.stays);
    }
    let with_each = [ChoicePart::Updates, ChoicePart::Dlc, ChoicePart::Art].into_iter();
    Ok(DeviceRows {
        total: rows.len(),
        takeable: games().count(),
        brings,
        stays: left,
        all_updates: games().filter(|r| r.all_updates).count(),
        chosen,
        with_each: with_each
            // No system and no game are named "": what the device says.
            .map(|p| (p.clone(), resolve(&rules, "", "", &p).take))
            .filter(|(_, take)| *take != Take::No)
            .collect(),
        followed: q.followed.clone(),
        stamp: stamp(of_library),
        rows,
        counts,
        systems: systems.into_iter().collect(),
        to_copy,
        to_update,
        lacking,
        to_decide,
        held,
        space,
        outdated,
    })
}

/// Says of each row whether it goes and what will be done, and the space
/// that all of it takes.
#[allow(clippy::too_many_arguments)]
fn decide(
    db: &LibraryDb,
    device: &Device,
    rules: &Rules,
    parts: &HashMap<String, GameParts>,
    away: &HashSet<String>,
    off: &HashSet<String>,
    library: &HashMap<String, Side>,
    offline: &HashSet<String>,
    whole_read: &HashSet<String>,
    q: &RowsQuery,
    rows: &mut [DeviceRow],
) -> Result<Space, DeviceError> {
    let demos: HashMap<String, String> = db
        .conn()
        .prepare_cached("SELECT id, demo_of FROM games WHERE demo_of IS NOT NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let there: HashSet<String> = (rows.iter())
        .filter(|r| r.device.is_some())
        .filter_map(|r| Some(r.library.as_ref()?.id.clone()))
        .collect();
    let goes = |system: &str, id: &str| match library.get(id) {
        Some(side) => rules.goes(system, id, side.kind, there.contains(id)),
        None => Goes::No,
    };
    for r in rows.iter_mut().filter(|r| !off.contains(&r.system_id)) {
        let Some(lib) = &r.library else { continue };
        r.goes = goes(&r.system_id, &lib.id);
        if r.goes == Goes::Collection {
            r.collection = rules.collection_of(&lib.id).map(str::to_string);
        }
        if let Some(full) = demos.get(&lib.id).filter(|_| r.goes == Goes::No) {
            let demo = resolve(rules, &r.system_id, full, &ChoicePart::Demo);
            if demo.take != Take::No && goes(&r.system_id, full).is_yes() {
                r.goes = Goes::WithItsGame;
            }
        }
        // Of one that was refused nothing is wanted.
        let Some(parts) = parts.get(&lib.id).filter(|_| !r.goes.is_said_no()) else {
            continue;
        };
        let (system, id) = (&*r.system_id, &*lib.id);
        let own = |items: Vec<&Item>| items.into_iter().cloned().collect::<Vec<Item>>();
        let coming = match r.device {
            Some(_) => {
                r.missing = own(missing(rules, system, id, parts));
                if rules.is_beside(id) {
                    r.going = r.missing.clone();
                }
                &r.missing
            }
            None => {
                r.going = own(going_with(rules, system, id, parts));
                &r.going
            }
        };
        r.brings.add(coming);
        r.all_updates = !parts.sure_newest
            && r.brings.updates > 1
            && resolve(rules, system, id, &ChoicePart::Updates).take == Take::Latest;
        r.stays = own(stays(rules, system, id, parts));
    }
    let held = held_of(db.conn(), &device.id)?;
    for r in rows.iter_mut().filter(|r| r.device.is_none()) {
        // One that is not to go anyway is nobody's question.
        let id = (r.library.as_ref()).filter(|_| !r.goes.is_said_no());
        r.held_since = id.and_then(|l| held.get(&l.id).copied());
    }
    let now: HashMap<&str, Now> = (rows.iter())
        .filter_map(|r| {
            let id = &*r.library.as_ref()?.id;
            let state = match (&r.device, r.held_since, r.goes) {
                (Some(_), ..) => Now::There,
                (None, Some(since), _) => Now::Held(since),
                (None, None, Goes::Picked) => Now::Picked,
                (None, None, goes) if goes.is_yes() => Now::Absent,
                _ => return None,
            };
            Some((id, state))
        })
        .collect();
    let taken_out = left_there(db.conn(), &device.id)?;
    let OneOfEach { mut instead, by_ra } =
        one_of_each(db.conn(), &now, &q.versions, offline, rules.prefer_ra)?;
    drop(now);
    for r in (rows.iter_mut()).filter(|r| r.goes.is_yes() || r.held_since.is_some()) {
        let other = (r.library.as_ref()).and_then(|l| instead.remove(&l.id));
        r.for_ra = (r.library.as_ref()).and_then(|l| by_ra.get(&l.id).cloned());
        let held = r.held_since;
        if let Some(o) = &other {
            r.held_since = o.held_since;
        }
        let beside = (r.library.as_ref()).is_some_and(|l| rules.is_beside(&l.id) && !l.incomplete);
        let changes = match (&other, r.status) {
            (Some(o), _) => o.there && !o.same,
            (_, Status::OnlyLibrary | Status::Same) => false,
            _ => r.device.is_some(),
        };
        let anyway = r.goes == Goes::Picked
            && (r.library.as_ref()).is_some_and(|l| l.incomplete && rules.is_beside(&l.id));
        // Coverly put it there as the console opens it: nothing to decide.
        let own = (r.library.as_ref()).is_some_and(|l| taken_out.contains(&l.id));
        let status = match r.status {
            Status::OtherFormat if own => Status::Same,
            status => status,
        };
        r.will = match (&other, status) {
            _ if beside && changes && r.goes == Goes::Picked => Will::Copy,
            // Changing the version of what is there is the user's to say.
            (Some(o), _) if o.there && !o.same && r.goes == Goes::Picked => Will::Decide,
            (Some(_), _) => Will::Nothing,
            _ if held.is_some() => Will::Held,
            // It stays as it is.
            _ if r.goes == Goes::AsIs => match status == Status::Same && r.lacks().next().is_some()
            {
                // But for a mod that was ticked.
                true => Will::Complete,
                false => Will::Nothing,
            },
            // Nothing of it has a place there.
            _ if r.alone && r.brings == Tally::default() => Will::Nothing,
            // Not compared yet, nothing says that it is there.
            (_, Status::OnlyLibrary) => Will::Copy,
            (_, Status::Unchecked) if r.device.is_none() => Will::Copy,
            (_, Status::Same) if r.missing.is_empty() => Will::Nothing,
            (_, Status::Same) => Will::Complete,
            (None, Status::Incomplete) if anyway && r.device.is_none() => Will::Copy,
            _ => Will::Decide,
        };
        r.instead = other.map(|o| o.title);
    }
    say_both(db.conn(), device, library, whole_read, rows)?;

    let wanted: Vec<Wanted> = (rows.iter())
        .filter_map(|r| {
            let lacks = match r.will {
                Will::Copy => None,
                Will::Complete => Some(r.lacks().collect()),
                _ => return None,
            };
            Some(Wanted {
                game: &r.library.as_ref()?.id,
                system: &r.system_id,
                lacks,
                unsure: r.status == Status::Unchecked || away.contains(&r.library.as_ref()?.id),
            })
        })
        .collect();
    let profile = (device_profiles().into_iter())
        .map(|p| p.profile)
        .find(|p| p.id == device.profile_id);
    let images = profile.as_ref().map_or(0, |p| p.slots.len());
    let mut going = going(db.conn(), rules, parts, &wanted)?;
    let systems = SystemDb::builtin();
    for g in &mut going {
        if profile
            .as_ref()
            .is_some_and(|p| g.is_taken_out(p, &systems))
        {
            let listed = library.get(&g.game).and_then(|s| s.content.packed());
            g.take_out(listed.map(|(_, size)| size));
        }
    }
    let mut space = device_space_needed(device, &going, images);
    space.sure &= !q.followed.is_unsure();
    space.waiting = rows.iter().filter(|r| r.will == Will::Decide).count();
    Ok(space)
}

/// The games of the library that Coverly left on a device, and that are still
/// there with their size. What was read of them says if they are the same.
///
/// `CROSS JOIN` keeps the order, each table by its key. On its own, SQLite
/// tried every file that was left with every game: 47 s with 12,000.
pub(super) fn left_there(conn: &Connection, device: &str) -> Result<HashSet<String>, DeviceError> {
    let mut query = conn.prepare_cached(
        "SELECT l.game_id FROM device_storages s
         CROSS JOIN device_games g ON g.storage_id = s.id AND g.missing_since IS NULL
         CROSS JOIN device_files f ON f.device_game_id = g.id
         CROSS JOIN device_left l ON l.storage_id = g.storage_id AND l.rel_path = f.rel_path
           AND l.size = f.size
         WHERE s.device_id = ?1 AND l.part = 'rom' AND l.verified = 1
           AND l.game_id IS NOT NULL",
    )?;
    let ids = query.query_map([device], |r| r.get(0))?;
    Ok(ids.collect::<rusqlite::Result<_>>()?)
}

/// Says of the rows to decide whether both may be there. By the names of the
/// last read: the plan looks at the card again.
fn say_both(
    conn: &Connection,
    device: &Device,
    library: &HashMap<String, Side>,
    whole_read: &HashSet<String>,
    rows: &mut [DeviceRow],
) -> Result<(), DeviceError> {
    let waits =
        |r: &DeviceRow| r.will == Will::Decide && (r.device.is_some() || r.instead.is_some());
    if !rows.iter().any(waits) {
        return Ok(());
    }
    let last = |rel: &str| rel.rsplit('/').next().unwrap_or(rel).to_string();
    let mut there: HashMap<String, HashSet<String>> = HashMap::new();
    let mut query = conn.prepare_cached(
        "SELECT g.system_id, g.rel_path, f.rel_path FROM device_games g
           JOIN device_storages s ON s.id = g.storage_id
           JOIN device_files f ON f.device_game_id = g.id
         WHERE s.device_id = ?1 AND g.missing_since IS NULL",
    )?;
    let mut found = query.query([&device.id])?;
    while let Some(r) = found.next()? {
        let (game, file): (String, String) = (r.get(1)?, r.get(2)?);
        let names = there.entry(r.get(0)?).or_default();
        names.insert(name_key(&last(&game)));
        if !is_below(&file, &game) {
            names.insert(name_key(&last(&file)));
        }
    }
    let profile = (device_profiles().into_iter()).find(|p| p.profile.id == device.profile_id);
    let mut files = conn.prepare_cached(
        "SELECT rel_path FROM files
         WHERE game_id = ?1 AND missing_since IS NULL AND role IN ('rom', 'disc-member')",
    )?;
    for r in rows.iter_mut().filter(|r| waits(r)) {
        let Some(lib) = &r.library else { continue };
        let read = |d: &RowSide| {
            whole_read.contains(&d.id) && library.get(&lib.id).is_some_and(|l| !l.in_part)
        };
        let unsure = matches!(r.status, Status::Unsure | Status::Unchecked);
        let rels: Vec<String> =
            (files.query_map([&lib.id], |r| r.get(0))?).collect::<rusqlite::Result<_>>()?;
        let mut names: Vec<String> = match rels.contains(&lib.rel_path) {
            true => rels.iter().map(|rel| last(rel)).collect(),
            false => {
                let suffix = (profile.as_ref())
                    .and_then(|p| p.profile.folder_game_suffix.get(&r.system_id))
                    .map_or("", String::as_str);
                let name = last(&lib.rel_path);
                vec![format!("{name}{suffix}"), name]
            }
        };
        // A loose file gets a name that the card can keep.
        if let [one] = names.as_mut_slice() {
            *one = safe_file_name(one).unwrap_or_default();
        }
        let taken = there.get(&r.system_id);
        r.both = Some(if lib.incomplete {
            Both::Broken
        } else if unsure && r.device.as_ref().is_some_and(|d| !read(d)) {
            Both::CheckFirst
        } else if (names.iter()).any(|n| taken.is_some_and(|t| t.contains(&name_key(n)))) {
            Both::SameName
        } else {
            Both::Yes
        });
    }
    Ok(())
}

/// The games that were decided, and the ones that could not be so.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Decided {
    pub done: usize,
    pub left: usize,
    /// The stamp that the filter on screen has after it, when before it had
    /// the one it was seen with: only this changed it.
    pub seen: Option<String>,
}

/// The games a decision is of.
#[derive(Clone, Copy, Debug)]
pub enum Decide<'a> {
    /// With what is not in the database.
    Games(&'a [String], &'a RowsQuery),
    /// The same, while all of a filter is ticked.
    Seen(&'a [String], Shown<'a>),
    Filter(Shown<'a>),
}

/// Answers the games to decide, all the ones it can be said of. It only
/// chooses: the card is not touched.
pub fn decide_games(
    db: &LibraryDb,
    device_id: &str,
    offline: &HashSet<String>,
    of: Decide<'_>,
    decision: Decision,
) -> Result<Decided, DeviceError> {
    let device = db.device(device_id)?;
    let tx = Transaction::new_unchecked(db.conn(), TransactionBehavior::Immediate)?;
    let now =
        |shown: &Shown| Ok::<_, DeviceError>(matching(db, &device, offline, shown.query)?.stamp);
    let seen = match of {
        Decide::Seen(_, shown) if now(&shown)? == shown.stamp => Some(shown),
        _ => None,
    };
    let (rows, ids): (Vec<DeviceRow>, HashSet<&str>) = match of {
        Decide::Games(ids, base) | Decide::Seen(ids, Shown { query: base, .. }) => (
            matching(db, &device, offline, &whole(base))?.rows,
            ids.iter().map(String::as_str).collect(),
        ),
        Decide::Filter(shown) => {
            let found = matching(db, &device, offline, shown.query)?;
            if found.stamp != shown.stamp {
                return Err(DeviceError::ChoiceChanged);
            }
            (
                found.rows,
                shown.except.iter().map(String::as_str).collect(),
            )
        }
    };
    let listed = !matches!(of, Decide::Filter(_));
    let mut out = Decided::default();
    for r in rows.iter().filter(|r| listed || !r.alone) {
        let Some(id) = r.library.as_ref().map(|l| &*l.id) else {
            continue;
        };
        if ids.contains(id) != listed {
            continue;
        }
        let may = match decision {
            Decision::KeepTheirs => r.both.is_some(),
            Decision::Both => r.both == Some(Both::Yes),
            Decision::Anyway => {
                let cut = r.library.as_ref().is_some_and(|l| l.incomplete);
                cut && r.device.is_none() && r.will == Will::Decide
            }
        };
        if !may {
            out.left += 1;
            continue;
        }
        out.done += 1;
        decide_one(&tx, device_id, id, r.device.is_some(), decision)?;
    }
    if let Some(shown) = seen {
        out.seen = Some(now(&shown)?);
    }
    tx.commit()?;
    Ok(out)
}

/// Writes what the user says of `game`, one to decide.
pub(super) fn decide_one(
    tx: &Transaction<'_>,
    device: &str,
    game: &str,
    is_there: bool,
    decision: Decision,
) -> Result<(), DeviceError> {
    match decision {
        // It is not there: what goes is the other one.
        Decision::KeepTheirs if !is_there => tx
            .prepare_cached("DELETE FROM device_picks WHERE device_id = ?1 AND game_id = ?2")?
            .execute([device, game])?,
        _ => tx
            .prepare_cached(
                "INSERT INTO device_picks (device_id, game_id, take, as_is, beside)
                   VALUES (?1, ?2, 1, ?3, 1 - ?3)
                 ON CONFLICT (device_id, game_id) DO UPDATE
                   SET take = 1, as_is = excluded.as_is, beside = excluded.beside",
            )?
            .execute(params![device, game, decision == Decision::KeepTheirs])?,
    };
    Ok(())
}

/// Without accents or capitals.
pub(super) fn fold(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    text.nfd()
        .filter(|c| !('\u{0300}'..='\u{036F}').contains(c))
        .collect::<String>()
        .to_lowercase()
}

/// Both sides, as they are and as they were compared.
pub(super) struct Sides {
    pub kept: Vec<Kept>,
    /// The device is to be paired again.
    pub outdated: bool,
}

/// The games of the library, as every device is compared with them.
pub(super) struct Library {
    pub games: HashMap<String, Side>,
    facts: LibraryFacts,
}

impl Library {
    pub fn of(db: &LibraryDb) -> Result<Library, DeviceError> {
        let mut games: HashMap<String, Side> = HashMap::new();
        let facts = LibraryFacts::of(db.conn(), &mut |seen| {
            match seen {
                Seen::Game(r) => {
                    let side = side(r, r.get(5)?)?;
                    games.insert(side.side.id.clone(), side);
                }
                Seen::File(r) => {
                    if let Some(side) = games.get_mut(r.get_ref(0)?.as_str()?) {
                        // «Comprobar la biblioteca» read it whole.
                        let checked = r.get_ref(6)? != ValueRef::Null;
                        add_file(side, r, checked)?;
                    }
                }
                Seen::DeviceGame(_) | Seen::DeviceFile(_) => {}
            }
            Ok(())
        })?;
        Ok(Library { games, facts })
    }
}

pub(super) fn sides(
    db: &LibraryDb,
    device: &Device,
    library: &Library,
) -> Result<Sides, DeviceError> {
    let mut out = Sides {
        kept: Vec::new(),
        outdated: false,
    };
    for storage in &device.storages {
        let from = out.kept.len();
        let mut at: HashMap<String, usize> = HashMap::new();
        let mut said: Vec<Option<i64>> = Vec::new();
        let now = Facts::of(db.conn(), &storage.id, &library.facts, &mut |seen| {
            match seen {
                Seen::DeviceGame(r) => {
                    let side = side(r, String::new())?;
                    at.insert(side.side.id.clone(), out.kept.len());
                    said.push(r.get(11)?);
                    out.kept.push(Kept {
                        side,
                        holds: false,
                        odd_sheet: r.get(5)?,
                        game_id: r.get(6)?,
                        relation: r.get(7)?,
                        proof: r.get(8)?,
                        whole: r.get(9)?,
                        by_user: r.get(10)?,
                    });
                }
                Seen::DeviceFile(r) => {
                    if let Some(i) = at.get(r.get_ref(0)?.as_str()?) {
                        add_file(&mut out.kept[*i].side, r, false)?;
                    }
                }
                Seen::Game(_) | Seen::File(_) => {}
            }
            Ok(())
        })?;
        for (k, said) in out.kept[from..].iter_mut().zip(said) {
            k.holds = said == Some(now.of_pair(&k.side.side.id, k.game_id.as_deref()));
            out.outdated |= !k.holds;
        }
        let then: Option<i64> = db.conn().query_row(
            "SELECT paired_from FROM device_storages WHERE id = ?1",
            [&storage.id],
            |r| r.get(0),
        )?;
        out.outdated |= then != Some(now.of_all());
    }
    Ok(out)
}

/// A game of either side, without its files.
fn side(r: &rusqlite::Row, root: String) -> rusqlite::Result<Side> {
    Ok(Side {
        side: RowSide {
            id: r.get(0)?,
            title: r.get(2)?,
            rel_path: r.get(3)?,
            format: String::new(),
            files: 0,
            bytes: 0,
            incomplete: false,
        },
        system: r.get(1)?,
        root,
        kind: GameKind::parse(&r.get::<_, String>(4)?),
        pending: None,
        content: Content {
            // Until its own file is seen.
            folder: true,
            ..Content::default()
        },
        cut: false,
        in_part: false,
    })
}

/// A file of a side; `checked`: its checksum is known by other means.
fn add_file(side: &mut Side, r: &rusqlite::Row, checked: bool) -> rusqlite::Result<()> {
    let rel_path = r.get_ref(1)?.as_str().unwrap_or_default();
    let known = r.get_ref(5)?.as_str_or_null()?.unwrap_or_default();
    let gist = Gist::of(known);
    // What is left out is never read.
    if !gist.read && is_left_out(rel_path) {
        return Ok(());
    }
    side.side.files += 1;
    let size = u64::try_from(r.get::<_, i64>(3)?).unwrap_or(0);
    side.side.bytes += size;
    side.cut |= known.contains("\"kind\":\"whole\",\"yes\":false");
    if rel_path == side.side.rel_path {
        side.side.format = extension(rel_path);
        side.content.folder = false;
    }
    if !is_learned(rel_path) {
        return Ok(());
    }
    if !gist.read && side.pending.is_none() {
        side.pending = Some(rel_path.to_string());
    }
    side.in_part |= !(gist.full || checked);
    // Updates are parts of their own (V14).
    let role = FileRole::parse(r.get_ref(2)?.as_str()?);
    if !matches!(role, FileRole::Update | FileRole::Dlc) || side.kind == GameKind::Unknown {
        let ext = extension(rel_path);
        let listed = gist.listed.map(|(_, size)| size);
        let holds = Holds::of(&ext, size, gist.read, listed);
        (side.content).add(&side.system, rel_path, &ext, holds, gist.read);
        side.content.listed = gist.listed;
        side.content.full = gist.full || checked;
        side.content.titled |= gist.title;
        side.content.serial |= gist.serial;
    }
    Ok(())
}

/// When the files of a game of the device were read: the first of them, and
/// whether the card's own file says what is known of one.
fn read_at(db: &LibraryDb, id: &str, full: bool) -> Result<(Option<i64>, bool), DeviceError> {
    let mut query = db.conn().prepare_cached(
        "SELECT rel_path, evidence_json, evidence_from FROM device_files WHERE device_game_id = ?1",
    )?;
    let mut rows = query.query([id])?;
    let mut first: Option<i64> = None;
    let mut from_card = false;
    while let Some(r) = rows.next()? {
        let json: Option<String> = r.get(1)?;
        if !is_learned(&r.get::<_, String>(0)?) {
            continue;
        }
        let known: Option<FileEvidence> = json.and_then(|j| serde_json::from_str(&j).ok());
        let Some(known) = known.filter(FileEvidence::is_read) else {
            continue;
        };
        let whole = known.items.iter().find_map(|e| match e {
            Evidence::Full { read_at, .. } if full => Some(*read_at),
            _ => None,
        });
        let at = whole.unwrap_or(known.at);
        first = Some(first.map_or(at, |f| f.min(at)));
        from_card |= r.get::<_, String>(2)? == "card";
    }
    Ok((first, from_card))
}

fn also_on(db: &LibraryDb, device_id: &str, game: &str) -> Result<Vec<String>, DeviceError> {
    let mut query = db.conn().prepare_cached(
        "SELECT DISTINCT d.nickname FROM device_games g
           JOIN device_storages s ON s.id = g.storage_id
           JOIN devices d ON d.id = s.device_id
         WHERE g.game_id = ?1 AND g.missing_since IS NULL AND d.id <> ?2
           AND d.profile_id = (SELECT profile_id FROM devices WHERE id = ?2)
         ORDER BY d.nickname",
    )?;
    let names = query.query_map([game, device_id], |r| r.get(0))?;
    Ok(names.collect::<rusqlite::Result<_>>()?)
}

/// The device of a game of the table.
pub fn device_of_game(db: &LibraryDb, device_game_id: &str) -> Result<String, DeviceError> {
    (db.conn())
        .query_row(
            "SELECT s.device_id FROM device_games g JOIN device_storages s ON s.id = g.storage_id
             WHERE g.id = ?1",
            [device_game_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(DeviceError::NotFound)
}
