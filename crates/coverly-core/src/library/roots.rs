//! Creating the library and keeping track of its roots (library spec D4–D6,
//! D9, D10, §5.4). A root is `(volume identity, path relative to the
//! volume's mount point)` plus the last absolute path seen, so it survives
//! a new mount point, a new drive letter and a renamed volume.

use std::path::{Component, Path, PathBuf};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{new_id, LibraryDb, LibraryDbError, RootInvalid};
use crate::volumes::{shown_path, VolumeIdentity, VolumeResolver};

/// Longest library name, in characters.
pub const MAX_NAME_CHARS: usize = 80;
/// Most snapshot files sampled by «Localizar…» (D6).
pub const LOCATE_SAMPLE: usize = 200;
/// Share of the sample that must be found, in percent (D6).
pub const LOCATE_PERCENT: usize = 80;

/// Folders a root may not be, contain or sit inside (D10).
#[derive(Clone, Debug, Default)]
pub struct ForbiddenDirs {
    /// The user's home folder (refused itself, allowed inside).
    pub home: Option<PathBuf>,
    /// The cache dir, the app data dir and the job data folder.
    pub app: Vec<PathBuf>,
}

/// The library's identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Library {
    pub id: String,
    pub name: String,
    /// The master layout's profile id (D9).
    pub layout: String,
    pub created_at: i64,
}

/// Where a root is now (§5.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RootState {
    Online,
    Offline,
    Missing,
    Ambiguous,
}

/// A root with its state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RootStatus {
    pub id: String,
    pub position: u32,
    /// The first root: the default import target.
    pub main: bool,
    pub state: RootState,
    /// Where it is now, when online.
    pub path: Option<PathBuf>,
    pub last_path: PathBuf,
    pub label: Option<String>,
    pub volume_id: String,
    pub weak: bool,
    /// Both paths, when ambiguous.
    pub candidates: Vec<PathBuf>,
    pub games: u64,
    pub bytes: u64,
    pub last_scan_at: Option<i64>,
}

/// A location's row, cached by the app's monitor so it can resolve
/// states without opening the database every tick (A.2 §6.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocationRow {
    pub id: String,
    pub position: u32,
    pub volume_id: String,
    pub weak: bool,
    pub rel_path: String,
    pub last_path: PathBuf,
    pub label: Option<String>,
}

/// What «Actualizar ruta» checked for a new folder (A.2 D48): how many
/// sampled snapshot files are there with the same size, whether that is
/// enough (≥ 80 %, or nothing to compare), and the drive it is on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PathCheck {
    pub found: usize,
    pub sampled: usize,
    pub accepted: bool,
    pub old_path: PathBuf,
    pub new_path: PathBuf,
    pub same_volume: bool,
    pub volume_label: Option<String>,
}

/// The name a person knows a location by (A.2 §9.6 `{volume}`): its
/// volume label, else the volume folder of its last path (`TinyExt` for
/// `/Volumes/TinyExt/Arcade`, `CARD` for `/media/user/CARD/ROMS`, `E:` on
/// Windows), else the folder's own name.
pub fn location_label(status: &RootStatus) -> String {
    label_of(
        status.label.as_deref(),
        status.path.as_ref().unwrap_or(&status.last_path),
    )
}

/// [`location_label`] of each of `roots`, in order, with the folder's own
/// name after it when two of them are on one disk: `TinyExt (Arcade)`.
pub fn location_names(roots: &[RootStatus]) -> Vec<String> {
    let labels: Vec<String> = roots.iter().map(location_label).collect();
    labels
        .iter()
        .zip(roots)
        .map(|(label, root)| {
            let twice = labels.iter().filter(|l| *l == label).count() > 1;
            let path = root.path.as_ref().unwrap_or(&root.last_path);
            match path.file_name() {
                Some(name) if twice => format!("{label} ({})", name.to_string_lossy()),
                _ => label.clone(),
            }
        })
        .collect()
}

/// The name of a drive that was saved: the ones without a name were saved as
/// `\\\\?\\E:` on Windows.
fn named(label: &str) -> String {
    shown_path(Path::new(label))
}

fn label_of(label: Option<&str>, path: &Path) -> String {
    if let Some(label) = label.filter(|l| !l.trim().is_empty()) {
        return label.to_string();
    }
    let parts: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(n) => Some(n.to_string_lossy().into_owned()),
            Component::Prefix(p) => Some(p.as_os_str().to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    let first = |n: usize| parts.get(n).cloned();
    let picked = match parts.first().map(String::as_str) {
        Some("Volumes") => first(1),
        Some("media") if parts.len() > 2 => first(2),
        Some("run") if parts.get(1).map(String::as_str) == Some("media") => first(3),
        Some(p) if p.ends_with(':') => first(0),
        _ => None,
    };
    picked
        .or_else(|| parts.last().cloned())
        .unwrap_or_else(|| path.display().to_string())
}

/// A row of `roots`.
#[derive(Clone, Debug)]
struct RootRow {
    id: String,
    position: u32,
    volume_id: String,
    weak: bool,
    rel_path: String,
    last_path: PathBuf,
    label: Option<String>,
    games: u64,
    bytes: u64,
    last_scan_at: Option<i64>,
}

const ROOT_COLUMNS: &str = "id, position, volume_id, volume_weak, rel_path, last_path, volume_label, games, bytes, last_scan_at";

fn root_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RootRow> {
    Ok(RootRow {
        id: r.get(0)?,
        position: r.get::<_, i64>(1)? as u32,
        volume_id: r.get(2)?,
        weak: r.get::<_, i64>(3)? != 0,
        rel_path: r.get(4)?,
        last_path: PathBuf::from(r.get::<_, String>(5)?),
        label: r.get::<_, Option<String>>(6)?.map(|l| named(&l)),
        games: r.get::<_, i64>(7)?.max(0) as u64,
        bytes: r.get::<_, i64>(8)?.max(0) as u64,
        last_scan_at: r.get(9)?,
    })
}

/// A library name: trimmed, 1–80 characters, no control characters.
pub fn validate_name(name: &str) -> Result<String, LibraryDbError> {
    let name = name.trim();
    let chars = name.chars().count();
    if chars == 0 || chars > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(LibraryDbError::BadName);
    }
    Ok(name.to_string())
}

/// Path components compared case-insensitively on Windows.
fn same_component(a: &Component<'_>, b: &Component<'_>) -> bool {
    if cfg!(windows) {
        a.as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&b.as_os_str().to_string_lossy())
    } else {
        a == b
    }
}

/// Whether `inner` is `outer` or below it, by component.
pub fn is_within(inner: &Path, outer: &Path) -> bool {
    let mut inner = inner.components();
    for o in outer.components() {
        match inner.next() {
            Some(i) if same_component(&i, &o) => {}
            _ => return false,
        }
    }
    true
}

fn same_path(a: &Path, b: &Path) -> bool {
    is_within(a, b) && is_within(b, a)
}

/// `path` canonical when it exists, else as given.
pub(crate) fn canonical_or_same(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// `real` relative to `mount`, `/`-separated (`""` for the mount itself).
fn rel_to_mount(real: &Path, mount: &Path) -> Option<String> {
    let rest = real.strip_prefix(mount).ok().or_else(|| {
        // Windows drive roots may differ in case.
        let n = mount.components().count();
        is_within(real, mount).then(|| {
            let mut c = real.components();
            for _ in 0..n {
                c.next();
            }
            c.as_path()
        })
    })?;
    Some(
        rest.components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
    )
}

/// `mount` joined with a `/`-separated relative path.
fn join_rel(mount: &Path, rel: &str) -> PathBuf {
    let mut out = mount.to_path_buf();
    for part in rel.split('/').filter(|p| !p.is_empty()) {
        out.push(part);
    }
    out
}

#[cfg(feature = "test-util")]
thread_local! {
    static MANY_PER_DISK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Test builds only: when this environment variable is set, several
/// folders of one disk may be locations, so end-to-end tests need no
/// second disk.
#[cfg(feature = "test-util")]
pub const MANY_PER_DISK_ENV: &str = "COVERLY_TEST_MANY_PER_DISK";

/// Test hook: [`MANY_PER_DISK_ENV`] for the calling thread.
#[cfg(feature = "test-util")]
#[doc(hidden)]
pub fn set_many_per_disk_override(on: bool) {
    MANY_PER_DISK.with(|c| c.set(on));
}

fn many_per_disk() -> bool {
    #[cfg(feature = "test-util")]
    {
        MANY_PER_DISK.with(std::cell::Cell::get) || std::env::var_os(MANY_PER_DISK_ENV).is_some()
    }
    #[cfg(not(feature = "test-util"))]
    false
}

/// Whether two folders are on one disk (storage spec S22): the same
/// volume identity, told by the volume and never by the path. A weak
/// identity (a network share, a volume the system does not name) proves
/// nothing, so it never is.
pub(super) fn same_disk(a: (&str, bool), b: (&str, bool)) -> bool {
    !a.1 && !b.1 && a.0 == b.0
}

/// A folder accepted as a root: its canonical path and volume identity.
pub(crate) struct Checked {
    pub(crate) real: PathBuf,
    pub(crate) identity: VolumeIdentity,
    pub(crate) rel: String,
}

/// D10 for one folder, against the other roots' paths.
fn check_folder(
    path: &Path,
    others: &[PathBuf],
    forbidden: &ForbiddenDirs,
    r: &dyn VolumeResolver,
) -> Result<Checked, LibraryDbError> {
    check_folder_or_drive(path, others, forbidden, r, false)
}

/// Whether `drive`, which has no parent, is the one of the system. On
/// Windows every card is a drive of its own.
fn is_system_drive(drive: &Path) -> bool {
    if !cfg!(windows) {
        return true;
    }
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let letter = |s: &str| s.trim_start_matches(r"\\?\").to_ascii_uppercase();
    letter(&drive.to_string_lossy()).starts_with(&letter(&system))
}

/// [`check_folder`]; with `whole_drive`, also for the root of a drive that
/// is not the system's.
pub(crate) fn check_folder_or_drive(
    path: &Path,
    others: &[PathBuf],
    forbidden: &ForbiddenDirs,
    r: &dyn VolumeResolver,
    whole_drive: bool,
) -> Result<Checked, LibraryDbError> {
    let invalid = |why| Err(LibraryDbError::RootInvalid(why));
    let Ok(real) = std::fs::canonicalize(path) else {
        return invalid(RootInvalid::NotAFolder);
    };
    if !real.is_dir() {
        return invalid(RootInvalid::NotAFolder);
    }
    if real.parent().is_none() && !(whole_drive && !is_system_drive(&real)) {
        return invalid(RootInvalid::SystemRoot);
    }
    if let Some(home) = &forbidden.home {
        if same_path(&real, &canonical_or_same(home)) {
            return invalid(RootInvalid::Home);
        }
    }
    for app in &forbidden.app {
        let app = canonical_or_same(app);
        if is_within(&real, &app) || is_within(&app, &real) {
            return invalid(RootInvalid::AppDir);
        }
    }
    for other in others {
        if is_within(&real, other) || is_within(other, &real) {
            return invalid(RootInvalid::Nested);
        }
    }
    let Some(identity) = r.identity(&real) else {
        return invalid(RootInvalid::NotAFolder);
    };
    let Some(rel) = rel_to_mount(&real, &identity.mount) else {
        return invalid(RootInvalid::NotAFolder);
    };
    Ok(Checked {
        real,
        identity,
        rel,
    })
}

impl LibraryDb {
    /// The library, if one was created.
    pub fn library(&self) -> Result<Option<Library>, LibraryDbError> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, name, layout, created_at FROM libraries ORDER BY created_at, id LIMIT 1",
                [],
                |r| {
                    Ok(Library {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        layout: r.get(2)?,
                        created_at: r.get(3)?,
                    })
                },
            )
            .optional()?)
    }

    fn require_library(&self) -> Result<Library, LibraryDbError> {
        self.library()?.ok_or(LibraryDbError::NotFound)
    }

    /// Creates the one library (D4) with `roots` (the first is the main
    /// root). Nothing is written outside the database (D7).
    pub fn create_library(
        &mut self,
        name: &str,
        layout: &str,
        roots: &[PathBuf],
        known_layouts: &[String],
        forbidden: &ForbiddenDirs,
        r: &dyn VolumeResolver,
    ) -> Result<Library, LibraryDbError> {
        let name = validate_name(name)?;
        if !known_layouts.iter().any(|l| l == layout) {
            return Err(LibraryDbError::UnknownProfile(layout.to_string()));
        }
        if self.library()?.is_some() {
            return Err(LibraryDbError::Exists);
        }
        if roots.is_empty() {
            return Err(LibraryDbError::RootInvalid(RootInvalid::NotAFolder));
        }
        let mut checked: Vec<Checked> = Vec::new();
        for path in roots {
            let others: Vec<PathBuf> = checked.iter().map(|c| c.real.clone()).collect();
            let next = check_folder(path, &others, forbidden, r)?;
            let there = checked.iter().find(|c| {
                same_disk(
                    (&c.identity.id, c.identity.weak),
                    (&next.identity.id, next.identity.weak),
                )
            });
            if let Some(there) = there.filter(|_| !many_per_disk()) {
                return Err(LibraryDbError::DiskHasLocation {
                    id: String::new(),
                    label: label_of(there.identity.label.as_deref(), &there.real),
                    path: there.real.clone(),
                });
            }
            checked.push(next);
        }
        let now = crate::time::now_unix();
        let library = Library {
            id: new_id(),
            name,
            layout: layout.to_string(),
            created_at: now,
        };
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if tx.query_row("SELECT count(*) FROM libraries", [], |r| r.get::<_, i64>(0))? > 0 {
            return Err(LibraryDbError::Exists);
        }
        tx.execute(
            "INSERT INTO libraries (id, name, layout, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
            params![library.id, library.name, library.layout, now],
        )?;
        for (position, c) in checked.iter().enumerate() {
            insert_root(&tx, &library.id, position as u32, c, now)?;
        }
        // Favoritos and Ocultos exist in every library (tanda 3.3 K2).
        for (position, key) in ["favorites", "hidden"].into_iter().enumerate() {
            tx.execute(
                "INSERT INTO collections (id, library_id, kind, system_key, name, name_norm, position, created_at, updated_at)
                 VALUES (?1, ?2, 'system', ?3, '', char(1) || ?3, ?4, ?5, ?5)",
                params![new_id(), library.id, key, position as i64, now],
            )?;
        }
        tx.commit()?;
        Ok(library)
    }

    fn root_rows(&self) -> Result<Vec<RootRow>, LibraryDbError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ROOT_COLUMNS} FROM roots ORDER BY position"
        ))?;
        let rows = stmt
            .query_map([], root_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    fn root_row(&self, id: &str) -> Result<RootRow, LibraryDbError> {
        self.conn
            .query_row(
                &format!("SELECT {ROOT_COLUMNS} FROM roots WHERE id = ?1"),
                [id],
                root_row,
            )
            .optional()?
            .ok_or(LibraryDbError::NotFound)
    }

    /// Every root with its state now, main root first.
    pub fn roots(&self, r: &dyn VolumeResolver) -> Result<Vec<RootStatus>, LibraryDbError> {
        let rows = self.root_rows()?;
        let main = rows.first().map(|row| row.position);
        Ok(rows
            .into_iter()
            .map(|row| resolve(&row, main == Some(row.position), r))
            .collect())
    }

    /// [`Self::roots`], persisting the new last path of roots that resolved
    /// at another mount point or drive letter (§9).
    pub fn refresh_roots(
        &mut self,
        r: &dyn VolumeResolver,
    ) -> Result<Vec<RootStatus>, LibraryDbError> {
        let roots = self.roots(r)?;
        for root in &roots {
            if let (RootState::Online, Some(path)) = (root.state, &root.path) {
                if *path != root.last_path {
                    self.touch_root(&root.id, path, root.label.as_deref())?;
                }
            }
        }
        self.record_disks(&roots, r)?;
        self.roots(r)
    }

    /// One root with its state now.
    pub fn resolve_root(
        &self,
        id: &str,
        r: &dyn VolumeResolver,
    ) -> Result<RootStatus, LibraryDbError> {
        self.roots(r)?
            .into_iter()
            .find(|root| root.id == id)
            .ok_or(LibraryDbError::NotFound)
    }

    /// Records that root `id` was found at `path` now.
    pub fn touch_root(
        &mut self,
        id: &str,
        path: &Path,
        label: Option<&str>,
    ) -> Result<(), LibraryDbError> {
        let now = crate::time::now_unix();
        self.conn.execute(
            "UPDATE roots SET last_path = ?2, last_seen_at = ?3, volume_label = COALESCE(?4, volume_label) WHERE id = ?1",
            params![id, path.to_string_lossy(), now, label],
        )?;
        Ok(())
    }

    /// Adds a root after the others.
    pub fn add_root(
        &mut self,
        path: &Path,
        forbidden: &ForbiddenDirs,
        r: &dyn VolumeResolver,
    ) -> Result<RootStatus, LibraryDbError> {
        let library = self.require_library()?;
        let others = self.other_root_paths(None, r)?;
        let checked = check_folder(path, &others, forbidden, r)?;
        self.backup_daily()?;
        let now = crate::time::now_unix();
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let position: i64 = tx.query_row(
            "SELECT COALESCE(MAX(position) + 1, 0) FROM roots WHERE library_id = ?1",
            [&library.id],
            |r| r.get(0),
        )?;
        let id = insert_root(&tx, &library.id, position as u32, &checked, now)?;
        tx.commit()?;
        self.resolve_root(&id, r)
    }

    /// Paths of every root except `except` (their resolved path, and the
    /// last one seen), for the nesting rule.
    fn other_root_paths(
        &self,
        except: Option<&str>,
        r: &dyn VolumeResolver,
    ) -> Result<Vec<PathBuf>, LibraryDbError> {
        let mut out = Vec::new();
        for root in self.roots(r)? {
            if Some(root.id.as_str()) == except {
                continue;
            }
            if let Some(p) = root.path {
                out.push(p);
            }
            out.push(root.last_path);
        }
        Ok(out)
    }

    /// The name location `id` goes by, connected or not.
    pub(super) fn location_label_of(&self, id: &str) -> Result<String, LibraryDbError> {
        let row = self.root_row(id)?;
        Ok(label_of(row.label.as_deref(), &row.last_path))
    }

    /// Removes a root that has no games (its import history is kept).
    pub fn remove_root(&mut self, id: &str) -> Result<(), LibraryDbError> {
        self.root_row(id)?;
        let games: i64 = self.conn.query_row(
            "SELECT count(*) FROM games WHERE root_id = ?1 AND missing_since IS NULL",
            [id],
            |r| r.get(0),
        )?;
        if games > 0 {
            return Err(LibraryDbError::RootHasGames);
        }
        self.backup_daily()?;
        self.conn.execute("DELETE FROM roots WHERE id = ?1", [id])?;
        Ok(())
    }

    /// «Localizar…» (D6): accepts `path` for root `id` when at least 80 %
    /// of a sample of up to 200 snapshot files are there with the same
    /// size; then the root points there (another volume included).
    pub fn locate_root(
        &mut self,
        id: &str,
        path: &Path,
        r: &dyn VolumeResolver,
    ) -> Result<RootStatus, LibraryDbError> {
        self.relocate(id, path, &ForbiddenDirs::default(), r)
    }

    /// The validation shared by [`Self::relocate`] and
    /// [`Self::check_location_path`] (D6, A.2 D48): the folder rules, the
    /// nesting rule against the other locations and the 80 % sample.
    fn path_check(
        &self,
        id: &str,
        path: &Path,
        forbidden: &ForbiddenDirs,
        r: &dyn VolumeResolver,
    ) -> Result<(PathCheck, Checked), LibraryDbError> {
        let row = self.root_row(id)?;
        let others = self.other_root_paths(Some(id), r)?;
        let checked = check_folder(path, &others, forbidden, r)?;
        let (found, sampled) = self.sample_counts(id, &checked.real)?;
        let check = PathCheck {
            found,
            sampled,
            accepted: sampled == 0 || found * 100 >= sampled * LOCATE_PERCENT,
            old_path: row.last_path,
            new_path: checked.real.clone(),
            same_volume: row.volume_id == checked.identity.id,
            volume_label: checked.identity.label.clone(),
        };
        Ok((check, checked))
    }

    /// «Actualizar ruta», step one (A.2 D48): what Coverly would check
    /// before pointing location `id` at `path`, without writing anything.
    /// `LocationOnline` while the location is connected; `RootInvalid` as
    /// [`Self::update_location_path`].
    pub fn check_location_path(
        &self,
        id: &str,
        path: &Path,
        forbidden: &ForbiddenDirs,
        r: &dyn VolumeResolver,
    ) -> Result<PathCheck, LibraryDbError> {
        let now = self.resolve_root(id, r)?;
        if now.state == RootState::Online {
            return Err(LibraryDbError::LocationOnline {
                path: now.path.unwrap_or(now.last_path),
            });
        }
        self.path_check(id, path, forbidden, r).map(|(c, _)| c)
    }

    /// Points location `id` at `path` when it holds its games (D6), in one
    /// update of its volume, relative path, last path and label.
    fn relocate(
        &mut self,
        id: &str,
        path: &Path,
        forbidden: &ForbiddenDirs,
        r: &dyn VolumeResolver,
    ) -> Result<RootStatus, LibraryDbError> {
        let (check, checked) = self.path_check(id, path, forbidden, r)?;
        if !check.accepted {
            return Err(LibraryDbError::RootMismatch);
        }
        self.backup_daily()?;
        let now = crate::time::now_unix();
        let changed = self.conn.execute(
            "UPDATE roots SET volume_id = ?2, volume_weak = ?3, rel_path = ?4, last_path = ?5,
                    volume_label = ?6, last_seen_at = ?7 WHERE id = ?1",
            params![
                id,
                checked.identity.id,
                checked.identity.weak as i64,
                checked.rel,
                checked.real.to_string_lossy(),
                checked.identity.label,
                now
            ],
        );
        match changed {
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                return Err(LibraryDbError::RootInvalid(RootInvalid::Nested))
            }
            other => {
                other?;
            }
        }
        self.resolve_root(id, r)
    }

    /// The location rows, main first, for a cache (A.2 §6.2).
    pub fn location_rows(&self) -> Result<Vec<LocationRow>, LibraryDbError> {
        Ok(self
            .root_rows()?
            .into_iter()
            .map(|r| LocationRow {
                id: r.id,
                position: r.position,
                volume_id: r.volume_id,
                weak: r.weak,
                rel_path: r.rel_path,
                last_path: r.last_path,
                label: r.label,
            })
            .collect())
    }

    /// Resolves cached rows like [`Self::roots`], without the database:
    /// `(id, state, path now)` in row order.
    pub fn resolve_rows(
        rows: &[LocationRow],
        r: &dyn VolumeResolver,
    ) -> Vec<(String, RootState, Option<PathBuf>)> {
        rows.iter()
            .map(|row| {
                let full = RootRow {
                    id: row.id.clone(),
                    position: row.position,
                    volume_id: row.volume_id.clone(),
                    weak: row.weak,
                    rel_path: row.rel_path.clone(),
                    last_path: row.last_path.clone(),
                    label: row.label.clone(),
                    games: 0,
                    bytes: 0,
                    last_scan_at: None,
                };
                let s = resolve(&full, false, r);
                (s.id, s.state, s.path)
            })
            .collect()
    }

    /// Location `id` when it is online now; else `LocationOffline` with
    /// the drive to connect (A.2 D36: every cleanup that would mark or
    /// remove games goes through this).
    pub fn require_online(
        &self,
        id: &str,
        r: &dyn VolumeResolver,
    ) -> Result<RootStatus, LibraryDbError> {
        let status = self.resolve_root(id, r)?;
        if status.state == RootState::Online {
            Ok(status)
        } else {
            Err(LibraryDbError::LocationOffline {
                label: location_label(&status),
            })
        }
    }

    /// How many of location `id`'s sampled snapshot files are at `real`
    /// with the same size: `(found, sampled)` (D6).
    pub fn sample_counts(&self, id: &str, real: &Path) -> Result<(usize, usize), LibraryDbError> {
        let sample: Vec<(String, i64)> = {
            let mut stmt = self.conn.prepare(
                "SELECT rel_path, size FROM files WHERE root_id = ?1 AND missing_since IS NULL
                 ORDER BY rel_path LIMIT ?2",
            )?;
            let rows = stmt
                .query_map(params![id, LOCATE_SAMPLE as i64], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        let found = sample
            .iter()
            .filter(|(rel, size)| {
                std::fs::metadata(join_rel(real, rel))
                    .is_ok_and(|m| m.is_file() && m.len() as i64 == *size)
            })
            .count();
        Ok((found, sample.len()))
    }

    /// Whether `real` holds location `id`'s games: at least 80 % of the
    /// sample; a location with no snapshot files matches nothing here
    /// (callers that relocate skip the check for those).
    fn sample_matches(&self, id: &str, real: &Path) -> Result<bool, LibraryDbError> {
        let (found, total) = self.sample_counts(id, real)?;
        Ok(total > 0 && found * 100 >= total * LOCATE_PERCENT)
    }

    /// «Actualizar ruta» (A.2 D37): relocates a whole location that is not
    /// online to `path`, with the real forbidden folders; refused with
    /// `LocationOnline` when the location is connected.
    pub fn update_location_path(
        &mut self,
        id: &str,
        path: &Path,
        forbidden: &ForbiddenDirs,
        r: &dyn VolumeResolver,
    ) -> Result<RootStatus, LibraryDbError> {
        let now = self.resolve_root(id, r)?;
        if now.state == RootState::Online {
            return Err(LibraryDbError::LocationOnline {
                path: now.path.unwrap_or(now.last_path),
            });
        }
        self.relocate(id, path, forbidden, r)
    }

    /// The offline or missing location whose snapshot `path` holds (≥ 80 %
    /// of its sample), if any (A.2 D37).
    pub fn find_matching_location(
        &self,
        path: &Path,
        r: &dyn VolumeResolver,
    ) -> Result<Option<RootStatus>, LibraryDbError> {
        let Ok(real) = std::fs::canonicalize(path) else {
            return Ok(None);
        };
        for root in self.roots(r)? {
            if !matches!(root.state, RootState::Offline | RootState::Missing) {
                continue;
            }
            if self.sample_matches(&root.id, &real)? {
                return Ok(Some(root));
            }
        }
        Ok(None)
    }

    /// The location on the disk that holds `path`, connected or not
    /// (storage spec S22); `None` when there is none or the disk cannot be
    /// told apart.
    pub fn location_on_disk(
        &self,
        path: &Path,
        r: &dyn VolumeResolver,
    ) -> Result<Option<RootStatus>, LibraryDbError> {
        let Some(identity) = r.identity(&canonical_or_same(path)) else {
            return Ok(None);
        };
        Ok(self
            .roots(r)?
            .into_iter()
            .find(|root| same_disk((&root.volume_id, root.weak), (&identity.id, identity.weak))))
    }

    /// «Añadir ubicación»: refused for a folder that cannot be one (D10),
    /// then with `LocationMatches` when it holds an offline location's
    /// games (a reformatted or cloned drive, A.2 D37), then with
    /// `DiskHasLocation` when its disk has a location (storage spec S22);
    /// else [`Self::add_root`].
    pub fn add_location(
        &mut self,
        path: &Path,
        forbidden: &ForbiddenDirs,
        r: &dyn VolumeResolver,
    ) -> Result<RootStatus, LibraryDbError> {
        check_folder(path, &self.other_root_paths(None, r)?, forbidden, r)?;
        if let Some(found) = self.find_matching_location(path, r)? {
            return Err(LibraryDbError::LocationMatches {
                label: location_label(&found),
                id: found.id,
            });
        }
        if let Some(there) = self.location_on_disk(path, r)?.filter(|_| !many_per_disk()) {
            return Err(LibraryDbError::DiskHasLocation {
                label: location_label(&there),
                path: there.path.unwrap_or(there.last_path),
                id: there.id,
            });
        }
        self.add_root(path, forbidden, r)
    }

    /// Picks one of an ambiguous root's candidates (two volumes with one
    /// identity: a cloned card). Only the last path changes.
    pub fn pick_root(
        &mut self,
        id: &str,
        path: &Path,
        r: &dyn VolumeResolver,
    ) -> Result<RootStatus, LibraryDbError> {
        let row = self.root_row(id)?;
        let candidates = candidates(&row, r);
        let real = canonical_or_same(path);
        let Some(chosen) = candidates.iter().find(|c| same_path(c, &real)) else {
            return Err(LibraryDbError::RootMismatch);
        };
        let label = r.identity(chosen).and_then(|i| i.label);
        self.touch_root(id, chosen, label.as_deref())?;
        self.resolve_root(id, r)
    }
}

fn insert_root(
    tx: &rusqlite::Transaction<'_>,
    library_id: &str,
    position: u32,
    c: &Checked,
    now: i64,
) -> Result<String, LibraryDbError> {
    let id = new_id();
    let result = tx.execute(
        "INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path, last_path,
                            volume_label, added_at, last_seen_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![
            id,
            library_id,
            position as i64,
            c.identity.id,
            c.identity.weak as i64,
            c.rel,
            c.real.to_string_lossy(),
            c.identity.label,
            now
        ],
    );
    match result {
        Err(rusqlite::Error::SqliteFailure(e, _))
            if e.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            Err(LibraryDbError::RootInvalid(RootInvalid::Nested))
        }
        other => {
            other?;
            Ok(id)
        }
    }
}

/// Every mounted folder that may be the root: volumes with its identity,
/// joined with its relative path, that are folders now (deduplicated).
fn candidates(row: &RootRow, r: &dyn VolumeResolver) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for volume in r.mounted() {
        if volume.identity.id != row.volume_id {
            continue;
        }
        let path = join_rel(&volume.mount, &row.rel_path);
        if path.is_dir() && !out.iter().any(|p| same_path(p, &path)) {
            out.push(path);
        }
    }
    out.sort();
    out
}

/// D5: the last path when it still is this volume; else the mounted
/// volumes with this identity; else offline (missing when the volume is
/// there but the folder is not, or the identity is weak).
fn resolve(row: &RootRow, main: bool, r: &dyn VolumeResolver) -> RootStatus {
    let mut status = RootStatus {
        id: row.id.clone(),
        position: row.position,
        main,
        state: RootState::Offline,
        path: None,
        last_path: row.last_path.clone(),
        label: row.label.clone(),
        volume_id: row.volume_id.clone(),
        weak: row.weak,
        candidates: Vec::new(),
        games: row.games,
        bytes: row.bytes,
        last_scan_at: row.last_scan_at,
    };
    if row.last_path.is_dir()
        && r.identity(&row.last_path)
            .is_some_and(|i| i.id == row.volume_id)
    {
        status.state = RootState::Online;
        status.path = Some(row.last_path.clone());
        return status;
    }
    let found = candidates(row, r);
    match found.len() {
        0 => {
            let volume_here = r.mounted().iter().any(|v| v.identity.id == row.volume_id);
            status.state = if volume_here || row.weak {
                RootState::Missing
            } else {
                RootState::Offline
            };
        }
        1 => {
            status.state = RootState::Online;
            status.path = found.into_iter().next();
        }
        _ => {
            status.state = RootState::Ambiguous;
            status.candidates = found;
        }
    }
    status
}
