//! The open library as parts, one per location (library A.2 D27–D29).
//!
//! Each location is a [`Part`]: `Live` (scanned now, a tanda A
//! [`Session`]) or `Snapshot` (an offline location's games from the
//! database). Parts are reused across generations, so where a part's ids
//! and systems sit in the merged view lives in its [`Slot`], never in the
//! part: slot *k* owns the global entry ids `[offset, offset + len)`.
//! Every `(generation, id)` command routes with one subtraction; the core
//! never sees a global id.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use coverly_core::library::RootState;
use coverly_core::volumes::shown_path;

use super::refresh::EntryArtUpdate;
use super::view::{
    EntryView, LibraryRootRef, LibraryView, LocationDir, LocationView, OtherCovers, SystemView,
};
use super::Session;

/// Where a part's files are, and how a person names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocationRef {
    /// The location id; `None` for «Abrir carpeta».
    pub id: Option<String>,
    pub label: String,
    /// Where it is now (online) or was last seen.
    pub path: PathBuf,
    pub main: bool,
    pub volume_id: Option<String>,
}

/// The one location of a folder opened with «Abrir carpeta», on the volume
/// `volume_id` when it was opened.
pub fn folder_location(path: &std::path::Path, volume_id: Option<String>) -> LocationRef {
    LocationRef {
        id: None,
        label: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string()),
        path: path.to_path_buf(),
        main: true,
        volume_id,
    }
}

/// What a part holds.
#[derive(Debug)]
pub enum PartKind {
    /// Scanned now. `gone` flips when the drive disconnects (D28).
    Live {
        session: Arc<Session>,
        gone: AtomicBool,
    },
    /// Offline (or unreadable) at open: the snapshot, no files (D20).
    Snapshot { read_at: i64 },
}

/// One location of the open library.
#[derive(Debug)]
pub struct Part {
    pub location: LocationRef,
    pub kind: PartKind,
    /// State at open (snapshot parts: offline, missing or ambiguous).
    pub state: RootState,
    /// The part's own view, with part-local ids and systems.
    pub view: LibraryView,
    pub loose_files: u32,
    pub writable: bool,
    pub other_covers: Option<OtherCovers>,
}

impl Part {
    /// This part, with the covers it keeps for another layout.
    pub fn with_other_covers(mut self, covers: Option<OtherCovers>) -> Part {
        self.other_covers = covers;
        self
    }

    /// A live part.
    pub fn live(
        location: LocationRef,
        session: Session,
        view: LibraryView,
        writable: bool,
    ) -> Part {
        let loose_files = u32::try_from(view.loose_files).unwrap_or(u32::MAX);
        Part {
            location,
            kind: PartKind::Live {
                session: Arc::new(session),
                gone: AtomicBool::new(false),
            },
            state: RootState::Online,
            view,
            loose_files,
            writable,
            other_covers: None,
        }
    }

    /// A snapshot part.
    pub fn snapshot(
        location: LocationRef,
        state: RootState,
        read_at: i64,
        view: LibraryView,
    ) -> Part {
        Part {
            location,
            kind: PartKind::Snapshot { read_at },
            state,
            view,
            loose_files: 0,
            writable: false,
            other_covers: None,
        }
    }

    /// What its frontend does not see; nothing while its drive is away.
    fn misplaced(&self) -> Option<super::misplaced::MisplacedView> {
        self.session().and_then(|s| s.misplaced.clone())
    }

    fn new_catalogue(&self) -> bool {
        self.session().is_some_and(|s| s.new_catalogue)
    }

    /// The session behind a live part whose drive is still there.
    pub fn session(&self) -> Option<&Arc<Session>> {
        match &self.kind {
            PartKind::Live { session, gone } if !gone.load(Ordering::SeqCst) => Some(session),
            _ => None,
        }
    }

    /// The session of a live part, gone or not (jobs that already hold
    /// it, refreshes keeping a gone part's entries).
    pub fn any_session(&self) -> Option<&Arc<Session>> {
        match &self.kind {
            PartKind::Live { session, .. } => Some(session),
            PartKind::Snapshot { .. } => None,
        }
    }

    pub fn is_gone(&self) -> bool {
        matches!(&self.kind, PartKind::Live { gone, .. } if gone.load(Ordering::SeqCst))
    }

    /// Marks a live part's drive as gone; true when it was not yet.
    pub fn set_gone(&self) -> bool {
        match &self.kind {
            PartKind::Live { gone, .. } => !gone.swap(true, Ordering::SeqCst),
            PartKind::Snapshot { .. } => false,
        }
    }

    /// The state a person sees now.
    pub fn state_now(&self) -> RootState {
        if self.is_gone() {
            RootState::Offline
        } else {
            self.state
        }
    }

    /// The same part with a new session (same `gone`) and its view's art
    /// marks updated: a refresh after a write (D27, copy-on-write).
    pub fn with_session(&self, session: Session, updates: &[EntryArtUpdate]) -> Part {
        let mut view = self.view.clone();
        for u in updates {
            if let Some(e) = view.entries.get_mut(u.id as usize) {
                e.art = u.art;
                if let Some(a) = &u.addons {
                    e.content.addons = Some(*a);
                }
            }
        }
        let gone = self.is_gone();
        Part {
            location: self.location.clone(),
            kind: PartKind::Live {
                session: Arc::new(session),
                gone: AtomicBool::new(gone),
            },
            state: self.state,
            view,
            loose_files: self.loose_files,
            writable: self.writable,
            // As of the last read of the location.
            other_covers: self.other_covers.clone(),
        }
    }
}

/// Where a part sits in one generation of the merged view.
#[derive(Clone, Debug)]
pub struct Slot {
    pub offset: u32,
    pub len: u32,
    /// Part-local system index → merged index.
    pub system_map: Vec<u16>,
    pub part: Arc<Part>,
}

impl Slot {
    pub fn global(&self, local: u32) -> u32 {
        self.offset + local
    }
}

/// The library open in the app: its parts and the merged id space.
#[derive(Clone, Debug)]
pub struct OpenLibrary {
    pub generation: u64,
    /// `None` for «Abrir carpeta».
    pub library: Option<LibraryRootRef>,
    pub slots: Vec<Slot>,
}

/// A system's merge key: its id, else its folder name.
fn system_key(s: &SystemView) -> String {
    match &s.system_id {
        Some(id) => format!("id:{id}"),
        None => format!("folder:{}", s.folder.to_lowercase()),
    }
}

impl OpenLibrary {
    /// Merges `parts` (in location order, main first) into one library
    /// and its view: systems merged by system id (unknown folders by
    /// name), entries concatenated with global ids, links and version
    /// groups offset per part (D27, D34).
    pub fn build(
        generation: u64,
        library: Option<LibraryRootRef>,
        parts: Vec<Arc<Part>>,
    ) -> (OpenLibrary, LibraryView) {
        let in_library = library.is_some();
        let mut systems: Vec<SystemView> = Vec::new();
        let mut keys: Vec<String> = Vec::new();
        let mut dirs_of: Vec<Vec<LocationDir>> = Vec::new();
        let mut entries: Vec<EntryView> = Vec::new();
        let mut slots: Vec<Slot> = Vec::with_capacity(parts.len());
        let mut locations: Vec<LocationView> = Vec::with_capacity(parts.len());
        let mut warnings = Vec::new();
        let mut revision_defaults = BTreeMap::new();
        let mut scan_ms = 0u64;
        let mut loose = 0usize;
        for (k, part) in parts.into_iter().enumerate() {
            let k16 = u16::try_from(k).unwrap_or(u16::MAX);
            let offset = u32::try_from(entries.len()).unwrap_or(u32::MAX);
            let view = &part.view;
            let mut system_map = Vec::with_capacity(view.systems.len());
            for s in &view.systems {
                let key = system_key(s);
                let merged = match keys.iter().position(|k| *k == key) {
                    Some(i) => {
                        systems[i].roms += s.roms;
                        i
                    }
                    None => {
                        let i = systems.len();
                        keys.push(key);
                        dirs_of.push(Vec::new());
                        systems.push(SystemView {
                            index: u16::try_from(i).unwrap_or(u16::MAX),
                            location_dirs: None,
                            ..s.clone()
                        });
                        i
                    }
                };
                dirs_of[merged].push(LocationDir {
                    location: k16,
                    dir: s.dir.clone(),
                });
                system_map.push(u16::try_from(merged).unwrap_or(u16::MAX));
            }
            let group = |g: &String| {
                if in_library {
                    format!("{k}:{g}")
                } else {
                    g.clone()
                }
            };
            for e in &view.entries {
                let mut e = e.clone();
                e.id += offset;
                e.system = system_map
                    .get(e.system as usize)
                    .copied()
                    .unwrap_or(e.system);
                e.location = k16;
                if let Some(o) = e.content.orphan_of.as_mut() {
                    *o += offset;
                }
                if let Some(d) = e.content.demo.as_mut() {
                    if let Some(of) = d.of.as_mut() {
                        *of += offset;
                    }
                }
                if let Some(n) = e.content.newer_elsewhere.as_mut() {
                    n.entry += offset;
                }
                if let Some(g) = e.content.version_group.as_mut() {
                    *g = group(g);
                }
                entries.push(e);
            }
            for (g, rel) in &view.revision_defaults {
                revision_defaults.insert(group(g), rel.clone());
            }
            warnings.extend(view.warnings.iter().cloned());
            scan_ms = scan_ms.saturating_add(view.scan_ms);
            loose += part.loose_files as usize;
            let len = u32::try_from(view.entries.len()).unwrap_or(u32::MAX);
            locations.push(LocationView {
                index: k16,
                id: part.location.id.clone(),
                label: shown_path(Path::new(&part.location.label)),
                path: part.location.path.display().to_string(),
                main: part.location.main,
                state: part.state_now(),
                read_at: match &part.kind {
                    PartKind::Snapshot { read_at } => Some(*read_at),
                    PartKind::Live { .. } => None,
                },
                games: len,
                loose_files: part.loose_files,
                writable: part.writable && !part.is_gone(),
                other_covers: part.other_covers.clone(),
                misplaced: part.misplaced(),
                new_catalogue: part.new_catalogue(),
            });
            slots.push(Slot {
                offset,
                len,
                system_map,
                part,
            });
        }
        // `location_dirs` only when the folders differ between locations.
        for (s, dirs) in systems.iter_mut().zip(dirs_of) {
            if dirs.iter().any(|d| d.dir != s.dir) {
                s.location_dirs = Some(dirs);
            }
        }
        let first = slots.first().map(|s| &s.part.view);
        let view = LibraryView {
            generation,
            root: first.map(|v| v.root.clone()).unwrap_or_default(),
            name: match &library {
                Some(l) => l.name.clone(),
                None => first.map(|v| v.name.clone()).unwrap_or_default(),
            },
            profile: slots
                .iter()
                .find(|s| matches!(s.part.kind, PartKind::Live { .. }))
                .or(slots.first())
                .map(|s| s.part.view.profile.clone())
                .unwrap_or_else(|| super::view::ProfileView {
                    id: String::new(),
                    name: String::new(),
                    media: Vec::new(),
                    detected: false,
                    evidence: Vec::new(),
                    fitted: false,
                    gamelist: false,
                }),
            systems,
            entries,
            warnings,
            scan_ms,
            loose_files: loose,
            revision_defaults,
            library: library.clone(),
            locations,
        };
        (
            OpenLibrary {
                generation,
                library,
                slots,
            },
            view,
        )
    }

    /// The slot holding global id `id` and the id inside its part.
    pub fn slot_of(&self, id: u32) -> Option<(usize, u32)> {
        let i = self.slots.partition_point(|s| s.offset + s.len <= id);
        let s = self.slots.get(i)?;
        (id >= s.offset && id < s.offset + s.len).then(|| (i, id - s.offset))
    }

    /// The same library with slot `i`'s part replaced (same generation,
    /// same offsets: a refresh never changes entry counts).
    pub fn with_part(&self, i: usize, part: Part) -> OpenLibrary {
        let mut next = self.clone();
        debug_assert_eq!(
            part.view.entries.len(),
            next.slots[i].part.view.entries.len(),
            "a refresh keeps the entry count"
        );
        next.slots[i].part = Arc::new(part);
        next
    }

    /// The library with the parts holding `ids` refreshed by `f` (given
    /// each part's session and its local ids), and the updates with
    /// global ids. Snapshot parts are left alone.
    pub fn refreshed(
        &self,
        ids: &[u32],
        mut f: impl FnMut(&Session, &[u32]) -> (Session, Vec<EntryArtUpdate>),
    ) -> (OpenLibrary, Vec<EntryArtUpdate>) {
        let mut next = self.clone();
        let mut all = Vec::new();
        for (slot, local, _) in self.group_ids(ids) {
            let part = &self.slots[slot].part;
            let Some(session) = part.any_session() else {
                continue;
            };
            let (session, mut updates) = f(session, &local);
            next.slots[slot].part = Arc::new(part.with_session(session, &updates));
            let offset = self.slots[slot].offset;
            for u in &mut updates {
                u.id += offset;
            }
            all.extend(updates);
        }
        (next, all)
    }

    /// Global entry ids grouped by slot: `(slot, local ids, global ids)`.
    pub fn group_ids(&self, ids: &[u32]) -> Vec<(usize, Vec<u32>, Vec<u32>)> {
        let mut out: Vec<(usize, Vec<u32>, Vec<u32>)> = Vec::new();
        for &id in ids {
            let Some((slot, local)) = self.slot_of(id) else {
                continue;
            };
            match out.iter_mut().find(|(s, _, _)| *s == slot) {
                Some((_, l, g)) => {
                    l.push(local);
                    g.push(id);
                }
                None => out.push((slot, vec![local], vec![id])),
            }
        }
        out
    }

    /// The slot whose live session has root `root` (absolute or
    /// canonical), for journals and undo reports.
    pub fn slot_of_root(&self, root: &std::path::Path) -> Option<usize> {
        self.slots.iter().position(|s| {
            s.part.any_session().is_some_and(|session| {
                std::path::absolute(&session.root).is_ok_and(|a| a == root)
                    || session.root_canon == root
                    || session.root == root
            })
        })
    }

    /// The location views of this generation, with states now.
    pub fn location_views(&self) -> Vec<LocationView> {
        self.slots
            .iter()
            .enumerate()
            .map(|(k, s)| LocationView {
                index: u16::try_from(k).unwrap_or(u16::MAX),
                id: s.part.location.id.clone(),
                label: shown_path(Path::new(&s.part.location.label)),
                path: s.part.location.path.display().to_string(),
                main: s.part.location.main,
                state: s.part.state_now(),
                read_at: match &s.part.kind {
                    PartKind::Snapshot { read_at } => Some(*read_at),
                    PartKind::Live { .. } => None,
                },
                games: s.len,
                loose_files: s.part.loose_files,
                writable: s.part.writable && !s.part.is_gone(),
                other_covers: s.part.other_covers.clone(),
                misplaced: s.part.misplaced(),
                new_catalogue: s.part.new_catalogue(),
            })
            .collect()
    }
}
