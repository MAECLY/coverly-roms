//! The whole library open as one merged view (library A.2 D27–D29):
//! one part per location, systems merged, global entry ids, offline
//! locations from their snapshot. No Tauri runtime; volumes come from a
//! fake resolver.

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use common::write;
use coverly_core::identify::sniff::fixtures;
use coverly_core::library::RootState;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::library::view::{ArtMark, LibraryView};
use coverly_roms_lib::state::AppState;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    resolver: Arc<FakeResolver>,
}

impl Fx {
    fn new() -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        fs::create_dir_all(base.join("ROMS")).unwrap();
        let resolver = Arc::new(FakeResolver::new([(base.as_path(), "uuid:DISK")]));
        Fx {
            _tmp: tmp,
            base,
            resolver,
        }
    }

    fn state(&self) -> AppState {
        AppState::new(
            self.base.join("config"),
            FillConfig::new(self.base.join("cache"), self.base.join("data")),
        )
        .with_volume_resolver(self.resolver.clone())
    }

    fn main(&self) -> PathBuf {
        self.base.join("ROMS")
    }

    /// Creates the library on `ROMS` and adds `more` as locations.
    fn library(&self, st: &AppState, more: &[PathBuf]) {
        st.create_library(
            "Mi biblioteca",
            "coverly-library",
            &[self.main().display().to_string()],
        )
        .unwrap();
        for p in more {
            st.add_library_root(&p.display().to_string()).unwrap();
        }
    }
}

fn open(st: &AppState) -> LibraryView {
    st.open_my_library(&mut |_| {}).unwrap()
}

fn names_at(view: &LibraryView, k: u16) -> Vec<String> {
    let mut v: Vec<String> = view
        .entries
        .iter()
        .filter(|e| e.location == k)
        .map(|e| e.rel_path.clone())
        .collect();
    v.sort();
    v
}

#[test]
fn merged_view_two_online_one_offline() {
    let f = Fx::new();
    let two = f.base.join("Two");
    let tiny = f.base.join("TinyExt");
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write(&two, "GBA/Gamma (USA).gba", &fixtures::gba_tagged(2));
    write(&two, "GB/Beta (USA).gb", &fixtures::gb_tagged(0, 3));
    write(
        &tiny,
        "Arcade/GBA/Delta (USA).gba",
        &fixtures::gba_tagged(4),
    );
    f.resolver.mount(&tiny, "uuid:TINY");
    let st = f.state();
    f.library(&st, &[two.clone(), tiny.join("Arcade")]);
    // Read once online so the snapshot holds Delta, then unplug.
    open(&st);
    f.resolver.unmount(&tiny);
    fs::rename(&tiny, f.base.join("away")).unwrap();

    let view = open(&st);
    assert_eq!(view.library.as_ref().unwrap().name, "Mi biblioteca");
    let states: Vec<RootState> = view.locations.iter().map(|l| l.state).collect();
    assert_eq!(
        states,
        [RootState::Online, RootState::Online, RootState::Offline]
    );
    assert!(view.locations[0].main);
    assert!(view.locations[2].read_at.is_some_and(|t| t > 0));
    assert!(!view.locations[2].writable);
    assert_eq!(view.locations[2].label, "TinyExt");
    assert_eq!(names_at(&view, 0), ["GBA/Alpha (USA).gba"]);
    assert_eq!(
        names_at(&view, 1),
        ["GB/Beta (USA).gb", "GBA/Gamma (USA).gba"]
    );
    assert_eq!(names_at(&view, 2), ["GBA/Delta (USA).gba"]);
    // One GBA system across the three locations.
    let gba: Vec<_> = view
        .systems
        .iter()
        .filter(|s| s.system_id.as_deref() == Some("gba"))
        .collect();
    assert_eq!(gba.len(), 1);
    assert_eq!(gba[0].roms, 3);
    for e in &view.entries {
        assert_eq!(view.systems[e.system as usize].index, e.system);
    }
    let delta = view.entries.iter().find(|e| e.location == 2).unwrap();
    assert_eq!(delta.art.cover, ArtMark::Unsupported);
    assert_eq!(
        view.systems[delta.system as usize].system_id.as_deref(),
        Some("gba")
    );
}

#[test]
fn same_rel_path_in_two_locations_are_two_entries() {
    let f = Fx::new();
    let two = f.base.join("Two");
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write(&two, "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    let st = f.state();
    f.library(&st, std::slice::from_ref(&two));
    let view = open(&st);
    let alphas: Vec<_> = view
        .entries
        .iter()
        .filter(|e| e.rel_path == "GBA/Alpha (USA).gba")
        .collect();
    assert_eq!(alphas.len(), 2);
    assert_ne!(alphas[0].id, alphas[1].id);
    assert_ne!(alphas[0].location, alphas[1].location);
}

#[test]
fn global_ids_and_links_offset() {
    let f = Fx::new();
    let two = f.base.join("Two");
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write(&f.main(), "GBA/Beta (USA).gba", &fixtures::gba_tagged(2));
    write(&two, "GBA/Star (USA).gba", &fixtures::gba_tagged(3));
    write(&two, "GBA/Star (USA) (Rev 1).gba", &fixtures::gba_tagged(4));
    let st = f.state();
    f.library(&st, std::slice::from_ref(&two));
    let view = open(&st);
    assert!(view
        .entries
        .iter()
        .enumerate()
        .all(|(i, e)| e.id as usize == i));
    let at_two: Vec<_> = view.entries.iter().filter(|e| e.location == 1).collect();
    assert_eq!(at_two.len(), 2);
    assert!(at_two.iter().all(|e| e.id >= 2));
    // Version groups are per location: «1:» in front of the second's.
    for e in &at_two {
        let group = e.content.version_group.as_deref().unwrap();
        assert!(group.starts_with("1:"), "{group}");
    }
    // A refresh routes a global id to its part and answers with it.
    let id = at_two[0].id;
    let updates = st
        .refresh_entries(view.generation, &[id], &SystemDb::builtin())
        .unwrap();
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].id, id);
}

#[test]
fn folder_mode_is_one_slot_without_locations_ui() {
    let f = Fx::new();
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    let st = f.state();
    let view = st
        .open(
            &f.main(),
            Some("coverly-library"),
            &SystemDb::builtin(),
            &mut |_| {},
        )
        .unwrap();
    assert!(view.library.is_none());
    assert_eq!(view.locations.len(), 1);
    assert_eq!(view.locations[0].id, None);
    assert!(view.entries.iter().all(|e| e.location == 0));
    let json = serde_json::to_value(&view).unwrap();
    assert!(json.get("library").is_none());
    // The ungrouped version groups keep their tanda A shape.
    assert!(view.entries.iter().all(|e| e
        .content
        .version_group
        .as_deref()
        .is_none_or(|g| !g.starts_with("0:"))));
}

#[test]
fn open_does_not_remember_locations_as_recent() {
    let f = Fx::new();
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    let st = f.state();
    f.library(&st, &[]);
    open(&st);
    assert!(st.recent().is_empty());
}

#[test]
fn a_superseded_open_does_not_install() {
    let f = Fx::new();
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    let st = f.state();
    f.library(&st, &[]);
    let first = open(&st);
    let second = open(&st);
    assert!(second.generation > first.generation);
    assert!(st.open_library(first.generation).is_err());
    assert_eq!(st.open_library(second.generation).unwrap().slots.len(), 1);
}

#[test]
fn empty_system_folders_are_listed() {
    // «Empiezo de cero» made SFC/ and nothing is in it yet (A.2 D52).
    let f = Fx::new();
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    fs::create_dir_all(f.main().join("SFC")).unwrap();
    let st = f.state();
    f.library(&st, &[]);
    let view = open(&st);
    let sfc = view
        .systems
        .iter()
        .find(|s| s.folder == "SFC")
        .unwrap_or_else(|| panic!("no SFC in {:?}", view.systems));
    assert_eq!(sfc.roms, 0);
    assert_eq!(sfc.system_id.as_deref(), Some("snes"));
}
