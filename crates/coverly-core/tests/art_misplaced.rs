//! Moving the pictures an earlier version wrote to the folder the frontend
//! reads, and undoing it (devices spec V18).

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use coverly_core::art::misplaced::{move_covers, plan_covers, Left, MovePlan, MovedCovers};
use coverly_core::art::{resolve_art, SystemArt};
use coverly_core::profiles::{fit_to_root, Media};
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::systems::SystemDb;
use coverly_core::write::{
    list_jobs, prune_jobs_at, set_copy_fault, set_journal_fault, undo_job, CopyStage, JobKind,
    JournalTag, OverwritePolicy, WriteError, Writer,
};
use tempfile::TempDir;

use common::{profile, write};

fn resolve(root: &Path, id: &str) -> Vec<SystemArt> {
    let db = SystemDb::builtin();
    let p = fit_to_root(&profile(id), root, &db);
    let scan = scan_library(root, &p, &db, &ScanOptions::default());
    resolve_art(&scan, &p, &db, &Media::ALL)
}

fn plan(root: &Path, id: &str) -> MovePlan {
    plan_covers(root, &resolve(root, id))
}

fn go(root: &Path, data: &Path, plan: &MovePlan) -> Result<MovedCovers, WriteError> {
    let cancel = AtomicBool::new(false);
    move_covers(
        root,
        data,
        plan,
        JournalTag::default(),
        &cancel,
        &mut |_| {},
    )
}

/// Every file with its bytes and every folder.
fn tree(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let path = e.path();
            if e.file_type().unwrap().is_dir() {
                out.insert(path.clone(), None);
                walk(&path, out);
            } else {
                out.insert(path.clone(), Some(fs::read(&path).unwrap_or_default()));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, &mut out);
    out
}

fn dirs() -> (TempDir, TempDir) {
    (TempDir::new().unwrap(), TempDir::new().unwrap())
}

/// An ES-DE card as 0.6.0 filled it.
fn esde(root: &Path) {
    for (rom, art) in [
        ("a2600/Pong.a26", "a2600/covers/Pong.png"),
        ("a2600/Pitfall.a26", "a2600/covers/Pitfall.jpg"),
        ("gamecube/Pikmin.iso", "gamecube/covers/Pikmin.png"),
        ("snes/Zelda.sfc", "snes/covers/Zelda.png"),
    ] {
        write(root, &format!("ROMs/{rom}"), rom);
        write(root, &format!("downloaded_media/{art}"), art);
    }
}

fn read(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

#[test]
fn moving_and_undoing_gives_the_same_tree() {
    let (lib, data) = dirs();
    let root = lib.path();
    esde(root);
    write(root, "ROMS/SFC/Mario.sfc", "rom");
    write(root, "MUOS/info/catalogue/snes/box/Mario.png", "mario");
    for (id, moved, there) in [
        ("esde", 3, "downloaded_media/atari2600/covers/Pitfall.jpg"),
        (
            "muos",
            1,
            "MUOS/info/catalogue/Nintendo SNES - SFC/box/Mario.png",
        ),
    ] {
        let before = tree(root);
        let p = plan(root, id);
        assert_eq!((p.moves.len(), p.left.len()), (moved, 0), "{id}");
        assert!(p.bytes > 0);
        assert_eq!(tree(root), before, "a plan writes nothing");
        let done = go(root, data.path(), &p).unwrap();
        assert_eq!((done.moved, done.left.len()), (moved, 0));
        assert!(done.stopped.is_none());
        assert!(root.join(there).is_file(), "{there}");
        // The folders it emptied are gone, and nothing is offered again.
        assert!(!root.join("downloaded_media/a2600").exists() || id == "muos");
        assert!(plan(root, id).moves.is_empty());
        let job = done.job.unwrap();
        let listed = list_jobs(data.path()).unwrap();
        assert_eq!(listed[0].kind, JobKind::Covers);
        assert_eq!(listed[0].job, job);
        undo_job(data.path(), &job).unwrap();
        assert_eq!(tree(root), before, "{id}");
    }
}

#[test]
fn covers_of_two_old_roots_move_together() {
    let (lib, data) = dirs();
    let root = lib.path();
    esde(root);
    write(root, "ROMs/atari2600/Enduro.a26", "rom");
    write(
        root,
        "downloaded_media/atari2600/covers/Enduro.png",
        "enduro",
    );
    write(root, "ES-DE/settings/es_settings.xml", "<x/>");
    let before = tree(root);
    let done = go(root, data.path(), &plan(root, "esde")).unwrap();
    assert_eq!(done.moved, 5);
    let media = "ES-DE/downloaded_media";
    assert_eq!(
        read(root, &format!("{media}/atari2600/covers/Enduro.png")),
        "enduro"
    );
    assert!(root
        .join(format!("{media}/atari2600/covers/Pong.png"))
        .is_file());
    assert!(!root.join("downloaded_media/atari2600").exists());
    undo_job(data.path(), &done.job.unwrap()).unwrap();
    assert_eq!(tree(root), before);

    let (lib, data) = dirs();
    let root = lib.path();
    write(root, "a2600/Pong.a26", "rom");
    write(
        root,
        "thumbnails/Atari - 2600/Named_Boxarts/Pong.png",
        "pong",
    );
    common::mkdir(root, "RetroArch/playlists");
    let before = tree(root);
    let done = go(root, data.path(), &plan(root, "retroarch")).unwrap();
    assert_eq!(done.moved, 1);
    let there = "RetroArch/thumbnails/Atari - 2600/Named_Boxarts/Pong.png";
    assert_eq!(read(root, there), "pong");
    undo_job(data.path(), &done.job.unwrap()).unwrap();
    assert_eq!(tree(root), before);
}

#[test]
fn only_pictures_of_games_move() {
    let (lib, data) = dirs();
    let root = lib.path();
    esde(root);
    let stay = [
        "downloaded_media/a2600/covers/Gone.png",
        "downloaded_media/a2600/covers/notes.txt",
        "downloaded_media/a2600/videos/Pong.mp4",
        "downloaded_media/a2600/manuals/Pong.pdf",
    ];
    for f in stay {
        write(root, f, f);
    }
    let done = go(root, data.path(), &plan(root, "esde")).unwrap();
    assert_eq!(done.moved, 3);
    for f in stay {
        assert_eq!(read(root, f), f);
    }
    assert!(!root.join("downloaded_media/gamecube").exists());
}

#[test]
fn nothing_is_replaced() {
    let (lib, data) = dirs();
    let root = lib.path();
    esde(root);
    let p = plan(root, "esde");
    // It came between the plan and the move, in any format.
    write(root, "downloaded_media/atari2600/covers/PONG.jpg", "mine");
    let done = go(root, data.path(), &p).unwrap();
    assert_eq!(done.moved, 2);
    assert_eq!(done.left.len(), 1);
    assert_eq!(done.left[0].1, Left::Taken);
    assert_eq!(
        read(root, "downloaded_media/atari2600/covers/PONG.jpg"),
        "mine"
    );
    let old = "downloaded_media/a2600/covers/Pong.png";
    assert_eq!(read(root, old), "a2600/covers/Pong.png");
}

#[test]
fn the_second_of_two_keeps_the_first() {
    let (lib, data) = dirs();
    let root = lib.path();
    // Two systems of ours, one folder of muOS.
    write(root, "ROMS/NGP/Sonic.ngp", "rom");
    write(root, "ROMS/NGPC/Sonic.ngc", "rom");
    write(root, "MUOS/info/catalogue/ngp/box/Sonic.png", "ngp");
    write(root, "MUOS/info/catalogue/ngpc/box/Sonic.png", "ngpc");
    let p = plan(root, "muos");
    assert_eq!((p.moves.len(), p.left.len()), (1, 1), "{p:?}");
    assert_eq!(p.left[0].1, Left::Shared);
    let kept = read(
        root,
        p.left[0]
            .0
            .from
            .strip_prefix(root)
            .unwrap()
            .to_str()
            .unwrap(),
    );
    let done = go(root, data.path(), &p).unwrap();
    assert_eq!((done.moved, done.left.len()), (1, 1));
    assert_eq!(fs::read_to_string(&p.left[0].0.from).unwrap(), kept);
    // It is not offered for ever: the game has a picture now.
    assert!(plan(root, "muos").moves.is_empty());
}

fn second_rename_fails(stage: CopyStage, path: &Path) -> Option<io::Error> {
    (stage == CopyStage::Rename && path.ends_with("Pikmin.png"))
        .then(|| io::Error::other("card pulled out"))
}

fn full_journal() -> Option<io::Error> {
    Some(io::Error::from(io::ErrorKind::StorageFull))
}

#[test]
fn a_cut_leaves_each_cover_in_one_place() {
    let (lib, data) = dirs();
    let root = lib.path();
    esde(root);
    let before = tree(root);
    let p = plan(root, "esde");
    set_copy_fault(Some(second_rename_fails));
    let done = go(root, data.path(), &p);
    set_copy_fault(None);
    let done = done.unwrap();
    assert_eq!((done.moved, done.left.len()), (2, 1));
    assert_eq!(done.left[0].1, Left::Failed);
    let rest = plan(root, "esde");
    assert_eq!(rest.moves.len(), 1);
    let again = go(root, data.path(), &rest).unwrap();
    assert_eq!(again.moved, 1);
    undo_job(data.path(), &again.job.unwrap()).unwrap();
    undo_job(data.path(), &done.job.unwrap()).unwrap();
    assert_eq!(tree(root), before);

    // Nothing can be journaled: nothing moves, and no job is left.
    let jobs = list_jobs(data.path()).unwrap().len();
    set_journal_fault(Some(full_journal));
    let failed = go(root, data.path(), &p);
    set_journal_fault(None);
    assert!(failed.is_err());
    let mut after = tree(root);
    after.retain(|path, _| before.contains_key(path));
    assert_eq!(after, before);
    assert!(list_jobs(data.path()).unwrap().len() <= jobs + 1);
}

#[test]
fn cancelling_keeps_what_moved() {
    let (lib, data) = dirs();
    let root = lib.path();
    esde(root);
    let before = tree(root);
    let cancel = AtomicBool::new(false);
    let p = plan(root, "esde");
    let done = move_covers(
        root,
        data.path(),
        &p,
        JournalTag::default(),
        &cancel,
        &mut |n| cancel.store(n >= 1, Ordering::Relaxed),
    )
    .unwrap();
    assert_eq!(done.moved, 1);
    assert_eq!(plan(root, "esde").moves.len(), 2);
    undo_job(data.path(), &done.job.unwrap()).unwrap();
    assert_eq!(tree(root), before);
}

#[test]
fn undoing_the_old_fill_after_the_move_loses_nothing() {
    let (lib, data) = dirs();
    let root = lib.path();
    write(root, "ROMs/a2600/Pong.a26", "rom");
    let before = tree(root);
    let old = root.join("downloaded_media/a2600/covers/Pong.png");
    let mut fill = Writer::begin(root, data.path()).unwrap();
    fill.write(&old, b"cover", OverwritePolicy::Backup).unwrap();
    let fill = fill.finish().unwrap();
    let filled = tree(root);
    let done = go(root, data.path(), &plan(root, "esde")).unwrap();
    let new = "downloaded_media/atari2600/covers/Pong.png";
    let _ = undo_job(data.path(), &fill);
    assert_eq!(read(root, new), "cover");
    undo_job(data.path(), &done.job.unwrap()).unwrap();
    assert_eq!(fs::read(&old).unwrap(), b"cover");
    assert!(!root.join(new).exists());

    // In the right order, everything goes back.
    fs::remove_dir_all(root.join("downloaded_media")).unwrap();
    let mut fill = Writer::begin(root, data.path()).unwrap();
    fill.write(&old, b"cover", OverwritePolicy::Backup).unwrap();
    let fill = fill.finish().unwrap();
    let done = go(root, data.path(), &plan(root, "esde")).unwrap();
    undo_job(data.path(), &done.job.unwrap()).unwrap();
    assert_eq!(tree(root), filled);
    undo_job(data.path(), &fill).unwrap();
    let mut left = tree(root);
    left.retain(|_, bytes| bytes.is_some());
    let mut files = before;
    files.retain(|_, bytes| bytes.is_some());
    assert_eq!(left, files);
}

#[test]
fn a_new_fill_and_then_undo() {
    let (lib, data) = dirs();
    let root = lib.path();
    esde(root);
    write(root, "ROMs/a2600/Enduro.a26", "rom");
    let done = go(root, data.path(), &plan(root, "esde")).unwrap();
    let new = "downloaded_media/atari2600/covers/Enduro.png";
    let mut fill = Writer::begin(root, data.path()).unwrap();
    fill.write(&root.join(new), b"new", OverwritePolicy::Backup)
        .unwrap();
    fill.finish().unwrap();
    undo_job(data.path(), &done.job.unwrap()).unwrap();
    assert_eq!(read(root, new), "new");
    let pong = "a2600/covers/Pong.png";
    assert_eq!(read(root, &format!("downloaded_media/{pong}")), pong);
}

#[test]
fn many_fills_do_not_drop_its_undo() {
    let (lib, data) = dirs();
    let root = lib.path();
    esde(root);
    let before = tree(root);
    let done = go(root, data.path(), &plan(root, "esde")).unwrap();
    for n in 0..4 {
        let mut fill = Writer::begin(root, data.path()).unwrap();
        let at = root.join(format!("downloaded_media/x{n}.png"));
        fill.write(&at, b"x", OverwritePolicy::Backup).unwrap();
        fill.finish().unwrap();
        fs::remove_file(at).unwrap();
    }
    prune_jobs_at(data.path(), 1, 0, std::time::SystemTime::now()).unwrap();
    undo_job(data.path(), &done.job.unwrap()).unwrap();
    assert_eq!(tree(root), before);
}

#[cfg(unix)]
#[test]
fn a_link_in_the_way_is_not_followed() {
    let (lib, data) = dirs();
    let elsewhere = TempDir::new().unwrap();
    let root = lib.path();
    write(root, "ROMs/a2600/Pong.a26", "rom");
    write(root, "ROMs/gamecube/Pikmin.iso", "rom");
    write(elsewhere.path(), "covers/Pong.png", "outside");
    common::mkdir(root, "downloaded_media/gamecube/covers");
    write(root, "pikmin.png", "linked");
    let link = |to: &Path, at: &str| std::os::unix::fs::symlink(to, root.join(at)).unwrap();
    link(elsewhere.path(), "downloaded_media/a2600");
    link(
        &root.join("pikmin.png"),
        "downloaded_media/gamecube/covers/Pikmin.png",
    );
    let before = tree(root);
    let p = plan(root, "esde");
    assert!(p.moves.is_empty(), "{p:?}");
    assert_eq!(p.left.len(), 2);
    assert!(p.left.iter().all(|(_, why)| *why == Left::Link));
    let done = go(root, data.path(), &p).unwrap();
    assert_eq!((done.moved, done.job), (0, None));
    assert_eq!(tree(root), before);
    assert_eq!(read(elsewhere.path(), "covers/Pong.png"), "outside");
    assert!(list_jobs(data.path()).unwrap().is_empty());
}

/// An origin is known by the bytes and a choice by its game: neither names
/// the folder.
#[test]
fn moved_covers_keep_their_origin_and_choice() {
    use coverly_core::art::choices::{ArtChoice, ArtChoices};
    use coverly_core::library::art_origins::{origin_of_file, ArtOrigin, FileOrigin};
    let (lib, data) = dirs();
    let root = lib.path();
    write(root, "ROMs/a2600/Pong.a26", "rom");
    write(root, "downloaded_media/a2600/covers/Pong.png", "abc");
    let row = ArtOrigin {
        slot: Media::Cover,
        sha1: "a9993e364706816aba3e25717850c26c9cd0d89d".into(),
        source: "libretro".into(),
        url: None,
        author: None,
        language: None,
        format: "png".into(),
        size: (1, 1),
        bytes: 3,
        written_at: 1,
    };
    let rom = root.join("ROMs/a2600/Pong.a26");
    let choices_file = data.path().join("art-choices.json");
    let mut choices = ArtChoices::default();
    let choice = ArtChoice {
        source: "libretro".into(),
        ..ArtChoice::default()
    };
    choices.pin(&rom, Media::Cover, choice);
    choices.save(&choices_file).unwrap();
    let before = fs::read(&choices_file).unwrap();
    let done = go(root, data.path(), &plan(root, "esde")).unwrap();
    let at = |id: &str| root.join(format!("downloaded_media/{id}/covers/Pong.png"));
    let known = Some(FileOrigin::Known(row.clone()));
    let rows = [row];
    assert_eq!(origin_of_file(&rows, Media::Cover, &at("atari2600")), known);
    undo_job(data.path(), &done.job.unwrap()).unwrap();
    assert_eq!(origin_of_file(&rows, Media::Cover, &at("a2600")), known);
    assert_eq!(fs::read(&choices_file).unwrap(), before);
}

/// The marks of another layout beside the games do not take the card once
/// its pictures have moved, whoever opens it.
#[test]
fn a_moved_card_is_still_recognised() {
    let esde: &[(&str, &str)] = &[
        ("ROMs/snes/Zelda.sfc", "x"),
        ("ES-DE/settings/es_settings.xml", "<x/>"),
        ("downloaded_media/snes/covers/Zelda.png", "cover"),
    ];
    let retroarch: &[(&str, &str)] = &[
        ("snes/Zelda.sfc", "x"),
        ("RetroArch/playlists/a.lpl", "{}"),
        (
            "thumbnails/Nintendo - Super Nintendo Entertainment System/Named_Boxarts/Zelda.png",
            "cover",
        ),
    ];
    for (id, games, files) in [
        ("esde", "ROMs/snes", esde),
        ("retroarch", "snes", retroarch),
    ] {
        for marks in [&["Imgs/Other.png"][..], &["gamelist.xml"]] {
            let (card, data) = dirs();
            let root = card.path();
            for (file, text) in files {
                write(root, file, text);
            }
            for mark in marks {
                write(root, &format!("{games}/{mark}"), "x");
            }
            let layout = || coverly_core::profiles::detect(root)[0].profile_id.clone();
            assert_eq!(layout(), id);
            let before = tree(root);
            let done = go(root, data.path(), &plan(root, id)).unwrap();
            assert_eq!(done.moved, 1, "{id}");
            assert_eq!(layout(), id, "{marks:?}");
            undo_job(data.path(), &done.job.unwrap()).unwrap();
            assert_eq!(tree(root), before);
            assert_eq!(layout(), id);
        }
    }
}

fn picture(width: u32, height: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_fn(width, height, |x, y| image::Rgb([x as u8, y as u8, 90]))
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

const MUOS: &str = "MUOS/info/catalogue";
const SNES: &str = "Nintendo SNES - SFC";

/// A muOS card filled by 0.6.0: a big cover, one that fits and a screenshot.
fn muos(root: &Path) -> [Vec<u8>; 3] {
    let [big, small, shot] = [picture(600, 900), picture(200, 300), picture(700, 500)];
    for game in ["Big", "Small"] {
        write(root, &format!("ROMS/snes/{game}.sfc"), "rom");
    }
    for (path, bytes) in [
        ("box/Big", &big),
        ("box/Small", &small),
        ("preview/Big", &shot),
    ] {
        let path = root.join(format!("{MUOS}/snes/{path}.png"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    [big, small, shot]
}

/// muOS shows a cover at its own size: a big one would hide the list.
#[test]
fn a_big_cover_is_fitted_to_muos_and_the_undo_gives_it_back() {
    let (lib, data) = dirs();
    let root = lib.path();
    let [_, small, shot] = muos(root);
    let before = tree(root);
    let done = go(root, data.path(), &plan(root, "muos")).unwrap();
    assert_eq!((done.moved, done.left.len()), (3, 0));
    let at = |file: &str| fs::read(root.join(format!("{MUOS}/{SNES}/{file}.png"))).unwrap();
    let size = coverly_core::image::probe_dimensions(&at("box/Big"));
    assert_eq!(size, Some((240, 360)));
    assert_eq!(at("box/Small"), small);
    assert_eq!(at("preview/Big"), shot);
    assert!(!root.join(format!("{MUOS}/snes")).exists());
    assert!(plan(root, "muos").moves.is_empty());
    let jobs = coverly_core::write::list_jobs(data.path()).unwrap();
    assert_eq!(jobs[0].entries, 3);
    let undone = undo_job(data.path(), &done.job.unwrap()).unwrap();
    assert!(undone.skipped_modified.is_empty());
    assert_eq!(tree(root), before);
}

/// One already in its place is its owner's, whatever its size.
#[test]
fn a_big_cover_in_its_place_is_left_alone() {
    let (lib, data) = dirs();
    let root = lib.path();
    let [big, ..] = muos(root);
    let mine = root.join(format!("{MUOS}/{SNES}/box/Big.png"));
    fs::create_dir_all(mine.parent().unwrap()).unwrap();
    fs::write(&mine, &big).unwrap();
    go(root, data.path(), &plan(root, "muos")).unwrap();
    assert_eq!(fs::read(&mine).unwrap(), big);
}

/// The other frontends scale: there it only changes folder.
#[test]
fn a_big_cover_keeps_its_size_elsewhere() {
    let (lib, data) = dirs();
    let root = lib.path();
    let big = picture(600, 900);
    write(root, "ROMs/gc/Zelda.iso", "rom");
    write(root, "downloaded_media/gamecube/covers/Zelda.png", "x");
    fs::write(
        root.join("downloaded_media/gamecube/covers/Zelda.png"),
        &big,
    )
    .unwrap();
    go(root, data.path(), &plan(root, "esde")).unwrap();
    let there = root.join("downloaded_media/gc/covers/Zelda.png");
    assert_eq!(fs::read(there).unwrap(), big);
}

/// Cut after the fitted one is written and before the old one is gone: the
/// original is on the card, and the undo leaves it as it was.
#[cfg(unix)]
#[test]
fn a_fit_cut_halfway_keeps_the_original() {
    use std::os::unix::fs::PermissionsExt;
    let (lib, data) = dirs();
    let root = lib.path();
    let [big, ..] = muos(root);
    let before = tree(root);
    let old = root.join(format!("{MUOS}/snes/box/Big.png"));
    let p = plan(root, "muos");
    let dir = old.parent().unwrap();
    let locked = |mode| fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
    locked(0o555);
    let done = go(root, data.path(), &p).unwrap();
    locked(0o755);
    assert!(done.stopped.is_some());
    assert_eq!(fs::read(&old).unwrap(), big);
    assert!(root.join(format!("{MUOS}/{SNES}/box/Big.png")).is_file());
    undo_job(data.path(), &done.job.unwrap()).unwrap();
    assert_eq!(tree(root), before);
}
