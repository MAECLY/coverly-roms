//! What stays beside the copies compared without being one of them: the
//! other name of a hard link, a link, a file left out for any reason. A
//! copy that leaves never takes a file one of these uses, and never is the
//! file a link leads to.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use super::units::{Unit, UnitKind};
use crate::scan::LibraryScan;
use crate::systems::SystemDb;
use crate::write::{name_key, same_entry};

/// Every link in the system folders of `scan`, with what it leads to.
pub(super) fn links_in(scan: &LibraryScan) -> Vec<(PathBuf, PathBuf)> {
    scan.systems
        .iter()
        .flat_map(|sys| WalkDir::new(&sys.dir).follow_links(false))
        .filter_map(Result::ok)
        .filter(|e| e.path_is_symlink())
        .filter_map(|e| Some((e.path().to_path_buf(), fs::canonicalize(e.path()).ok()?)))
        .collect()
}

/// One of `unit`'s files, or one inside its folder, is what a link leads
/// to.
pub(super) fn is_linked(unit: &Unit, targets: &HashSet<PathBuf>) -> bool {
    let is_target = |real: PathBuf| match unit.kind {
        UnitKind::Folder => targets.iter().any(|t| t.starts_with(&real)),
        _ => targets.contains(&real),
    };
    !targets.is_empty()
        && unit
            .files
            .iter()
            .any(|f| fs::canonicalize(f).is_ok_and(is_target))
}

/// The games of `scan`, and the links to one (`links`), that are in none of
/// `units`.
pub(super) fn bystanders(
    scan: &LibraryScan,
    links: &[(PathBuf, PathBuf)],
    units: &[Unit],
    db: &SystemDb,
) -> Vec<Unit> {
    let key = |p: &Path| name_key(&p.to_string_lossy());
    // Two names that differ in case only are two games on some disks.
    let mut seen: HashMap<String, Vec<PathBuf>> = HashMap::new();
    for file in units.iter().flat_map(|u| &u.files) {
        seen.entry(key(file)).or_default().push(file.clone());
    }
    let mut out = Vec::new();
    for sys in &scan.systems {
        let Some(system) = sys.system_id.as_deref().and_then(|id| db.get(id)) else {
            continue;
        };
        let linked = links
            .iter()
            .map(|(link, _)| link)
            .filter(|l| l.starts_with(&sys.dir))
            .filter(|l| {
                l.extension().is_some_and(|ext| {
                    let ext = ext.to_string_lossy();
                    system
                        .extensions
                        .iter()
                        .any(|e| e.eq_ignore_ascii_case(&ext))
                })
            });
        for path in sys.roms.iter().map(|r| &r.path).chain(linked) {
            let alike = seen.entry(key(path)).or_default();
            if alike.iter().any(|p| p == path || same_entry(p, path)) {
                continue;
            }
            alike.push(path.clone());
            let (Some(stem), Some(dir)) = (path.file_stem(), path.parent()) else {
                continue;
            };
            out.push(Unit {
                stem: stem.to_string_lossy().into_owned(),
                rel_dir: dir
                    .strip_prefix(&sys.dir)
                    .map(Path::to_path_buf)
                    .unwrap_or_default(),
                ..Unit::placed(0, &system.id, path.clone(), UnitKind::Single)
            });
        }
    }
    out
}
