//! One gather: every game, every kind of image, every source. A source that
//! stops answering is set aside and the run goes on with the others; it
//! pauses only when no online source is left and waiting can help.

use std::time::Instant;

use super::*;
use crate::fill::search::Gap;
use crate::net::NetError;
use crate::plan::confidence;
use crate::progress::Ending;
use crate::sources::TroubleKind;

/// The server of the name catalogues, as a source in trouble. It gives no
/// art: the search goes on by file name without it.
pub const CATALOGUES_ID: &str = "libretro-database";

/// What it waits when the source did not say how long.
const DEFAULT_WAIT: Duration = Duration::from_secs(5);

/// A source this run does not ask any more.
struct Aside {
    why: String,
    /// The pause it causes once nobody else is left. None when waiting does
    /// not help: a refused key, a used-up quota, a server that is down.
    pause: Option<PauseKind>,
    /// It answers from what it keeps, so it goes on being asked.
    keeps: bool,
    /// Asked to slow down: when it may be asked again.
    again: Option<Instant>,
}

/// A server's fault: the item that met it, and the address.
struct Fault {
    at: usize,
    url: String,
}

pub(super) struct Run<'a> {
    pub targets: &'a [GatherTarget],
    pub systems: &'a SystemDb,
    pub sources: &'a [&'a dyn ArtSource],
    pub identifier: &'a Identifier<'a>,
    pub cache: &'a Cache,
    pub opts: &'a GatherOptions,
    pub progress: &'a dyn ProgressSink,
    pub cancel: &'a AtomicBool,
    pub out: Gathered,
    /// Online sources that have something to offer here.
    online: BTreeSet<String>,
    aside: BTreeMap<String, Aside>,
    /// The last fault of each server, until it answers well: one broken page
    /// is not an outage, nor are those of one game; two games in a row are.
    broken: BTreeMap<String, Fault>,
    /// Games a source did not ask about, to spare its daily limit.
    held: BTreeMap<String, BTreeSet<PathBuf>>,
    /// Items that no catalogue named because it could not be had: without
    /// an image, nobody can say that there is none.
    unnamed: BTreeSet<usize>,
    /// Systems whose identification failure was already reported: a DAT that
    /// cannot be read fails every ROM of the system the same way.
    warned: BTreeSet<String>,
    /// (item, kind of image) → source and why it gave nothing.
    errors: BTreeMap<(usize, Media), Vec<(String, String)>>,
    /// The target of each item of `out`.
    target_of: Vec<usize>,
    /// What was said of each item of `out` that is over.
    endings: Vec<Option<Ending>>,
}

impl<'a> Run<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        targets: &'a [GatherTarget],
        systems: &'a SystemDb,
        sources: &'a [&'a dyn ArtSource],
        identifier: &'a Identifier<'a>,
        cache: &'a Cache,
        opts: &'a GatherOptions,
        progress: &'a dyn ProgressSink,
        cancel: &'a AtomicBool,
    ) -> Run<'a> {
        let wanted: BTreeSet<(&str, Media)> = targets
            .iter()
            .flat_map(|t| t.media.iter().map(|m| (t.system_id.as_str(), *m)))
            .collect();
        let offers = |src: &&&dyn ArtSource| {
            wanted
                .iter()
                .any(|(id, m)| systems.get(id).is_some_and(|s| src.offers(s, *m)))
        };
        let online = sources.iter().filter(|s| !s.is_local()).filter(offers);
        Run {
            targets,
            systems,
            sources,
            identifier,
            cache,
            opts,
            progress,
            cancel,
            out: Gathered::default(),
            online: online.map(|s| s.id().to_string()).collect(),
            aside: BTreeMap::new(),
            broken: BTreeMap::new(),
            held: BTreeMap::new(),
            unnamed: BTreeSet::new(),
            warned: BTreeSet::new(),
            errors: BTreeMap::new(),
            target_of: Vec::new(),
            endings: Vec::new(),
        }
    }

    pub fn go(mut self) -> Gathered {
        let targets = self.targets;
        let total = targets.len();
        self.progress.event(ProgressEvent::Started {
            phase: Phase::Gather,
            total,
        });
        for (n, t) in targets.iter().enumerate() {
            if self.cancel.load(Ordering::SeqCst) {
                self.out.cancelled = true;
                break;
            }
            let Some(system) = self.systems.get(&t.system_id) else {
                continue;
            };
            self.progress.event(ProgressEvent::Item {
                phase: Phase::Gather,
                done: n,
                total,
                label: t.rom.stem.clone(),
            });
            let identity = self.identity(t, system);
            self.out.items.push(GatherItem {
                target: summary(t),
                identity,
                candidates: BTreeMap::new(),
                errors: BTreeMap::new(),
            });
            self.target_of.push(n);
            self.endings.push(None);
            self.item(t, system);
            if self.out.paused.is_some() {
                break;
            }
            self.over(self.out.items.len() - 1, n + 1, total);
        }
        if !self.out.cancelled && self.out.paused.is_none() {
            self.ask_again();
        }
        self.finish()
    }

    /// Says what item `at` came to, now that nobody is left to ask.
    fn over(&mut self, at: usize, done: usize, total: usize) {
        let ending = self.ending(at);
        let before = self.endings[at].replace(ending);
        self.progress.event(ProgressEvent::Ended {
            phase: Phase::Gather,
            done,
            total,
            ending,
            before,
        });
    }

    fn ending(&self, at: usize) -> Ending {
        let item = &self.out.items[at];
        let (mut found, mut missed) = (false, false);
        for &media in &item.target.media {
            let sure = |c: &Candidate| confidence(c) >= self.opts.least;
            if item
                .candidates
                .get(&media)
                .is_some_and(|c| c.iter().any(sure))
            {
                found = true;
            } else {
                missed |= self.not_searched(at, media);
            }
        }
        match (found, missed) {
            (true, false) => Ending::Found,
            (true, true) => Ending::FoundPartly,
            (false, true) => Ending::NotSearched,
            (false, false) => Ending::Nothing,
        }
    }

    /// Whether item `at` has no image of `media` because somebody who could
    /// have it did not answer, by the rule the plan uses.
    fn not_searched(&self, at: usize, media: Media) -> bool {
        let t = &self.out.items[at].target;
        let silent = self.out.unanswered.get(&(t.path.clone(), media));
        let Some(gaps) = &self.opts.gaps else {
            return silent.is_some();
        };
        let mut all = gaps.off.clone();
        all.extend(silent.into_iter().flatten().cloned());
        let nameless = |t: &SourceTrouble| t.source == CATALOGUES_ID;
        if self.unnamed.contains(&at) && self.out.troubles.iter().any(nameless) {
            all.insert(CATALOGUES_ID.to_string());
        }
        let troubles: Vec<SourceTrouble> = gaps
            .troubles
            .iter()
            .chain(&self.out.troubles)
            .cloned()
            .collect();
        matches!(
            gaps.facts.gap(&t.system_id, media, &all, &troubles),
            Gap::NotSearched { .. }
        )
    }

    fn tell_troubles(&self) {
        let now = self.out.troubles.clone();
        self.progress.event(ProgressEvent::Troubles(now));
    }

    /// What `t` is. The name catalogues that do not answer never stop the
    /// run: their server is left alone and the games go by file name, or by
    /// nothing when only their contents count.
    fn identity(&mut self, t: &GatherTarget, system: &System) -> Identity {
        let (identifier, at) = (self.identifier, self.out.items.len());
        let by_name =
            || identifier.unidentified(names::parse_name(t.rom.title_stem(), t.strip_numbering));
        if !self.opts.identify {
            return by_name();
        }
        identifier.take_lacked();
        let ask = || identifier.identify(&t.rom, system, t.strip_numbering);
        let e = match ask() {
            Ok(i) => return self.named(i),
            Err(e) => e,
        };
        let outage = match &e {
            DatError::Net(n) if n.pauses() => SourceError::Net(n.clone()).trouble(),
            DatError::Net(n) if is_fault(&mut self.broken, CATALOGUES_ID, at, n) => {
                Some(TroubleKind::NotResponding)
            }
            _ => None,
        };
        if let Some(kind) = outage {
            identifier.rest_catalogues();
            let instead = match by_name().method {
                IdMethod::Unknown => "a game they do not have here is not identified",
                _ => "file names are used",
            };
            let why = format!("the name catalogues are not responding ({e}); {instead}");
            self.note(CATALOGUES_ID, kind, why, false);
            return match ask() {
                Ok(i) => self.named(i),
                Err(_) => {
                    self.unnamed.insert(at);
                    by_name()
                }
            };
        }
        // The first fault of an outage says no more than this.
        if matches!(e, DatError::Net(_) | DatError::Unavailable { .. }) {
            self.unnamed.insert(at);
        }
        if self.warned.insert(t.system_id.clone()) {
            self.warn(format!("{}: identification failed: {e}", t.folder));
        }
        by_name()
    }

    /// Notes whether the next item has its name from a catalogue or could
    /// not have it.
    fn named(&mut self, i: Identity) -> Identity {
        if self.identifier.take_lacked() && i.canonical.is_none() {
            self.unnamed.insert(self.out.items.len());
        }
        i
    }

    /// Asks every source for each image of the last item, until nobody is
    /// left to ask.
    fn item(&mut self, t: &GatherTarget, system: &System) {
        let at = self.out.items.len() - 1;
        for &media in &t.media {
            for &src in self.sources {
                self.ask(at, t, system, media, src);
            }
            if let Some((reason, kind)) = self.nobody_left(t, media) {
                // The media not searched to the end say so, so they never
                // read as "no art".
                let from = t.media.iter().position(|m| *m == media).unwrap_or(0);
                for &m in &t.media[from..] {
                    self.out.items[at].candidates.remove(&m);
                    self.errors
                        .insert((at, m), vec![(String::new(), format!("paused: {reason}"))]);
                    let online = self.sources.iter().filter(|s| !s.is_local());
                    self.out.unanswered.insert(
                        (t.rom.path.clone(), m),
                        online.map(|s| s.id().to_string()).collect(),
                    );
                }
                self.out.paused = Some(reason);
                self.out.pause_kind = Some(kind);
                return;
            }
        }
    }

    /// Asks `src` for one image of item `at`. False when it gave no answer.
    fn ask(
        &mut self,
        at: usize,
        t: &GatherTarget,
        system: &System,
        media: Media,
        src: &dyn ArtSource,
    ) -> bool {
        let id = src.id().to_string();
        let resting = self.aside.get(&id).map(|a| (a.why.clone(), a.keeps));
        let identity = &self.out.items[at].identity;
        let may_ask = resting.as_ref().is_none_or(|(_, keeps)| *keeps);
        let answer = match kept_candidates(src, system, media, identity, t, self.cache, self.opts) {
            Some(found) => Ok((found, false)),
            None if may_ask => {
                ask_candidates(src, system, media, identity, t, self.cache, self.opts)
                    // What it keeps says nothing about its server today.
                    .map(|(found, asked)| (found, asked && resting.is_none()))
            }
            None => {
                // Said again per item, so a plan with nothing else says why.
                let why = resting.map(|(why, _)| why).unwrap_or_default();
                self.gave_nothing(at, t, media, &id, why);
                return false;
            }
        };
        let unit = (id.clone(), system.id.clone(), media);
        match answer {
            Ok((found, asked)) => {
                if !src.is_local() {
                    self.out.searched.insert(unit);
                }
                // A list from the cache says nothing about the source today:
                // only a real answer counts (D29).
                if asked {
                    self.answered(&id);
                }
                self.out.items[at]
                    .candidates
                    .entry(media)
                    .or_default()
                    .extend(found);
                true
            }
            Err(e) => {
                let why = self.failed(src, at, &e);
                // It has nothing of that system: that is an answer.
                let known = matches!(e, SourceError::SystemUnavailable { .. });
                if known && !src.is_local() {
                    self.out.searched.insert(unit);
                }
                if matches!(e, SourceError::NotAsked { .. }) {
                    let games = self.held.entry(id.clone()).or_default();
                    games.insert(t.rom.path.clone());
                }
                if known || src.is_local() {
                    self.error(at, media, &id, why);
                } else {
                    self.gave_nothing(at, t, media, &id, why);
                }
                known
            }
        }
    }

    fn error(&mut self, at: usize, media: Media, id: &str, why: String) {
        let all = self.errors.entry((at, media)).or_default();
        all.push((id.to_string(), why));
    }

    fn gave_nothing(&mut self, at: usize, t: &GatherTarget, media: Media, id: &str, why: String) {
        self.error(at, media, id, why);
        let silent = self.out.unanswered.entry((t.rom.path.clone(), media));
        silent.or_default().insert(id.to_string());
    }

    /// `id` answered now: its server is well, and so is the connection.
    fn answered(&mut self, id: &str) {
        self.broken.remove(id);
        self.out.answered.insert(id.to_string());
        self.out
            .asked_at
            .entry(id.to_string())
            .or_insert_with(now_unix);
        let mut other = false;
        for t in &mut self.out.troubles {
            if t.kind == TroubleKind::Offline && t.source != id {
                t.kind = TroubleKind::NotResponding;
                other = true;
            }
        }
        if other {
            self.tell_troubles();
        }
    }

    /// Notes what `e` says about its source, sets it aside when it is not
    /// worth asking again in this run, and gives the reason to show.
    fn failed(&mut self, src: &dyn ArtSource, at: usize, e: &SourceError) -> String {
        let id = src.id();
        let down = match e {
            SourceError::Net(n) => is_fault(&mut self.broken, id, at, n),
            SourceError::NotResponding { .. } => src.is_down(),
            _ => false,
        };
        let why = match e {
            SourceError::Net(_) if down => {
                SourceError::NotResponding { source: id.into() }.to_string()
            }
            SourceError::Net(n) if n.pauses() => format!("{id}: {n}"),
            _ => e.to_string(),
        };
        let kind = e.trouble().or(down.then_some(TroubleKind::NotResponding));
        if let Some(kind) = kind {
            // Questions held back are counted, and said once at the end.
            let held_back = matches!(e, SourceError::NotAsked { .. });
            self.note(id, kind, why.clone(), held_back);
        }
        let pause = e.pause_kind();
        if let SourceError::Net(NetError::RateLimited {
            retry_after: Some(wait),
            ..
        }) = e
        {
            let wait = i64::try_from(wait.as_secs()).unwrap_or(i64::MAX);
            let until = now_unix().saturating_add(wait);
            self.out.waits.insert(id.to_string(), until);
        }
        if (down || pause.is_some() || e.is_source_wide()) && !self.aside.contains_key(id) {
            let again = match e {
                SourceError::Net(NetError::RateLimited { retry_after, .. }) => {
                    Instant::now().checked_add(retry_after.unwrap_or(DEFAULT_WAIT))
                }
                _ => None,
            };
            let aside = Aside {
                why: why.clone(),
                pause,
                keeps: src.rest(),
                again,
            };
            self.aside.insert(id.to_string(), aside);
        }
        why
    }

    /// Records a trouble, and says it once: an outage comes back with every
    /// game. A source has one trouble, the last that was seen.
    fn note(&mut self, id: &str, kind: TroubleKind, why: String, held_back: bool) {
        match self.out.troubles.iter_mut().find(|t| t.source == id) {
            // Somebody else has answered since.
            Some(t) if t.kind == TroubleKind::NotResponding && kind == TroubleKind::Offline => {}
            Some(t) if t.kind == kind => {}
            Some(t) => {
                t.kind = kind;
                self.tell_troubles();
            }
            None => {
                if !held_back {
                    self.warn(why);
                }
                self.out.asked_at.insert(id.to_string(), now_unix());
                self.out.troubles.push(SourceTrouble {
                    source: id.to_string(),
                    kind,
                });
                self.tell_troubles();
            }
        }
    }

    fn warn(&mut self, w: String) {
        self.progress.event(ProgressEvent::Warning(w.clone()));
        self.out.warnings.push(w);
    }

    /// Why the run stops here: no online source is left, this image was not
    /// answered by one of them, and that one may answer later.
    fn nobody_left(&self, t: &GatherTarget, media: Media) -> Option<(String, PauseKind)> {
        if self.online.iter().any(|id| !self.aside.contains_key(id)) {
            return None;
        }
        let silent = self.out.unanswered.get(&(t.rom.path.clone(), media))?;
        silent.iter().find_map(|id| {
            let a = self.aside.get(id)?;
            Some((a.why.clone(), a.pause?))
        })
    }

    /// Once everything else is searched, asks the sources that wanted a
    /// short wait for what they left out.
    fn ask_again(&mut self) {
        for &src in self.sources {
            let id = src.id();
            let Some(at) = self.aside.get(id).and_then(|a| a.again) else {
                continue;
            };
            if at.saturating_duration_since(Instant::now()) > self.opts.limited_wait {
                continue;
            }
            self.progress.event(ProgressEvent::Asking {
                source: Some(id.to_string()),
            });
            self.wait_until(at);
            self.progress.event(ProgressEvent::Asking { source: None });
            if !self.out.cancelled {
                self.ask_rest(src);
            }
            if self.out.cancelled {
                return;
            }
        }
    }

    fn wait_until(&mut self, at: Instant) {
        loop {
            if self.cancel.load(Ordering::SeqCst) {
                self.out.cancelled = true;
                return;
            }
            let left = at.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            std::thread::sleep(left.min(Duration::from_millis(100)));
        }
    }

    /// Asks `src`, set aside, for every image it has not answered about,
    /// counting the games that have one.
    fn ask_rest(&mut self, src: &dyn ArtSource) {
        let id = src.id();
        src.wake();
        self.aside.remove(id);
        let targets = self.targets;
        let left: Vec<usize> = (0..self.target_of.len())
            .filter(|at| {
                let t = &targets[self.target_of[*at]];
                t.media.iter().any(|m| {
                    let silent = self.out.unanswered.get(&(t.rom.path.clone(), *m));
                    silent.is_some_and(|s| s.contains(id))
                })
            })
            .collect();
        for (done, &at) in left.iter().enumerate() {
            let t = &targets[self.target_of[at]];
            self.progress.event(ProgressEvent::Item {
                phase: Phase::Gather,
                done,
                total: left.len(),
                label: t.rom.stem.clone(),
            });
            let Some(system) = self.systems.get(&t.system_id) else {
                continue;
            };
            for &media in &t.media {
                if self.cancel.load(Ordering::SeqCst) {
                    self.out.cancelled = true;
                    return;
                }
                let key = (t.rom.path.clone(), media);
                let silent = self.out.unanswered.get_mut(&key);
                if !silent.is_some_and(|s| s.remove(id)) {
                    continue;
                }
                if self.out.unanswered[&key].is_empty() {
                    self.out.unanswered.remove(&key);
                }
                if let Some(all) = self.errors.get_mut(&(at, media)) {
                    all.retain(|(source, _)| source != id);
                }
                self.ask(at, t, system, media, src);
                if self.aside.contains_key(id) {
                    return self.over(at, done, left.len());
                }
            }
            self.over(at, done + 1, left.len());
        }
        // It answered for all of them: there is nothing left to say.
        let limited = |t: &SourceTrouble| t.source == id && t.kind == TroubleKind::Limited;
        if self.out.troubles.iter().any(limited) {
            self.out.troubles.retain(|t| !limited(t));
            let said = format!("{id}: rate limited");
            self.out.warnings.retain(|w| !w.starts_with(&said));
            self.tell_troubles();
        }
    }

    /// The sources that answered and are not set aside, with the systems
    /// they said nothing about.
    fn partial(&self) -> BTreeMap<String, u32> {
        let mut systems: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for item in &self.out.items {
            for &media in &item.target.media {
                let silent = self.out.unanswered.get(&(item.target.path.clone(), media));
                for id in silent.into_iter().flatten() {
                    let up = self.out.answered.contains(id) && !self.aside.contains_key(id);
                    if up && id != CATALOGUES_ID {
                        let of = systems.entry(id).or_default();
                        of.insert(&item.target.system_id);
                    }
                }
            }
        }
        systems
            .into_iter()
            .map(|(id, s)| (id.to_string(), u32::try_from(s.len()).unwrap_or(u32::MAX)))
            .collect()
    }

    fn finish(mut self) -> Gathered {
        if self.out.troubles.iter().any(|t| t.source == CATALOGUES_ID) {
            for at in std::mem::take(&mut self.unnamed) {
                let Some(item) = self.out.items.get(at) else {
                    continue;
                };
                for &media in &item.target.media {
                    let silent = self.out.unanswered.entry((item.target.path.clone(), media));
                    silent.or_default().insert(CATALOGUES_ID.to_string());
                }
            }
        }
        self.out.partial = self.partial();
        for (at, item) in self.out.items.iter_mut().enumerate() {
            for &media in &item.target.media {
                let errors = self.errors.remove(&(at, media)).unwrap_or_default();
                let paused = errors.first().is_some_and(|(id, _)| id.is_empty());
                if !errors.is_empty() {
                    let all: Vec<String> = errors.into_iter().map(|(_, why)| why).collect();
                    item.errors.insert(media, all.join("; "));
                }
                if !paused {
                    let all = item.candidates.entry(media).or_default();
                    merge_candidates(all, self.opts.consensus);
                }
            }
        }
        for (source, games) in std::mem::take(&mut self.held) {
            let n = games.len();
            let games = if n == 1 { "game" } else { "games" };
            self.warn(format!(
                "{source}: near today's limit of unanswered questions; {n} {games} not searched. \
                 Run it again tomorrow"
            ));
        }
        self.progress.event(ProgressEvent::Finished {
            phase: Phase::Gather,
        });
        self.out
    }
}

/// Whether `e`, met by item `at`, is the second server fault of `id` in a
/// row: of another game than the one before, at another address.
fn is_fault(broken: &mut BTreeMap<String, Fault>, id: &str, at: usize, e: &NetError) -> bool {
    match e {
        NetError::Status { status, url } if *status >= 500 => {
            let url = url.clone();
            let last = broken.insert(
                id.to_string(),
                Fault {
                    at,
                    url: url.clone(),
                },
            );
            last.is_some_and(|l| l.at != at && l.url != url)
        }
        _ => false,
    }
}
