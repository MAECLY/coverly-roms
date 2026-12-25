//! Pictures of the open library that are where the frontend does not look,
//! and moving them to the folder it reads (devices spec V18). The webview
//! gets counts and one example, never the list.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use coverly_core::art::choices::ArtChoices;
use coverly_core::art::misplaced::{move_covers, plan_covers, MovePlan};
use coverly_core::art::{resolve_art, SystemArt};
use coverly_core::profiles::{Media, Profile};
use coverly_core::systems::SystemDb;
use coverly_core::write::prune_jobs_at;
use serde::Serialize;

use super::open::OpenLibrary;
use super::refresh::{present_paths, subset_scan, EntryArtUpdate};
use super::view::{ArtMarks, LocationView};
use super::{rel_string, Session};
use crate::error::IpcError;
use crate::state::gallery::overlay_kept;
use crate::state::AppState;

/// Between two progress events.
const EVERY: Duration = Duration::from_millis(80);

/// The pictures of a location its frontend does not see.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MisplacedView {
    /// Name of the frontend's layout.
    pub profile: String,
    pub games: u32,
    /// The ones that would move.
    pub pictures: u32,
    /// The ones that would stay: another one is there, or a link is.
    pub left: u32,
    pub bytes: u64,
    /// The folders of the first one, below the location, with `/`.
    pub from: String,
    pub to: String,
    /// How many other folders have some too.
    pub more_folders: u32,
    /// Larger covers are reduced on the way: the frontend shows them at
    /// their own size.
    pub fitted: bool,
}

impl MisplacedView {
    /// `None` when nothing would move. Read-only.
    pub fn of(root: &Path, profile: &Profile, art: &[SystemArt]) -> Option<MisplacedView> {
        if art.iter().all(|s| s.misplaced.is_empty()) {
            return None;
        }
        MisplacedView::of_plan(root, profile, &plan_covers(root, art))
    }

    fn of_plan(root: &Path, profile: &Profile, plan: &MovePlan) -> Option<MisplacedView> {
        let first = plan.moves.first()?;
        let games: HashSet<&Path> = plan.moves.iter().map(|m| m.rom.as_path()).collect();
        let folders: HashSet<Option<&Path>> = plan.moves.iter().map(|m| m.from.parent()).collect();
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let folder = |file: &Path| rel_string(root, file.parent().unwrap_or(root));
        Some(MisplacedView {
            profile: profile.name.clone(),
            games: count(games.len()),
            pictures: count(plan.moves.len()),
            left: count(plan.left.len()),
            bytes: plan.bytes,
            from: folder(&first.from),
            to: folder(&first.to),
            more_folders: count(folders.len() - 1),
            fitted: plan.moves.iter().any(|m| m.fit.is_some()),
        })
    }
}

/// Whether a fill would make the first catalogue of a muOS card.
pub(super) fn new_catalogue(root: &Path, profile: &Profile) -> bool {
    profile.id == "muos" && !has_catalogue(root)
}

/// Whether muOS keeps its pictures on the card at `root`.
fn has_catalogue(root: &Path) -> bool {
    let inside = |dir: PathBuf, name: &str| {
        let mut entries = std::fs::read_dir(dir).ok()?.flatten();
        let found = entries.find(|e| e.file_name().eq_ignore_ascii_case(name))?;
        found.path().is_dir().then(|| found.path())
    };
    ["MUOS", "info", "catalogue"]
        .into_iter()
        .try_fold(root.to_path_buf(), inside)
        .is_some()
}

/// The art of the open library read again from disk.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ArtPlacesView {
    /// The games whose pictures or places changed.
    pub entries: Vec<EntryArtUpdate>,
    pub locations: Vec<LocationView>,
}

/// What a move did.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MovedCoversView {
    /// Its undo; `None` when nothing moved.
    pub job: Option<String>,
    pub moved: u32,
    pub left: u32,
    pub cancelled: bool,
    /// What ended it early; what had moved stays moved.
    pub stopped: Option<IpcError>,
    pub places: ArtPlacesView,
}

/// `covers-progress`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct CoversProgressEvent {
    pub done: usize,
    pub total: usize,
}

/// The whole session with its art read again, and the games it changed for.
fn read_again(session: &Session, systems: &SystemDb) -> (Session, Vec<EntryArtUpdate>) {
    // A disk that left is not one whose pictures are gone.
    if !session.root.is_dir() {
        return (session.clone(), Vec::new());
    }
    let ids: Vec<u32> = (0..session.entries.len() as u32).collect();
    let (scan, order) = subset_scan(session, &ids);
    let art = resolve_art(&scan, &session.profile, systems, &Media::ALL);
    let mut next = session.clone();
    next.misplaced = MisplacedView::of(&session.root, &session.profile, &art);
    next.new_catalogue = new_catalogue(&session.root, &session.profile);
    let mut updates = Vec::new();
    for (id, rom) in order.into_iter().zip(art.iter().flat_map(|s| &s.roms)) {
        let paths = present_paths(&rom.art);
        let entry = &mut next.entries[id as usize];
        if entry.art != paths {
            entry.art = paths;
            updates.push(EntryArtUpdate {
                id,
                art: ArtMarks::from_states(&rom.art),
                addons: None,
            });
        }
    }
    (next, updates)
}

/// `current` with the art of its connected locations read again.
fn places_again(
    current: &OpenLibrary,
    systems: &SystemDb,
    choices: &ArtChoices,
) -> (OpenLibrary, ArtPlacesView) {
    // One game of each location reaches all of its session.
    let ids: Vec<u32> = (current.slots.iter())
        .filter(|s| s.len > 0 && s.part.session().is_some())
        .map(|s| s.offset)
        .collect();
    let (next, mut entries) = current.refreshed(&ids, |session, _| read_again(session, systems));
    for u in &mut entries {
        let path = next.slot_of(u.id).and_then(|(k, local)| {
            let session = next.slots[k].part.any_session()?;
            Some(session.entries.get(local as usize)?.rom.path.clone())
        });
        if let Some(path) = path {
            overlay_kept(&mut u.art, choices, &path);
        }
    }
    let locations = next.location_views();
    (next, ArtPlacesView { entries, locations })
}

impl AppState {
    /// Reads the art of every connected location again: after a move or an
    /// undo, which change where the pictures of many games are.
    pub fn refresh_art_places(&self, generation: u64) -> Result<ArtPlacesView, IpcError> {
        let systems = SystemDb::builtin();
        let choices = self.read_choices();
        // The disk is read with the library free: a card takes seconds.
        loop {
            let current = self.open_library(generation)?;
            let (next, view) = places_again(&current, &systems, &choices);
            let mut slot = self.session.lock().unwrap_or_else(PoisonError::into_inner);
            // It changed meanwhile (a cover, a drive): read it once more.
            if !slot.as_ref().is_some_and(|s| Arc::ptr_eq(s, &current)) {
                continue;
            }
            *slot = Some(Arc::new(next));
            return Ok(view);
        }
    }

    /// Moves the pictures location `location` (its index in the view) has
    /// where its frontend does not look, in one job. What moves is decided
    /// again from the disk. Refused while anything else writes.
    pub fn move_misplaced_covers(
        &self,
        generation: u64,
        location: u16,
        progress: &mut dyn FnMut(CoversProgressEvent),
    ) -> Result<MovedCoversView, IpcError> {
        if self.jobs().paused() {
            return Err(IpcError::JobRunning);
        }
        let library = self.open_library(generation)?;
        let slot = (library.slots.get(usize::from(location)))
            .filter(|s| s.len > 0)
            .ok_or_else(|| IpcError::BadRequest("that location has no games".into()))?;
        // The checks of any write on a game: the disk, the backup folder.
        let (writing, session, _, cfg) = self.writable_entry(generation, slot.offset)?;
        self.covers_cancel.store(false, Ordering::Relaxed);
        let ids: Vec<u32> = (0..session.entries.len() as u32).collect();
        let (scan, _) = subset_scan(&session, &ids);
        let art = resolve_art(&scan, &session.profile, &SystemDb::builtin(), &Media::ALL);
        let plan = plan_covers(&session.root, &art);
        let total = plan.moves.len();
        let mut last = Instant::now();
        progress(CoversProgressEvent { done: 0, total });
        let done = move_covers(
            &session.root,
            &cfg.data_dir,
            &plan,
            self.entry_tag(generation, slot.offset),
            &self.covers_cancel,
            &mut |done| {
                if done == total || last.elapsed() >= EVERY {
                    last = Instant::now();
                    progress(CoversProgressEvent { done, total });
                }
            },
        )?;
        let keep = cfg.settings.manual_options();
        // Pruning only frees space: failing to prune is not an error.
        let _ = prune_jobs_at(
            &cfg.data_dir,
            keep.keep_jobs,
            keep.keep_organize_days,
            SystemTime::now(),
        );
        self.dedupe().forget_all();
        self.organize().forget_all();
        self.moves.forget_all();
        let mut why: BTreeMap<String, usize> = BTreeMap::new();
        for (_, left) in &done.left {
            *why.entry(format!("{left:?}")).or_default() += 1;
        }
        log::info!("moved {} of {total} pictures; stayed: {why:?}", done.moved);
        if done.stopped.is_some() {
            log::warn!("the move of pictures stopped early");
        }
        // It is done; a library reopened meanwhile only loses the refresh.
        let places = self
            .refresh_art_places(generation)
            .unwrap_or(ArtPlacesView {
                entries: Vec::new(),
                locations: Vec::new(),
            });
        drop(writing);
        Ok(MovedCoversView {
            job: done.job,
            moved: u32::try_from(done.moved).unwrap_or(u32::MAX),
            left: u32::try_from(done.left.len()).unwrap_or(u32::MAX),
            cancelled: self.covers_cancel.load(Ordering::Relaxed),
            stopped: done.stopped.map(IpcError::from),
            places,
        })
    }

    /// Ends the running move after the picture it is on.
    pub fn cancel_misplaced_covers(&self) {
        self.covers_cancel.store(true, Ordering::Relaxed);
    }
}
