//! «Imágenes»: what is listed, what is said of each image, the small
//! pictures, and «Quitar» with its way back.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::fill::{fill_world, FillWorld};
use common::write;
use coverly_core::image::probe_dimensions;
use coverly_core::net::testing::png_bytes;
use coverly_core::profiles::Media;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::library::images::LibraryImage;
use coverly_roms_lib::library::view::{ArtMark, LibraryView};
use coverly_roms_lib::state::AppState;

/// A library of two locations with a game each; the main one is a folder
/// of `coverly-library`.
struct Lib {
    w: FillWorld,
    st: AppState,
    view: LibraryView,
    roots: [PathBuf; 2],
}

fn library() -> Lib {
    let w = fill_world();
    let base = w.dirs.path().canonicalize().unwrap();
    let roots = [base.join("One"), base.join("Two")];
    write(
        &roots[0],
        "GBA/002 Golden Adventure.gba",
        b"golden-adventure",
    );
    write(&roots[1], "GBA/Beta (USA).gba", b"beta");
    let st = AppState::new(base.join("config"), (*w.cfg).clone())
        .with_volume_resolver(Arc::new(FakeResolver::new([(base.as_path(), "uuid:DISK")])));
    common::fast(&st);
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[roots[0].display().to_string()],
    )
    .unwrap();
    st.add_library_root(&roots[1].display().to_string())
        .unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    assert_eq!(view.entries.len(), 2);
    Lib { w, st, view, roots }
}

impl Lib {
    fn gen(&self) -> u64 {
        self.view.generation
    }
    fn list(&self) -> Vec<LibraryImage> {
        let list = self.st.library_images(self.gen()).unwrap();
        let mine = list.iter().filter(|i| i.mine).count();
        assert_eq!(self.st.count_library_images(self.gen()).unwrap(), mine);
        list
    }
    fn upload(&self, id: u32, media: Media, size: (u32, u32)) {
        let file = self.w.dirs.path().join("pick.png");
        fs::write(&file, png_bytes(size.0, size.1)).unwrap();
        self.st
            .set_entry_art_from_file(self.gen(), id, media, &file)
            .unwrap();
    }
    fn pick(&self) {
        let found = self
            .st
            .entry_candidates(self.gen(), 0, Media::Cover, None)
            .unwrap();
        let japan = found
            .iter()
            .find(|c| c.name == "Golden Adventure (Japan)")
            .unwrap();
        self.st
            .set_entry_art(self.gen(), 0, Media::Cover, japan.index)
            .unwrap();
    }
}

fn pngs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in fs::read_dir(root).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(pngs(&p));
        } else if p.extension().is_some_and(|x| x == "png") {
            out.push(p);
        }
    }
    out
}

#[test]
fn each_image_says_what_is_known_of_it() {
    let l = library();
    assert!(l.list().is_empty());
    l.pick();
    l.upload(1, Media::Cover, (300, 400));
    let list = l.list();
    assert_eq!(list.len(), 2);
    assert_eq!((list[0].entry, list[0].slot), (0, Media::Cover));
    assert_eq!(list[0].source.as_deref(), Some("libretro"));
    assert_eq!(list[1].entry, 1, "by the id of the whole library");
    assert_eq!(list[1].source.as_deref(), Some("upload"));
    assert_eq!((list[1].width, list[1].height), (Some(300), Some(400)));
    assert_eq!(list[1].format.as_deref(), Some("png"));
    for i in &list {
        assert!(i.mine && i.added_at.unwrap() > 1_700_000_000);
        assert_eq!(
            &l.st.library_image(l.gen(), i.entry, i.slot).unwrap(),
            i,
            "the viewer agrees"
        );
    }
}

#[test]
fn an_image_that_is_not_ours_any_more_was_there_already() {
    let l = library();
    l.pick();
    let file = &pngs(&l.roots[0])[0];
    let len = fs::metadata(file).unwrap().len();
    // Another program put its own there.
    fs::write(file, png_bytes(50, 60)).unwrap();
    let i = &l.list()[0];
    assert!(!i.mine);
    assert_eq!((&i.source, i.added_at), (&None, None));
    // One of the same length and size fools the list, not the viewer.
    let mut other =
        l.st.read_entry_art_with(l.gen(), 0, Media::Cover, false)
            .unwrap();
    other.resize(usize::try_from(len).unwrap(), 0);
    fs::write(file, other).unwrap();
    assert!(!l.st.library_image(l.gen(), 0, Media::Cover).unwrap().mine);
}

#[test]
fn a_folder_without_a_library_knows_its_jobs() {
    let w = fill_world();
    write(
        w.lib.path(),
        "ROMS/GBA/Imgs/001 Golden Sun.png",
        &png_bytes(10, 20),
    );
    let st = AppState::new(w.dirs.path().to_path_buf(), (*w.cfg).clone());
    common::fast(&st);
    let view = st
        .open(w.lib.path(), None, &SystemDb::builtin(), &mut |_| {})
        .unwrap();
    let file = w.dirs.path().join("pick.png");
    fs::write(&file, png_bytes(300, 400)).unwrap();
    st.set_entry_art_from_file(view.generation, 1, Media::Cover, &file)
        .unwrap();
    let list = st.library_images(view.generation).unwrap();
    let of = |id: u32| list.iter().find(|i| i.entry == id).unwrap();
    assert!(!of(0).mine, "it was there before Coverly");
    assert!(of(1).mine && of(1).added_at.is_some());
    assert_eq!(of(1).source, None, "never made up");
}

#[test]
fn a_small_picture_is_small_and_keeps_its_shape() {
    let l = library();
    l.upload(1, Media::Cover, (300, 400));
    let small = l.st.library_image_thumb(l.gen(), 1, Media::Cover).unwrap();
    assert_eq!(probe_dimensions(&small), Some((300, 400)), "as it is");
    // What follows the end of a PNG is not read: a large file.
    let mut big = png_bytes(1600, 1200);
    big.resize(big.len() + 100 * 1024, 0);
    let path = &pngs(&l.roots[1])[0];
    fs::write(path, &big).unwrap();
    let thumb = l.st.library_image_thumb(l.gen(), 1, Media::Cover).unwrap();
    assert_eq!(probe_dimensions(&thumb), Some((640, 480)));
    assert!(thumb.len() < big.len());
    assert!(matches!(
        l.st.library_image_thumb(l.gen(), 0, Media::Cover),
        Err(IpcError::ArtMissing(_))
    ));
}

#[test]
fn a_removed_image_comes_back_with_what_was_known() {
    let l = library();
    l.upload(1, Media::Cover, (300, 400));
    let before = l.list();
    let kept = l.st.game_sheet(l.gen(), 1, 1).unwrap().kept_art;
    assert_eq!(kept.len(), 1);
    let gone = l.st.remove_library_image(l.gen(), 1, Media::Cover).unwrap();
    assert_eq!(gone.entries[0].art.cover, ArtMark::Missing);
    assert!(l.list().is_empty());
    assert!(pngs(&l.roots[1]).is_empty());
    let back =
        l.st.undo_remove_library_image(l.gen(), gone.ticket)
            .unwrap();
    assert_eq!((back[0].id, back[0].art.cover), (1, ArtMark::Present));
    assert_eq!(l.list(), before);
    let again = l.st.game_sheet(l.gen(), 1, 2).unwrap().kept_art;
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].source, kept[0].source);
    // Once.
    assert_eq!(
        l.st.undo_remove_library_image(l.gen(), gone.ticket),
        Err(IpcError::NothingToUndo)
    );
}

#[test]
fn a_newer_job_is_never_undone_instead() {
    let l = library();
    l.upload(1, Media::Cover, (300, 400));
    let gone = l.st.remove_library_image(l.gen(), 1, Media::Cover).unwrap();
    l.upload(0, Media::Cover, (30, 40));
    assert_eq!(
        l.st.undo_remove_library_image(l.gen(), gone.ticket),
        Err(IpcError::NothingToUndo)
    );
    assert_eq!(l.list().len(), 1, "the newer image stays");
    // Once that one is undone, it can be asked again.
    l.st.undo_last_job(l.gen()).unwrap();
    l.st.undo_remove_library_image(l.gen(), gone.ticket)
        .unwrap();
    assert_eq!(l.list()[0].entry, 1);
}

/// `cargo test -p coverly-roms --release --test images_state -- --ignored --nocapture`
#[test]
#[ignore = "measures; run in release"]
fn five_thousand_images() {
    let l = library();
    l.upload(1, Media::Cover, (600, 800));
    let first = pngs(&l.roots[1]).remove(0);
    let bytes = fs::read(&first).unwrap();
    let name = first.file_name().unwrap().to_str().unwrap();
    for i in 0..5000 {
        write(&l.roots[1], &format!("GBA/Game {i}.gba"), b"rom");
        let to = first.with_file_name(name.replace("Beta (USA)", &format!("Game {i}")));
        fs::write(to, &bytes).unwrap();
    }
    let view = l.st.open_my_library(&mut |_| {}).unwrap();
    for what in ["first", "again"] {
        let at = std::time::Instant::now();
        let n = l.st.library_images(view.generation).unwrap().len();
        println!("list, {what}: {n} images in {:?}", at.elapsed());
    }
    let at = std::time::Instant::now();
    l.st.count_library_images(view.generation).unwrap();
    println!("count: {:?}", at.elapsed());
}
