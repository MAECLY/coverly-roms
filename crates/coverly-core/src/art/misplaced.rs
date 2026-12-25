//! Moving the pictures that are where an earlier version wrote them to the
//! folder the frontend reads (devices spec V18). Only pictures of games
//! that are there move; nothing is replaced, and one undo puts all back.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::{key, ArtState, Misplaced, SystemArt, IMAGE_EXTS};
use crate::profiles::Media;
use crate::write::{Collision, JobKind, JobMeta, JournalTag, MoveOutcome, WriteError, Writer};

/// Why a picture stays where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    /// Another picture is there already.
    Taken,
    /// Two games want that name, or that picture.
    Shared,
    /// A link is on the way: what it leads to is not ours to move.
    Link,
    /// It is not there any more.
    Gone,
    /// The disk refused.
    Failed,
}

/// What a move would do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MovePlan {
    pub moves: Vec<Misplaced>,
    pub left: Vec<(Misplaced, Left)>,
    /// Of the pictures that move.
    pub bytes: u64,
}

/// What a move did.
#[derive(Debug)]
pub struct MovedCovers {
    /// `None` when nothing changed.
    pub job: Option<String>,
    pub moved: usize,
    pub left: Vec<(Misplaced, Left)>,
    /// What ended it early (a full or missing disk). What had moved stays
    /// moved, and the undo of `job` puts it back.
    pub stopped: Option<WriteError>,
}

/// The pictures of `art` (of the library at `root`) to move, in scan
/// order. Reads names and sizes only.
pub fn plan_covers(root: &Path, art: &[SystemArt]) -> MovePlan {
    let all = || art.iter().flat_map(|s| &s.misplaced);
    // Pictures some game shows from their right place.
    let mut used: HashSet<&Path> = HashSet::new();
    for system in art {
        let old: HashSet<(&Path, Media)> = (system.misplaced.iter())
            .map(|m| (m.rom.as_path(), m.media))
            .collect();
        for rom in &system.roms {
            used.extend(rom.art.iter().filter_map(|(m, state)| match state {
                ArtState::Present { path } if !old.contains(&(&rom.rom.path, *m)) => {
                    Some(path.as_path())
                }
                _ => None,
            }));
        }
    }
    let mut wanted: HashMap<&Path, HashSet<&Path>> = HashMap::new();
    for m in all() {
        wanted.entry(&m.from).or_default().insert(&m.to);
    }
    let mut links = Links::default();
    let mut taken = Taken::default();
    let mut seen: HashSet<&Path> = HashSet::new();
    let mut plan = MovePlan::default();
    for m in all() {
        let shared = used.contains(m.from.as_path()) || wanted[m.from.as_path()].len() > 1;
        if !shared && !seen.insert(&m.from) {
            // Two games of one name and one picture: it moves once.
            continue;
        }
        let why = if shared {
            Some(Left::Shared)
        } else if links.on_the_way(root, &m.from) || links.on_the_way(root, &m.to) {
            Some(Left::Link)
        } else {
            taken.claim(&m.to)
        };
        match (why, fs::symlink_metadata(&m.from)) {
            (Some(why), _) => plan.left.push((m.clone(), why)),
            (None, Err(_)) => plan.left.push((m.clone(), Left::Gone)),
            (None, Ok(meta)) => {
                plan.bytes += meta.len();
                plan.moves.push(m.clone());
            }
        }
    }
    plan
}

/// Moves what `plan` says in one [`JobKind::Covers`] job, and removes the
/// folders that leaves empty. Every picture is looked at again right before
/// it moves. `progress` gets how many are done; after `cancel` no other
/// moves. The caller prunes old jobs.
pub fn move_covers(
    root: &Path,
    data_dir: &Path,
    plan: &MovePlan,
    tag: JournalTag,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize),
) -> Result<MovedCovers, WriteError> {
    let mut done = MovedCovers {
        job: None,
        moved: 0,
        left: plan.left.clone(),
        stopped: None,
    };
    if plan.moves.is_empty() {
        return Ok(done);
    }
    let meta = JobMeta {
        kind: JobKind::Covers,
        tag,
        ..JobMeta::default()
    };
    let mut writer = Writer::begin_with(root, data_dir, meta)?;
    let mut links = Links::default();
    let mut taken = Taken::default();
    let mut emptied: BTreeSet<PathBuf> = BTreeSet::new();
    for (n, m) in plan.moves.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let why = if links.on_the_way(root, &m.from) || links.on_the_way(root, &m.to) {
            Some(Left::Link)
        } else if fs::symlink_metadata(&m.from).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
            Some(Left::Gone)
        } else {
            taken.claim(&m.to)
        };
        if let Some(why) = why {
            done.left.push((m.clone(), why));
        } else {
            match writer.move_file_indexed(&m.from, &m.to, Collision::Skip, Some(n)) {
                Ok(MoveOutcome::SkippedExists { .. }) => done.left.push((m.clone(), Left::Taken)),
                Ok(_) => {
                    done.moved += 1;
                    emptied.extend(m.from.parent().map(Path::to_path_buf));
                }
                Err(e) => {
                    done.left.push((m.clone(), Left::Failed));
                    let all = matches!(
                        e,
                        WriteError::DiskFull | WriteError::Denied(_) | WriteError::Journal(_)
                    );
                    if all || writer.still_there().is_err() {
                        done.stopped = Some(e);
                        break;
                    }
                }
            }
        }
        progress(n + 1);
    }
    if done.stopped.is_none() {
        let mut marked = false;
        for dir in &emptied {
            // What says whose card it is stays, empty: `downloaded_media/`,
            // and one folder of `thumbnails/`. Without it the folders of
            // another layout beside the games would decide.
            let top = dir.strip_prefix(root).ok().and_then(|d| d.iter().next());
            if top.is_some_and(|d| d.eq_ignore_ascii_case("thumbnails"))
                && !std::mem::replace(&mut marked, true)
            {
                continue;
            }
            // Up to the first one that holds something.
            let inside = |d: &&Path| *d != root && d.parent().is_some_and(|up| up != root);
            for dir in dir.ancestors().take_while(inside) {
                if writer.remove_empty_dir(dir).is_err() {
                    break;
                }
            }
        }
    }
    if writer.has_entries() {
        done.job = Some(writer.finish()?);
        return Ok(done);
    }
    writer.discard()?;
    match done.stopped {
        Some(e) => Err(e),
        None => Ok(done),
    }
}

/// Which folders are links, each asked once.
#[derive(Default)]
struct Links(HashMap<PathBuf, bool>);

impl Links {
    /// Whether `path` or a folder of it below `root` is a link.
    fn on_the_way(&mut self, root: &Path, path: &Path) -> bool {
        let link = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink());
        link(path)
            || (path.ancestors().skip(1))
                .take_while(|d| *d != root)
                .any(|d| match self.0.get(d) {
                    Some(known) => *known,
                    None => {
                        let is = link(d);
                        self.0.insert(d.to_path_buf(), is);
                        is
                    }
                })
    }
}

/// The names of the pictures in each target folder, listed once, and the
/// ones claimed since.
#[derive(Default)]
struct Taken {
    there: HashMap<PathBuf, HashSet<String>>,
    claimed: HashSet<(PathBuf, String)>,
}

impl Taken {
    /// Takes the place of `to`, whatever its format; why not, when it is
    /// someone else's.
    fn claim(&mut self, to: &Path) -> Option<Left> {
        let (Some(dir), Some(stem)) = (to.parent(), to.file_stem()) else {
            return Some(Left::Taken);
        };
        let stem = key(&stem.to_string_lossy());
        let there = (self.there)
            .entry(dir.to_path_buf())
            .or_insert_with(|| pictures(dir));
        if there.contains(&stem) {
            return Some(Left::Taken);
        }
        let folded = PathBuf::from(key(&dir.to_string_lossy()));
        (!self.claimed.insert((folded, stem))).then_some(Left::Shared)
    }
}

/// The stems of the pictures directly in `dir`, as [`key`] folds them.
fn pictures(dir: &Path) -> HashSet<String> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .map(|e| PathBuf::from(e.file_name()))
        .filter(|name| {
            (name.extension())
                .is_some_and(|e| IMAGE_EXTS.contains(&e.to_string_lossy().to_lowercase().as_str()))
        })
        .filter_map(|name| Some(key(&name.file_stem()?.to_string_lossy())))
        .collect()
}
