//! Art choices follow the game id across rescans and renames (tanda B
//! B14, spec §7.4).

use std::io::Cursor;
use std::path::{Path, PathBuf};

use coverly_core::art::choices::{keep_bytes, ArtChoice, ArtChoices, SgdbGameRef, CHOICES_DIR};
use coverly_core::identify::overrides::{ManualIdentity, Overrides};
use coverly_core::library::art_store::{path_of, KeptArt};
use coverly_core::library::choices_sync::{import_choices_once, reconcile_choices};
use coverly_core::library::snapshot::MovedGame;
use coverly_core::library::{LibraryDb, RootState, RootStatus};
use coverly_core::metadata::GameIdKind;
use coverly_core::profiles::Media;

fn png(shade: u8) -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(3, 3, image::Rgba([shade, 1, 2, 255]));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

struct W {
    _dir: tempfile::TempDir,
    lib: PathBuf,
    data: PathBuf,
    roms: PathBuf,
    db: LibraryDb,
}

fn w() -> W {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    let data = dir.path().join("data");
    let roms = dir.path().join("ROMS");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(roms.join("GBA")).unwrap();
    let db = LibraryDb::open(&lib).unwrap();
    db.conn()
        .execute_batch(
            "INSERT INTO libraries VALUES ('lib', 'B', 'coverly-library', 1, 1);
             INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path, last_path, added_at)
               VALUES ('r1', 'lib', 0, 'vol', 0, 'ROMS', '/x', 1);
             INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at, missing_since)
               VALUES ('g1', 'r1', 'gba', 'Golden Sun', 'GBA/Golden Sun (USA).gba', 'base', 1, 1, NULL),
                      ('g2', 'r1', 'gba', 'Gone', 'GBA/Gone.gba', 'base', 1, 1, 9);",
        )
        .unwrap();
    W {
        _dir: dir,
        lib,
        data,
        roms,
        db,
    }
}

fn root(w: &W) -> RootStatus {
    RootStatus {
        id: "r1".into(),
        position: 0,
        main: true,
        state: RootState::Online,
        path: Some(w.roms.clone()),
        last_path: w.roms.clone(),
        label: None,
        volume_id: "vol".into(),
        weak: false,
        candidates: vec![],
        games: 2,
        bytes: 0,
        last_scan_at: None,
    }
}

fn pin(url: &str, at: i64) -> ArtChoice {
    ArtChoice {
        source: "steamgriddb".into(),
        asset_id: Some(7),
        url: url.into(),
        chosen_at: at,
        ..ArtChoice::default()
    }
}

fn rom(w: &W, rel: &str) -> PathBuf {
    w.roms.join(rel)
}

#[test]
fn moved_game_rekeys_mirror_and_overrides() {
    let mut w = w();
    let old = rom(&w, "GBA/Old Name.gba");
    let mut choices = ArtChoices::default();
    choices.pin(&old, Media::Logo, pin("u1", 5));
    let mut overrides = Overrides::default();
    overrides.set(
        &old,
        ManualIdentity {
            name: "Golden Sun (USA, Europe)".into(),
            source: "libretro".into(),
            set_at: 1,
        },
    );
    let moved = [MovedGame {
        game_id: "g1".into(),
        from: "GBA/Old Name.gba".into(),
        to: "GBA/Golden Sun (USA).gba".into(),
    }];
    let r = root(&w);
    let rep = reconcile_choices(
        &mut w.db,
        &w.lib,
        &w.data,
        &mut choices,
        &mut overrides,
        &r,
        &moved,
        10,
    )
    .unwrap();
    assert_eq!(rep.rekeyed, 1);
    let new = rom(&w, "GBA/Golden Sun (USA).gba");
    assert!(choices.slot(&old, Media::Logo).is_none());
    assert_eq!(choices.slot(&new, Media::Logo).unwrap().url, "u1");
    assert!(overrides.get(&old).is_none());
    assert!(overrides.get(&new).is_some());
    // The moved pin is now the game's choice in the database too.
    assert_eq!(w.db.chosen_art("g1").unwrap()[0].url.as_deref(), Some("u1"));
    // A move that would leave the location is ignored.
    let bad = [MovedGame {
        game_id: "g1".into(),
        from: "../x".into(),
        to: "/etc/y".into(),
    }];
    let rep = reconcile_choices(
        &mut w.db,
        &w.lib,
        &w.data,
        &mut choices,
        &mut overrides,
        &r,
        &bad,
        11,
    )
    .unwrap();
    assert_eq!(rep.rekeyed, 0);
}

fn reconcile(
    w: &mut W,
    choices: &mut ArtChoices,
    now: i64,
) -> coverly_core::library::choices_sync::ReconcileReport {
    let mut overrides = Overrides::default();
    let r = root(w);
    reconcile_choices(
        &mut w.db,
        &w.lib,
        &w.data,
        choices,
        &mut overrides,
        &r,
        &[],
        now,
    )
    .unwrap()
}

#[test]
fn db_choice_is_mirrored_under_current_path() {
    let mut w = w();
    let sha1 = coverly_core::library::art_store::keep(&w.lib, &png(9), "png").unwrap();
    let mut art = KeptArt::stored(Media::Background, &sha1, "png", "steamgriddb");
    art.url = Some("https://cdn.example/hero.png".into());
    art.asset_id = Some(42);
    art.chosen_at = Some(4);
    w.db.choose_art("g1", &art, 4).unwrap();
    let mut choices = ArtChoices::default();
    let rep = reconcile(&mut w, &mut choices, 10);
    assert_eq!(rep.mirrored, 1);
    let pin = choices
        .slot(&rom(&w, "GBA/Golden Sun (USA).gba"), Media::Background)
        .unwrap();
    assert_eq!(pin.url, "https://cdn.example/hero.png");
    assert_eq!(pin.chosen_at, 4);
    // Never a kept mark copied from the library's store: the layout may
    // hold the slot, and fill keeps its own originals.
    assert_eq!(pin.sha1, None);
    assert!(!w
        .data
        .join(CHOICES_DIR)
        .join(format!("{sha1}.png"))
        .exists());
    // A second pass changes nothing.
    let rep = reconcile(&mut w, &mut choices, 11);
    assert_eq!((rep.mirrored, rep.imported), (0, 0));
}

#[test]
fn choices_fill_cannot_fetch_are_not_mirrored() {
    let mut w = w();
    let sha1 = coverly_core::library::art_store::keep(&w.lib, &png(9), "png").unwrap();
    // An upload, and a title-search pick recorded without its URL.
    let mut upload = KeptArt::stored(Media::Background, &sha1, "png", "upload");
    upload.chosen_at = Some(4);
    w.db.choose_art("g1", &upload, 4).unwrap();
    let mut searched = KeptArt::stored(Media::Cover, &sha1, "png", "libretro");
    searched.chosen_at = Some(4);
    w.db.choose_art("g1", &searched, 4).unwrap();
    let mut choices = ArtChoices::default();
    let rep = reconcile(&mut w, &mut choices, 10);
    assert_eq!(rep.mirrored, 0);
    assert!(choices.get(&rom(&w, "GBA/Golden Sun (USA).gba")).is_none());
    // Both stay the game's choices in the database.
    assert_eq!(w.db.chosen_art("g1").unwrap().len(), 2);
}

#[test]
fn a_pin_recorded_with_its_own_time_keeps_its_job() {
    let mut w = w();
    let rom_path = rom(&w, "GBA/Golden Sun (USA).gba");
    let mut choices = ArtChoices::default();
    choices.pin(
        &rom_path,
        Media::Logo,
        ArtChoice {
            job: Some("job-1".into()),
            ..pin("u1", 7)
        },
    );
    // What «keep» records for that pin: the same image, the pin's time.
    let mut art = KeptArt::stored(Media::Logo, "", "png", "steamgriddb");
    art.sha1 = None;
    art.ext = None;
    art.url = Some("u1".into());
    art.asset_id = Some(7);
    art.chosen_at = Some(7);
    w.db.choose_art("g1", &art, 30).unwrap();
    let rep = reconcile(&mut w, &mut choices, 31);
    assert_eq!((rep.mirrored, rep.imported), (0, 0));
    assert_eq!(
        choices.slot(&rom_path, Media::Logo).unwrap().job.as_deref(),
        Some("job-1")
    );
}

#[test]
fn mirror_only_pin_is_imported() {
    let mut w = w();
    let mut choices = ArtChoices::default();
    choices.pin(
        &rom(&w, "GBA/Golden Sun (USA).gba"),
        Media::Logo,
        pin("u2", 3),
    );
    let mut overrides = Overrides::default();
    let r = root(&w);
    let rep = reconcile_choices(
        &mut w.db,
        &w.lib,
        &w.data,
        &mut choices,
        &mut overrides,
        &r,
        &[],
        10,
    )
    .unwrap();
    assert_eq!(rep.imported, 1);
    let art = &w.db.chosen_art("g1").unwrap()[0];
    assert_eq!((art.slot, art.url.as_deref()), (Media::Logo, Some("u2")));
    assert_eq!(art.chosen_at, Some(3));
    // A newer CLI pick wins over the database's older choice.
    choices.pin(
        &rom(&w, "GBA/Golden Sun (USA).gba"),
        Media::Logo,
        pin("u3", 20),
    );
    reconcile_choices(
        &mut w.db,
        &w.lib,
        &w.data,
        &mut choices,
        &mut overrides,
        &r,
        &[],
        21,
    )
    .unwrap();
    assert_eq!(w.db.chosen_art("g1").unwrap()[0].url.as_deref(), Some("u3"));
}

#[test]
fn missing_games_keep_their_pins() {
    let mut w = w();
    let gone = rom(&w, "GBA/Gone.gba");
    let mut choices = ArtChoices::default();
    choices.pin(&gone, Media::Cover, pin("kept", 2));
    let mut overrides = Overrides::default();
    let r = root(&w);
    reconcile_choices(
        &mut w.db,
        &w.lib,
        &w.data,
        &mut choices,
        &mut overrides,
        &r,
        &[],
        10,
    )
    .unwrap();
    assert_eq!(choices.slot(&gone, Media::Cover).unwrap().url, "kept");
    // An offline location changes nothing at all.
    let mut off = r.clone();
    off.path = None;
    off.state = RootState::Offline;
    let before = choices.clone();
    let rep = reconcile_choices(
        &mut w.db,
        &w.lib,
        &w.data,
        &mut choices,
        &mut overrides,
        &off,
        &[],
        11,
    )
    .unwrap();
    assert_eq!(rep, Default::default());
    assert_eq!(choices, before);
}

#[test]
fn import_runs_once() {
    let mut w = w();
    let path = rom(&w, "GBA/Golden Sun (USA).gba");
    let mut choices = ArtChoices::default();
    choices.pin(&path, Media::Logo, pin("u", 3));
    choices.set_sgdb_game(
        &path,
        Some(SgdbGameRef {
            id: 4242,
            name: "Golden Sun".into(),
            verified: true,
        }),
    );
    let r = root(&w);
    assert_eq!(
        import_choices_once(
            &mut w.db,
            &w.lib,
            &w.data,
            &choices,
            std::slice::from_ref(&r),
            5
        )
        .unwrap(),
        1
    );
    assert_eq!(
        import_choices_once(&mut w.db, &w.lib, &w.data, &choices, &[r], 6).unwrap(),
        0
    );
    let ids = w.db.ext_ids("g1").unwrap();
    assert!(ids
        .iter()
        .any(|e| e.kind == GameIdKind::Steamgriddb && e.value.as_deref() == Some("4242")));
}

#[test]
fn import_copies_kept_bytes_into_store() {
    let mut w = w();
    let bytes = png(77);
    let sha1 = keep_bytes(&w.data.join(CHOICES_DIR), &bytes, "png").unwrap();
    let mut p = pin("", 3);
    p.sha1 = Some(sha1.clone());
    p.ext = Some("png".into());
    let mut choices = ArtChoices::default();
    choices.pin(&rom(&w, "GBA/Golden Sun (USA).gba"), Media::Icon, p);
    let r = root(&w);
    import_choices_once(&mut w.db, &w.lib, &w.data, &choices, &[r], 5).unwrap();
    let art = &w.db.chosen_art("g1").unwrap()[0];
    assert_eq!(art.sha1.as_deref(), Some(sha1.as_str()));
    let stored = path_of(&w.lib, &sha1, "png").unwrap();
    assert_eq!(std::fs::read(stored).unwrap(), bytes);
    assert!(Path::new(&w.lib).join("art").is_dir());
}
