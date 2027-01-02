//! Which of the user's cards is connected (devices spec V7). No single clue
//! says it: [`judge`] weighs them against every stored storage, and asks
//! when they do not settle it.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use unicode_normalization::UnicodeNormalization;

use super::card_format::CardId;
use super::card_store::{peek, read_copies, DiskCard, Peek};
use super::{
    inside, real_dir, real_file, AskWhy, DeviceError, DeviceStorage, Question, SampleFile,
};
use crate::cache::mtime_ns;
use crate::library::job_disks::same_time;
use crate::library::LibraryDb;
use crate::organize::file_system_is_fat32;
use crate::volumes::{MountedVolume, VolumeIdentity, VolumeResolver};
use crate::write::name_key;

/// Files kept to know a card again.
pub const SAMPLE: usize = 64;
/// Files that must be found, at least.
pub const ENOUGH: usize = 3;
/// And how many of the sample, in percent.
pub const PERCENT: usize = 80;
/// Points of percentage between a card and the next that resembles it.
pub const LEAD: usize = 20;

/// The volume's own id against the stored one, both by this route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdClue {
    Same,
    Other,
    /// One of them has none.
    Unknown,
}

/// The card id in Coverly's own file there against the stored one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardClue {
    Same,
    Other,
    /// One of them has none.
    Unknown,
}

/// What a connected folder has of one stored storage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Score {
    pub storage_id: String,
    pub id: IdClue,
    /// Its id was seen in two cards.
    pub shared: bool,
    /// Both totals known, by this route, and different.
    pub other_disk: bool,
    /// Files of its sample that are there.
    pub found: usize,
    pub sample: usize,
    pub card: CardClue,
    /// Its card id was seen in two cards.
    pub card_shared: bool,
    /// The card id is the same, and its place or its index are not what
    /// they should be.
    pub odd: Option<AskWhy>,
}

impl Score {
    /// The content says that it is this one.
    fn reaches(&self) -> bool {
        self.found >= ENOUGH && self.found * 100 >= self.sample * PERCENT
    }

    /// Hundredths of a point of percentage.
    fn points(&self) -> usize {
        self.found * 10_000 / self.sample.max(1)
    }

    /// `other` has so much of it there that `self` cannot be told from it.
    fn is_followed_by(&self, other: &Score) -> bool {
        other.reaches() || (other.found > 0 && self.points() < other.points() + LEAD * 100)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Sure,
    /// Why, and the storages it may be.
    Ask(AskWhy, Vec<String>),
    No,
}

/// Whether the connected folder that gave `scores` is the storage `target`.
/// Pure. `scores` has every stored storage, connected or not. The rules are
/// those of the table of spec V7, the ones that ask before the one that
/// recognises.
pub fn judge(target: &str, scores: &[Score]) -> Verdict {
    let Some(t) = scores.iter().find(|s| s.storage_id == target) else {
        return Verdict::No;
    };
    if t.other_disk && t.id != IdClue::Same && t.card != CardClue::Same {
        return Verdict::No;
    }
    let others = || (scores.iter()).filter(|s| s.storage_id != target && !s.other_disk);
    let ask = |why, with: &dyn Fn(&Score) -> bool| {
        let options = (scores.iter())
            .filter(|s| s.storage_id == target || (!s.other_disk && with(s)))
            .map(|s| s.storage_id.clone());
        Verdict::Ask(why, options.collect())
    };
    let changed = AskWhy::ChangedALot {
        found: t.found,
        sample: t.sample,
    };

    if let Some(verdict) = by_card(t, scores, changed) {
        return verdict;
    }
    // Its id on a disk of another size: a copy on a bigger card, or it was
    // formatted again.
    if t.other_disk {
        return ask(AskWhy::OtherCard, &|_| false);
    }
    // Its id is in two cards.
    if t.id == IdClue::Same && t.shared && t.card != CardClue::Same {
        return ask(AskWhy::SharedId, &|s| s.id == IdClue::Same);
    }
    // The id says one storage and the content another.
    if t.id == IdClue::Same && !t.reaches() && others().any(Score::reaches) {
        return ask(AskWhy::IdAndContentDisagree, &Score::reaches);
    }
    let named = |s: &Score| s.id == IdClue::Same && !s.reaches();
    if t.id != IdClue::Same && t.reaches() && others().any(named) {
        return ask(AskWhy::IdAndContentDisagree, &|s| named(s) || s.reaches());
    }
    match t.id {
        IdClue::Same if t.sample == 0 => ask(AskWhy::Empty, &|_| false),
        IdClue::Same if !t.reaches() => ask(changed, &|_| false),
        IdClue::Same => {
            // Its own id: one whose id is another is no rival.
            let rival = |s: &Score| s.id != IdClue::Other && t.is_followed_by(s);
            match others().any(rival) {
                true => ask(AskWhy::Alike, &rival),
                false => Verdict::Sure,
            }
        }
        IdClue::Other => {
            // The card is another one's, by its id and its content.
            if !t.reaches() || others().any(|s| s.id == IdClue::Same) {
                return Verdict::No;
            }
            let rival = |s: &Score| t.is_followed_by(s);
            match others().any(|s| s.id == IdClue::Unknown && rival(s)) {
                true => ask(AskWhy::Alike, &rival),
                false => ask(AskWhy::OtherCard, &rival),
            }
        }
        IdClue::Unknown if t.reaches() => {
            let rival = |s: &Score| t.is_followed_by(s);
            match others().any(rival) {
                true => ask(AskWhy::Alike, &rival),
                false => Verdict::Sure,
            }
        }
        // Nothing of it is there, or too little to say so.
        IdClue::Unknown if others().any(|s| s.reaches() || s.id == IdClue::Same) => Verdict::No,
        IdClue::Unknown if t.sample == 0 => {
            ask(AskWhy::Empty, &|s| s.sample == 0 && s.id == IdClue::Unknown)
        }
        IdClue::Unknown if t.sample < ENOUGH && t.found == t.sample => ask(changed, &|_| false),
        IdClue::Unknown => Verdict::No,
    }
}

/// Some games of `target`, which has no volume to say it, are in a card that
/// is of nobody else: it may be that one, with others since.
fn may_be_changed(target: &str, scores: &[Score]) -> bool {
    let of_another = |s: &Score| s.id == IdClue::Same || s.card == CardClue::Same || s.reaches();
    (scores.iter()).all(|s| match s.storage_id == target {
        true => s.found >= ENOUGH && s.card != CardClue::Other,
        false => !of_another(s),
    })
}

/// What Coverly's own file settles (spec V45). It never does alone: a
/// folder can be copied with it.
fn by_card(t: &Score, scores: &[Score], changed: AskWhy) -> Option<Verdict> {
    let others = || scores.iter().filter(|s| s.storage_id != t.storage_id);
    let ask = |why, with: &dyn Fn(&Score) -> bool| {
        let options = (scores.iter())
            .filter(|s| s.storage_id == t.storage_id || with(s))
            .map(|s| s.storage_id.clone());
        Some(Verdict::Ask(why, options.collect()))
    };
    let has_it = |s: &Score| s.card == CardClue::Same;
    let reaches = |s: &Score| !s.other_disk && s.reaches();
    let same_id = t.id == IdClue::Same;
    match t.card {
        // Its file on another volume, or on one of another size.
        CardClue::Same if t.id == IdClue::Other || t.other_disk => ask(AskWhy::MaybeCopy, &has_it),
        CardClue::Same if t.odd.is_some() => ask(t.odd?, &has_it),
        CardClue::Same if t.card_shared => ask(AskWhy::SharedId, &has_it),
        // Both ids: the same games in another card do not matter.
        CardClue::Same if same_id && (t.reaches() || t.sample == 0) => Some(Verdict::Sure),
        CardClue::Same if same_id || t.reaches() => None,
        CardClue::Same if others().any(reaches) => ask(AskWhy::IdAndContentDisagree, &reaches),
        CardClue::Same if t.sample == 0 => ask(AskWhy::Empty, &|_| false),
        CardClue::Same => ask(changed, &|_| false),
        // It is the file of another one.
        CardClue::Other if others().any(has_it) => match same_id && !t.shared {
            true => ask(AskWhy::IdAndContentDisagree, &has_it),
            false => Some(Verdict::No),
        },
        CardClue::Other if same_id || t.reaches() => ask(AskWhy::OtherCard, &|_| false),
        CardClue::Other => Some(Verdict::No),
        CardClue::Unknown if same_id && !t.shared && others().any(has_it) => {
            ask(AskWhy::IdAndContentDisagree, &has_it)
        }
        CardClue::Unknown => None,
    }
}

/// Where a storage is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageMatch {
    /// `answered`: only because the user said so, and it is not confirmed
    /// yet. It can be read; who writes must ask again (spec V7).
    Sure {
        path: PathBuf,
        answered: bool,
    },
    Ask(Question),
    Offline,
}

/// What the user said of the cards that are connected. It lasts while each
/// one stays mounted with what it had.
#[derive(Clone, Debug, Default)]
pub struct Answers(Vec<Answer>);

#[derive(Clone, Debug)]
struct Answer {
    volume_id: String,
    /// Its number, if known: the id may be the one of the slot.
    serial: Option<u32>,
    mount: PathBuf,
    place: PathBuf,
    storage: String,
    yes: bool,
    /// The sample there was then: a read stores another one.
    sample: Vec<SampleFile>,
    /// Shared by the copies of the answers: a job renews it for all.
    signature: Arc<AtomicU64>,
    /// The user was asked again, before writing.
    confirmed: bool,
}

impl Answer {
    fn is_as_it_was(&self) -> bool {
        self.signature.load(Ordering::Relaxed) == signature(&self.place, &self.sample)
    }
}

/// The answers about a card that held when a job began on it. What Coverly
/// itself writes or deletes there does not make it another card.
#[derive(Debug, Default)]
pub(super) struct Held(Vec<Answer>);

impl Held {
    /// Only while the card has been the same disk since then.
    pub fn renew(self) {
        for a in self.0 {
            (a.signature).store(signature(&a.place, &a.sample), Ordering::Relaxed);
        }
    }
}

impl Answers {
    /// The answers about the folder at `place` that hold now.
    pub(super) fn holding(&self, place: &Path) -> Held {
        let at = self.0.iter().filter(|a| a.place == place);
        Held(at.filter(|a| a.is_as_it_was()).cloned().collect())
    }

    /// The folder at `place` is `storage`.
    pub fn say(&mut self, r: &dyn VolumeResolver, place: &Path, storage: &DeviceStorage) {
        self.put(r, place, storage, true);
    }

    /// The folder at `place` is another one.
    pub fn deny(&mut self, r: &dyn VolumeResolver, place: &Path, storage: &DeviceStorage) {
        self.put(r, place, storage, false);
    }

    /// Forgets what was said of `storage`.
    pub fn forget(&mut self, storage: &str) {
        self.0.retain(|a| a.storage != storage);
    }

    /// Forgets the cards that left.
    pub fn keep_mounted(&mut self, mounted: &[MountedVolume]) {
        self.0.retain(|a| {
            (mounted.iter()).any(|m| m.identity.id == a.volume_id && m.mount == a.mount)
        });
    }

    fn put(&mut self, r: &dyn VolumeResolver, place: &Path, storage: &DeviceStorage, yes: bool) {
        let Some(v) = r.identity(place) else {
            return;
        };
        self.0.retain(|a| {
            // One folder is one card, and one card is in one folder.
            a.place != place || (a.storage != storage.id && !(yes && a.yes))
        });
        if yes {
            self.0.retain(|a| !(a.yes && a.storage == storage.id));
        }
        self.0.push(Answer {
            volume_id: v.id,
            serial: r.serial(place),
            mount: v.mount,
            place: place.to_path_buf(),
            storage: storage.id.clone(),
            yes,
            sample: storage.sample.clone(),
            signature: Arc::new(signature(place, &storage.sample).into()),
            confirmed: false,
        });
    }

    /// «Yes, it is this one»: from now on it can be written on. Also when
    /// it was only what was left after a no to another one.
    pub fn confirm(&mut self, r: &dyn VolumeResolver, place: &Path, storage: &DeviceStorage) {
        let said = |a: &Answer| a.yes && a.storage == storage.id && a.place == place;
        if !self.0.iter().any(said) {
            self.say(r, place, storage);
        }
        for a in self.0.iter_mut().filter(|a| said(a)) {
            a.confirmed = true;
        }
    }

    fn is_confirmed(&self, storage: &str) -> bool {
        (self.0.iter()).any(|a| a.yes && a.storage == storage && a.confirmed)
    }

    /// What was said of `storage` at `place`, if it still holds.
    fn about(
        &self,
        r: &dyn VolumeResolver,
        v: &VolumeIdentity,
        place: &Path,
        storage: &DeviceStorage,
    ) -> Option<bool> {
        let a = (self.0.iter()).find(|a| {
            a.storage == storage.id && a.place == place && a.volume_id == v.id && a.mount == v.mount
        })?;
        let same_number = (a.serial.zip(r.serial(place))).is_none_or(|(then, now)| then == now);
        let holds = same_number
            && a.is_as_it_was()
            && (a.sample == storage.sample || {
                let found = (storage.sample.iter()).filter(|f| is_there(place, f));
                found.count() * 100 >= storage.sample.len() * PERCENT
            });
        holds.then_some(a.yes)
    }

    /// After a read was stored: if its content already says which card it
    /// is by itself, there is no need of what was said of it.
    pub fn settle(
        &mut self,
        db: &LibraryDb,
        r: &dyn VolumeResolver,
        storage: &str,
    ) -> Result<(), DeviceError> {
        let mut without = self.clone();
        without.forget(storage);
        let found = resolve_storage(db, r, storage, &without)?;
        let by_itself = matches!(
            found,
            StorageMatch::Sure {
                answered: false,
                ..
            }
        );
        if by_itself || !self.is_confirmed(storage) && matches!(found, StorageMatch::Sure { .. }) {
            *self = without;
        }
        Ok(())
    }
}

/// What a folder holds, as far as it tells that another one took its place:
/// which files of the sample are there, and some names of the folder unless
/// it was in a phone (spec V11). Only its hash is kept.
fn signature(place: &Path, sample: &[SampleFile]) -> u64 {
    let mut hash = DefaultHasher::new();
    for f in sample {
        is_there(place, f).hash(&mut hash);
    }
    if fs::symlink_metadata(place.join("Android")).is_err() {
        let mut names: Vec<_> = (fs::read_dir(place).into_iter().flatten().flatten())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.') && n != "System Volume Information")
            .collect();
        names.sort_unstable();
        names.truncate(SAMPLE);
        names.hash(&mut hash);
    }
    hash.finish()
}

/// `file` is in `place` with its size and, but for the hours a FAT card
/// changes with the time zone, its date. Its name in either Unicode form:
/// macOS writes one and most others the other.
pub(super) fn is_there(place: &Path, file: &SampleFile) -> bool {
    let same = |rel: &str| {
        real_file(place, rel).is_ok_and(|(_, m)| {
            m.len() == file.size
                && m.modified()
                    .is_ok_and(|t| same_time(mtime_ns(t), file.mtime_ns))
        })
    };
    let rel = &file.rel_path;
    same(rel)
        || (!rel.is_ascii()
            && [rel.nfc().collect::<String>(), rel.nfd().collect()]
                .iter()
                .any(|other| other != rel && same(other)))
}

/// The id of the volume `v` against the one of `s`. A number of the volume
/// that both have is worth more than its id, which on Windows may be the
/// one of the slot. An id of another system tells nothing.
pub(super) fn id_clue(s: &DeviceStorage, v: &VolumeIdentity, serial: Option<u32>) -> IdClue {
    let clue = |same| if same { IdClue::Same } else { IdClue::Other };
    let known = |n: Option<u32>| n.filter(|n| *n != 0);
    if let (Some(then), Some(now)) = (known(s.volume_serial), known(serial)) {
        return clue(then == now);
    }
    let kind = |id: &str| id.split(':').next().map(str::to_string);
    if s.is_imported() || s.volume_weak || v.weak || kind(&s.volume_id) != kind(&v.id) {
        return IdClue::Unknown;
    }
    clue(s.volume_id == v.id)
}

/// Game files only, those no other storage has first: they are the ones
/// that tell two cards apart. The rest from all over the card.
pub fn take_sample(games: &[SampleFile], others: &[&DeviceStorage]) -> Vec<SampleFile> {
    let key = |f: &SampleFile| (name_key(&f.rel_path), f.size);
    let elsewhere: HashSet<_> = (others.iter())
        .flat_map(|s| s.sample.iter().map(key))
        .collect();
    let (common, own): (Vec<_>, Vec<_>) = games.iter().partition(|f| elsewhere.contains(&key(f)));
    let some = |all: &[&SampleFile], most: usize| -> Vec<SampleFile> {
        let n = most.min(all.len());
        (0..n).map(|i| all[i * all.len() / n].clone()).collect()
    };
    let mut out = some(&own, SAMPLE);
    out.extend(some(&common, SAMPLE - out.len()));
    out.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    out
}

/// Where the storage `storage_id` is connected, if it is certain. The only
/// way from a stored storage to a path. It writes nothing, and looks only
/// at the files of the samples. One that came in a copy of a library is
/// never certain before the user says it, whatever the card has.
pub fn resolve_storage(
    db: &LibraryDb,
    r: &dyn VolumeResolver,
    storage_id: &str,
    answers: &Answers,
) -> Result<StorageMatch, DeviceError> {
    let all: Vec<DeviceStorage> = (db.devices()?.into_iter())
        .flat_map(|d| d.storages)
        .collect();
    let target = (all.iter())
        .find(|s| s.id == storage_id)
        .ok_or(DeviceError::NotFound)?;
    let mut sure: Vec<(PathBuf, bool)> = Vec::new();
    let mut asked: Option<Question> = None;
    for volume in r.mounted() {
        inside(&volume.mount, &target.rel_path)?;
        // The way to it had no links when it was added.
        let Ok(place) = real_dir(&volume.mount, &target.rel_path) else {
            continue;
        };
        let v = &volume.identity;
        match answers.about(r, v, &place, target) {
            Some(true) => {
                return Ok(StorageMatch::Sure {
                    path: place,
                    answered: !answers.is_confirmed(&target.id),
                })
            }
            Some(false) => continue,
            None => {}
        }
        // The user said it is another of them, or that it is not one.
        let said = |s: &DeviceStorage| {
            let there = real_dir(&volume.mount, &s.rel_path).ok()?;
            answers.about(r, v, &there, s)
        };
        let here = |s: &&DeviceStorage| s.rel_path == target.rel_path;
        if all.iter().filter(here).any(|s| said(s) == Some(true)) {
            continue;
        }
        let (denied, left): (Vec<_>, Vec<_>) = all.iter().partition(|s| said(s) == Some(false));
        let serial = r.serial(&volume.mount);
        let total = r.space(&volume.mount).map(|s| s.total);
        let own_file = peek(&place);
        let mut scores = left
            .iter()
            .map(|s| score(s, target, &volume, serial, total, &own_file))
            .collect::<Result<Vec<_>, _>>()?;
        for s in scores.iter_mut().filter(|s| s.storage_id == target.id) {
            if s.card == CardClue::Same {
                s.odd = oddity(target, &place, &own_file, total);
            }
        }
        let own = scores.iter().find(|s| s.storage_id == target.id);
        let named = !target.is_imported() && v.id == target.volume_id;
        if !own.is_some_and(|s| {
            s.found > 0 || s.id == IdClue::Same || s.card == CardClue::Same || named
        }) {
            continue;
        }
        let verdict = match judge(&target.id, &scores) {
            Verdict::Sure if target.is_imported() => {
                Verdict::Ask(AskWhy::Imported, vec![target.id.clone()])
            }
            Verdict::Ask(_, options) if target.is_imported() => {
                Verdict::Ask(AskWhy::Imported, options)
            }
            Verdict::No if target.is_imported() && may_be_changed(&target.id, &scores) => {
                Verdict::Ask(AskWhy::Imported, vec![target.id.clone()])
            }
            verdict => verdict,
        };
        match verdict {
            Verdict::Sure => sure.push((place, !denied.is_empty())),
            Verdict::Ask(why, options) => {
                asked.get_or_insert(Question {
                    why,
                    path: place,
                    options,
                });
            }
            Verdict::No => {}
        }
    }
    let twice = sure.len() > 1;
    Ok(match (sure.into_iter().next(), asked) {
        (Some((path, _)), _) if twice => StorageMatch::Ask(Question {
            why: AskWhy::Alike,
            path,
            options: vec![target.id.clone()],
        }),
        (Some((path, answered)), _) => StorageMatch::Sure { path, answered },
        (None, Some(question)) => StorageMatch::Ask(question),
        (None, None) => StorageMatch::Offline,
    })
}

/// How much of `s` is in `volume`, where `target` is looked for.
fn score(
    s: &DeviceStorage,
    target: &DeviceStorage,
    volume: &MountedVolume,
    serial: Option<u32>,
    total: Option<u64>,
    own_file: &Peek,
) -> Result<Score, DeviceError> {
    inside(&volume.mount, &s.rel_path)?;
    let place = real_dir(&volume.mount, &s.rel_path).ok();
    let mut id = id_clue(s, &volume.identity, serial);
    if id == IdClue::Same && s.rel_path != target.rel_path {
        // Another folder of the same disk is another device.
        id = IdClue::Other;
    }
    Ok(Score {
        storage_id: s.id.clone(),
        id,
        shared: s.volume_shared,
        other_disk: matches!((s.disk_total, total), (Some(then), Some(now)) if then != now),
        found: place.map_or(0, |place| {
            s.sample.iter().filter(|f| is_there(&place, f)).count()
        }),
        sample: s.sample.len(),
        card: match (&s.card_id, &own_file.id) {
            (Some(then), Some(now)) if then == now.as_str() => CardClue::Same,
            (Some(_), Some(_)) => CardClue::Other,
            _ => CardClue::Unknown,
        },
        card_shared: s.card_shared,
        odd: None,
    })
}

/// Coverly's file at `place` is the one of `s`: whether it is where it was
/// written, and its index the remembered one or one that comes from it.
fn oddity(s: &DeviceStorage, place: &Path, found: &Peek, total: Option<u64>) -> Option<AskWhy> {
    // Each system counts the size in its own way.
    let noted = (found.identity.as_ref()).filter(|i| i.os == std::env::consts::OS);
    if let Some(i) = noted {
        let fat32 = Some(file_system_is_fat32(place));
        let differ = |a: Option<u64>, b: Option<u64>| a.zip(b).is_some_and(|(a, b)| a != b);
        let moved =
            differ(i.total, total) || i.fat32.zip(fat32).is_some_and(|(then, now)| then != now);
        // The user said it is this one, and its file is not written yet.
        let known = total.is_some() && s.disk_total == total && s.fat32 == fat32;
        if moved && !known {
            return Some(AskWhy::MaybeCopy);
        }
    }
    let known = s.card_index.as_ref()?;
    let head = &found.head.as_ref()?.line;
    if known.is(head) || (head.no > known.no && head.comes_from(known)) {
        return None;
    }
    // The first line is not proven: now all of it.
    let copies = read_copies(&DiskCard::to_read(place), found.id.as_ref(), i64::MAX / 2);
    let newest = &copies.newest?.1.head.line;
    if newest.no > known.no {
        return (!newest.comes_from(known)).then_some(AskWhy::OtherBranch);
    }
    // One damaged copy beside an older one is a write that was cut.
    (copies.both && !known.is(newest)).then_some(AskWhy::OlderCopy)
}

/// The devices whose games are in the folder at `place`, which is not known
/// to be any of them: its user has to say.
pub fn alike(db: &LibraryDb, place: &Path) -> Result<Vec<String>, DeviceError> {
    let mut out = Vec::new();
    for device in db.devices()? {
        let here = |s: &DeviceStorage| {
            let found = s.sample.iter().filter(|f| is_there(place, f)).count();
            found >= ENOUGH && found * 100 >= s.sample.len() * PERCENT
        };
        if device.storages.iter().any(here) {
            out.push(device.id);
        }
    }
    Ok(out)
}

/// Two mounted volumes with one id: marks its storages as shared, since
/// from now on that id settles nothing. True when something changed.
pub fn note_clones(db: &mut LibraryDb, r: &dyn VolumeResolver) -> Result<bool, DeviceError> {
    let mounted: Vec<_> = (r.mounted().into_iter())
        .filter(|m| !m.identity.weak)
        .map(|m| (r.serial(&m.mount), m))
        .collect();
    let mut changed = false;
    for (i, (serial, a)) in mounted.iter().enumerate() {
        let twin = mounted[i + 1..].iter().any(|(other, b)| {
            // Two numbers under one id are two cards in one slot.
            a.identity.id == b.identity.id
                && a.mount != b.mount
                && serial.zip(*other).is_none_or(|(x, y)| x == y)
        });
        if twin {
            changed |= db.conn().execute(
                "UPDATE device_storages SET volume_shared = 1
                 WHERE volume_id = ?1 AND volume_weak = 0 AND volume_shared = 0",
                [&a.identity.id],
            )? > 0;
        }
    }
    // And the ones with one file of Coverly's.
    let folders: BTreeSet<String> = (db.devices()?.into_iter())
        .flat_map(|d| d.storages)
        .filter(|s| s.card_id.is_some())
        .map(|s| s.rel_path)
        .collect();
    let mut seen: HashSet<CardId> = HashSet::new();
    for place in (r.mounted().iter())
        .flat_map(|m| folders.iter().filter_map(|f| real_dir(&m.mount, f).ok()))
        .collect::<BTreeSet<_>>()
    {
        let Some(id) = peek(&place).id else {
            continue;
        };
        if !seen.insert(id.clone()) {
            changed |= db.conn().execute(
                "UPDATE device_storages SET card_shared = 1
                 WHERE card_id = ?1 AND card_shared = 0",
                [id.as_str()],
            )? > 0;
        }
    }
    Ok(changed)
}
