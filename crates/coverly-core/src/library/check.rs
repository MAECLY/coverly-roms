//! «Comprobar la biblioteca» (tanda D spec T2, T13, T14): a read-only pass
//! over the online locations that reads each file once for its CRC32, MD5
//! and SHA1 (and, for small files, the RetroAchievements hash in the same
//! read), judges it against the DAT and stores the result.
//!
//! Nothing is ever written inside a location: results go to the library
//! database and the cache. Console keys and licences are never opened.
//! A file whose size or modification time changes while it is read is
//! «unreadable» and nothing about it is memoised.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::achievements::{resolve_game, RaState, Resolution};
use super::choices_sync::under;
use super::integrity::{judge, FileCheck, FileState, IntegrityStatus, INTEGRITY_MAX_BYTES};
use super::snapshot::FileRole;
use super::{LibraryDb, LibraryDbError, RootState};
use crate::cache::{mtime_ns, Cache, RaHashRow};
use crate::identify::dat::{dat_sources, DatStore};
use crate::identify::hash::{
    hash_stream, hash_zip_single, zip_content, HashOutcome, HeaderRule, ZipContent, NAME_ONLY_EXTS,
};
use crate::identify::names::compare_key;
use crate::identify::rahash::{
    algo_of, hash_buffer, hash_path, hash_zip_entry, ra_console, RaAlgo, RaConsole, RaHash,
    RA_HASH_VERSION, RA_MAX_BUFFER,
};
use crate::metadata::{GameIdKind, SourceId};
use crate::sources::retroachievements::{
    RaClient, RaError, RaGame, RaGameDetail, RA_BATCH, RA_TTL_PROGRESS,
};
use crate::systems::SystemDb;
use crate::volumes::{volume_uuid, VolumeResolver};

/// Which games a check covers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "kebab-case")]
pub enum CheckScope {
    All,
    Games(Vec<String>),
    Location(String),
}

/// What a check does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckOptions {
    /// Read the files and judge them against the DAT.
    pub integrity: bool,
    /// Compute the RetroAchievements hashes (only with an account).
    pub ra: bool,
    /// Download the DATs that are not cached yet (once per system).
    pub download_dats: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckPhase {
    Dats,
    Files,
    /// Asking RetroAchievements ([`ra_sync`]), after the files.
    Achievements,
    Saving,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckProgress {
    pub done: usize,
    pub total: usize,
    pub current: Option<String>,
    pub phase: CheckPhase,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckSummary {
    pub checked: usize,
    pub good: usize,
    pub bad: usize,
    pub unknown: usize,
    pub offline_skipped: usize,
    pub ra_hashed: usize,
    pub cancelled: bool,
}

struct GameRef {
    id: String,
    root_id: String,
    system_id: String,
    title: String,
    rel_path: String,
    kind: String,
}

struct FileRef {
    rel_path: String,
    role: FileRole,
    size: u64,
    mtime_ns: i64,
    missing: bool,
}

fn games_in(db: &LibraryDb, scope: &CheckScope) -> Result<Vec<GameRef>, LibraryDbError> {
    let mut stmt = db.conn().prepare(
        "SELECT id, root_id, system_id, title, rel_path, kind FROM games
         WHERE missing_since IS NULL ORDER BY root_id, rel_path",
    )?;
    let all = stmt
        .query_map([], |r| {
            Ok(GameRef {
                id: r.get(0)?,
                root_id: r.get(1)?,
                system_id: r.get(2)?,
                title: r.get(3)?,
                rel_path: r.get(4)?,
                kind: r.get(5)?,
            })
        })?
        .filter_map(Result::ok);
    Ok(match scope {
        CheckScope::All => all.collect(),
        CheckScope::Location(id) => all.filter(|g| &g.root_id == id).collect(),
        CheckScope::Games(ids) => {
            let want: BTreeSet<&String> = ids.iter().collect();
            all.filter(|g| want.contains(&g.id)).collect()
        }
    })
}

fn files_of(db: &LibraryDb, game_id: &str) -> Result<Vec<FileRef>, LibraryDbError> {
    let mut stmt = db.conn().prepare(
        "SELECT rel_path, role, size, mtime_ns, missing_since IS NOT NULL FROM files
         WHERE game_id = ?1 ORDER BY rel_path",
    )?;
    let rows = stmt
        .query_map([game_id], |r| {
            Ok(FileRef {
                rel_path: r.get(0)?,
                role: FileRole::parse(&r.get::<_, String>(1)?),
                size: r.get::<_, i64>(2)?.max(0) as u64,
                mtime_ns: r.get(3)?,
                missing: r.get(4)?,
            })
        })?
        .filter_map(Result::ok)
        .collect();
    Ok(rows)
}

/// The online locations: id → (path now, volume UUID).
fn online_roots(
    db: &LibraryDb,
    resolver: &dyn VolumeResolver,
) -> Result<HashMap<String, (PathBuf, String)>, LibraryDbError> {
    Ok(db
        .roots(resolver)?
        .into_iter()
        .filter(|r| r.state == RootState::Online)
        .filter_map(|r| {
            let path = r.path?;
            let vol = volume_uuid(&path).unwrap_or_else(|| r.volume_id.clone());
            Some((r.id, (path, vol)))
        })
        .collect())
}

fn file_name(rel: &str) -> &str {
    rel.rsplit(['/', '\\']).next().unwrap_or(rel)
}

fn ext_of(rel: &str) -> String {
    file_name(rel)
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

/// `(size, mtime_ns)` on disk now; only a regular file has one (a device
/// or a pipe could be read for ever).
fn stat(path: &Path) -> io::Result<(u64, i64)> {
    let m = std::fs::metadata(path)?;
    if !m.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    Ok((m.len(), mtime_ns(m.modified()?)))
}

fn row_to_hash(row: &RaHashRow) -> Option<RaHash> {
    match row.outcome.as_str() {
        "hashed" => row.hash.clone().map(RaHash::Hashed),
        "unsupported" => Some(RaHash::Unsupported),
        "not-console-rom" => Some(RaHash::NotConsoleRom),
        _ => None,
    }
}

/// The RetroAchievements hash of a game's primary file: the memo when its
/// size and mtime still match, else computed (from `buf` when the bytes
/// were just read) and memoised. `(hash, computed now)`; `None` when the
/// file cannot be read.
pub fn ra_hash_memo(
    cache: &Cache,
    volume: &str,
    path: &Path,
    size: u64,
    mtime: i64,
    console: RaConsole,
    buf: Option<&[u8]>,
) -> Option<(RaHash, bool)> {
    if let Ok(Some(row)) = cache.ra_hash(volume, path, size, mtime, RA_HASH_VERSION) {
        if let Some(h) = row_to_hash(&row) {
            return Some((h, false));
        }
    }
    let name = path.file_name()?.to_string_lossy().into_owned();
    if crate::consoles::is_key_material(&name) || !path.is_file() {
        return None;
    }
    let ext = ext_of(&name);
    let hash = match algo_of(console, &ext) {
        None => RaHash::Unsupported,
        Some(RaAlgo::Arcade) => hash_path(RaAlgo::Arcade, path).ok()?,
        Some(algo) if ext == "zip" => hash_zip_entry(algo, path).ok()?,
        Some(algo) => match buf {
            Some(bytes) if algo.is_cartridge() && !matches!(algo, RaAlgo::N64 | RaAlgo::Nds) => {
                hash_buffer(algo, bytes)
            }
            _ => hash_path(algo, path).ok()?,
        },
    };
    let _ = cache.put_ra_hash(&RaHashRow {
        volume_uuid: volume.to_string(),
        path: path.to_path_buf(),
        size,
        mtime_ns: mtime,
        console: console.0,
        version: RA_HASH_VERSION,
        hash: hash.hash().map(str::to_string),
        outcome: hash.outcome().to_string(),
    });
    Some((hash, true))
}

/// The title key the RA title match uses: the title without its tag groups.
fn title_key(title: &str) -> String {
    compare_key(title.split(['(', '[']).next().unwrap_or(title))
}

/// The person's own RA id of `game_id`, if they set one.
fn user_ra_id(db: &LibraryDb, game_id: &str) -> Option<u32> {
    db.ext_ids(game_id)
        .ok()?
        .into_iter()
        .find(|r| r.kind == GameIdKind::Retroachievements && r.source == SourceId::User)
        .and_then(|r| r.value)
        .and_then(|v| v.parse().ok())
}

/// The cached console lists, each read from the cache once per pass.
struct RaLists<'a> {
    cache: &'a Cache,
    seen: HashMap<u16, Option<Vec<RaGame>>>,
}

impl<'a> RaLists<'a> {
    fn new(cache: &'a Cache) -> RaLists<'a> {
        RaLists {
            cache,
            seen: HashMap::new(),
        }
    }

    fn of(&mut self, console: RaConsole) -> Option<&[RaGame]> {
        let cache = self.cache;
        self.seen
            .entry(console.0)
            .or_insert_with(|| {
                cache
                    .get_json::<Vec<RaGame>>("ra-gamelist", &console.0.to_string())
                    .ok()
                    .flatten()
                    .map(|s| s.value)
            })
            .as_deref()
    }
}

/// Stores the RA resolution of a game from what is known without a
/// request. `hash` is `None` when the file could not be read now: what
/// was known of the game stays. A hashed game whose console list is not
/// cached keeps its hash as «not hashed» until [`ra_sync`] asks for it.
fn store_resolution(
    db: &mut LibraryDb,
    lists: &mut RaLists<'_>,
    game: &GameRef,
    hash: Option<&RaHash>,
    now: i64,
) -> Result<(), LibraryDbError> {
    let console = ra_console(&game.system_id);
    let user = user_ra_id(db, &game.id);
    let before = db.achievements(&game.id)?;
    let stored = before
        .as_ref()
        .and_then(|r| r.ra_hash.clone())
        .map(RaHash::Hashed);
    let unread = hash.is_none();
    let hash = hash.or(stored.as_ref());
    if unread && hash.is_none() && before.is_some() && user.is_none() && console.is_some() {
        return Ok(());
    }
    let list = console.and_then(|c| lists.of(c));
    let r = resolve_game(
        hash,
        console,
        list.unwrap_or(&[]),
        &title_key(&game.title),
        user,
    );
    let decided = list.is_some()
        || user.is_some()
        || matches!(
            r.state,
            RaState::UnknownSystem | RaState::Unsupported | RaState::NotHashed
        );
    if decided {
        return db.put_resolution(&game.id, &r, now);
    }
    if before.is_some_and(|b| b.ra_hash == r.ra_hash) {
        return Ok(());
    }
    let waiting = Resolution {
        state: RaState::NotHashed,
        ra_game_id: None,
        ra_title: None,
        total: None,
        points_total: None,
        compatible: Vec::new(),
        ..r
    };
    db.put_resolution(&game.id, &waiting, now)
}

/// A reader that stops with an error once `cancel` is set, so a cancel
/// does not wait for the end of a 4 GB image. The first 64 MiB always go
/// through: a small game under way ends.
struct Cancellable<'a, R> {
    inner: R,
    cancel: &'a AtomicBool,
    read: u64,
}

impl<R: Read> Read for Cancellable<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.read > RA_MAX_BUFFER && self.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::other("cancelled"));
        }
        let n = self.inner.read(buf)?;
        self.read += n as u64;
        Ok(n)
    }
}

/// Reads one file once: its digests and, when `keep` and small enough, its
/// bytes for the RA hash. With `zipped`, the only file of the zip is what is
/// hashed. Stats before and after: a change is an error.
fn read_file(
    path: &Path,
    rule: HeaderRule,
    zipped: bool,
    keep: bool,
    cancel: &AtomicBool,
    after_read: &dyn Fn(&Path),
) -> io::Result<(u64, i64, crate::identify::hash::RomHashes, Option<Vec<u8>>)> {
    let (size, mtime) = stat(path)?;
    if zipped {
        let hashes = hash_zip_single(path, rule)?;
        after_read(path);
        if stat(path)? != (size, mtime) {
            return Err(io::Error::other("the file changed while it was read"));
        }
        return Ok((size, mtime, hashes, None));
    }
    let f: File = crate::consoles::open_rom(path)?;
    // One byte past the size shows a file that grew; never more than that.
    let mut f = Cancellable {
        inner: f,
        cancel,
        read: 0,
    }
    .take(size.saturating_add(1));
    let (hashes, bytes) = if keep && size <= RA_MAX_BUFFER {
        let mut buf = Vec::with_capacity(size as usize);
        f.read_to_end(&mut buf)?;
        (hash_stream(Cursor::new(&buf), size, rule)?, Some(buf))
    } else {
        (hash_stream(&mut f, size, rule)?, None)
    };
    after_read(path);
    if stat(path)? != (size, mtime) || hashes.full.size != size {
        return Err(io::Error::other("the file changed while it was read"));
    }
    Ok((size, mtime, hashes, bytes))
}

/// [`run_check_hooked`] without a hook.
#[allow(clippy::too_many_arguments)]
pub fn run_check(
    db: &mut LibraryDb,
    cache: &Cache,
    dats: Option<&DatStore>,
    resolver: &dyn VolumeResolver,
    scope: &CheckScope,
    opts: &CheckOptions,
    progress: &dyn Fn(&CheckProgress),
    cancel: &AtomicBool,
) -> Result<CheckSummary, LibraryDbError> {
    run_check_hooked(
        db,
        cache,
        dats,
        resolver,
        scope,
        opts,
        progress,
        cancel,
        &|_| {},
    )
}

/// The check, with `after_read` called after each file's bytes were read
/// and before it is stat'ed again (tests change a file there).
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn run_check_hooked(
    db: &mut LibraryDb,
    cache: &Cache,
    dats: Option<&DatStore>,
    resolver: &dyn VolumeResolver,
    scope: &CheckScope,
    opts: &CheckOptions,
    progress: &dyn Fn(&CheckProgress),
    cancel: &AtomicBool,
    after_read: &dyn Fn(&Path),
) -> Result<CheckSummary, LibraryDbError> {
    let systems = SystemDb::builtin();
    let roots = online_roots(db, resolver)?;
    let games = games_in(db, scope)?;
    let mut summary = CheckSummary::default();
    let (online, offline): (Vec<GameRef>, Vec<GameRef>) = games
        .into_iter()
        .partition(|g| roots.contains_key(&g.root_id));
    summary.offline_skipped = offline.len();
    let total = online.len();

    if opts.integrity && opts.download_dats {
        if let Some(store) = dats {
            let wanted: BTreeSet<String> = online
                .iter()
                .filter_map(|g| systems.get(&g.system_id))
                .flat_map(dat_sources)
                .collect();
            for (i, dat) in wanted.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    summary.cancelled = true;
                    return Ok(summary);
                }
                progress(&CheckProgress {
                    done: i,
                    total: wanted.len(),
                    current: Some(dat.clone()),
                    phase: CheckPhase::Dats,
                });
                // Offline or missing: those systems end as «no DAT».
                let _ = store.ensure(dat);
            }
        }
    }

    let now = crate::time::now_unix();
    let mut lists = RaLists::new(cache);
    'games: for (i, game) in online.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            break;
        }
        progress(&CheckProgress {
            done: i,
            total,
            current: Some(game.rel_path.clone()),
            phase: CheckPhase::Files,
        });
        let (root_path, volume) = &roots[&game.root_id];
        let system = systems.get(&game.system_id);
        let rule = system.map_or(HeaderRule::Plain, |s| s.header);
        let console = ra_console(&game.system_id);
        let files = files_of(db, &game.id)?;
        let mut checks: Vec<FileCheck> = Vec::new();
        let mut stamp: Vec<(String, u64, i64)> = Vec::new();
        let mut fresh: Vec<(String, u64, i64, String)> = Vec::new();
        let mut gone: Vec<String> = Vec::new();
        let mut ra: Option<RaHash> = None;
        let mut ra_done = false;
        for f in &files {
            let primary = f.rel_path == game.rel_path;
            let wants_ra = opts.ra && primary && console.is_some();
            let program = matches!(f.role, FileRole::Rom | FileRole::DiscMember);
            let key = crate::consoles::is_key_material(file_name(&f.rel_path));
            let mut check = FileCheck {
                rel_path: f.rel_path.clone(),
                role: f.role,
                size: f.size,
                mtime_ns: f.mtime_ns,
                full: None,
                headerless: None,
                payload_sha1: None,
                state: FileState::Read,
            };
            if f.missing {
                // Not in the stamp, which holds the files that are there.
                check.state = FileState::Missing;
                checks.push(check);
                continue;
            }
            // A path that could leave the location is never opened.
            let Some(abs) = under(root_path, &f.rel_path) else {
                check.state = FileState::Unreadable;
                stamp.push((f.rel_path.clone(), f.size, f.mtime_ns));
                ra_done |= wants_ra;
                checks.push(check);
                continue;
            };
            if key || !program || !opts.integrity {
                stamp.push((f.rel_path.clone(), f.size, f.mtime_ns));
                if wants_ra {
                    if let Some((h, computed)) = ra_hash_memo(
                        cache,
                        volume,
                        &abs,
                        f.size,
                        f.mtime_ns,
                        console.unwrap_or(RaConsole(0)),
                        None,
                    ) {
                        summary.ra_hashed += usize::from(computed);
                        ra = Some(h);
                    }
                    ra_done = true;
                }
                if program && !key {
                    check.state = FileState::NameOnly;
                    checks.push(check);
                }
                continue;
            }
            let ext = ext_of(&f.rel_path);
            if NAME_ONLY_EXTS.contains(&ext.as_str()) {
                check.state = FileState::NameOnly;
            } else if f.size > INTEGRITY_MAX_BYTES {
                check.state = FileState::TooLarge;
            }
            // A zipped game is its only file, not the container. Arcade
            // sets are zips by design and are not judged.
            let is_zip = ext == "zip";
            let mut entry: Option<(u64, String)> = None;
            if is_zip && check.state == FileState::Read && !system.is_some_and(|s| s.arcade) {
                match zip_content(&abs) {
                    Ok(ZipContent::Single { size, .. }) if size > INTEGRITY_MAX_BYTES => {
                        check.state = FileState::TooLarge;
                    }
                    // As when it is loose: no catalogue has its sum.
                    Ok(ZipContent::Single { name, .. })
                        if NAME_ONLY_EXTS.contains(&ext_of(&name).as_str()) =>
                    {
                        check.state = FileState::NameOnly;
                    }
                    Ok(ZipContent::Single { size, crc32, .. }) => entry = Some((size, crc32)),
                    Ok(ZipContent::Other) => check.state = FileState::NameOnly,
                    // Read below as it is, or found unreadable there.
                    Ok(ZipContent::NotAZip) | Err(_) => {}
                }
            }
            if check.state != FileState::Read {
                stamp.push((f.rel_path.clone(), f.size, f.mtime_ns));
                if wants_ra {
                    if let Some((h, computed)) = ra_hash_memo(
                        cache,
                        volume,
                        &abs,
                        f.size,
                        f.mtime_ns,
                        console.unwrap_or(RaConsole(0)),
                        None,
                    ) {
                        summary.ra_hashed += usize::from(computed);
                        ra = Some(h);
                    }
                    ra_done = true;
                }
                checks.push(check);
                continue;
            }
            // The memo first: a file unchanged since its last read is not
            // read again.
            // A zip has its own memo row, beside the one of the
            // identification: there «content» would mean the container.
            let memo_path = if is_zip {
                abs.join("<entry>")
            } else {
                abs.clone()
            };
            let memo = stat(&abs).ok().and_then(|(size, mtime)| {
                let holds = |h: &crate::identify::hash::RomHashes| match &entry {
                    Some((s, crc)) => h.full.size == *s && h.full.crc32.eq_ignore_ascii_case(crc),
                    None => h.full.size == size,
                };
                match cache.quick_id(&memo_path, size, mtime).ok().flatten() {
                    // Without the payload digest (an older memo) a swapped
                    // N64 image could not be recognised: read again.
                    Some(HashOutcome::Content(h)) if holds(&h) && h.payload_sha1.is_some() => {
                        Some((size, mtime, h))
                    }
                    _ => None,
                }
            });
            let ra_memo_hit = |size: u64, mtime: i64| {
                cache
                    .ra_hash(volume, &abs, size, mtime, RA_HASH_VERSION)
                    .ok()
                    .flatten()
                    .and_then(|r| row_to_hash(&r))
            };
            let from_memo = memo.and_then(|(size, mtime, h)| {
                if wants_ra {
                    ra_memo_hit(size, mtime).map(|r| (size, mtime, h, Some(r)))
                } else {
                    Some((size, mtime, h, None))
                }
            });
            match from_memo {
                Some((size, mtime, h, r)) => {
                    if let Some(r) = r {
                        ra = Some(r);
                        ra_done = true;
                    }
                    check.size = size;
                    check.mtime_ns = mtime;
                    check.full = Some(h.full.clone());
                    check.headerless = h.headerless.clone();
                    check.payload_sha1 = h.payload_sha1.clone();
                    stamp.push((f.rel_path.clone(), size, mtime));
                    fresh.push((f.rel_path.clone(), size, mtime, h.full.crc32.clone()));
                }
                None => {
                    match read_file(&abs, rule, entry.is_some(), wants_ra, cancel, after_read) {
                        Ok((size, mtime, h, bytes)) => {
                            let _ = cache.put_quick_id(
                                &memo_path,
                                size,
                                mtime,
                                &HashOutcome::Content(h.clone()),
                            );
                            if wants_ra {
                                if let Some((r, computed)) = ra_hash_memo(
                                    cache,
                                    volume,
                                    &abs,
                                    size,
                                    mtime,
                                    console.unwrap_or(RaConsole(0)),
                                    bytes.as_deref(),
                                ) {
                                    summary.ra_hashed += usize::from(computed);
                                    ra = Some(r);
                                }
                                ra_done = true;
                            }
                            check.size = size;
                            check.mtime_ns = mtime;
                            check.full = Some(h.full.clone());
                            check.headerless = h.headerless.clone();
                            check.payload_sha1 = h.payload_sha1.clone();
                            stamp.push((f.rel_path.clone(), size, mtime));
                            fresh.push((f.rel_path.clone(), size, mtime, h.full.crc32.clone()));
                        }
                        Err(_) if f.size > RA_MAX_BUFFER && cancel.load(Ordering::Relaxed) => {
                            summary.cancelled = true;
                            break 'games;
                        }
                        Err(e) => {
                            // Gone since the last scan, with its location still
                            // there; a drive pulled out reads as unreadable.
                            if e.kind() == io::ErrorKind::NotFound && root_path.is_dir() {
                                check.state = FileState::Missing;
                                gone.push(f.rel_path.clone());
                            } else {
                                check.state = FileState::Unreadable;
                                stamp.push((f.rel_path.clone(), f.size, f.mtime_ns));
                            }
                            if wants_ra {
                                ra_done = true;
                            }
                        }
                    }
                }
            }
            checks.push(check);
        }
        // A game whose primary is not among its file rows (a folder game).
        if opts.ra && !ra_done {
            if let Some(c) = console {
                let hashed = under(root_path, &game.rel_path).and_then(|abs| {
                    let (size, mtime) = stat(&abs).ok()?;
                    ra_hash_memo(cache, volume, &abs, size, mtime, c, None)
                });
                if let Some((h, computed)) = hashed {
                    summary.ra_hashed += usize::from(computed);
                    ra = Some(h);
                }
            }
        }

        progress(&CheckProgress {
            done: i,
            total,
            current: Some(game.rel_path.clone()),
            phase: CheckPhase::Saving,
        });
        for rel in &gone {
            db.conn().execute(
                "UPDATE files SET missing_since = ?3
                 WHERE root_id = ?1 AND rel_path = ?2 AND missing_since IS NULL",
                params![game.root_id, rel, now],
            )?;
        }
        for (rel, size, mtime, crc) in &fresh {
            db.conn().execute(
                "UPDATE files SET crc32 = ?3, size = ?4, mtime_ns = ?5, changed_at = NULL
                 WHERE root_id = ?1 AND rel_path = ?2",
                params![game.root_id, rel, crc, *size as i64, mtime],
            )?;
        }
        if opts.ra {
            store_resolution(db, &mut lists, game, ra.as_ref(), now)?;
        }
        if opts.integrity {
            let stem = Path::new(file_name(&game.rel_path))
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let verdict = match system {
                Some(s) => judge(s, &stem, game.kind == "folder", &checks, cache),
                // A system this build does not know has no DAT.
                None => super::integrity::Verdict {
                    status: IntegrityStatus::Unknown,
                    reason: super::integrity::IntegrityReason::NoDat,
                    dat: None,
                    dat_game: None,
                    detail: Vec::new(),
                },
            };
            match verdict.status {
                IntegrityStatus::Good => summary.good += 1,
                IntegrityStatus::Bad => summary.bad += 1,
                IntegrityStatus::Unknown => summary.unknown += 1,
            }
            db.put_integrity(&game.id, &verdict, &stamp, now)?;
        }
        summary.checked += 1;
    }
    if !summary.cancelled {
        progress(&CheckProgress {
            done: total,
            total,
            current: None,
            phase: CheckPhase::Saving,
        });
    }
    Ok(summary)
}

/// The post-scan RetroAchievements pass (spec T2 a): cartridge primaries
/// of at most 64 MiB only, memo hits free. How many were hashed now.
pub fn ra_pass(
    db: &mut LibraryDb,
    cache: &Cache,
    resolver: &dyn VolumeResolver,
    games: &[String],
    cancel: &AtomicBool,
) -> Result<usize, LibraryDbError> {
    let roots = online_roots(db, resolver)?;
    let list = games_in(db, &CheckScope::Games(games.to_vec()))?;
    let now = crate::time::now_unix();
    let mut hashed = 0;
    let mut lists = RaLists::new(cache);
    for game in &list {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Some((root_path, volume)) = roots.get(&game.root_id) else {
            continue;
        };
        let Some(console) = ra_console(&game.system_id) else {
            store_resolution(db, &mut lists, game, None, now)?;
            continue;
        };
        let ext = ext_of(&game.rel_path);
        let algo = algo_of(console, &ext);
        let cartridge = algo.is_some_and(|a| a.is_cartridge() || a == RaAlgo::Arcade);
        if !cartridge {
            if algo.is_none() {
                store_resolution(db, &mut lists, game, Some(&RaHash::Unsupported), now)?;
            }
            continue;
        }
        let Some(abs) = under(root_path, &game.rel_path) else {
            continue;
        };
        let Ok((size, mtime)) = stat(&abs) else {
            continue;
        };
        if size > RA_MAX_BUFFER {
            continue;
        }
        if let Some((h, computed)) = ra_hash_memo(cache, volume, &abs, size, mtime, console, None) {
            hashed += usize::from(computed);
            store_resolution(db, &mut lists, game, Some(&h), now)?;
        }
    }
    Ok(hashed)
}

/// The post-scan ids pass (block 3.1, tanda 2 §5.1): reads the serial and
/// title id of the games of location `root_id` whose system has a header
/// reader, in path order, into the memo the next identification uses.
/// Makes no request; a file that cannot be read is skipped. Stops as soon
/// as `stop` says so, and the next pass goes on from the memo. How many
/// games were looked at.
pub fn ids_pass(
    db: &LibraryDb,
    cache: &Cache,
    systems: &crate::systems::SystemDb,
    resolver: &dyn VolumeResolver,
    root_id: &str,
    stop: &dyn Fn() -> bool,
) -> Result<usize, LibraryDbError> {
    let roots = online_roots(db, resolver)?;
    let Some((root_path, _)) = roots.get(root_id) else {
        return Ok(0);
    };
    let mut seen = 0;
    for game in games_in(db, &CheckScope::Location(root_id.to_string()))? {
        if stop() {
            break;
        }
        let Some(system) = systems.get(&game.system_id) else {
            continue;
        };
        if !crate::identify::title_ids::has_reader(system) {
            continue;
        }
        let Some(path) = under(root_path, &game.rel_path) else {
            continue;
        };
        crate::identify::title_ids::read_title_ids(&path, system, cache);
        seen += 1;
    }
    Ok(seen)
}

/// What [`ra_sync`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RaSyncReport {
    /// Games whose state changed.
    pub resolved: usize,
    /// Games whose progress was stored.
    pub progress: usize,
    /// Why some answers are missing (what was stored before stays).
    pub error: Option<RaError>,
}

/// The network half of a scan's or a check's achievements (spec T4): the
/// console lists not cached yet, only of consoles with hashed games in
/// `scope`; then the person's progress in the games with achievements
/// that have none (with `refresh`, also those whose progress is older
/// than six hours: a check asks for them, a scan does not), [`RA_BATCH`]
/// ids a request. Reads no game file. `stop` is asked before every request and
/// again before its answer is stored. An account forgotten meanwhile stops
/// it too, and nothing more is stored ([`RaClient::store`]).
pub fn ra_sync(
    db: &mut LibraryDb,
    client: &RaClient<'_>,
    scope: &CheckScope,
    refresh: bool,
    now: i64,
    stop: &dyn Fn() -> bool,
) -> Result<RaSyncReport, LibraryDbError> {
    let mut report = RaSyncReport::default();
    if !client.has_account() {
        return Ok(report);
    }
    let stop = || stop() || !client.live();
    let rows = db.all_achievements()?;
    let mut by_console: BTreeMap<u16, Vec<(GameRef, Option<u32>)>> = BTreeMap::new();
    let games = games_in(db, scope)?;
    let ids: BTreeSet<String> = games.iter().map(|g| g.id.clone()).collect();
    for game in games {
        let Some(console) = ra_console(&game.system_id) else {
            continue;
        };
        let user = user_ra_id(db, &game.id);
        if user.is_some() || rows.get(&game.id).is_some_and(|r| r.ra_hash.is_some()) {
            by_console.entry(console.0).or_default().push((game, user));
        }
    }
    for (console, games) in &by_console {
        if stop() {
            return Ok(report);
        }
        let list = client.game_list(RaConsole(*console), now);
        if stop() {
            return Ok(report);
        }
        let list = match list {
            Ok(list) => list,
            // One odd answer does not stop the other consoles.
            Err(e @ (RaError::Format | RaError::Net(_))) => {
                report.error.get_or_insert(e);
                continue;
            }
            Err(e) => {
                report.error = Some(e);
                return Ok(report);
            }
        };
        for (game, user) in games {
            let before = rows.get(&game.id);
            let hash = before.and_then(|r| r.ra_hash.clone()).map(RaHash::Hashed);
            let r = resolve_game(
                hash.as_ref(),
                Some(RaConsole(*console)),
                &list,
                &title_key(&game.title),
                *user,
            );
            let same = before.is_some_and(|b| {
                b.state == Some(r.state) && b.ra_game_id == r.ra_game_id && b.ra_title == r.ra_title
            });
            if !same {
                let Ok(stored) = client.store(|| db.put_resolution(&game.id, &r, now)) else {
                    return Ok(report);
                };
                stored?;
                report.resolved += 1;
            }
        }
    }
    let mut wanted: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for (id, row) in db.all_achievements()? {
        let old = row
            .progress_at
            .is_none_or(|at| refresh && now.saturating_sub(at) >= RA_TTL_PROGRESS);
        if let (true, Some(ra), Some(RaState::HasAchievements)) =
            (old && ids.contains(&id), row.ra_game_id, row.state)
        {
            wanted.entry(ra).or_default().push(id);
        }
    }
    let ra_ids: Vec<u32> = wanted.keys().copied().collect();
    for chunk in ra_ids.chunks(RA_BATCH) {
        if stop() {
            return Ok(report);
        }
        let answers = client.progress(chunk, now);
        if stop() {
            return Ok(report);
        }
        let answers = match answers {
            Ok(a) => a,
            Err(e) => {
                report.error = Some(e);
                return Ok(report);
            }
        };
        for (ra, p) in &answers {
            for game in wanted.get(ra).into_iter().flatten() {
                let Ok(stored) = client.store(|| db.put_progress(game, p, now)) else {
                    return Ok(report);
                };
                report.progress += usize::from(stored?);
            }
        }
    }
    Ok(report)
}

/// Why «Actualizar logros» did nothing (tanda D §7.1).
#[derive(Debug, thiserror::Error)]
pub enum RefreshError {
    #[error("that game is not in the library: {0}")]
    UnknownGame(String),
    /// The hash needs the file and its location is not connected.
    #[error("{0} is not connected")]
    LocationOffline(String),
    /// The location is there but the game's file is not, or cannot be
    /// read, and its hash was never computed.
    #[error("the file of that game cannot be read: {0}")]
    Unreadable(String),
    #[error(transparent)]
    Ra(#[from] RaError),
    #[error(transparent)]
    Db(#[from] LibraryDbError),
}

/// «Actualizar logros» on one game (spec §7.1): its RA hash (memoised;
/// computed when missing, which needs its location), the console list,
/// the resolution, then the person's progress and the game's achievement
/// list when it has achievements, or the compatible version names when
/// its version is not supported. Returns the achievement list when asked.
/// An account forgotten meanwhile is [`RaError::NoAccount`]: nothing asked
/// for it is stored.
pub fn refresh_achievements(
    db: &mut LibraryDb,
    cache: &Cache,
    client: &RaClient<'_>,
    resolver: &dyn VolumeResolver,
    game_id: &str,
    now: i64,
) -> Result<Option<RaGameDetail>, RefreshError> {
    if !client.has_account() {
        return Err(RaError::NoAccount.into());
    }
    let game = games_in(db, &CheckScope::Games(vec![game_id.to_string()]))?
        .into_iter()
        .next()
        .ok_or_else(|| RefreshError::UnknownGame(game_id.to_string()))?;
    let Some(console) = ra_console(&game.system_id) else {
        store_resolution(db, &mut RaLists::new(cache), &game, None, now)?;
        return Ok(None);
    };
    let roots = online_roots(db, resolver)?;
    let user = user_ra_id(db, &game.id);
    let read = roots.get(&game.root_id).and_then(|(root, volume)| {
        let abs = under(root, &game.rel_path)?;
        let (size, mtime) = stat(&abs).ok()?;
        ra_hash_memo(cache, volume, &abs, size, mtime, console, None).map(|(h, _)| h)
    });
    // A file that is not there now: what a check found before still holds.
    let hash = match read {
        Some(h) => Some(h),
        None => db
            .achievements(&game.id)?
            .and_then(|r| r.ra_hash)
            .map(RaHash::Hashed),
    };
    if hash.is_none() && user.is_none() {
        if roots.contains_key(&game.root_id) {
            return Err(RefreshError::Unreadable(game.rel_path));
        }
        let label = db
            .roots(resolver)?
            .into_iter()
            .find(|r| r.id == game.root_id)
            .map(|r| super::location_label(&r))
            .unwrap_or_default();
        return Err(RefreshError::LocationOffline(label));
    }
    let list = client.game_list(console, now)?;
    let r = resolve_game(
        hash.as_ref(),
        Some(console),
        &list,
        &title_key(&game.title),
        user,
    );
    client.store(|| db.put_resolution(&game.id, &r, now))??;
    let Some(ra_id) = r.ra_game_id else {
        return Ok(None);
    };
    match r.state {
        RaState::HasAchievements => {
            if let Some(p) = client.progress(&[ra_id], now)?.get(&ra_id) {
                client.store(|| db.put_progress(&game.id, p, now))??;
            }
            let detail = client.game_progress(ra_id, now)?;
            let last = detail
                .achievements
                .iter()
                .filter_map(|a| {
                    let at = match (a.earned_at, a.earned_hardcore_at) {
                        (Some(x), Some(y)) => Some(x.max(y)),
                        (x, y) => x.or(y),
                    }?;
                    Some((at, a))
                })
                .max_by_key(|(at, a)| (*at, a.id));
            if let Some((at, a)) = last {
                client.store(|| db.put_last_unlock(&game.id, &a.title, &a.badge, at))??;
            }
            Ok(Some(detail))
        }
        RaState::UnsupportedVersion => {
            let mut names: Vec<String> = Vec::new();
            for h in client.game_hashes(ra_id, now)? {
                let name = h.name.trim().to_string();
                if !name.is_empty() && !names.contains(&name) {
                    names.push(name);
                }
            }
            client.store(|| db.put_compatible(&game.id, &names))??;
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// The ids of the games of location `root_id` that are not missing.
pub fn games_of_location(db: &LibraryDb, root_id: &str) -> Result<Vec<String>, LibraryDbError> {
    Ok(games_in(db, &CheckScope::Location(root_id.to_string()))?
        .into_iter()
        .map(|g| g.id)
        .collect())
}

/// One game a check covers: id, title, system id (online or not).
pub fn games_listed(
    db: &LibraryDb,
    scope: &CheckScope,
) -> Result<Vec<(String, String, String)>, LibraryDbError> {
    Ok(games_in(db, scope)?
        .into_iter()
        .map(|g| (g.id, g.title, g.system_id))
        .collect())
}
