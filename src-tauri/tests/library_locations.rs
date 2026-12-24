//! Entry commands on the merged library (library A.2 D27): a global id
//! routes to its location's part; an entry on a disconnected location
//! answers `location-offline` and nothing is read or written.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::write;
use coverly_core::identify::sniff::fixtures;
use coverly_core::library::RootState;
use coverly_core::net::testing::png_bytes;
use coverly_core::profiles::Media;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use coverly_roms_lib::error::IpcError;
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
}

fn pngs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(root) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(pngs(&p));
        } else if p.extension().is_some_and(|x| x == "png") {
            out.push(p);
        }
    }
    out
}

/// A library on `ROMS` (Alpha) and `Two` (Beta), opened.
fn two_locations(f: &Fx) -> (AppState, LibraryView, PathBuf) {
    let two = f.base.join("Two");
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write(&two, "GBA/Beta (USA).gba", &fixtures::gba_tagged(2));
    let st = f.state();
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[f.main().display().to_string()],
    )
    .unwrap();
    st.add_library_root(&two.display().to_string()).unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    (st, view, two)
}

#[test]
fn art_from_a_file_lands_in_the_entrys_own_location() {
    let f = Fx::new();
    let (st, view, two) = two_locations(&f);
    let beta = view.entries.iter().find(|e| e.location == 1).unwrap();
    assert_eq!(beta.id, 1, "after the main location's one entry");
    let file = f.base.join("pick.png");
    fs::write(&file, png_bytes(300, 300)).unwrap();
    let updates = st
        .set_entry_art_from_file(view.generation, beta.id, Media::Cover, &file)
        .unwrap();
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].id, beta.id, "answered with the global id");
    assert_eq!(updates[0].art.cover, ArtMark::Present);
    assert_eq!(pngs(&two).len(), 1, "written under the second location");
    assert!(pngs(&f.main()).is_empty(), "nothing under the main one");
    // Reading it back goes to the same part.
    assert!(!st
        .read_entry_art_with(view.generation, beta.id, Media::Cover, false)
        .unwrap()
        .is_empty());
}

#[test]
fn an_entry_on_a_disconnected_location_is_location_offline() {
    let f = Fx::new();
    let tiny = f.base.join("TinyExt");
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write(
        &tiny,
        "Arcade/GBA/Delta (USA).gba",
        &fixtures::gba_tagged(4),
    );
    f.resolver.mount(&tiny, "uuid:TINY");
    let st = f.state();
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[f.main().display().to_string()],
    )
    .unwrap();
    st.add_library_root(&tiny.join("Arcade").display().to_string())
        .unwrap();
    st.open_my_library(&mut |_| {}).unwrap();
    f.resolver.unmount(&tiny);
    st.wait_ids_pass();
    fs::rename(&tiny, f.base.join("away")).unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let delta = view.entries.iter().find(|e| e.location == 1).unwrap();
    let file = f.base.join("pick.png");
    fs::write(&file, png_bytes(300, 300)).unwrap();
    assert_eq!(
        st.set_entry_art_from_file(view.generation, delta.id, Media::Cover, &file)
            .unwrap_err(),
        IpcError::LocationOffline {
            volume: "TinyExt".into()
        }
    );
    assert!(matches!(
        st.read_entry_art_with(view.generation, delta.id, Media::Cover, false),
        Err(IpcError::LocationOffline { .. })
    ));
    // The online entry still answers.
    let alpha = view.entries.iter().find(|e| e.location == 0).unwrap();
    assert!(st.game_details(view.generation, alpha.id, 1).is_ok());
}

#[test]
fn an_id_past_the_last_location_is_unknown() {
    let f = Fx::new();
    let (st, view, _) = two_locations(&f);
    let past = u32::try_from(view.entries.len()).unwrap();
    assert_eq!(
        st.game_details(view.generation, past, 1).unwrap_err(),
        IpcError::UnknownEntry(past)
    );
}

#[test]
fn a_stale_generation_is_refused_before_routing() {
    let f = Fx::new();
    let (st, view, _) = two_locations(&f);
    st.open_my_library(&mut |_| {}).unwrap();
    assert_eq!(
        st.game_details(view.generation, 1, 1).unwrap_err(),
        IpcError::StaleLibrary
    );
}

#[test]
fn a_write_on_a_gone_location_marks_it_and_wakes_the_monitor() {
    let f = Fx::new();
    let (st, view, two) = two_locations(&f);
    let nudged = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let n = Arc::clone(&nudged);
    st.set_monitor_nudge(Arc::new(move || {
        n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }));
    st.wait_ids_pass();
    fs::rename(&two, f.base.join("pulled")).unwrap();
    let beta = view.entries.iter().find(|e| e.location == 1).unwrap();
    let file = f.base.join("pick.png");
    fs::write(&file, png_bytes(300, 300)).unwrap();
    for _ in 0..2 {
        assert_eq!(
            st.set_entry_art_from_file(view.generation, beta.id, Media::Cover, &file)
                .unwrap_err(),
            IpcError::LocationOffline {
                volume: view.locations[1].label.clone()
            }
        );
    }
    assert_eq!(nudged.load(std::sync::atomic::Ordering::SeqCst), 1);
    let library = st.open_library(view.generation).unwrap();
    assert!(library.slots[1].part.is_gone());
    assert!(!library.slots[0].part.is_gone());
}

#[test]
fn a_refresh_rebuilds_only_its_part() {
    let f = Fx::new();
    let (st, view, _) = two_locations(&f);
    let before = st.open_library(view.generation).unwrap();
    st.refresh_entries(
        view.generation,
        &[1],
        &coverly_core::systems::SystemDb::builtin(),
    )
    .unwrap();
    let after = st.open_library(view.generation).unwrap();
    assert!(Arc::ptr_eq(&before.slots[0].part, &after.slots[0].part));
    assert!(!Arc::ptr_eq(&before.slots[1].part, &after.slots[1].part));
}

/// Main (Alpha), Two (Beta) and TinyExt/Arcade (Delta), with TinyExt
/// read once and then unplugged; opened while it is away.
fn with_tiny_away(f: &Fx) -> (AppState, LibraryView, PathBuf) {
    let two = f.base.join("Two");
    let tiny = f.base.join("TinyExt");
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write(&two, "GBA/Beta (USA).gba", &fixtures::gba_tagged(2));
    write(
        &tiny,
        "Arcade/GBA/Delta (USA).gba",
        &fixtures::gba_tagged(4),
    );
    f.resolver.mount(&tiny, "uuid:TINY");
    let st = f.state();
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[f.main().display().to_string()],
    )
    .unwrap();
    st.add_library_root(&two.display().to_string()).unwrap();
    st.add_library_root(&tiny.join("Arcade").display().to_string())
        .unwrap();
    st.open_my_library(&mut |_| {}).unwrap();
    f.resolver.unmount(&tiny);
    let away = f.base.join("away");
    st.wait_ids_pass();
    fs::rename(&tiny, &away).unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    assert_eq!(view.locations[2].state, RootState::Offline);
    (st, view, away)
}

#[test]
fn reconnect_refresh_reuses_other_parts() {
    let f = Fx::new();
    let (st, view, away) = with_tiny_away(&f);
    let tiny = f.base.join("TinyExt");
    fs::rename(&away, &tiny).unwrap();
    f.resolver.mount(&tiny, "uuid:TINY");
    let before = st.open_library(view.generation).unwrap();
    let id = view.locations[2].id.clone().unwrap();
    let next = st
        .refresh_location(view.generation, &id, &mut |_| {})
        .unwrap();
    assert!(next.generation > view.generation);
    assert_eq!(next.entries.len(), view.entries.len());
    assert_eq!(next.locations[2].state, RootState::Online);
    let after = st.open_library(next.generation).unwrap();
    assert!(Arc::ptr_eq(&before.slots[0].part, &after.slots[0].part));
    assert!(Arc::ptr_eq(&before.slots[1].part, &after.slots[1].part));
    assert!(after.slots[2].part.session().is_some());
    // The old generation is gone.
    assert_eq!(
        st.game_details(view.generation, 0, 1).unwrap_err(),
        IpcError::StaleLibrary
    );
}

#[test]
fn reconnect_at_a_new_mount_keeps_one_location() {
    let f = Fx::new();
    let (st, view, away) = with_tiny_away(&f);
    let card = f.base.join("TinyExt 1");
    fs::rename(&away, &card).unwrap();
    f.resolver.mount(&card, "uuid:TINY");
    let id = view.locations[2].id.clone().unwrap();
    let next = st
        .refresh_location(view.generation, &id, &mut |_| {})
        .unwrap();
    assert_eq!(next.locations.len(), 3);
    let deltas = next
        .entries
        .iter()
        .filter(|e| e.rel_path == "GBA/Delta (USA).gba")
        .count();
    assert_eq!(deltas, 1);
    // Compared as a path: Windows separates with `\\`.
    assert!(Path::new(&next.locations[2].path).ends_with(Path::new("TinyExt 1").join("Arcade")));
}

#[test]
fn refresh_of_an_offline_location_is_location_offline() {
    let f = Fx::new();
    let (st, view, _) = with_tiny_away(&f);
    let id = view.locations[2].id.clone().unwrap();
    assert!(matches!(
        st.refresh_location(view.generation, &id, &mut |_| {}),
        Err(IpcError::LocationOffline { .. })
    ));
}

#[test]
fn refresh_after_a_newer_open_is_stale() {
    let f = Fx::new();
    let (st, view, _) = with_tiny_away(&f);
    let newer = st.open_my_library(&mut |_| {}).unwrap();
    let id = view.locations[1].id.clone().unwrap();
    assert_eq!(
        st.refresh_location(view.generation, &id, &mut |_| {})
            .unwrap_err(),
        IpcError::StaleLibrary
    );
    assert!(st.open_library(newer.generation).is_ok());
}

fn set_cover(st: &AppState, f: &Fx, generation: u64, id: u32) {
    let file = f.base.join("pick.png");
    fs::write(&file, png_bytes(300, 300)).unwrap();
    st.set_entry_art_from_file(generation, id, Media::Cover, &file)
        .unwrap();
}

#[test]
fn undo_last_undoes_the_newest_write_on_its_own_location() {
    let f = Fx::new();
    let (st, view, two) = two_locations(&f);
    set_cover(&st, &f, view.generation, 0);
    set_cover(&st, &f, view.generation, 1);
    assert_eq!(pngs(&two).len(), 1);
    let undone = st.undo_last_job(view.generation).unwrap();
    assert_eq!(undone.removed, 1);
    assert!(pngs(&two).is_empty(), "the newest, on Two, is undone");
    assert_eq!(pngs(&f.main()).len(), 1, "the older one stays");
}

#[test]
fn undo_last_refuses_the_newest_offline_never_an_older_one() {
    let f = Fx::new();
    let (st, view, two) = two_locations(&f);
    set_cover(&st, &f, view.generation, 0);
    set_cover(&st, &f, view.generation, 1);
    st.wait_ids_pass();
    fs::rename(&two, f.base.join("pulled")).unwrap();
    assert!(matches!(
        st.undo_last_job(view.generation),
        Err(IpcError::LocationOffline { .. })
    ));
    assert_eq!(pngs(&f.main()).len(), 1, "the older write is untouched");
}

#[test]
fn a_fill_of_games_on_two_locations_is_one_job() {
    let f = Fx::new();
    let (st, view, _) = two_locations(&f);
    let rec = Arc::new(common::fill::Recorder::default());
    let v = st
        .start_fill(
            view.generation,
            &common::fill::request(Some(vec![0, 1])),
            rec,
        )
        .unwrap();
    assert_eq!(v.locations.len(), 2, "one part per location");
    assert_eq!(v.locations[0].label, view.locations[0].label);
    assert_eq!(v.locations[1].label, view.locations[1].label);
}

fn tree_of(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            out.push(p.strip_prefix(base).unwrap().display().to_string());
            if p.is_dir() {
                walk(base, &p, out);
            }
        }
    }
    walk(root, root, &mut out);
    out.sort();
    out
}

#[test]
fn probe_reads_without_writing() {
    let f = Fx::new();
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write(&f.main(), "GBA/Beta (USA).gba", &fixtures::gba_tagged(2));
    write(&f.main(), "GB/Gamma (USA).gb", &fixtures::gb_tagged(0, 3));
    let before = tree_of(&f.base);
    let st = f.state();
    let probe = st
        .probe_library_folder(&f.main().display().to_string())
        .unwrap();
    assert_eq!(probe.games, 3);
    assert_eq!(probe.systems[0].id, "gba");
    assert_eq!(probe.systems[0].games, 2);
    assert_eq!(tree_of(&f.base), before, "nothing written, no database");
}

/// A folder as Organise leaves it: the systems inside its `ROMS/`.
fn organised(f: &Fx) -> PathBuf {
    let games = f.base.join("Juegos");
    write(&games, "ROMS/GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write(&games, "ROMS/GB/Beta (USA).gb", &fixtures::gb_tagged(0, 2));
    games
}

#[test]
fn probe_finds_the_games_of_an_organised_folder_in_its_roms() {
    let f = Fx::new();
    let games = organised(&f);
    let before = tree_of(&f.base);
    let st = f.state();
    let probe = st
        .probe_library_folder(&games.display().to_string())
        .unwrap();
    assert_eq!(probe.games, 2);
    assert_eq!(
        probe.path,
        games.join("ROMS").display().to_string(),
        "the location is the folder that holds the systems"
    );
    assert_eq!(tree_of(&f.base), before, "nothing written");
}

#[test]
fn probe_keeps_a_chosen_folder_that_holds_the_systems_itself() {
    let f = Fx::new();
    let games = organised(&f);
    write(&games, "SFC/Gamma (USA).sfc", b"gamma");
    let probe = f
        .state()
        .probe_library_folder(&games.display().to_string())
        .unwrap();
    assert_eq!(probe.path, games.display().to_string());
    // An empty `ROMS/` is nobody's games folder either.
    let new = f.base.join("Nueva");
    fs::create_dir_all(new.join("ROMS")).unwrap();
    let probe = f
        .state()
        .probe_library_folder(&new.display().to_string())
        .unwrap();
    assert_eq!(probe.path, new.display().to_string());
}

#[test]
fn a_location_is_the_folder_that_holds_the_systems() {
    let f = Fx::new();
    let games = organised(&f);
    // Created from the form, without a probe.
    let st = f.state();
    let home = st
        .create_library(
            "Mi biblioteca",
            "coverly-library",
            &[games.display().to_string()],
        )
        .unwrap();
    assert_eq!(home.roots.len(), 1);
    assert_eq!(home.roots[0].path, games.join("ROMS").display().to_string());
    // The imports and the snapshot read the same folder the view shows.
    let view = st.open_my_library(&mut |_| {}).unwrap();
    assert_eq!(view.entries.len(), 2);
    assert_eq!(st.library_home().unwrap().roots[0].games, 2);
}

#[test]
fn an_added_location_is_the_folder_that_holds_the_systems() {
    let f = Fx::new();
    write(&f.main(), "GBA/Main (USA).gba", &fixtures::gba_tagged(9));
    let games = organised(&f);
    let resolver = Arc::new(FakeResolver::new([
        (f.base.as_path(), "uuid:DISK"),
        (games.as_path(), "uuid:OTHER"),
    ]));
    let st = AppState::new(
        f.base.join("config"),
        FillConfig::new(f.base.join("cache"), f.base.join("data")),
    )
    .with_volume_resolver(resolver);
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[f.main().display().to_string()],
    )
    .unwrap();
    let home = st
        .add_library_location(&games.display().to_string())
        .unwrap();
    assert_eq!(home.roots.len(), 2);
    assert_eq!(home.roots[1].path, games.join("ROMS").display().to_string());
    // Still one location per disk: its parent is the same place.
    assert!(st
        .add_library_location(&games.display().to_string())
        .is_err());
}

#[test]
fn structure_creates_the_library_and_undoes() {
    let f = Fx::new();
    let st = f.state();
    let fresh = f.base.join("Fresh");
    let made = st
        .create_library_structure(
            "Mi biblioteca",
            "coverly-library",
            &fresh.display().to_string(),
            &["snes".to_string(), "gba".to_string()],
        )
        .unwrap();
    assert!(made.home.library.is_some());
    assert!(fresh.join("SFC").is_dir());
    assert!(fresh.join("GBA").is_dir());
    coverly_core::write::undo_job(&f.base.join("data"), &made.job).unwrap();
    assert!(!fresh.join("SFC").exists());
    assert!(fresh.is_dir(), "the location folder stays");
}

#[test]
fn structure_refuses_a_folder_with_files() {
    let f = Fx::new();
    write(&f.main(), "notes.txt", b"mine");
    let st = f.state();
    assert_eq!(
        st.create_library_structure(
            "Mi biblioteca",
            "coverly-library",
            &f.main().display().to_string(),
            &["snes".to_string()],
        )
        .unwrap_err(),
        IpcError::StructureExists
    );
}

#[test]
fn structure_is_taken_back_when_a_library_exists() {
    let f = Fx::new();
    let (st, _, _) = two_locations(&f);
    let fresh = f.base.join("Fresh");
    assert_eq!(
        st.create_library_structure(
            "Otra",
            "coverly-library",
            &fresh.display().to_string(),
            &["snes".to_string()],
        )
        .unwrap_err(),
        IpcError::LibraryExists
    );
    assert!(!fresh.join("SFC").exists());
}

#[test]
fn update_path_on_a_connected_location_is_location_online() {
    let f = Fx::new();
    let (st, view, two) = two_locations(&f);
    let id = view.locations[1].id.clone().unwrap();
    assert!(matches!(
        st.update_location_path(&id, &two.display().to_string()),
        Err(IpcError::LocationOnline { .. })
    ));
}

#[test]
fn update_path_moves_an_offline_location() {
    let f = Fx::new();
    let (st, view, away) = with_tiny_away(&f);
    let id = view.locations[2].id.clone().unwrap();
    let home = st
        .update_location_path(&id, &away.join("Arcade").display().to_string())
        .unwrap();
    let row = home.roots.iter().find(|r| r.id == id).unwrap();
    assert_eq!(row.state, RootState::Online);
}

#[test]
fn adding_a_folder_that_matches_an_offline_location_is_location_matches() {
    let f = Fx::new();
    let (st, view, away) = with_tiny_away(&f);
    let err = st
        .add_library_location(&away.join("Arcade").display().to_string())
        .unwrap_err();
    assert!(
        matches!(&err, IpcError::LocationMatches { id, .. } if Some(id) == view.locations[2].id.as_ref()),
        "{err:?}"
    );
}

#[test]
fn the_fresh_location_ends_with_roms() {
    let f = Fx::new();
    let got = f.state().default_fresh_location();
    // Exactly `Documents/ROMs` (capital R, lowercase s), compared by
    // component so `ROMS` or `MyROMs` do not pass.
    assert!(
        std::path::Path::new(&got).ends_with(std::path::Path::new("Documents").join("ROMs")),
        "{got}"
    );
}

#[test]
fn undo_after_a_drive_came_back_at_another_path_is_location_moved() {
    let f = Fx::new();
    let tiny = f.base.join("TinyExt");
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write(
        &tiny,
        "Arcade/GBA/Delta (USA).gba",
        &fixtures::gba_tagged(4),
    );
    f.resolver.mount(&tiny, "uuid:TINY");
    let st = f.state();
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[f.main().display().to_string()],
    )
    .unwrap();
    st.add_library_root(&tiny.join("Arcade").display().to_string())
        .unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let delta = view.entries.iter().find(|e| e.location == 1).unwrap().id;
    set_cover(&st, &f, view.generation, delta);
    // Unplugged, then back as `TinyExt 1`.
    f.resolver.unmount(&tiny);
    let card = f.base.join("TinyExt 1");
    st.wait_ids_pass();
    fs::rename(&tiny, &card).unwrap();
    f.resolver.mount(&card, "uuid:TINY");
    let id = view.locations[1].id.clone().unwrap();
    let next = st
        .refresh_location(view.generation, &id, &mut |_| {})
        .unwrap();
    let undone = st.undo_last_job(next.generation);
    assert!(
        matches!(undone, Err(IpcError::LocationMoved { .. })),
        "{undone:?}"
    );
    let library = st.open_library(next.generation).unwrap();
    assert!(
        !library.slots[1].part.is_gone(),
        "a connected drive is never marked gone for an old path"
    );
    assert_eq!(pngs(&card).len(), 1, "nothing was undone");
}

// ── «Deshacer las carpetas creadas» (A.2 D51) ─────────────────────────

fn fresh_structure(f: &Fx, st: &AppState) -> (PathBuf, String) {
    let fresh = f.base.join("Fresh");
    let made = st
        .create_library_structure(
            "Mi biblioteca",
            "coverly-library",
            &fresh.display().to_string(),
            &["snes".to_string(), "ps4".to_string()],
        )
        .unwrap();
    (fresh, made.job)
}

#[test]
fn undo_structure_removes_empty_folders() {
    let f = Fx::new();
    let st = f.state();
    let (fresh, job) = fresh_structure(&f, &st);
    let undone = st.undo_library_structure(&job).unwrap();
    assert_eq!((undone.removed, undone.kept), (2, 0), "{undone:?}");
    assert!(fresh.is_dir(), "the location folder stays");
    assert!(
        st.library_home().unwrap().library.is_some(),
        "the library stays"
    );
    // Undone once: a second time is refused.
    assert!(matches!(
        st.undo_library_structure(&job),
        Err(IpcError::BadRequest(_))
    ));
}

#[test]
fn undo_structure_keeps_folders_with_files() {
    let f = Fx::new();
    let st = f.state();
    let (fresh, job) = fresh_structure(&f, &st);
    write(&fresh, "SFC/Mario (USA).sfc", b"mine");
    let undone = st.undo_library_structure(&job).unwrap();
    assert_eq!((undone.removed, undone.kept), (1, 1), "{undone:?}");
    assert_eq!(
        fs::read(fresh.join("SFC/Mario (USA).sfc")).unwrap(),
        b"mine"
    );
    assert!(st.library_home().unwrap().library.is_some());
}

/// The folder names of another disk at that path are not the ones it made.
#[test]
fn undo_structure_asks_for_its_own_disk() {
    let f = Fx::new();
    let card = f.base.join("Card");
    fs::create_dir_all(&card).unwrap();
    f.resolver.mount(&card, "uuid:CARD");
    let st = f.state();
    let made = st
        .create_library_structure(
            "Mi biblioteca",
            "coverly-library",
            &card.join("ROMs").display().to_string(),
            &["snes".to_string()],
        )
        .unwrap();
    fs::remove_dir_all(st.library_dir()).unwrap();
    f.resolver.unmount(&card);
    f.resolver.mount(&card, "uuid:OTHER");
    let undone = st.undo_library_structure(&made.job);
    assert!(
        matches!(undone, Err(IpcError::DiskUnconfirmed { .. })),
        "{undone:?}"
    );
    f.resolver.unmount(&card);
    f.resolver.mount(&card, "uuid:CARD");
    assert_eq!(st.undo_library_structure(&made.job).unwrap().removed, 1);
}

#[test]
fn undo_structure_refuses_other_kinds() {
    let f = Fx::new();
    let (st, view, _) = two_locations(&f);
    set_cover(&st, &f, view.generation, 0);
    let fill = st
        .job_history()
        .unwrap()
        .into_iter()
        .find(|j| j.kind == coverly_core::write::JobKind::Fill)
        .unwrap();
    assert!(matches!(
        st.undo_library_structure(&fill.job),
        Err(IpcError::BadRequest(_))
    ));
}

// ── «Actualizar ruta»: the check (A.2 D48) and the audit (D58) ──────────

#[test]
fn check_path_reports_sample_and_volume() {
    let f = Fx::new();
    let (st, view, away) = with_tiny_away(&f);
    let id = view.locations[2].id.clone().unwrap();
    // The card came back reformatted: another volume, same files.
    f.resolver.mount(&away, "uuid:NEW");
    let before = st.library_home().unwrap();
    let check = st
        .check_location_path(&id, &away.join("Arcade").display().to_string())
        .unwrap();
    assert!(check.accepted, "{check:?}");
    assert_eq!(check.found, check.sampled);
    assert!(!check.same_volume);
    assert_eq!(check.volume_label.as_deref(), Some("away"));
    assert!(check.old_path.ends_with("Arcade"));
    assert_eq!(st.library_home().unwrap(), before, "nothing written");
    // A connected location is refused with the reason.
    let main = view.locations[0].id.clone().unwrap();
    assert!(matches!(
        st.check_location_path(&main, &away.display().to_string()),
        Err(IpcError::LocationOnline { .. })
    ));
}

#[test]
fn export_audit_covers_the_connected_locations_when_the_first_is_offline() {
    let f = Fx::new();
    let tiny = f.base.join("TinyExt");
    write(
        &tiny,
        "Arcade/GBA/Delta (USA).gba",
        &fixtures::gba_tagged(4),
    );
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    f.resolver.mount(&tiny, "uuid:TINY");
    let st = f.state();
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[tiny.join("Arcade").display().to_string()],
    )
    .unwrap();
    st.add_library_root(&f.main().display().to_string())
        .unwrap();
    st.open_my_library(&mut |_| {}).unwrap();
    f.resolver.unmount(&tiny);
    st.wait_ids_pass();
    fs::rename(&tiny, f.base.join("away")).unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    assert_eq!(view.locations[0].state, RootState::Offline);
    let dest = f.base.join("audit.csv");
    let label = st
        .export_audit(
            view.generation,
            coverly_roms_lib::jobs::view::ExportFormat::Csv,
            &dest,
        )
        .unwrap();
    assert_eq!(label, "Mi biblioteca", "the file is the library's");
    let csv = fs::read_to_string(&dest).unwrap();
    assert!(csv.contains("Alpha"), "{csv}");
}

/// Alpha has its cover where an Anbernic card keeps it, Beta has none.
fn with_imgs(f: &Fx) -> AppState {
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write(&f.main(), "GBA/Beta (USA).gba", &fixtures::gba_tagged(2));
    write(&f.main(), "GBA/Imgs/Alpha (USA).png", &png_bytes(300, 300));
    let st = f.state();
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[f.main().display().to_string()],
    )
    .unwrap();
    st
}

#[test]
fn covers_kept_for_a_device_are_counted_not_shown() {
    let f = Fx::new();
    let st = with_imgs(&f);
    let before = tree_of(&f.main());
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let covers = view.locations[0].other_covers.as_ref().unwrap();
    assert_eq!(covers.layout, "anbernic-stock");
    assert_eq!(covers.games, 1, "Beta has no cover anywhere");
    assert!(view.entries.iter().all(|e| e.art.cover == ArtMark::Missing));
    assert_eq!(tree_of(&f.main()), before, "nothing written");
    // The folder on its own shows it, as the notice says.
    let folder = st
        .open(
            &f.main(),
            Some(&covers.layout),
            &SystemDb::builtin(),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(
        folder
            .entries
            .iter()
            .filter(|e| e.art.cover == ArtMark::Present)
            .count(),
        1
    );
}

#[test]
fn a_game_with_its_cover_in_the_library_too_is_not_counted() {
    let f = Fx::new();
    let st = with_imgs(&f);
    write(
        &f.main(),
        "GBA/.media/Alpha (USA).png",
        &png_bytes(300, 300),
    );
    let view = st.open_my_library(&mut |_| {}).unwrap();
    assert_eq!(view.locations[0].other_covers, None);
}
