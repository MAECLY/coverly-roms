//! Pictures the frontend does not see, in the app: the offer, the move and
//! its undo (devices spec V18).

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use common::fill::{fill_world, FillWorld};
use common::write;
use coverly_core::profiles::Media;
use coverly_core::systems::SystemDb;
use coverly_core::write::JobKind;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::library::view::{ArtMark, LibraryView};
use coverly_roms_lib::state::AppState;
use tempfile::TempDir;

/// An ES-DE card as 0.6.0 filled it.
fn card() -> TempDir {
    let card = TempDir::new().unwrap();
    for f in [
        "ROMs/a2600/Pong.a26",
        "ROMs/a2600/Secret Name.a26",
        "ROMs/gamecube/Pikmin.iso",
        "ROMs/snes/Zelda.sfc",
        "downloaded_media/a2600/covers/Pong.png",
        "downloaded_media/a2600/screenshots/Pong.png",
        "downloaded_media/a2600/covers/Secret Name.png",
        "downloaded_media/snes/covers/Zelda.png",
    ] {
        write(card.path(), f, f.as_bytes());
    }
    card
}

fn state(w: &FillWorld) -> AppState {
    let st = AppState::new(w.dirs.path().to_path_buf(), (*w.cfg).clone());
    common::fast(&st);
    st
}

fn open(st: &AppState, root: &Path) -> LibraryView {
    st.open(root, None, &SystemDb::builtin(), &mut |_| {})
        .unwrap()
}

fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() {
                out.insert(e.path(), Vec::new());
                dirs.push(e.path());
            } else {
                out.insert(e.path(), fs::read(e.path()).unwrap());
            }
        }
    }
    out
}

fn id_of(view: &LibraryView, name: &str) -> u32 {
    view.entries.iter().find(|e| e.name == name).unwrap().id
}

#[test]
fn the_offer_counts_what_the_plan_moves_and_opening_never_moves() {
    let (w, card) = (fill_world(), card());
    let st = state(&w);
    let before = tree(card.path());
    let view = open(&st, card.path());
    assert_eq!(view.profile.id, "esde");
    let offer = view.locations[0].misplaced.clone().unwrap();
    assert_eq!((offer.pictures, offer.games, offer.left), (3, 2, 0));
    assert_eq!(offer.profile, "ES-DE");
    assert_eq!(offer.from, "downloaded_media/a2600/covers");
    assert_eq!(offer.to, "downloaded_media/atari2600/covers");
    assert_eq!(offer.more_folders, 1, "the screenshots");
    assert!(offer.bytes > 0);
    // They are the covers of their games meanwhile.
    let pong = &view.entries[id_of(&view, "Pong") as usize];
    assert_eq!(pong.art.cover, ArtMark::Present);
    assert_eq!(tree(card.path()), before);
    let clean = TempDir::new().unwrap();
    write(clean.path(), "ROMs/snes/Zelda.sfc", b"x");
    write(clean.path(), "downloaded_media/snes/covers/Zelda.png", b"x");
    assert_eq!(open(&st, clean.path()).locations[0].misplaced, None);
}

#[test]
fn a_removed_cover_is_no_longer_offered() {
    let (w, card) = (fill_world(), card());
    let st = state(&w);
    let view = open(&st, card.path());
    let pong = id_of(&view, "Pong");
    st.remove_entry_art(view.generation, pong, Media::Cover)
        .unwrap();
    let places = st.refresh_art_places(view.generation).unwrap();
    let offer = places.locations[0].misplaced.clone().unwrap();
    assert_eq!(offer.pictures, 2);
}

#[test]
fn moving_refreshes_the_library_and_undo_brings_the_offer_back() {
    let (w, card) = (fill_world(), card());
    let st = state(&w);
    let before = tree(card.path());
    let view = open(&st, card.path());
    let mut seen = Vec::new();
    let done = st
        .move_misplaced_covers(view.generation, 0, &mut |e| seen.push((e.done, e.total)))
        .unwrap();
    assert_eq!((done.moved, done.left, done.cancelled), (3, 0, false));
    assert_eq!(done.stopped, None);
    assert_eq!(seen.first(), Some(&(0, 3)));
    assert_eq!(seen.last(), Some(&(3, 3)));
    assert_eq!(done.places.locations[0].misplaced, None);
    assert_eq!(done.places.entries.len(), 2, "only the games it changed");
    assert!(card
        .path()
        .join("downloaded_media/atari2600/covers/Pong.png")
        .is_file());
    // The open library reads them from there.
    let library = st.open_library(view.generation).unwrap();
    let session = library.slots[0].part.session().unwrap();
    let pong = &session.entries[id_of(&view, "Pong") as usize];
    assert!(pong.art[&Media::Cover].is_file());
    let history = st.job_history().unwrap();
    assert_eq!(history[0].kind, JobKind::Covers);
    assert_eq!(Some(&history[0].job), done.job.as_ref());
    assert_eq!(history[0].entries, 3, "its pictures, not the folders");

    let undone = st.undo_last_job(view.generation).unwrap();
    assert_eq!((undone.restored, undone.kept), (3, 0));
    assert_eq!(tree(card.path()), before);
    let places = st.refresh_art_places(view.generation).unwrap();
    assert_eq!(places.locations[0].misplaced.as_ref().unwrap().pictures, 3);
}

#[test]
fn it_is_undone_from_the_history_too() {
    let (w, card) = (fill_world(), card());
    let st = state(&w);
    let before = tree(card.path());
    let view = open(&st, card.path());
    let done = st
        .move_misplaced_covers(view.generation, 0, &mut |_| {})
        .unwrap();
    let undone = st.organize_undo(&done.job.unwrap(), false).unwrap();
    assert_eq!(undone.report[0].restored.len(), 3);
    assert_eq!(tree(card.path()), before);
    let places = st.refresh_art_places(view.generation).unwrap();
    assert!(places.locations[0].misplaced.is_some());
    assert_eq!(places.entries.len(), 2, "their pictures are back there");
}

#[test]
fn it_is_refused_while_something_writes_and_on_a_folder_that_left() {
    let (w, card) = (fill_world(), card());
    let st = state(&w);
    let view = open(&st, card.path());
    let go = |generation| {
        st.move_misplaced_covers(generation, 0, &mut |_| {})
            .unwrap_err()
    };
    {
        let _writing = st.jobs().begin_manual().unwrap();
        assert_eq!(go(view.generation), IpcError::JobRunning);
    }
    assert_eq!(go(view.generation + 1), IpcError::StaleLibrary);
    let away = card.path().with_extension("away");
    fs::rename(card.path(), &away).unwrap();
    let e = go(view.generation);
    assert!(matches!(e, IpcError::LocationOffline { .. }), "{e:?}");
    // Reading again does not take its pictures for missing.
    let places = st.refresh_art_places(view.generation);
    assert!(places.unwrap().entries.is_empty());
    fs::rename(&away, card.path()).unwrap();
}

#[test]
fn it_can_be_cancelled() {
    let (w, card) = (fill_world(), card());
    let st = state(&w);
    let view = open(&st, card.path());
    let before = tree(card.path());
    let done = st
        .move_misplaced_covers(view.generation, 0, &mut |_| st.cancel_misplaced_covers())
        .unwrap();
    assert!(done.cancelled);
    assert_eq!((done.moved, done.job), (0, None));
    assert_eq!(tree(card.path()), before);
}

/// `Imgs` of another firmware beside `ES-DE/`: detected as Anbernic, as in
/// 0.6.0, until its owner says that it is ES-DE.
#[test]
fn a_folder_opens_again_as_the_frontend_its_owner_chose() {
    let w = fill_world();
    let st = state(&w);
    let card = TempDir::new().unwrap();
    for f in [
        "ROMs/snes/Zelda.sfc",
        "ROMs/snes/Imgs/Zelda.png",
        "ES-DE/settings/es_settings.xml",
        "ES-DE/downloaded_media/snes/covers/Zelda.png",
    ] {
        write(card.path(), f, b"x");
    }
    assert_eq!(open(&st, card.path()).profile.id, "anbernic-stock");
    st.open(card.path(), Some("esde"), &SystemDb::builtin(), &mut |_| {})
        .unwrap();
    assert_eq!(open(&st, card.path()).profile.id, "esde");
    // Not once the frontend left the card: another one may be in its place.
    fs::remove_dir_all(card.path().join("ES-DE")).unwrap();
    assert_eq!(open(&st, card.path()).profile.id, "anbernic-stock");
}

/// The same after a fill of RetroArch, whose pictures went to `RetroArch/`.
#[test]
fn a_card_filled_for_retroarch_opens_as_retroarch() {
    let w = fill_world();
    let st = state(&w);
    let card = TempDir::new().unwrap();
    let named = "thumbnails/Nintendo - Super Nintendo Entertainment System/Named_Boxarts";
    for f in [
        "snes/Zelda.sfc",
        "snes/Imgs/Zelda.png",
        "RetroArch/playlists/a.lpl",
    ] {
        write(card.path(), f, b"x");
    }
    st.open(
        card.path(),
        Some("retroarch"),
        &SystemDb::builtin(),
        &mut |_| {},
    )
    .unwrap();
    write(card.path(), &format!("RetroArch/{named}/Zelda.png"), b"x");
    assert_eq!(open(&st, card.path()).profile.id, "retroarch");
}

#[test]
fn a_new_muos_card_says_so_until_it_has_a_catalogue() {
    let w = fill_world();
    let st = state(&w);
    let card = TempDir::new().unwrap();
    write(card.path(), "ROMS/SFC/Zelda.sfc", b"x");
    let open = |id: &str| {
        st.open(card.path(), Some(id), &SystemDb::builtin(), &mut |_| {})
            .unwrap()
    };
    assert!(open("muos").locations[0].new_catalogue);
    assert!(!open("anbernic-stock").locations[0].new_catalogue);
    let view = open("muos");
    fs::create_dir_all(card.path().join("MUOS/info/catalogue")).unwrap();
    // After a fill made it, without opening the card again.
    let places = st.refresh_art_places(view.generation).unwrap();
    assert!(!places.locations[0].new_catalogue);
    assert!(!open("muos").locations[0].new_catalogue);
}

/// Every line this binary logs.
static LOGGED: Mutex<Vec<String>> = Mutex::new(Vec::new());
struct Lines;
impl log::Log for Lines {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool {
        true
    }
    fn log(&self, record: &log::Record<'_>) {
        LOGGED.lock().unwrap().push(record.args().to_string());
    }
    fn flush(&self) {}
}

#[test]
fn paths_and_names_are_not_logged() {
    log::set_logger(&Lines).unwrap();
    log::set_max_level(log::LevelFilter::Info);
    let (w, card) = (fill_world(), card());
    write(
        card.path(),
        "downloaded_media/atari2600/covers/other.png",
        b"x",
    );
    let st = state(&w);
    let view = open(&st, card.path());
    st.move_misplaced_covers(view.generation, 0, &mut |_| {})
        .unwrap();
    let lines = LOGGED.lock().unwrap();
    assert!(lines.iter().any(|l| l.starts_with("moved 3 of 3")));
    assert!(!lines.iter().any(|l| l.contains("Secret Name")));
    assert!(!lines
        .iter()
        .any(|l| l.contains("moved") && l.contains("downloaded_media")));
}
