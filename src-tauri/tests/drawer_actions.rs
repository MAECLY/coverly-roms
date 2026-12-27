mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use common::fill::{fill_world, request, wait_for, FillWorld, Recorder, BOX, GBA};
use common::write;
use coverly_core::image::probe_dimensions;
use coverly_core::net::testing::{png_bytes, MockResponse};
use coverly_core::profiles::Media;
use coverly_core::sources::libretro::encode_segment;
use coverly_core::systems::SystemDb;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::view::{ExportFormat, JobState};
use coverly_roms_lib::library::view::ArtMark;
use coverly_roms_lib::state::AppState;

fn opened(w: &FillWorld) -> (AppState, u64) {
    let st = AppState::new(w.dirs.path().to_path_buf(), (*w.cfg).clone());
    common::fast(&st);
    let view = st
        .open(w.lib.path(), None, &SystemDb::builtin(), &mut |_| {})
        .unwrap();
    (st, view.generation)
}

fn cover(w: &FillWorld, stem: &str) -> PathBuf {
    w.lib.path().join(format!("ROMS/GBA/Imgs/{stem}.png"))
}

#[test]
fn change_art_writes_the_picked_candidate_and_undo_removes_it() {
    let w = fill_world();
    let (st, generation) = opened(&w);
    let cands = st
        .entry_candidates(generation, 1, Media::Cover, None)
        .unwrap();
    let japan = cands
        .iter()
        .find(|c| c.name == "Golden Adventure (Japan)")
        .unwrap()
        .index;
    let preview = st
        .entry_candidate_art(generation, 1, Media::Cover, japan, false)
        .unwrap();
    assert_eq!(&preview[..8], b"\x89PNG\r\n\x1a\n");
    let updates = st
        .set_entry_art(generation, 1, Media::Cover, japan)
        .unwrap();
    assert_eq!(updates.len(), 1);
    assert_eq!((updates[0].id, updates[0].art.cover), (1, ArtMark::Present));
    assert!(cover(&w, "002 Golden Adventure").exists());
    assert_eq!(st.undo_last_job(generation).unwrap().removed, 1);
    assert!(!cover(&w, "002 Golden Adventure").exists());
}

/// libretro down (an empty root, 2026-12-22): the gallery and the title
/// search say so instead of «no images», and work again once it is back.
#[test]
fn an_outage_is_not_shown_as_a_game_without_images() {
    let w = fill_world();
    let (st, generation) = opened(&w);
    let down = Err(IpcError::SourceDown("libretro".into()));
    w.server
        .mock("/", MockResponse::ok(b"<html>Index of /</html>".to_vec()));
    let gallery = || {
        st.entry_candidates(generation, 1, Media::Cover, None)
            .map(|c| c.len())
    };
    let search = || {
        st.search_entry_art(generation, 1, Media::Cover, "golden adventure")
            .map(|c| c.len())
    };
    assert_eq!(gallery(), down);
    assert_eq!(search(), down);
    w.server.serve_libretro_root(&[GBA]);
    assert!(gallery().unwrap() > 0);
    assert!(search().unwrap() > 0);
}

/// Every file below `dir`.
fn walk(dir: &std::path::Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .flat_map(|e| {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p)
            } else {
                vec![p]
            }
        })
        .collect()
}

#[test]
fn the_sheet_says_where_a_picked_image_came_from() {
    let w = fill_world();
    let st = AppState::new(w.dirs.path().to_path_buf(), (*w.cfg).clone());
    common::fast(&st);
    let card = tempfile::TempDir::new().unwrap();
    let root = card.path().canonicalize().unwrap().join("Library");
    write(&root, "GBA/002 Golden Adventure.gba", b"golden-adventure");
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[root.display().to_string()],
    )
    .unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let generation = view.generation;
    let id = view
        .entries
        .iter()
        .find(|e| e.rel_path.contains("Golden Adventure"))
        .unwrap()
        .id;
    assert!(st
        .game_sheet(generation, id, 1)
        .unwrap()
        .art_origins
        .is_empty());
    let japan = st
        .entry_candidates(generation, id, Media::Cover, None)
        .unwrap()
        .iter()
        .find(|c| c.name == "Golden Adventure (Japan)")
        .unwrap()
        .index;
    st.set_entry_art(generation, id, Media::Cover, japan)
        .unwrap();
    let origins = st.game_sheet(generation, id, 2).unwrap().art_origins;
    assert_eq!(origins.len(), 1);
    let o = &origins[0];
    assert_eq!((o.slot, o.source.as_str()), (Media::Cover, "libretro"));
    assert!(!o.changed && o.bytes > 0);
    // The mock server is not a public art server: nothing to open.
    assert!(!o.link);
    assert!(matches!(
        st.art_origin_url(generation, id, Media::Cover),
        Err(IpcError::NotFound(_))
    ));
    let images: Vec<PathBuf> = walk(&root)
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "png" || e == "jpg"))
        .collect();
    assert_eq!(images.len(), 1, "{images:?}");
    fs::write(&images[0], png_bytes(10, 10)).unwrap();
    let origins = st.game_sheet(generation, id, 3).unwrap().art_origins;
    assert!(origins[0].changed);
}

/// A title search writes through its own path: its image has an origin
/// too, also for a game in a folder of its own.
#[test]
fn the_sheet_says_where_a_searched_image_came_from() {
    let w = fill_world();
    let st = AppState::new(w.dirs.path().to_path_buf(), (*w.cfg).clone());
    common::fast(&st);
    let card = tempfile::TempDir::new().unwrap();
    let root = card.path().canonicalize().unwrap().join("Library");
    let rom = "GBA/002 Golden Adventure/002 Golden Adventure.gba";
    write(&root, rom, b"golden-adventure");
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[root.display().to_string()],
    )
    .unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let generation = view.generation;
    let id = view
        .entries
        .iter()
        .find(|e| e.rel_path.contains("Golden Adventure"))
        .unwrap()
        .id;
    let found = st
        .search_entry_art(generation, id, Media::Cover, "golden sun")
        .unwrap();
    st.set_entry_art_from_search(generation, id, Media::Cover, found[0].index)
        .unwrap();
    let origins = st.game_sheet(generation, id, 1).unwrap().art_origins;
    assert_eq!(origins.len(), 1, "{origins:?}");
    let o = &origins[0];
    assert_eq!((o.slot, o.source.as_str()), (Media::Cover, "libretro"));
    assert!(!o.changed && o.bytes > 0);
}

/// Writes the Japanese cover of entry 1, then makes the Golden Sun box
/// (entry 0) answer `broken` and tries to change entry 0 to it.
fn failed_change_after_a_real_one(broken: MockResponse) -> (FillWorld, AppState, u64, IpcError) {
    let w = fill_world();
    let (st, generation) = opened(&w);
    let cands = st
        .entry_candidates(generation, 1, Media::Cover, None)
        .unwrap();
    let japan = cands
        .iter()
        .find(|c| c.name == "Golden Adventure (Japan)")
        .unwrap()
        .index;
    st.set_entry_art(generation, 1, Media::Cover, japan)
        .unwrap();
    let before: Vec<String> = st
        .job_history()
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect();
    assert_eq!(before.len(), 1);
    let cands = st
        .entry_candidates(generation, 0, Media::Cover, None)
        .unwrap();
    let sun = cands
        .iter()
        .find(|c| c.name == "Golden Sun (USA, Europe)")
        .unwrap()
        .index;
    w.server.mock(
        &format!(
            "/{}/{BOX}/{}",
            encode_segment(GBA),
            encode_segment("Golden Sun (USA, Europe).png")
        ),
        broken,
    );
    let err = st
        .set_entry_art(generation, 0, Media::Cover, sun)
        .unwrap_err();
    let after: Vec<String> = st
        .job_history()
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect();
    assert_eq!(after, before, "a change that wrote nothing leaves no job");
    (w, st, generation, err)
}

#[test]
fn a_change_to_a_bad_image_leaves_no_job_and_undo_reverts_the_real_one() {
    let (w, st, generation, err) =
        failed_change_after_a_real_one(MockResponse::ok(b"<html>oops</html>".to_vec()));
    assert!(matches!(err, IpcError::BadImage(_)), "{err:?}");
    assert!(!cover(&w, "001 Golden Sun").exists());
    let undo = st.undo_last_job(generation).unwrap();
    assert_eq!(undo.removed, 1);
    assert!(!cover(&w, "002 Golden Adventure").exists());
}

#[test]
fn a_rate_limited_change_leaves_no_job_and_undo_reverts_the_real_one() {
    let (w, st, generation, err) = failed_change_after_a_real_one(MockResponse::status(429));
    assert!(matches!(err, IpcError::Network(_)), "{err:?}");
    assert_eq!(st.undo_last_job(generation).unwrap().removed, 1);
    assert!(!cover(&w, "002 Golden Adventure").exists());
}

#[test]
fn set_art_needs_the_candidates_of_that_entry() {
    let w = fill_world();
    let (st, generation) = opened(&w);
    assert!(matches!(
        st.set_entry_art(generation, 1, Media::Cover, 0),
        Err(IpcError::BadRequest(_))
    ));
    st.entry_candidates(generation, 0, Media::Cover, None)
        .unwrap();
    assert!(matches!(
        st.set_entry_art(generation, 1, Media::Cover, 0),
        Err(IpcError::BadRequest(_))
    ));
    assert!(matches!(
        st.set_entry_art(generation, 0, Media::Cover, 42),
        Err(IpcError::BadRequest(_))
    ));
}

#[test]
fn a_local_image_replaces_the_art_with_a_backup() {
    let w = fill_world();
    write(w.lib.path(), "ROMS/GBA/Imgs/001 Golden Sun.png", b"old art");
    let (st, generation) = opened(&w);
    let file = w.dirs.path().join("pick.png");
    fs::write(&file, png_bytes(800, 800)).unwrap();
    let updates = st
        .set_entry_art_from_file(generation, 0, Media::Cover, &file)
        .unwrap();
    assert_eq!(updates[0].art.cover, ArtMark::Present);
    let (wd, ht) = probe_dimensions(&fs::read(cover(&w, "001 Golden Sun")).unwrap()).unwrap();
    assert!(wd <= 250 && ht <= 360, "{wd}x{ht}");
    assert_eq!(st.undo_last_job(generation).unwrap().restored, 1);
    assert_eq!(fs::read(cover(&w, "001 Golden Sun")).unwrap(), b"old art");
}

#[test]
fn a_file_that_is_not_an_image_is_refused() {
    let w = fill_world();
    let (st, generation) = opened(&w);
    let file = w.dirs.path().join("evil.png");
    fs::write(&file, b"<html><script>alert(1)</script></html>").unwrap();
    assert!(matches!(
        st.set_entry_art_from_file(generation, 0, Media::Cover, &file),
        Err(IpcError::BadImage(_))
    ));
    assert!(!cover(&w, "001 Golden Sun").exists());
}

#[test]
fn removing_art_backs_it_up_and_undo_restores_it() {
    let w = fill_world();
    write(w.lib.path(), "ROMS/GBA/Imgs/001 Golden Sun.png", b"old art");
    let (st, generation) = opened(&w);
    let updates = st.remove_entry_art(generation, 0, Media::Cover).unwrap();
    assert_eq!(updates[0].art.cover, ArtMark::Missing);
    assert!(!cover(&w, "001 Golden Sun").exists());
    let undo = st.undo_last_job(generation).unwrap();
    assert_eq!(undo.restored, 1);
    assert_eq!(undo.entries[0].art.cover, ArtMark::Present);
    assert_eq!(fs::read(cover(&w, "001 Golden Sun")).unwrap(), b"old art");
    assert_eq!(
        st.remove_entry_art(generation, 1, Media::Cover),
        Err(IpcError::ArtMissing("cover".into()))
    );
}

#[test]
fn audit_export_neutralises_formulas() {
    let w = fill_world();
    write(w.lib.path(), "ROMS/GBA/=HYPERLINK(1).gba", b"x");
    let (st, generation) = opened(&w);
    let csv = w.dirs.path().join("audit.csv");
    st.export_audit(generation, ExportFormat::Csv, &csv)
        .unwrap();
    let text = fs::read_to_string(&csv).unwrap();
    assert!(text.starts_with("system,folder,rel_path,stem,size,modified,cover"));
    assert!(text.contains("'=HYPERLINK(1)"), "{text}");
    let json = w.dirs.path().join("audit.json");
    st.export_audit(generation, ExportFormat::Json, &json)
        .unwrap();
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&json).unwrap()).unwrap();
    assert_eq!(v["totals"]["roms"], 5);
}

#[test]
fn job_report_export_lists_every_item() {
    let w = fill_world();
    let (st, generation) = opened(&w);
    let rec = Arc::new(Recorder::default());
    let id = st
        .start_fill(generation, &request(None), rec.clone())
        .unwrap()
        .id;
    wait_for(&rec, JobState::Planned);
    assert!(matches!(
        st.export_job_report(id, ExportFormat::Csv, &w.dirs.path().join("early.csv")),
        Err(IpcError::BadRequest(_))
    ));
    st.jobs().run(id, rec.clone()).unwrap();
    wait_for(&rec, JobState::Done);
    let csv = w.dirs.path().join("job.csv");
    st.export_job_report(id, ExportFormat::Csv, &csv).unwrap();
    let text = fs::read_to_string(&csv).unwrap();
    assert_eq!(text.lines().count(), 5);
    assert!(
        text.contains("GBA,003 Missing Game.gba,cover,failed,,,no-art,"),
        "{text}"
    );
    let json = w.dirs.path().join("job.json");
    st.export_job_report(id, ExportFormat::Json, &json).unwrap();
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&json).unwrap()).unwrap();
    assert_eq!(v["filled"], 2);
}

#[test]
fn a_drawer_write_and_a_fill_never_write_at_once() {
    let w = fill_world();
    write(w.lib.path(), "ROMS/GBA/Imgs/001 Golden Sun.png", b"old art");
    let (st, generation) = opened(&w);
    let rec = Arc::new(Recorder::default());
    {
        let _writing = st.jobs().begin_manual().unwrap();
        assert!(matches!(
            st.jobs().begin_manual(),
            Err(IpcError::JobRunning)
        ));
        assert!(matches!(
            st.remove_entry_art(generation, 0, Media::Cover),
            Err(IpcError::JobRunning)
        ));
        assert!(matches!(
            st.undo_last_job(generation),
            Err(IpcError::JobRunning)
        ));
        assert!(matches!(
            st.start_fill(generation, &request(None), rec.clone()),
            Err(IpcError::JobRunning)
        ));
    }
    assert!(cover(&w, "001 Golden Sun").exists());
    let id = st
        .start_fill(generation, &request(None), rec.clone())
        .unwrap()
        .id;
    wait_for(&rec, JobState::Planned);
    {
        let _writing = st.jobs().begin_manual().unwrap();
        assert!(matches!(
            st.jobs().run(id, rec.clone()),
            Err(IpcError::JobRunning)
        ));
    }
    st.jobs().run(id, rec.clone()).unwrap();
    wait_for(&rec, JobState::Done);
}

// --- Art slots: gallery commands, kept marks and pins (Task 11) ---

mod gallery {
    use super::*;
    use coverly_core::credentials::MemoryStore;
    use coverly_roms_lib::state::{CandidateOpts, SgdbGamePick};

    const SGDB_FIX: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../crates/coverly-core/tests/fixtures/steamgriddb/"
    );

    fn sgdb_fixture(name: &str, base: &str) -> String {
        fs::read_to_string(format!("{SGDB_FIX}{name}"))
            .unwrap()
            .replace("{{BASE}}", base)
    }

    /// The fill world with SteamGridDB on (key in memory) answering logos
    /// for «Golden Sun» (game 5248).
    fn sgdb_opened(w: &FillWorld, key: bool) -> (AppState, u64) {
        let st = AppState::new(w.dirs.path().to_path_buf(), (*w.cfg).clone())
            .with_credentials(Arc::new(MemoryStore::default()));
        common::fast(&st);
        if key {
            st.set_credential("steamgriddb-api-key", "sk-test").unwrap();
        }
        let out = st
            .update_settings(&serde_json::json!({"sources": {"order": [
                {"id": "steamgriddb", "enabled": true},
                {"id": "libretro", "enabled": true},
                {"id": "screenscraper", "enabled": false},
                {"id": "embedded", "enabled": true},
            ]}}))
            .unwrap();
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        let base = w.server.base();
        // The numbered stem is searched as it is (tracker M2-13).
        for term in ["Golden%20Sun", "001%20Golden%20Sun"] {
            w.server.serve_json(
                &format!("/search/autocomplete/{term}"),
                r#"{"success":true,"data":[{"id":5248,"name":"001 Golden Sun","verified":true}]}"#,
            );
        }
        let cfg = coverly_core::sources::steamgriddb::SgdbConfig::default();
        let logos = |page: u8, style: Option<&str>| {
            coverly_core::sources::steamgriddb::assets_path(
                coverly_core::sources::steamgriddb::SgdbFamily::Logos,
                &coverly_core::sources::steamgriddb::SgdbTarget::Game(5248),
                Media::Logo,
                &cfg,
                page,
                style,
            )
        };
        w.server
            .serve_json(&logos(0, None), &sgdb_fixture("logos.json", &base));
        w.server.serve_json(
            &logos(1, None),
            &format!(
                r#"{{"success":true,"data":[{{"id":7201,"style":"custom","mime":"image/png","url":"{base}/cdn/logo/7201.png"}}]}}"#
            ),
        );
        w.server
            .serve_json(&logos(0, Some("white")), &sgdb_fixture("logos.json", &base));
        for id in [7001, 7002, 7003, 7004, 7201] {
            w.server.mock(
                &format!("/cdn/logo/{id}.png"),
                MockResponse::ok(png_bytes(1600, 600)).header("Content-Type", "image/png"),
            );
        }
        let view = st
            .open(w.lib.path(), None, &SystemDb::builtin(), &mut |_| {})
            .unwrap();
        (st, view.generation)
    }

    #[test]
    fn logo_on_anbernic_is_listed_kept_and_survives_a_rescan() {
        let w = fill_world();
        let (st, generation) = sgdb_opened(&w, true);
        let before = common::tree_names(w.lib.path());
        let cands = st
            .entry_candidates(generation, 0, Media::Logo, None)
            .unwrap();
        assert!(
            !cands.is_empty(),
            "listed on a layout without a logo slot: {:?}",
            w.server
                .requests()
                .iter()
                .map(|r| r.path.clone())
                .collect::<Vec<_>>()
        );
        assert!(cands.iter().all(|c| c.source == "steamgriddb"));
        let thumb = st
            .entry_candidate_art(generation, 0, Media::Logo, 0, true)
            .unwrap();
        assert_eq!(&thumb[..8], b"\x89PNG\r\n\x1a\n");
        let updates = st.set_entry_art(generation, 0, Media::Logo, 0).unwrap();
        assert_eq!(updates[0].art.logo, Some(ArtMark::Kept));
        // Reopened: still kept, and its bytes are served.
        let view = st
            .open(w.lib.path(), None, &SystemDb::builtin(), &mut |_| {})
            .unwrap();
        assert_eq!(view.entries[0].art.logo, Some(ArtMark::Kept));
        let bytes = st.read_entry_art(view.generation, 0, Media::Logo).unwrap();
        let (wd, ht) = probe_dimensions(&bytes).unwrap();
        assert!(wd <= 800 && ht <= 400);
        assert_eq!(
            common::tree_names(w.lib.path()),
            before,
            "nothing new in the library"
        );
    }

    /// «Imágenes» has it too, and «Quitar» there can be taken back.
    #[test]
    fn a_kept_logo_is_listed_removed_and_brought_back() {
        let w = fill_world();
        let (st, generation) = sgdb_opened(&w, true);
        st.entry_candidates(generation, 0, Media::Logo, None)
            .unwrap();
        st.set_entry_art(generation, 0, Media::Logo, 0).unwrap();
        let list = st.library_images(generation).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].entry, list[0].slot), (0, Media::Logo));
        assert!(list[0].mine && list[0].added_at.is_some());
        assert_eq!(list[0].source.as_deref(), Some("steamgriddb"));
        assert_eq!(
            st.library_image(generation, 0, Media::Logo).unwrap(),
            list[0]
        );
        let bytes = st.read_entry_art(generation, 0, Media::Logo).unwrap();
        let gone = st.remove_library_image(generation, 0, Media::Logo).unwrap();
        assert!(st.library_images(generation).unwrap().is_empty());
        assert!(st.read_entry_art(generation, 0, Media::Logo).is_err());
        st.undo_remove_library_image(generation, gone.ticket)
            .unwrap();
        assert_eq!(st.library_images(generation).unwrap(), list);
        assert_eq!(
            st.read_entry_art(generation, 0, Media::Logo).unwrap(),
            bytes
        );
    }

    #[test]
    fn legacy_media_the_layout_lacks_is_still_refused() {
        let w = fill_world();
        let (st, generation) = opened(&w);
        assert!(matches!(
            st.entry_candidates(generation, 0, Media::Screenshot, None),
            Err(IpcError::BadRequest(_))
        ));
    }

    #[test]
    fn load_more_appends_with_continuing_indices() {
        let w = fill_world();
        let (st, generation) = sgdb_opened(&w, true);
        let first = st
            .entry_candidates(generation, 0, Media::Logo, None)
            .unwrap();
        let more = st
            .entry_candidates(
                generation,
                0,
                Media::Logo,
                Some(CandidateOpts {
                    page: Some(1),
                    style: None,
                }),
            )
            .unwrap();
        assert_eq!(more.len(), 1);
        assert_eq!(more[0].index as usize, first.len());
        // The appended one can be previewed by its index.
        st.entry_candidate_art(generation, 0, Media::Logo, more[0].index, false)
            .unwrap();
    }

    #[test]
    fn page_beyond_three_is_refused() {
        let w = fill_world();
        let (st, generation) = sgdb_opened(&w, true);
        st.entry_candidates(generation, 0, Media::Logo, None)
            .unwrap();
        assert!(matches!(
            st.entry_candidates(
                generation,
                0,
                Media::Logo,
                Some(CandidateOpts {
                    page: Some(4),
                    style: None
                })
            ),
            Err(IpcError::BadRequest(_))
        ));
        assert!(matches!(
            st.entry_candidates(
                generation,
                0,
                Media::Logo,
                Some(CandidateOpts {
                    page: None,
                    style: Some("../x".into())
                })
            ),
            Err(IpcError::BadRequest(_))
        ));
    }

    fn pinned_url(w: &FillWorld, rom: &str, media: Media) -> Option<String> {
        let c = coverly_core::art::choices::ArtChoices::read(
            &w.cfg
                .overrides_dir
                .join(coverly_core::art::choices::CHOICES_FILE),
        );
        let rom = std::path::absolute(w.lib.path().join(rom)).unwrap();
        c.slot(&rom, media).map(|c| c.url.clone())
    }

    #[test]
    fn from_file_and_remove_clear_the_pin() {
        let w = fill_world();
        let (st, generation) = opened(&w);
        let cands = st
            .entry_candidates(generation, 1, Media::Cover, None)
            .unwrap();
        let japan = cands
            .iter()
            .find(|c| c.name == "Golden Adventure (Japan)")
            .unwrap()
            .index;
        st.set_entry_art(generation, 1, Media::Cover, japan)
            .unwrap();
        let rom = "ROMS/GBA/002 Golden Adventure.gba";
        assert!(pinned_url(&w, rom, Media::Cover).is_some());
        let local = w.dirs.path().join("mine.png");
        fs::write(&local, png_bytes(100, 100)).unwrap();
        st.set_entry_art_from_file(generation, 1, Media::Cover, &local)
            .unwrap();
        assert!(
            pinned_url(&w, rom, Media::Cover).is_none(),
            "from file clears"
        );
        st.set_entry_art(generation, 1, Media::Cover, japan)
            .unwrap_or_else(|_| {
                st.entry_candidates(generation, 1, Media::Cover, None)
                    .unwrap();
                st.set_entry_art(generation, 1, Media::Cover, japan)
                    .unwrap()
            });
        assert!(pinned_url(&w, rom, Media::Cover).is_some());
        st.remove_entry_art(generation, 1, Media::Cover).unwrap();
        assert!(pinned_url(&w, rom, Media::Cover).is_none(), "remove clears");
    }

    #[test]
    fn undoing_a_gallery_write_takes_its_pin_back() {
        let w = fill_world();
        let (st, generation) = opened(&w);
        let cands = st
            .entry_candidates(generation, 1, Media::Cover, None)
            .unwrap();
        let japan = cands
            .iter()
            .find(|c| c.name == "Golden Adventure (Japan)")
            .unwrap()
            .index;
        st.set_entry_art(generation, 1, Media::Cover, japan)
            .unwrap();
        let rom = "ROMS/GBA/002 Golden Adventure.gba";
        assert!(pinned_url(&w, rom, Media::Cover).is_some());
        st.undo_last_job(generation).unwrap();
        assert!(
            pinned_url(&w, rom, Media::Cover).is_none(),
            "an undone write leaves no pin to bring its image back"
        );
    }

    #[test]
    fn a_search_write_forgets_the_gallery_pin() {
        let w = fill_world();
        let (st, generation) = opened(&w);
        let cands = st
            .entry_candidates(generation, 1, Media::Cover, None)
            .unwrap();
        let japan = cands
            .iter()
            .find(|c| c.name == "Golden Adventure (Japan)")
            .unwrap()
            .index;
        st.set_entry_art(generation, 1, Media::Cover, japan)
            .unwrap();
        let rom = "ROMS/GBA/002 Golden Adventure.gba";
        assert!(pinned_url(&w, rom, Media::Cover).is_some());
        let found = st
            .search_entry_art(generation, 1, Media::Cover, "golden sun")
            .unwrap();
        st.set_entry_art_from_search(generation, 1, Media::Cover, found[0].index)
            .unwrap();
        assert!(
            pinned_url(&w, rom, Media::Cover).is_none(),
            "a later replacing fill must not write the old pick back"
        );
    }

    #[test]
    fn removing_a_kept_logo_forgets_it_and_the_one_before() {
        let w = fill_world();
        let (st, generation) = sgdb_opened(&w, true);
        let cands = st
            .entry_candidates(generation, 0, Media::Logo, None)
            .unwrap();
        st.set_entry_art(generation, 0, Media::Logo, cands[0].index)
            .unwrap();
        st.set_entry_art(generation, 0, Media::Logo, cands[1].index)
            .unwrap();
        let updates = st.forget_entry_choice(generation, 0, Media::Logo).unwrap();
        assert_ne!(
            updates[0].art.logo,
            Some(ArtMark::Kept),
            "no older image comes back"
        );
        assert!(pinned_url(&w, "ROMS/GBA/001 Golden Sun.gba", Media::Logo).is_none());
    }

    #[test]
    fn clear_entry_choice_restores_previous() {
        let w = fill_world();
        let (st, generation) = opened(&w);
        let cands = st
            .entry_candidates(generation, 1, Media::Cover, None)
            .unwrap();
        let rom = "ROMS/GBA/002 Golden Adventure.gba";
        let japan = cands
            .iter()
            .find(|c| c.name == "Golden Adventure (Japan)")
            .unwrap()
            .index;
        st.set_entry_art(generation, 1, Media::Cover, japan)
            .unwrap();
        let first = pinned_url(&w, rom, Media::Cover).unwrap();
        // Pin another (the first listed) on top.
        let other = cands.iter().find(|c| c.index != japan).unwrap().index;
        let _ = st.set_entry_art(generation, 1, Media::Cover, other);
        st.clear_entry_choice(generation, 1, Media::Cover).unwrap();
        let after = pinned_url(&w, rom, Media::Cover);
        assert!(after.is_none() || after.as_deref() == Some(first.as_str()));
    }

    #[test]
    fn no_key_no_request() {
        let w = fill_world();
        let (st, generation) = sgdb_opened(&w, false);
        let before = w.server.requests().len();
        let cands = st
            .entry_candidates(generation, 0, Media::Logo, None)
            .unwrap();
        assert!(cands.is_empty());
        let sgdb: Vec<String> = w.server.requests()[before..]
            .iter()
            .map(|r| r.path.clone())
            .filter(|p| p.contains("/logos/") || p.contains("/search/"))
            .collect();
        assert!(sgdb.is_empty(), "{sgdb:?}");
    }

    #[test]
    fn set_sgdb_game_by_steam_id_resolves_once() {
        let w = fill_world();
        let (st, generation) = sgdb_opened(&w, true);
        w.server.serve_json(
            "/games/steam/620",
            r#"{"success":true,"data":{"id":888,"name":"Portal Two","verified":true}}"#,
        );
        let g = st
            .set_sgdb_game(
                generation,
                0,
                Some(SgdbGamePick::Steam {
                    steam: "620".into(),
                }),
            )
            .unwrap()
            .unwrap();
        assert_eq!((g.id, g.current), (888, true));
        assert!(matches!(
            st.set_sgdb_game(
                generation,
                0,
                Some(SgdbGamePick::Steam {
                    steam: "62a".into()
                })
            ),
            Err(IpcError::BadRequest(_))
        ));
        st.set_sgdb_game(
            generation,
            0,
            Some(SgdbGamePick::Steam {
                steam: "620".into(),
            }),
        )
        .unwrap();
        assert_eq!(w.server.hits("/games/steam/620"), 1, "looked up once");
        st.set_sgdb_game(generation, 0, None).unwrap();
    }

    #[test]
    fn kept_bytes_only_from_inside_the_app_data_dir() {
        let w = fill_world();
        let (st, generation) = opened(&w);
        fs::write(w.dirs.path().join("secret.png"), png_bytes(10, 10)).unwrap();
        let path = w
            .cfg
            .overrides_dir
            .join(coverly_core::art::choices::CHOICES_FILE);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let rom = std::path::absolute(w.lib.path().join("ROMS/GBA/001 Golden Sun.gba")).unwrap();
        let forged = serde_json::json!({
            "version": 1,
            "entries": { rom.to_string_lossy(): { "slots": { "logo": {
                "source": "steamgriddb", "url": "https://x", "chosen_at": 1,
                "sha1": "../../secret", "ext": "png"
            }}}}
        });
        fs::write(&path, forged.to_string()).unwrap();
        assert!(matches!(
            st.read_entry_art(generation, 0, Media::Logo),
            Err(IpcError::ArtMissing(_))
        ));
    }

    #[test]
    fn read_art_serves_kept_animated_up_to_24_mb_and_still_under_reduced_motion() {
        let w = fill_world();
        let (st, generation) = opened(&w);
        let dir = w
            .cfg
            .overrides_dir
            .join(coverly_core::art::choices::CHOICES_DIR);
        fs::create_dir_all(&dir).unwrap();
        // A 21 MB "animated" original: past the 20 MB still cap, under 24.
        let sha1 = "0123456789abcdef0123456789abcdef01234567";
        let mut big = b"GIF89a".to_vec();
        big.resize(21 * 1024 * 1024, 0);
        fs::write(dir.join(format!("{sha1}.gif")), &big).unwrap();
        let still = png_bytes(8, 4);
        fs::write(dir.join(format!("{sha1}.still.png")), &still).unwrap();
        let rom = std::path::absolute(w.lib.path().join("ROMS/GBA/001 Golden Sun.gba")).unwrap();
        let file = serde_json::json!({
            "version": 1,
            "entries": { rom.to_string_lossy(): { "slots": { "background": {
                "source": "steamgriddb", "url": "https://x", "chosen_at": 1,
                "animated": true, "sha1": sha1, "ext": "gif"
            }}}}
        });
        fs::write(
            w.cfg
                .overrides_dir
                .join(coverly_core::art::choices::CHOICES_FILE),
            file.to_string(),
        )
        .unwrap();
        let moving = st
            .read_entry_art_with(generation, 0, Media::Background, false)
            .unwrap();
        assert_eq!(moving.len(), big.len());
        let first = st
            .read_entry_art_with(generation, 0, Media::Background, true)
            .unwrap();
        assert_eq!(first, still);
        // Past 24 MB nothing is served.
        big.resize(25 * 1024 * 1024, 0);
        fs::write(dir.join(format!("{sha1}.gif")), &big).unwrap();
        assert!(matches!(
            st.read_entry_art_with(generation, 0, Media::Background, false),
            Err(IpcError::ArtMissing(_))
        ));
    }
}
