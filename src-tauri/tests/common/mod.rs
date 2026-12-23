//! Fixture libraries for the app's integration tests.

#![allow(dead_code)] // each test binary uses a different subset

pub mod fill;

use std::fs;
use std::path::Path;

use coverly_core::scan::ScanOptions;
use coverly_core::systems::SystemDb;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::library::view::LibraryView;
use coverly_roms_lib::library::{open_session, OpenRequest, Session};
use tempfile::TempDir;

/// Twenty folder names the built-in system database resolves.
pub const TWENTY_SYSTEMS: [&str; 20] = [
    "A2600", "A7800", "A800", "ATARIST", "C64", "FC", "FDS", "GB", "GBA", "GBC", "GG", "LYNX",
    "MD", "MSX", "NDS", "NGP", "PCE", "SFC", "SMS", "WS",
];

/// Writes `bytes` to `root/rel`, creating parent folders.
pub fn write(root: &Path, rel: &str, bytes: &[u8]) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// An Anbernic-stock SD (`anbernic/`, `ROMS/<SYS>/…`) with `per_system`
/// ROMs `Game NNNNN (USA).<first extension of the system>` in each folder;
/// every `art_every`-th ROM (0 = none) has a cover in `Imgs`.
pub fn anbernic_tree(folders: &[&str], per_system: usize, art_every: usize) -> TempDir {
    let dir = TempDir::new().unwrap();
    let db = SystemDb::builtin();
    fs::create_dir_all(dir.path().join("anbernic")).unwrap();
    for folder in folders {
        let system = db
            .resolve_folder(folder)
            .unwrap_or_else(|| panic!("{folder} is not a known system folder"));
        let ext = system
            .extensions
            .first()
            .unwrap_or_else(|| panic!("{folder} lists no extensions"));
        for i in 0..per_system {
            let stem = format!("Game {i:05} (USA)");
            write(dir.path(), &format!("ROMS/{folder}/{stem}.{ext}"), b"x");
            if art_every > 0 && i % art_every == 0 {
                write(
                    dir.path(),
                    &format!("ROMS/{folder}/Imgs/{stem}.png"),
                    b"png",
                );
            }
        }
    }
    dir
}

/// Opens `path` with default scan options as generation 7.
pub fn open(path: &Path, profile_id: Option<&str>) -> Result<(Session, LibraryView), IpcError> {
    open_session(
        &OpenRequest {
            path,
            profile_id,
            scan: &ScanOptions::default(),
            generation: 7,
            custom: &[],
            default_profile: None,
            settings: None,
        },
        &SystemDb::builtin(),
        &mut |_| {},
    )
}

/// A small Anbernic-stock SD: `anbernic/` and
/// `ROMS/GBA/{001 Golden Sun,002 Gldn Rsh}.gba`.
pub fn small_library() -> TempDir {
    let dir = TempDir::new().unwrap();
    fs::create_dir_all(dir.path().join("anbernic")).unwrap();
    write(dir.path(), "ROMS/GBA/001 Golden Sun.gba", b"x");
    write(dir.path(), "ROMS/GBA/002 Gldn Rsh.gba", b"y");
    dir
}

/// No retries: tests against a mock server fail fast.
pub fn fast(st: &coverly_roms_lib::state::AppState) {
    let out = st
        .update_settings(&serde_json::json!({"network": {"retries": 0}}))
        .unwrap();
    assert!(out.errors.is_empty(), "{:?}", out.errors);
}

/// Every path under `root` (relative, `/`-separated), sorted.
pub fn tree_names(root: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        let Ok(rd) = fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            out.push(
                p.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
            if p.is_dir() {
                walk(root, &p, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

/// The volumes of a [`FakeResolver`], where something happens to a disk
/// while a claim copies the library's database: once `backups` has a copy,
/// the next look at a volume finds it done. With `last`, it happens right
/// after the look at that folder, the last one before the first write.
///
/// [`FakeResolver`]: coverly_core::volumes::testing::FakeResolver
#[allow(dead_code)]
pub struct DuringTheClaim {
    pub volumes: std::sync::Arc<coverly_core::volumes::testing::FakeResolver>,
    pub backups: std::path::PathBuf,
    pub act: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>,
    pub last: Option<std::path::PathBuf>,
}

impl coverly_core::volumes::VolumeResolver for DuringTheClaim {
    fn mounted(&self) -> Vec<coverly_core::volumes::MountedVolume> {
        self.volumes.mounted()
    }

    fn identity(&self, path: &std::path::Path) -> Option<coverly_core::volumes::VolumeIdentity> {
        let copied = std::fs::read_dir(&self.backups).is_ok_and(|mut d| d.next().is_some());
        let now = copied && self.last.as_ref().is_none_or(|last| last == path);
        let before = self.volumes.identity(path);
        let act = now.then(|| self.act.lock().unwrap().take()).flatten();
        let Some(act) = act else { return before };
        act();
        match self.last {
            Some(_) => before,
            None => self.volumes.identity(path),
        }
    }

    fn space(&self, path: &std::path::Path) -> Option<coverly_core::volumes::DiskSpace> {
        self.volumes.space(path)
    }
}
