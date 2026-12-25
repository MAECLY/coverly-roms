mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use coverly_core::art::resolve_art;
use coverly_core::cache::Cache;
use coverly_core::credentials::SourceKeys;
use coverly_core::fill::{
    remove_art, remove_art_and, write_local_image, ArtError, Endpoints, FillEnv, FillSettings,
    ManualOptions, RomRef,
};
use coverly_core::image::probe_dimensions;
use coverly_core::jobs::{ApplyOptions, ItemStatus};
use coverly_core::net::testing::{png_bytes, MockServer};
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
use coverly_core::plan::{Decision, NoneReason, Plan, PlanAction};
use coverly_core::profiles::Media;
use coverly_core::progress::NoProgress;
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::systems::SystemDb;
use coverly_core::write::{list_jobs, undo_last, RemoveOutcome, WriteError, WriteOutcome};
use tempfile::TempDir;

const GBA: &str = "Nintendo - Game Boy Advance";
const BOX: &str = "Named_Boxarts";
const SUN: &str = "Golden Sun";
const RUSH: &str = "Gldn Rsh";

struct World {
    lib: TempDir,
    cache_dir: TempDir,
    data: TempDir,
    server: MockServer,
    http: PoliteHttp<UreqHttp>,
    cache: Cache,
    endpoints: Endpoints,
    keys: SourceKeys,
}

fn world() -> World {
    let lib = TempDir::new().unwrap();
    let r = lib.path();
    common::mkdir(r, "anbernic");
    common::write(r, &format!("ROMS/GBA/{SUN}.gba"), "golden-sun-bytes");
    common::write(r, &format!("ROMS/GBA/{RUSH}.gba"), "rush");
    let server = MockServer::start();
    server.serve_libretro_root(&[GBA]);
    server.serve_libretro_index(
        GBA,
        BOX,
        &[
            "Golden Sun (USA, Europe).png",
            "Golden Sun (Japan).png",
            "Golden Rush (USA).png",
        ],
    );
    server.serve_libretro_image(
        GBA,
        BOX,
        "Golden Sun (USA, Europe).png",
        png_bytes(1000, 1400),
    );
    server.serve_libretro_image(GBA, BOX, "Golden Sun (Japan).png", png_bytes(500, 700));
    server.serve_libretro_image(GBA, BOX, "Golden Rush (USA).png", png_bytes(200, 200));
    let cfg = NetConfig {
        retries: 0,
        ..NetConfig::default()
    };
    World {
        endpoints: Endpoints {
            libretro: server.base(),
            libretro_raw: server.url("/raw"),
            database: server.base(),
            gametdb: server.base(),
            gametdb_art: server.base(),
            wikidata: server.base(),
            wikidata_sparql: server.base(),
            x360db: server.base(),
            ..Endpoints::default()
        },
        http: PoliteHttp::new(UreqHttp::new(&cfg), &cfg),
        cache: Cache::in_memory().unwrap(),
        lib,
        cache_dir: TempDir::new().unwrap(),
        data: TempDir::new().unwrap(),
        server,
        keys: SourceKeys::default(),
    }
}

impl World {
    fn env(&self) -> FillEnv<'_> {
        FillEnv {
            cache: &self.cache,
            http: &self.http,
            endpoints: &self.endpoints,
            cache_dir: self.cache_dir.path(),
            data_dir: self.data.path(),
            keys: &self.keys,
        }
    }

    fn plan(&self) -> Plan {
        let profile = common::profile("anbernic-stock");
        let db = SystemDb::builtin();
        let scan = scan_library(self.lib.path(), &profile, &db, &ScanOptions::default());
        let art = resolve_art(&scan, &profile, &db, &[Media::Cover]);
        self.env().plan(
            self.lib.path(),
            &profile,
            &db,
            &art,
            &FillSettings::default(),
            &NoProgress,
            &AtomicBool::new(false),
        )
    }

    fn img(&self, stem: &str) -> PathBuf {
        self.lib.path().join(format!("ROMS/GBA/Imgs/{stem}.png"))
    }
}

/// A ROM for manual writes on a profile without a gamelist.
fn no_rom() -> RomRef<'static> {
    RomRef {
        system_id: "gba",
        folder: "GBA",
        system_dir: Path::new(""),
        rel_path: Path::new(""),
        stem: "",
    }
}

fn at(plan: &Plan, stem: &str) -> usize {
    plan.items.iter().position(|i| i.stem == stem).unwrap()
}

#[test]
fn plan_is_a_dry_run_with_auto_and_review_items() {
    let w = world();
    let p = w.plan();
    assert!(matches!(
        p.items[at(&p, SUN)].action,
        PlanAction::Auto { .. }
    ));
    assert!(matches!(
        p.items[at(&p, RUSH)].action,
        PlanAction::Review { .. }
    ));
    assert!(!w.lib.path().join("ROMS/GBA/Imgs").exists());
}

#[test]
fn decisions_turn_items_into_auto_or_skipped() {
    let w = world();
    let mut p = w.plan();
    let (sun, rush) = (at(&p, SUN), at(&p, RUSH));
    p.decide(&BTreeMap::from([
        (rush, Decision::Accept),
        (sun, Decision::Pick { candidate: 1 }),
    ]));
    assert!(matches!(p.items[rush].action, PlanAction::Auto { .. }));
    let PlanAction::Auto {
        chosen,
        alternatives,
        ..
    } = &p.items[sun].action
    else {
        panic!("{:?}", p.items[sun].action)
    };
    assert_eq!(chosen.name, "Golden Sun (Japan)");
    assert!(
        alternatives.is_empty(),
        "a picked image never falls back to another"
    );
    assert_eq!(p.totals.auto, 2);

    let mut skipped = w.plan();
    skipped.decide(&BTreeMap::from([
        (rush, Decision::Skip),
        (99, Decision::Accept),
    ]));
    assert!(matches!(
        skipped.items[rush].action,
        PlanAction::None {
            reason: NoneReason::Skipped
        }
    ));
    assert_eq!(skipped.totals.none, 1);
}

#[test]
fn apply_writes_the_picked_candidate() {
    let w = world();
    let mut p = w.plan();
    let (sun, rush) = (at(&p, SUN), at(&p, RUSH));
    p.decide(&BTreeMap::from([
        (sun, Decision::Pick { candidate: 1 }),
        (rush, Decision::Skip),
    ]));
    let r = w
        .env()
        .apply(
            &p,
            &common::profile("anbernic-stock"),
            &ApplyOptions {
                include_review: false,
                ..ApplyOptions::default()
            },
            &NoProgress,
            &AtomicBool::new(false),
        )
        .unwrap();
    assert!(
        matches!(&r.items[sun].status, ItemStatus::Filled { name, .. } if name == "Golden Sun (Japan)")
    );
    assert_eq!(r.items[rush].status, ItemStatus::SkippedNoMatch);
    let (wd, ht) = probe_dimensions(&fs::read(w.img(SUN)).unwrap()).unwrap();
    assert!(wd <= 250 && ht <= 360, "{wd}x{ht}");
}

#[test]
fn candidate_image_is_re_encoded_for_the_slot_and_downloaded_once() {
    let w = world();
    let p = w.plan();
    let PlanAction::Auto { chosen, .. } = &p.items[at(&p, SUN)].action else {
        panic!()
    };
    let profile = common::profile("anbernic-stock");
    let img = w
        .env()
        .candidate_image(&profile, chosen, &ManualOptions::default())
        .unwrap();
    assert!(img.width <= 250 && img.height <= 360);
    assert_eq!(&img.bytes[..8], b"\x89PNG\r\n\x1a\n");
    w.env()
        .candidate_image(&profile, chosen, &ManualOptions::default())
        .unwrap();
    assert_eq!(
        w.server.hits(
            "/Nintendo%20-%20Game%20Boy%20Advance/Named_Boxarts/Golden%20Sun%20(USA%2C%20Europe).png"
        ),
        1
    );
}

#[test]
fn a_local_image_is_re_encoded_backed_up_and_undoable() {
    let w = world();
    let target = w.img(SUN);
    common::write(w.lib.path(), &format!("ROMS/GBA/Imgs/{SUN}.png"), "old art");
    let (job, outcome) = write_local_image(
        w.lib.path(),
        &common::profile("anbernic-stock"),
        &no_rom(),
        Media::Cover,
        &target,
        &png_bytes(800, 800),
        w.data.path(),
        &ManualOptions::default(),
    )
    .unwrap();
    assert!(job.is_some());
    assert!(
        matches!(outcome, WriteOutcome::Replaced { .. }),
        "{outcome:?}"
    );
    let (wd, ht) = probe_dimensions(&fs::read(&target).unwrap()).unwrap();
    assert!(wd <= 250 && ht <= 360);
    undo_last(w.data.path()).unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "old art");
}

#[test]
fn a_local_file_that_is_not_an_image_is_refused_before_writing() {
    let w = world();
    let target = w.img(SUN);
    let r = write_local_image(
        w.lib.path(),
        &common::profile("anbernic-stock"),
        &no_rom(),
        Media::Cover,
        &target,
        b"<html>not an image</html>",
        w.data.path(),
        &ManualOptions::default(),
    );
    assert!(matches!(r, Err(ArtError::Image(_))), "{r:?}");
    assert!(!target.exists());
    assert!(matches!(
        write_local_image(
            w.lib.path(),
            &common::profile("anbernic-stock"),
            &no_rom(),
            Media::Screenshot,
            &target,
            &png_bytes(10, 10),
            w.data.path(),
            &ManualOptions::default(),
        ),
        Err(ArtError::NoSlot)
    ));
}

#[test]
fn removed_art_is_backed_up_and_undo_brings_it_back() {
    let w = world();
    let target = w.img(SUN);
    common::write(w.lib.path(), &format!("ROMS/GBA/Imgs/{SUN}.png"), "old art");
    let (_, out) = remove_art(
        w.lib.path(),
        &target,
        w.data.path(),
        &ManualOptions::default(),
    )
    .unwrap();
    assert!(matches!(out, RemoveOutcome::Removed { .. }));
    assert!(!target.exists());
    undo_last(w.data.path()).unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "old art");
}

/// A manual write that wrote `target` (job of its own), for the tests below.
fn real_job(w: &World, target: &std::path::Path) -> String {
    let (job, outcome) = write_local_image(
        w.lib.path(),
        &common::profile("anbernic-stock"),
        &no_rom(),
        Media::Cover,
        target,
        &png_bytes(100, 100),
        w.data.path(),
        &ManualOptions::default(),
    )
    .unwrap();
    assert!(
        matches!(outcome, WriteOutcome::Created { .. }),
        "{outcome:?}"
    );
    job.unwrap()
}

fn job_ids(w: &World) -> Vec<String> {
    list_jobs(w.data.path())
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect()
}

#[test]
fn refused_or_no_op_manual_writes_leave_no_job_behind() {
    let w = world();
    let target = w.img(SUN);
    let job = real_job(&w, &target);
    let local = |t: &std::path::Path| {
        write_local_image(
            w.lib.path(),
            &common::profile("anbernic-stock"),
            &no_rom(),
            Media::Cover,
            t,
            &png_bytes(100, 100),
            w.data.path(),
            &ManualOptions::default(),
        )
    };
    let outside = w.data.path().join("evil.png");
    assert!(matches!(
        local(&outside),
        Err(ArtError::Write(WriteError::OutsideRoot(_)))
    ));
    assert!(matches!(
        local(&w.img("a?b")),
        Err(ArtError::Write(WriteError::NameInvalid(_)))
    ));
    // A folder in the way is never replaced: nothing written.
    let folder = w.img(RUSH);
    fs::create_dir_all(&folder).unwrap();
    assert!(matches!(
        local(&folder),
        Ok((None, WriteOutcome::SkippedExists { .. }))
    ));
    assert!(matches!(
        remove_art(
            w.lib.path(),
            &folder,
            w.data.path(),
            &ManualOptions::default()
        ),
        Err(WriteError::NotAFile(_))
    ));
    assert!(matches!(
        remove_art(
            w.lib.path(),
            &w.img("Nothing Here"),
            w.data.path(),
            &ManualOptions::default()
        ),
        Ok((None, RemoveOutcome::Missing))
    ));
    assert!(matches!(
        remove_art(
            w.lib.path(),
            &outside,
            w.data.path(),
            &ManualOptions::default()
        ),
        Err(WriteError::OutsideRoot(_))
    ));
    assert_eq!(job_ids(&w), std::slice::from_ref(&job));

    // Undo reverts the real job, not a phantom one.
    assert_eq!(undo_last(w.data.path()).unwrap().job, job);
    assert!(!target.exists());
}

#[test]
fn failed_manual_writes_never_prune_a_real_job() {
    let w = world();
    let job = real_job(&w, &w.img(SUN));
    for _ in 0..(coverly_core::fill::KEEP_JOBS + 2) {
        let _ = remove_art(
            w.lib.path(),
            &w.img("Nothing Here"),
            w.data.path(),
            &ManualOptions::default(),
        );
        let _ = remove_art(
            w.lib.path(),
            &w.data.path().join("x.png"),
            w.data.path(),
            &ManualOptions::default(),
        );
    }
    assert_eq!(job_ids(&w), [job]);
}

#[cfg(unix)]
#[test]
fn a_read_only_art_folder_leaves_no_job_and_no_backup() {
    use std::os::unix::fs::PermissionsExt;
    let w = world();
    let job = real_job(&w, &w.img(SUN));
    let imgs = w.lib.path().join("ROMS/GBA/Imgs");
    fs::set_permissions(&imgs, fs::Permissions::from_mode(0o555)).unwrap();
    let new = write_local_image(
        w.lib.path(),
        &common::profile("anbernic-stock"),
        &no_rom(),
        Media::Cover,
        &w.img(RUSH),
        &png_bytes(100, 100),
        w.data.path(),
        &ManualOptions::default(),
    );
    // Replacing backs the old art up before the write is refused.
    let replace = write_local_image(
        w.lib.path(),
        &common::profile("anbernic-stock"),
        &no_rom(),
        Media::Cover,
        &w.img(SUN),
        &png_bytes(120, 120),
        w.data.path(),
        &ManualOptions::default(),
    );
    let removed = remove_art(
        w.lib.path(),
        &w.img(SUN),
        w.data.path(),
        &ManualOptions::default(),
    );
    fs::set_permissions(&imgs, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        matches!(new, Err(ArtError::Write(WriteError::Denied(_)))),
        "{new:?}"
    );
    assert!(
        matches!(replace, Err(ArtError::Write(WriteError::Denied(_)))),
        "{replace:?}"
    );
    assert!(matches!(removed, Err(WriteError::Denied(_))), "{removed:?}");
    assert!(w.img(SUN).exists());
    assert_eq!(job_ids(&w), [job]);
    let backups: Vec<_> = fs::read_dir(w.data.path().join("backups"))
        .map(|r| r.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default();
    assert!(backups.is_empty(), "{backups:?}");
}

#[test]
fn a_cancel_is_marked_in_the_report_but_not_in_the_plan() {
    let w = world();
    let profile = common::profile("anbernic-stock");
    let db = SystemDb::builtin();
    let scan = scan_library(w.lib.path(), &profile, &db, &ScanOptions::default());
    let art = resolve_art(&scan, &profile, &db, &[Media::Cover]);
    let cancel = AtomicBool::new(true);
    let p = w.env().plan(
        w.lib.path(),
        &profile,
        &db,
        &art,
        &FillSettings::default(),
        &NoProgress,
        &cancel,
    );
    // The caller tells a cancel apart by its own flag (FillEnv::plan doc).
    assert_eq!(p.paused, None);
    assert!(p.items.is_empty());

    let full = w.plan();
    let r = w
        .env()
        .apply(
            &full,
            &profile,
            &ApplyOptions::default(),
            &NoProgress,
            &cancel,
        )
        .unwrap();
    assert_eq!(r.paused, None);
    assert!(r.cancelled);
    assert!(r.items.iter().all(|i| i.status == ItemStatus::NotAttempted));
    assert!(!w.lib.path().join("ROMS/GBA/Imgs").exists());
}

#[test]
fn thresholds_and_fuzzy_from_settings_reach_the_plan() {
    let w = world();
    let profile = common::profile("anbernic-stock");
    let db = SystemDb::builtin();
    let scan = scan_library(w.lib.path(), &profile, &db, &ScanOptions::default());
    let art = resolve_art(&scan, &profile, &db, &[Media::Cover]);
    let mut s = coverly_core::settings::Settings::default();
    s.matching.auto_threshold = 1.0;
    s.matching.fuzzy = false;
    s.art.media = vec![Media::Cover];
    let plan = w.env().plan(
        w.lib.path(),
        &profile,
        &db,
        &art,
        &s.fill_settings(),
        &NoProgress,
        &AtomicBool::new(false),
    );
    let sun = &plan.items[at(&plan, SUN)];
    assert!(
        matches!(sun.action, PlanAction::Review { .. }),
        "a title match (0.95) is below an auto threshold of 1.0: {:?}",
        sun.action
    );
    let rush = &plan.items[at(&plan, RUSH)];
    assert!(
        matches!(
            rush.action,
            PlanAction::None {
                reason: NoneReason::NoCandidates
            }
        ),
        "only a fuzzy match exists for `Gldn Rsh`: {:?}",
        rush.action
    );
}

#[test]
fn apply_prunes_to_the_undo_depth_and_cleans_appledouble_junk() {
    let w = world();
    let profile = common::profile("anbernic-stock");
    // Three earlier jobs.
    for i in 0..3 {
        let mut writer = coverly_core::write::Writer::begin(w.lib.path(), w.data.path()).unwrap();
        writer
            .write(
                &w.lib.path().join(format!("ROMS/GBA/Imgs/old{i}.png")),
                b"x",
                coverly_core::write::OverwritePolicy::Never,
            )
            .unwrap();
        writer.finish().unwrap();
    }
    fs::create_dir_all(w.lib.path().join("ROMS/GBA/Imgs")).unwrap();
    fs::write(
        w.lib.path().join("ROMS/GBA/Imgs/._junk.png"),
        [0x00, 0x05, 0x16, 0x07, 0, 2, 0, 0],
    )
    .unwrap();
    let plan = w.plan();
    let opts = ApplyOptions {
        keep_jobs: 2,
        clean_apple_double: true,
        include_review: false,
        ..ApplyOptions::default()
    };
    w.env()
        .apply(&plan, &profile, &opts, &NoProgress, &AtomicBool::new(false))
        .unwrap();
    assert_eq!(list_jobs(w.data.path()).unwrap().len(), 2);
    assert!(!w.lib.path().join("ROMS/GBA/Imgs/._junk.png").exists());
}

#[test]
fn a_manual_identity_makes_the_plan_use_its_name() {
    let w = world();
    let rom = w.lib.path().join(format!("ROMS/GBA/{RUSH}.gba"));
    coverly_core::identify::overrides::remember_manual(
        w.data.path(),
        &rom,
        "Golden Rush (USA)",
        "libretro",
    )
    .unwrap();
    let plan = w.plan();
    let item = &plan.items[at(&plan, RUSH)];
    assert_eq!(
        item.identity_method,
        coverly_core::identify::IdMethod::Manual
    );
    assert_eq!(item.canonical.as_deref(), Some("Golden Rush (USA)"));
    match &item.action {
        PlanAction::Auto { chosen, .. } => assert_eq!(chosen.name, "Golden Rush (USA)"),
        other => panic!("expected auto, got {other:?}"),
    }
}

#[test]
fn overrides_can_live_outside_the_job_data_dir() {
    let w = world();
    let elsewhere = tempfile::tempdir().unwrap();
    let rom = w.lib.path().join(format!("ROMS/GBA/{RUSH}.gba"));
    coverly_core::identify::overrides::remember_manual(
        elsewhere.path(),
        &rom,
        "Golden Rush (USA)",
        "libretro",
    )
    .unwrap();
    let profile = common::profile("anbernic-stock");
    let db = SystemDb::builtin();
    let scan = scan_library(w.lib.path(), &profile, &db, &ScanOptions::default());
    let art = resolve_art(&scan, &profile, &db, &[Media::Cover]);
    let plan_with = |overrides_dir: Option<std::path::PathBuf>| {
        let settings = FillSettings {
            media: vec![Media::Cover],
            overrides_dir,
            ..FillSettings::default()
        };
        w.env().plan(
            w.lib.path(),
            &profile,
            &db,
            &art,
            &settings,
            &NoProgress,
            &AtomicBool::new(false),
        )
    };
    let plan = plan_with(None);
    assert_ne!(
        plan.items[at(&plan, RUSH)].identity_method,
        coverly_core::identify::IdMethod::Manual,
        "not in the data dir"
    );
    let plan = plan_with(Some(elsewhere.path().to_path_buf()));
    assert_eq!(
        plan.items[at(&plan, RUSH)].identity_method,
        coverly_core::identify::IdMethod::Manual
    );
}

#[test]
fn search_by_title_lists_candidates_and_refuses_bad_queries() {
    let w = world();
    let db = SystemDb::builtin();
    let gba = db.get("gba").unwrap();
    let found = w
        .env()
        .search_title(gba, Media::Cover, "  golden sun ", &FillSettings::default())
        .unwrap();
    assert!(
        found.iter().any(|c| c.name == "Golden Sun (USA, Europe)"),
        "{found:?}"
    );
    assert!(found.len() <= coverly_core::fill::SEARCH_LIMIT);
    let long = "x".repeat(121);
    for bad in ["", "   ", "a\u{7}b", long.as_str()] {
        assert!(matches!(
            w.env()
                .search_title(gba, Media::Cover, bad, &FillSettings::default()),
            Err(ArtError::BadQuery)
        ));
    }
}

#[test]
fn a_manual_pick_writes_to_the_rom_name_and_undo_removes_it() {
    let w = world();
    let profile = common::profile("anbernic-stock");
    let db = SystemDb::builtin();
    let gba = db.get("gba").unwrap();
    let found = w
        .env()
        .search_title(gba, Media::Cover, "golden sun", &FillSettings::default())
        .unwrap();
    let japan = found
        .iter()
        .find(|c| c.name == "Golden Sun (Japan)")
        .expect("listed")
        .clone();
    let system_dir = w.lib.path().join("ROMS/GBA");
    let rel = std::path::PathBuf::from(format!("{RUSH}.gba"));
    let rom = coverly_core::fill::RomRef {
        system_id: "gba",
        folder: "GBA",
        system_dir: &system_dir,
        rel_path: &rel,
        stem: RUSH,
    };
    let report = w
        .env()
        .apply_candidate(
            w.lib.path(),
            &profile,
            &rom,
            Media::Cover,
            &w.img(RUSH),
            &japan,
            &ManualOptions::default(),
        )
        .unwrap();
    assert_eq!(report.filled, 1, "{report:?}");
    assert!(w.img(RUSH).exists(), "written as the ROM's own name");
    assert!(!w
        .lib
        .path()
        .join("ROMS/GBA/Imgs/Golden Sun (Japan).png")
        .exists());
    undo_last(w.data.path()).unwrap();
    assert!(!w.img(RUSH).exists());
}

#[test]
fn saved_legacy_media_never_writes_new_slots() {
    // An ES-DE card with a logo folder in the layout, libretro listing a
    // logo for the game, and saved settings that only ask for the legacy
    // three: the plan never holds a logo item.
    let lib = TempDir::new().unwrap();
    let r = lib.path();
    common::write(r, &format!("ROMs/gba/{SUN}.gba"), "golden-sun-bytes");
    let w = world();
    w.server
        .serve_libretro_index(GBA, "Named_Logos", &["Golden Sun (USA, Europe).png"]);
    let mut profile = common::profile("esde");
    profile.slots.insert(
        Media::Logo,
        coverly_core::profiles::MediaSlot {
            template: "{root}/downloaded_media/{system_id}/marquees/{rel_dir}/{stem}.png".into(),
            format: coverly_core::profiles::ImageFormat::Png,
            max_size: Media::Logo.default_box(),
            bezel_ratio: None,
        },
    );
    let settings = coverly_core::settings::Settings::default();
    let fill = FillSettings {
        sources: vec!["libretro".into()],
        ..settings.fill_settings()
    };
    assert_eq!(fill.media, Media::LEGACY.to_vec());
    let db = SystemDb::builtin();
    let scan = scan_library(r, &profile, &db, &ScanOptions::default());
    let art = resolve_art(&scan, &profile, &db, &Media::ALL);
    let plan = w.env().plan(
        r,
        &profile,
        &db,
        &art,
        &fill,
        &NoProgress,
        &AtomicBool::new(false),
    );
    assert!(!plan.items.is_empty());
    assert!(plan.items.iter().all(|i| i.media != Media::Logo));
}

// --- Art slots: pinned choices and slots the layout lacks (Task 10) ---

use coverly_core::art::choices::{ArtChoice, ArtChoices, CHOICES_FILE};
use coverly_core::gather::Scope;
use coverly_core::matching::PickReason;
use coverly_core::sources::Candidate;

fn plan_with(w: &World, media: &[Media], scope: Scope, profile_id: &str) -> Plan {
    let profile = common::profile(profile_id);
    let db = SystemDb::builtin();
    let scan = scan_library(w.lib.path(), &profile, &db, &ScanOptions::default());
    let art = resolve_art(&scan, &profile, &db, &Media::ALL);
    w.env().plan(
        w.lib.path(),
        &profile,
        &db,
        &art,
        &FillSettings {
            media: media.to_vec(),
            scope,
            ..FillSettings::default()
        },
        &NoProgress,
        &AtomicBool::new(false),
    )
}

fn sun_rom(w: &World) -> PathBuf {
    w.lib.path().join(format!("ROMS/GBA/{SUN}.gba"))
}

/// Pins the Japanese cover (not the one the plan picks) for Golden Sun.
fn pin_japan(w: &World) -> String {
    let p = w.plan();
    let item = &p.items[at(&p, SUN)];
    let PlanAction::Auto { alternatives, .. } = &item.action else {
        panic!("{:?}", item.action)
    };
    let japan = alternatives
        .iter()
        .find(|c| c.name.contains("Japan"))
        .expect("the Japanese cover is an alternative")
        .clone();
    let path = w.data.path().join(CHOICES_FILE);
    let mut c = ArtChoices::load_for_update(&path);
    c.pin(
        &sun_rom(w),
        Media::Cover,
        ArtChoice {
            source: japan.source.clone(),
            url: japan.url.clone(),
            chosen_at: 1,
            ..ArtChoice::default()
        },
    );
    c.save(&path).unwrap();
    japan.url
}

#[test]
fn pinned_choice_wins_in_scope_all() {
    let w = world();
    let url = pin_japan(&w);
    let p = plan_with(&w, &[Media::Cover], Scope::All, "anbernic-stock");
    let item = &p.items[at(&p, SUN)];
    let PlanAction::Auto {
        chosen,
        confidence,
        alternatives,
    } = &item.action
    else {
        panic!("{:?}", item.action)
    };
    assert_eq!(chosen.url, url);
    assert_eq!(*confidence, 1.0);
    assert!(alternatives.is_empty());
    assert_eq!(item.reason, Some(PickReason::User));
    // The plan writes it.
    let report = w
        .env()
        .apply(
            &p,
            &common::profile("anbernic-stock"),
            &ApplyOptions::default(),
            &NoProgress,
            &AtomicBool::new(false),
        )
        .unwrap();
    assert!(report
        .items
        .iter()
        .any(|i| matches!(&i.status, ItemStatus::Filled { name, .. } if name == SUN)));
    let (wd, _) = probe_dimensions(&fs::read(w.img(SUN)).unwrap()).unwrap();
    assert!(wd <= 250);
}

#[test]
fn pinned_choice_does_not_overwrite_in_scope_missing() {
    let w = world();
    pin_japan(&w);
    common::write(w.lib.path(), &format!("ROMS/GBA/Imgs/{SUN}.png"), "mine");
    let p = plan_with(&w, &[Media::Cover], Scope::Missing, "anbernic-stock");
    assert!(
        p.items.iter().all(|i| i.stem != SUN),
        "existing art is kept"
    );
    assert_eq!(fs::read_to_string(w.img(SUN)).unwrap(), "mine");
}

#[test]
fn kept_choice_for_a_missing_slot_writes_nothing() {
    let w = world();
    let path = w.data.path().join(CHOICES_FILE);
    let mut c = ArtChoices::default();
    c.pin(
        &sun_rom(&w),
        Media::Logo,
        ArtChoice {
            source: "libretro".into(),
            url: w.server.url("/logo.png"),
            sha1: Some("0123456789abcdef0123456789abcdef01234567".into()),
            ext: Some("png".into()),
            chosen_at: 1,
            ..ArtChoice::default()
        },
    );
    c.save(&path).unwrap();
    let before = common::tree(w.lib.path());
    let p = plan_with(
        &w,
        &[Media::Cover, Media::Logo],
        Scope::All,
        "anbernic-stock",
    );
    assert!(p.items.iter().all(|i| i.media != Media::Logo));
    w.env()
        .apply(
            &p,
            &common::profile("anbernic-stock"),
            &ApplyOptions::default(),
            &NoProgress,
            &AtomicBool::new(false),
        )
        .unwrap();
    let after = common::tree(w.lib.path());
    assert!(
        after.keys().all(|k| !k.join("/").contains("logo")),
        "{:?}",
        after.keys()
    );
    assert!(after.len() >= before.len());
}

fn logo_candidate(w: &World, thumb: Option<String>) -> Candidate {
    w.server.mock(
        "/art/logo.png",
        coverly_core::net::testing::MockResponse::ok(png_bytes(1600, 800))
            .header("Content-Type", "image/png"),
    );
    Candidate {
        source: "libretro".into(),
        media: Media::Logo,
        name: SUN.into(),
        url: w.server.url("/art/logo.png"),
        thumb_url: thumb,
        ..Candidate::default()
    }
}

#[test]
fn preview_without_a_slot_uses_the_default_box() {
    let w = world();
    let c = logo_candidate(&w, None);
    let img = w
        .env()
        .candidate_image(
            &common::profile("anbernic-stock"),
            &c,
            &ManualOptions::default(),
        )
        .unwrap();
    assert!(
        img.width <= 800 && img.height <= 400,
        "{}x{}",
        img.width,
        img.height
    );
    assert_eq!(&img.bytes[..8], b"\x89PNG\r\n\x1a\n");
    // A legacy media the layout lacks is still refused.
    let shot = Candidate {
        media: Media::Screenshot,
        ..c
    };
    assert!(matches!(
        w.env().candidate_image(
            &common::profile("anbernic-stock"),
            &shot,
            &ManualOptions::default()
        ),
        Err(ArtError::NoSlot)
    ));
}

#[test]
fn kept_profile_plan_never_creates_the_virtual_path() {
    let w = world();
    w.server
        .serve_libretro_index(GBA, "Named_Logos", &["Golden Sun (USA, Europe).png"]);
    w.server.serve_libretro_image(
        GBA,
        "Named_Logos",
        "Golden Sun (USA, Europe).png",
        png_bytes(800, 300),
    );
    let settings = coverly_core::settings::Settings::default();
    let base = common::profile("anbernic-stock");
    let kept = settings.kept_profile(&base, Media::Logo);
    assert!(kept.slots.contains_key(&Media::Logo));
    assert_eq!(
        settings.kept_profile(&base, Media::Screenshot).slots.len(),
        base.slots.len(),
        "legacy media get no virtual slot"
    );
    let before = common::tree(w.lib.path());
    let db = SystemDb::builtin();
    let scan = scan_library(w.lib.path(), &kept, &db, &ScanOptions::default());
    let art = resolve_art(&scan, &kept, &db, &[Media::Logo]);
    let p = w.env().plan(
        w.lib.path(),
        &kept,
        &db,
        &art,
        &FillSettings {
            media: vec![Media::Logo],
            ..FillSettings::default()
        },
        &NoProgress,
        &AtomicBool::new(false),
    );
    let item = p
        .items
        .iter()
        .find(|i| i.stem == SUN && i.media == Media::Logo)
        .expect("listed against the virtual slot");
    assert!(item.target.to_string_lossy().contains(".media"));
    assert!(!item.target.exists());
    assert_eq!(common::tree(w.lib.path()), before);
}

#[test]
fn thumb_falls_back_to_the_full_image() {
    let w = world();
    let c = logo_candidate(&w, Some(w.server.url("/art/missing-thumb.png")));
    let img = w.env().thumb_image(&c).unwrap();
    assert!(img.width <= 512 && img.height <= 512);
    assert_eq!(w.server.hits("/art/logo.png"), 1);
    // A working thumbnail is used instead of the full image.
    w.server.mock(
        "/art/thumb.png",
        coverly_core::net::testing::MockResponse::ok(png_bytes(64, 32))
            .header("Content-Type", "image/png"),
    );
    let c2 = Candidate {
        url: w.server.url("/art/other.png"),
        thumb_url: Some(w.server.url("/art/thumb.png")),
        ..c
    };
    let img = w.env().thumb_image(&c2).unwrap();
    assert_eq!((img.width, img.height), (64, 32));
    assert_eq!(w.server.hits("/art/other.png"), 0);
}

/// A two-frame 6×4 GIF: red, then blue.
fn animated_gif() -> Vec<u8> {
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Frame, Rgba, RgbaImage};
    let mut out = Vec::new();
    {
        let mut enc = GifEncoder::new(&mut out);
        for px in [Rgba([255, 0, 0, 255]), Rgba([0, 0, 255, 255])] {
            enc.encode_frame(Frame::from_parts(
                RgbaImage::from_pixel(6, 4, px),
                0,
                0,
                Delay::from_numer_denom_ms(100, 1),
            ))
            .unwrap();
        }
    }
    out
}

fn animated_candidate(w: &World, media: Media) -> Candidate {
    w.server.mock(
        "/art/moving.gif",
        coverly_core::net::testing::MockResponse::ok(animated_gif())
            .header("Content-Type", "image/gif"),
    );
    Candidate {
        source: "libretro".into(),
        media,
        name: SUN.into(),
        url: w.server.url("/art/moving.gif"),
        animated: true,
        ..Candidate::default()
    }
}

#[test]
fn keeping_an_animated_pick_keeps_the_original_and_a_still() {
    let w = world();
    let dir = w.data.path().join(coverly_core::art::choices::CHOICES_DIR);
    let kept = w
        .env()
        .keep_candidate(&dir, &animated_candidate(&w, Media::Background))
        .unwrap();
    assert_eq!(kept.ext.as_deref(), Some("gif"));
    assert!(kept.animated);
    let sha1 = kept.sha1.unwrap();
    assert_eq!(
        fs::read(dir.join(format!("{sha1}.gif"))).unwrap(),
        animated_gif()
    );
    assert!(dir.join(format!("{sha1}.still.png")).is_file());
}

#[test]
fn layout_gets_the_still() {
    let w = world();
    let profile = common::profile("anbernic-stock");
    let system_dir = w.lib.path().join("ROMS/GBA");
    let rel = std::path::PathBuf::from(format!("{RUSH}.gba"));
    let rom = coverly_core::fill::RomRef {
        system_id: "gba",
        folder: "GBA",
        system_dir: &system_dir,
        rel_path: &rel,
        stem: RUSH,
    };
    let c = animated_candidate(&w, Media::Cover);
    let report = w
        .env()
        .apply_candidate(
            w.lib.path(),
            &profile,
            &rom,
            Media::Cover,
            &w.img(RUSH),
            &c,
            &ManualOptions::default(),
        )
        .unwrap();
    assert_eq!(report.filled, 1, "{report:?}");
    let written = fs::read(w.img(RUSH)).unwrap();
    assert_eq!(
        image::guess_format(&written).unwrap(),
        image::ImageFormat::Png,
        "a frontend folder gets a still"
    );
    assert_eq!(
        coverly_core::art::choices::sniff_animated(&written),
        None,
        "never the animation"
    );
}

#[test]
fn the_gallery_gets_an_animated_original_as_served() {
    let w = world();
    let c = animated_candidate(&w, Media::Logo);
    // The hover preview plays: the original bytes, not a re-encoded still.
    let moving = w.env().animated_original(&c).unwrap().expect("animated");
    assert_eq!(moving, animated_gif());
    // A still candidate (or bytes that do not move) gets none.
    let still = Candidate {
        animated: false,
        ..c.clone()
    };
    assert!(w.env().animated_original(&still).unwrap().is_none());
    w.server.mock(
        "/art/flat.png",
        coverly_core::net::testing::MockResponse::ok(coverly_core::net::testing::png_bytes(8, 8))
            .header("Content-Type", "image/png"),
    );
    let flat = Candidate {
        url: w.server.url("/art/flat.png"),
        ..c
    };
    assert!(w.env().animated_original(&flat).unwrap().is_none());
}

#[test]
fn backgrounds_are_written_whole_or_cropped_to_16_9_and_logos_never_stretch() {
    // Art follow-ups, item 4: «Fondos» decides what a background slot
    // gets (the source image itself is never changed); with "keep aspect"
    // off, logos still keep theirs (D7).
    use coverly_core::image::Fit;
    let w = world();
    let profile = common::profile("esde");
    let bg = w.lib.path().join("downloaded_media/gba/fanart/Sun.png");
    let hero = png_bytes(1920, 620);
    let whole = ManualOptions {
        fit: Fit::Stretch,
        ..ManualOptions::default()
    };
    let write = |media, target: &Path, bytes: &[u8], opts: &ManualOptions| {
        write_local_image(
            w.lib.path(),
            &profile,
            &no_rom(),
            media,
            target,
            bytes,
            w.data.path(),
            opts,
        )
        .unwrap();
        probe_dimensions(&fs::read(target).unwrap()).unwrap()
    };
    assert_eq!(write(Media::Background, &bg, &hero, &whole), (1920, 620));
    let cropped = ManualOptions {
        background_fit: Fit::Crop { w: 16, h: 9 },
        ..whole
    };
    assert_eq!(write(Media::Background, &bg, &hero, &cropped), (1102, 620));
    let logo = w.lib.path().join("downloaded_media/gba/marquees/Sun.png");
    assert_eq!(
        write(Media::Logo, &logo, &png_bytes(1600, 400), &cropped),
        (800, 200)
    );
}

#[test]
fn a_background_picked_in_the_gallery_follows_the_fondos_setting() {
    // Art follow-ups, item 4: «Recortados a 16:9» applies to a background
    // chosen by hand too, and the preview shows the same crop.
    use coverly_core::image::Fit;
    let w = world();
    let profile = common::profile("esde");
    w.server.mock(
        "/art/hero.png",
        coverly_core::net::testing::MockResponse::ok(png_bytes(1920, 620))
            .header("Content-Type", "image/png"),
    );
    let hero = Candidate {
        source: "libretro".into(),
        media: Media::Background,
        name: SUN.into(),
        url: w.server.url("/art/hero.png"),
        ..Candidate::default()
    };
    let system_dir = w.lib.path().join("ROMS/GBA");
    let rel = PathBuf::from(format!("{SUN}.gba"));
    let rom = coverly_core::fill::RomRef {
        system_id: "gba",
        folder: "GBA",
        system_dir: &system_dir,
        rel_path: &rel,
        stem: SUN,
    };
    let target = w.lib.path().join("downloaded_media/gba/fanart/Sun.png");
    let apply = |opts: &ManualOptions| {
        let report = w
            .env()
            .apply_candidate(
                w.lib.path(),
                &profile,
                &rom,
                Media::Background,
                &target,
                &hero,
                opts,
            )
            .unwrap();
        assert_eq!(report.filled + report.replaced, 1, "{report:?}");
        probe_dimensions(&fs::read(&target).unwrap()).unwrap()
    };
    assert_eq!(
        apply(&ManualOptions::default()),
        (1920, 620),
        "whole by default"
    );
    let cropped = ManualOptions {
        background_fit: Fit::Crop { w: 16, h: 9 },
        ..ManualOptions::default()
    };
    assert_eq!(apply(&cropped), (1102, 620));
    let preview = w.env().candidate_image(&profile, &hero, &cropped).unwrap();
    assert_eq!(probe_dimensions(&preview.bytes).unwrap(), (1102, 620));
}

#[test]
fn a_title_search_says_that_the_source_is_down_instead_of_nothing_found() {
    let w = world();
    w.server.mock(
        "/",
        coverly_core::net::testing::MockResponse::ok(b"<html>Index of /</html>".to_vec()),
    );
    let db = SystemDb::builtin();
    let e = w
        .env()
        .search_title(
            db.get("gba").unwrap(),
            Media::Cover,
            "golden sun",
            &FillSettings::default(),
        )
        .unwrap_err();
    assert_eq!(
        e.to_string(),
        "libretro is not responding right now; try again later"
    );
}

// --- Pictures in the places of an earlier version (devices B1) ---

/// Every file of the library with its bytes.
fn tree(w: &World) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let path = e.path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                out.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(w.lib.path(), &mut out);
    out
}

/// An ES-DE card filled before ES-DE made its folder.
fn filled_before_esde(w: &World) -> (coverly_core::profiles::Profile, PathBuf, PathBuf) {
    let root = w.lib.path();
    for stem in [SUN, RUSH] {
        let art = format!("downloaded_media/gba/covers/{stem}.png");
        common::write(root, &art, "old art");
    }
    common::mkdir(root, "ES-DE/gamelists");
    let db = SystemDb::builtin();
    let p = coverly_core::profiles::fit_to_root(&common::profile("esde"), root, &db);
    let cover = format!("gba/covers/{SUN}.png");
    let old = root.join("downloaded_media").join(&cover);
    let new = root.join("ES-DE/downloaded_media").join(&cover);
    (p, old, new)
}

fn covers_plan(w: &World, p: &coverly_core::profiles::Profile, scope: Scope) -> Plan {
    let db = SystemDb::builtin();
    let scan = scan_library(w.lib.path(), p, &db, &ScanOptions::default());
    let art = resolve_art(&scan, p, &db, &[Media::Cover]);
    let settings = FillSettings {
        scope,
        ..FillSettings::default()
    };
    let cancel = AtomicBool::new(false);
    w.env()
        .plan(w.lib.path(), p, &db, &art, &settings, &NoProgress, &cancel)
}

#[test]
fn an_old_cover_is_not_downloaded_again() {
    let w = world();
    let (p, ..) = filled_before_esde(&w);
    let plan = covers_plan(&w, &p, Scope::Missing);
    assert!(plan.items.is_empty(), "{:?}", plan.items);
}

#[test]
fn replacing_an_old_cover_leaves_one() {
    let w = world();
    let (p, old, new) = filled_before_esde(&w);
    let before = tree(&w);
    let plan = covers_plan(&w, &p, Scope::All);
    assert!(plan.items[at(&plan, SUN)].replaces_existing);
    let apply = |overwrite| {
        let opts = ApplyOptions {
            overwrite,
            ..ApplyOptions::default()
        };
        let cancel = AtomicBool::new(false);
        w.env()
            .apply(&plan, &p, &opts, &NoProgress, &cancel)
            .unwrap()
    };
    // Without leave to replace, nothing is written beside it.
    apply(coverly_core::write::OverwritePolicy::Never);
    assert_eq!(tree(&w), before);
    let report = apply(coverly_core::write::OverwritePolicy::Backup);
    let sun = &report.items[at(&plan, SUN)].status;
    assert!(matches!(sun, ItemStatus::Replaced { .. }), "{sun:?}");
    assert!(new.is_file() && !old.exists());
    undo_last(w.data.path()).unwrap();
    assert_eq!(tree(&w), before);
}

#[test]
fn a_picked_image_replaces_the_old_one_and_removing_it_leaves_none() {
    let w = world();
    let (p, old, new) = filled_before_esde(&w);
    let before = tree(&w);
    let dir = w.lib.path().join("ROMS/GBA");
    let name = format!("{SUN}.gba");
    let rom = RomRef {
        system_dir: &dir,
        rel_path: Path::new(&name),
        stem: SUN,
        ..no_rom()
    };
    let opts = ManualOptions::default();
    write_local_image(
        w.lib.path(),
        &p,
        &rom,
        Media::Cover,
        &new,
        &png_bytes(80, 80),
        w.data.path(),
        &opts,
    )
    .unwrap();
    assert!(new.is_file() && !old.exists());
    undo_last(w.data.path()).unwrap();
    assert_eq!(tree(&w), before);

    common::write(
        w.lib.path(),
        &format!("ES-DE/downloaded_media/gba/covers/{SUN}.png"),
        "new",
    );
    let before = tree(&w);
    let others = rom.old_files(w.lib.path(), &p, Media::Cover);
    assert_eq!(others, std::slice::from_ref(&old));
    remove_art_and(w.lib.path(), &new, &others, w.data.path(), &opts).unwrap();
    assert!(!new.exists() && !old.exists());
    undo_last(w.data.path()).unwrap();
    assert_eq!(tree(&w), before);
}

/// ES-DE on a computer: the two folders are one, by a link.
#[cfg(unix)]
#[test]
fn a_linked_old_folder_keeps_the_new_picture() {
    let w = world();
    let root = w.lib.path();
    let old = root.join(format!("downloaded_media/gba/covers/{SUN}.png"));
    common::write(
        root,
        &format!("downloaded_media/gba/covers/{SUN}.png"),
        "old art",
    );
    common::mkdir(root, "ES-DE");
    std::os::unix::fs::symlink("../downloaded_media", root.join("ES-DE/downloaded_media")).unwrap();
    let db = SystemDb::builtin();
    let p = coverly_core::profiles::fit_to_root(&common::profile("esde"), root, &db);
    let dir = root.join("ROMS/GBA");
    let name = format!("{SUN}.gba");
    let rom = RomRef {
        system_dir: &dir,
        rel_path: Path::new(&name),
        stem: SUN,
        ..no_rom()
    };
    assert!(rom.old_files(root, &p, Media::Cover).is_empty());
    let plan = covers_plan(&w, &p, Scope::All);
    assert!(plan.items.iter().all(|i| i.old_files.is_empty()));
    let new = root.join(format!("ES-DE/downloaded_media/gba/covers/{SUN}.png"));
    let opts = ManualOptions::default();
    let png = png_bytes(80, 80);
    // The app may name the target by either path.
    for target in [&new, &old] {
        let _ = write_local_image(
            root,
            &p,
            &rom,
            Media::Cover,
            target,
            &png,
            w.data.path(),
            &opts,
        );
        assert!(old.is_file(), "{}", target.display());
    }
    assert_ne!(fs::read(&old).unwrap(), b"old art");
}
