mod common;

use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};

use coverly_core::art::resolve_art;
use coverly_core::cache::Cache;
use coverly_core::gather::{gather, select_targets, GatherOptions, Scope, TargetFilter};
use coverly_core::identify::dat::DatStore;
use coverly_core::identify::{Identifier, IdentifyOptions};
use coverly_core::image::probe_dimensions;
use coverly_core::jobs::{
    apply_plan, ApplyOptions, ArtStore, ItemErrorKind, ItemStatus, JobReport,
};
use coverly_core::net::testing::{png_bytes, HangingServer, MockResponse, MockServer};
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
use coverly_core::plan::{build_plan, Plan, PlanAction, PlanOptions};
use coverly_core::profiles::Media;
use coverly_core::progress::{Ending, NoProgress, PauseKind, ProgressEvent, ProgressSink, Tally};
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::sources::libretro::{encode_segment, LibretroConfig, LibretroSource};
use coverly_core::sources::{ArtQuery, ArtSource, Candidate, FetchHint, SourceError};
use coverly_core::systems::{System, SystemDb};
use coverly_core::write::{list_jobs, undo_last};
use tempfile::TempDir;

const GBA: &str = "Nintendo - Game Boy Advance";
const BOX: &str = "Named_Boxarts";

struct World {
    lib: TempDir,
    data: TempDir,
    cache_dir: TempDir,
    http: PoliteHttp<UreqHttp>,
    cache: Cache,
    server: MockServer,
}

fn world() -> World {
    let lib = TempDir::new().unwrap();
    let r = lib.path();
    common::mkdir(r, "anbernic");
    common::write(r, "ROMS/GBA/001 Golden Sun.gba", "golden-sun-bytes");
    common::write(r, "ROMS/GBA/002 Golden Adventure.gba", "adv");
    common::write(r, "ROMS/GBA/003 Missing Game.gba", "missing");
    common::write(r, "ROMS/GBA/004 Gldn Rsh.gba", "rush");
    let server = MockServer::start();
    server.serve_libretro_root(&[GBA]);
    server.serve_libretro_index(
        GBA,
        BOX,
        &[
            "Golden Sun (USA, Europe).png",
            "Golden Adventure (USA).png",
            "Golden Adventure (Japan).png",
            "Missing Game (USA).png",
            "Golden Rush (USA).png",
        ],
    );
    let crc = format!("{:08X}", crc32fast::hash(b"golden-sun-bytes"));
    server.serve_dat("metadat/no-intro/Nintendo - Game Boy Advance.dat",
        &format!("game (\n name \"Golden Sun (USA, Europe)\"\n rom ( name \"g.gba\" size 16 crc {crc} )\n)\n"));
    server.serve_libretro_image(
        GBA,
        BOX,
        "Golden Sun (USA, Europe).png",
        png_bytes(1000, 1400),
    );
    server.serve_libretro_image(
        GBA,
        BOX,
        "Golden Adventure (USA).png",
        b"<html>oops</html>".to_vec(),
    );
    server.serve_libretro_image(
        GBA,
        BOX,
        "Golden Adventure (Japan).png",
        png_bytes(300, 300),
    );
    server.serve_libretro_image(GBA, BOX, "Golden Rush (USA).png", png_bytes(200, 200));
    let cfg = NetConfig {
        retries: 0,
        ..NetConfig::default()
    };
    World {
        lib,
        data: TempDir::new().unwrap(),
        cache_dir: TempDir::new().unwrap(),
        http: PoliteHttp::new(UreqHttp::new(&cfg), &cfg),
        cache: Cache::in_memory().unwrap(),
        server,
    }
}

fn libretro(w: &World) -> LibretroSource<'_> {
    LibretroSource::new(
        &w.http,
        &w.cache,
        LibretroConfig {
            base: w.server.base(),
            raw_base: w.server.url("/raw"),
            ..Default::default()
        },
    )
}

fn plan(w: &World) -> Plan {
    let profile = common::profile("anbernic-stock");
    let db = SystemDb::builtin();
    let scan = scan_library(w.lib.path(), &profile, &db, &ScanOptions::default());
    let art = resolve_art(&scan, &profile, &db, &[Media::Cover]);
    let targets = select_targets(
        &art,
        &TargetFilter {
            systems: vec![],
            media: vec![Media::Cover],
            scope: Scope::Missing,
        },
    );
    let dats = DatStore::new(&w.http, &w.cache, w.server.base());
    let id = Identifier::new(&w.cache, &dats, IdentifyOptions::default());
    let src = libretro(w);
    let sources: Vec<&dyn ArtSource> = vec![&src];
    let g = gather(
        &targets,
        &db,
        &sources,
        &id,
        &w.cache,
        &GatherOptions::default(),
        &NoProgress,
        &AtomicBool::new(false),
    );
    build_plan(w.lib.path(), &profile, &db, &g, &PlanOptions::default())
}

fn apply(w: &World, plan: &Plan, opts: &ApplyOptions, cancel: bool) -> JobReport {
    let src = libretro(w);
    let sources: Vec<&dyn ArtSource> = vec![&src];
    let store = ArtStore::new(w.cache_dir.path(), &w.cache);
    apply_plan(
        plan,
        &common::profile("anbernic-stock"),
        &sources,
        &store,
        w.data.path(),
        opts,
        &NoProgress,
        &AtomicBool::new(cancel),
    )
    .unwrap()
}

fn status<'a>(r: &'a JobReport, stem: &str) -> &'a ItemStatus {
    &r.items
        .iter()
        .find(|i| i.rel_path.to_string_lossy().contains(stem))
        .unwrap()
        .status
}

fn img(w: &World, stem: &str) -> std::path::PathBuf {
    w.lib.path().join(format!("ROMS/GBA/Imgs/{stem}.png"))
}

/// A source that serves an image at the size it is written in.
struct Sized<'a> {
    inner: LibretroSource<'a>,
    asked: std::sync::Mutex<Vec<String>>,
}

impl ArtSource for Sized<'_> {
    fn id(&self) -> &str {
        self.inner.id()
    }
    fn candidates(&self, q: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        self.inner.candidates(q)
    }
    fn has_name(&self, s: &System, m: Media, n: &str) -> Result<bool, SourceError> {
        self.inner.has_name(s, m, n)
    }
    fn at_size(&self, c: &Candidate, h: &FetchHint) -> Option<Candidate> {
        Some(Candidate {
            url: format!("{}#{:?}", c.url, h.max_size),
            ..c.clone()
        })
    }
    fn fetch(&self, c: &Candidate) -> Result<Vec<u8>, SourceError> {
        self.asked.lock().unwrap().push(c.url.clone());
        Ok(png_bytes(64, 64))
    }
}

#[test]
fn a_stored_original_is_reused_and_a_small_one_is_asked_otherwise() {
    let w = world();
    let p = plan(&w);
    let chosen = p
        .items
        .iter()
        .find_map(|i| match &i.action {
            PlanAction::Auto { chosen, .. } if chosen.name.starts_with("Golden Sun") => {
                Some(chosen.url.clone())
            }
            _ => None,
        })
        .unwrap();
    let run = |keep_original: bool| {
        let cache = TempDir::new().unwrap();
        let data = TempDir::new().unwrap();
        let store = ArtStore::new(cache.path(), &w.cache);
        if keep_original {
            store.put(&chosen, &png_bytes(1000, 1400)).unwrap();
        }
        let src = Sized {
            inner: libretro(&w),
            asked: Default::default(),
        };
        let report = apply_plan(
            &p,
            &common::profile("anbernic-stock"),
            &[&src],
            &store,
            data.path(),
            &ApplyOptions::default(),
            &NoProgress,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(matches!(status(&report, "001"), ItemStatus::Filled { .. }));
        std::fs::remove_file(img(&w, "001 Golden Sun")).unwrap();
        let asked = src.asked.into_inner().unwrap();
        (
            asked.iter().filter(|u| u.starts_with(&chosen)).count(),
            asked.iter().all(|u| u.contains('#')),
            store.get(&chosen).is_some(),
        )
    };
    // The small image never takes the original's place.
    assert_eq!(run(false), (1, true, false));
    assert_eq!(run(true), (0, true, true));
}

#[test]
fn fills_resizes_and_undo_removes() {
    let w = world();
    let p = plan(&w);
    let r = apply(
        &w,
        &p,
        &ApplyOptions {
            concurrency: 1,
            ..ApplyOptions::default()
        },
        false,
    );
    assert!(
        matches!(status(&r, "001"), ItemStatus::Filled { name, .. } if name == "Golden Sun (USA, Europe)")
    );
    let (wd, ht) = probe_dimensions(&fs::read(img(&w, "001 Golden Sun")).unwrap()).unwrap();
    assert!(wd <= 250 && ht <= 360, "{wd}x{ht}");
    assert!(r.job_id.is_some());
    undo_last(w.data.path()).unwrap();
    assert!(!img(&w, "001 Golden Sun").exists());
}

#[test]
fn fill_apply_writes_tag() {
    let w = world();
    let tag = coverly_core::write::JournalTag {
        group: Some("g".into()),
        location: Some(coverly_core::write::LocationTag {
            library_id: "L".into(),
            root_id: "R".into(),
        }),
        disks: None,
        held: None,
    };
    apply(
        &w,
        &plan(&w),
        &ApplyOptions {
            concurrency: 1,
            tag: tag.clone(),
            ..ApplyOptions::default()
        },
        false,
    );
    let jobs = coverly_core::write::list_jobs(w.data.path()).unwrap();
    assert_eq!(jobs[0].group, tag.group);
    assert_eq!(jobs[0].location, tag.location);
}

#[test]
fn bad_image_falls_back_to_next_candidate() {
    let w = world();
    let r = apply(&w, &plan(&w), &ApplyOptions::default(), false);
    assert!(
        matches!(status(&r, "002"), ItemStatus::Filled { name, .. } if name == "Golden Adventure (Japan)"),
        "{:?}",
        status(&r, "002")
    );
}

#[test]
fn missing_images_on_both_hosts_are_no_art() {
    let w = world();
    let r = apply(&w, &plan(&w), &ApplyOptions::default(), false);
    assert!(matches!(
        status(&r, "003"),
        ItemStatus::Failed {
            kind: ItemErrorKind::NoArt,
            ..
        }
    ));
    assert_eq!(r.no_art, 1);
}

#[test]
fn review_items_are_skipped_with_auto_only() {
    let w = world();
    let r = apply(
        &w,
        &plan(&w),
        &ApplyOptions {
            include_review: false,
            ..ApplyOptions::default()
        },
        false,
    );
    assert_eq!(status(&r, "004"), &ItemStatus::SkippedReview);
    assert!(!img(&w, "004 Gldn Rsh").exists());
}

#[test]
fn target_created_after_planning_is_skipped() {
    let w = world();
    let p = plan(&w);
    common::write(w.lib.path(), "ROMS/GBA/Imgs/001 Golden Sun.png", "user art");
    let r = apply(&w, &p, &ApplyOptions::default(), false);
    assert_eq!(status(&r, "001"), &ItemStatus::SkippedExists);
    assert_eq!((r.existing, r.skipped), (1, 0));
    assert_eq!(
        fs::read_to_string(img(&w, "001 Golden Sun")).unwrap(),
        "user art"
    );
}

#[test]
fn rate_limit_pauses_and_journal_allows_undo() {
    let w = world();
    let p = plan(&w);
    w.server.mock(
        "/Nintendo%20-%20Game%20Boy%20Advance/Named_Boxarts/Golden%20Adventure%20(USA).png",
        MockResponse::status(429).header("Retry-After", "0"),
    );
    let r = apply(
        &w,
        &p,
        &ApplyOptions {
            concurrency: 1,
            ..ApplyOptions::default()
        },
        false,
    );
    assert!(r.paused.is_some());
    assert!(matches!(status(&r, "001"), ItemStatus::Filled { .. }));
    assert_eq!(status(&r, "004"), &ItemStatus::NotAttempted);
    undo_last(w.data.path()).unwrap();
    assert!(!img(&w, "001 Golden Sun").exists());
}

#[test]
fn going_offline_pauses_the_job() {
    let w = world();
    let mut p = plan(&w);
    for item in &mut p.items {
        if let PlanAction::Auto {
            chosen,
            alternatives,
            ..
        }
        | PlanAction::Review {
            chosen,
            alternatives,
            ..
        } = &mut item.action
        {
            for c in std::iter::once(chosen).chain(alternatives.iter_mut()) {
                c.url = "http://127.0.0.1:9/gone.png".into();
                c.fallback_url = None;
            }
        }
    }
    let r = apply(
        &w,
        &p,
        &ApplyOptions {
            concurrency: 1,
            ..ApplyOptions::default()
        },
        false,
    );
    assert!(
        r.paused.as_deref().unwrap_or("").contains("offline"),
        "{:?}",
        r.paused
    );
    assert_eq!(r.filled, 0);
    assert!(
        r.items.iter().all(|i| !matches!(
            i.status,
            ItemStatus::Failed {
                kind: ItemErrorKind::Network,
                ..
            }
        )),
        "offline pauses instead of failing items one by one"
    );
}

#[test]
fn cancel_writes_nothing() {
    let w = world();
    let r = apply(&w, &plan(&w), &ApplyOptions::default(), true);
    assert!(r.cancelled);
    assert!(!w.lib.path().join("ROMS/GBA/Imgs").exists());
}

#[test]
fn art_store_avoids_downloading_twice() {
    let w = world();
    let p = plan(&w);
    let path =
        "/Nintendo%20-%20Game%20Boy%20Advance/Named_Boxarts/Golden%20Sun%20(USA%2C%20Europe).png";
    apply(&w, &p, &ApplyOptions::default(), false);
    undo_last(w.data.path()).unwrap();
    apply(&w, &p, &ApplyOptions::default(), false);
    assert_eq!(w.server.hits(path), 1);
    assert!(img(&w, "001 Golden Sun").exists());
}

#[test]
fn a_timeout_pauses_the_job_without_trying_every_item() {
    let w = world();
    let mut p = plan(&w);
    let hang = HangingServer::start();
    for item in &mut p.items {
        if let PlanAction::Auto {
            chosen,
            alternatives,
            ..
        }
        | PlanAction::Review {
            chosen,
            alternatives,
            ..
        } = &mut item.action
        {
            for c in std::iter::once(chosen).chain(alternatives.iter_mut()) {
                c.url = format!("{}/slow.png", hang.base());
                c.fallback_url = None;
            }
        }
    }
    let cfg = NetConfig {
        retries: 0,
        timeout: std::time::Duration::from_millis(300),
        ..NetConfig::default()
    };
    let http = PoliteHttp::new(UreqHttp::new(&cfg), &cfg);
    let src = LibretroSource::new(
        &http,
        &w.cache,
        LibretroConfig {
            base: w.server.base(),
            raw_base: w.server.url("/raw"),
            ..Default::default()
        },
    );
    let sources: Vec<&dyn ArtSource> = vec![&src];
    let store = ArtStore::new(w.cache_dir.path(), &w.cache);
    let opts = ApplyOptions {
        concurrency: 1,
        ..ApplyOptions::default()
    };
    let r = apply_plan(
        &p,
        &common::profile("anbernic-stock"),
        &sources,
        &store,
        w.data.path(),
        &opts,
        &NoProgress,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(r.paused.is_some(), "{r:?}");
    assert_eq!(hang.connections(), 1, "one timeout pauses the queue");
    assert!(r
        .items
        .iter()
        .all(|i| !matches!(i.status, ItemStatus::Failed { .. })));
}

#[test]
fn art_store_rejects_tampered_files() {
    let w = world();
    let store = ArtStore::new(w.cache_dir.path(), &w.cache);
    store
        .put("https://example.org/a.png", b"image bytes")
        .unwrap();
    assert_eq!(
        store.get("https://example.org/a.png").as_deref(),
        Some(&b"image bytes"[..])
    );
    assert_eq!(store.get("https://example.org/other.png"), None);
    for e in walk(w.cache_dir.path()) {
        fs::write(e, b"tampered").unwrap();
    }
    assert_eq!(store.get("https://example.org/a.png"), None);
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

#[cfg(unix)]
#[test]
fn read_only_volume_pauses_the_job() {
    use std::os::unix::fs::PermissionsExt;
    let w = world();
    let p = plan(&w);
    let imgs = w.lib.path().join("ROMS/GBA/Imgs");
    fs::create_dir_all(&imgs).unwrap();
    fs::set_permissions(&imgs, fs::Permissions::from_mode(0o555)).unwrap();
    let r = apply(
        &w,
        &p,
        &ApplyOptions {
            concurrency: 1,
            ..ApplyOptions::default()
        },
        false,
    );
    fs::set_permissions(&imgs, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        r.paused.as_deref().unwrap_or("").contains("read-only"),
        "{:?}",
        r.paused
    );
    assert!(
        matches!(
            status(&r, "001"),
            ItemStatus::Failed {
                kind: ItemErrorKind::WriteDenied,
                ..
            }
        ),
        "{:?}",
        status(&r, "001")
    );
    assert_eq!(status(&r, "004"), &ItemStatus::NotAttempted);
    assert_eq!(r.failed, 1);
    assert!(r.job_id.is_some());
}

#[test]
fn a_rate_limited_gather_reports_its_pause_kind() {
    let w = world();
    w.server
        .mock("/", MockResponse::status(429).header("Retry-After", "0"));
    let p = plan(&w);
    assert!(p.paused.is_some());
    assert_eq!(p.pause_kind, Some(PauseKind::RateLimit));
}

#[test]
fn a_paused_job_resumes_into_the_same_journal() {
    let w = world();
    let p = plan(&w);
    let path = "/Nintendo%20-%20Game%20Boy%20Advance/Named_Boxarts/Golden%20Adventure%20(USA).png";
    w.server
        .mock(path, MockResponse::status(429).header("Retry-After", "0"));
    let opts = ApplyOptions {
        concurrency: 1,
        ..ApplyOptions::default()
    };
    let mut r = apply(&w, &p, &opts, false);
    assert_eq!(r.pause_kind, Some(PauseKind::RateLimit));
    let todo = r.resumable_items();
    assert_eq!(todo, vec![1, 2, 3]);
    w.server
        .mock(path, MockResponse::ok(b"<html>oops</html>".to_vec()));
    let rest = p.subset(&todo);
    assert_eq!(rest.items.len(), 3);
    let again = apply(
        &w,
        &rest,
        &ApplyOptions {
            resume_job: r.job_id.clone(),
            ..opts
        },
        false,
    );
    assert_eq!(again.job_id, r.job_id);
    r.merge_resumed(&todo, again);
    assert_eq!(r.paused, None);
    assert_eq!(r.pause_kind, None);
    assert!(matches!(status(&r, "002"), ItemStatus::Filled { .. }));
    assert_eq!(r.filled, 3, "{r:?}");
    assert_eq!(list_jobs(w.data.path()).unwrap().len(), 1);
    assert_eq!(undo_last(w.data.path()).unwrap().removed.len(), 3);
}

#[test]
fn going_offline_reports_the_offline_kind() {
    let w = world();
    let mut p = plan(&w);
    for item in &mut p.items {
        if let PlanAction::Auto {
            chosen,
            alternatives,
            ..
        }
        | PlanAction::Review {
            chosen,
            alternatives,
            ..
        } = &mut item.action
        {
            for c in std::iter::once(chosen).chain(alternatives.iter_mut()) {
                c.url = "http://127.0.0.1:9/gone.png".into();
                c.fallback_url = None;
            }
        }
    }
    let r = apply(
        &w,
        &p,
        &ApplyOptions {
            concurrency: 1,
            ..ApplyOptions::default()
        },
        false,
    );
    assert_eq!(r.pause_kind, Some(PauseKind::Offline));
}

#[cfg(unix)]
#[test]
fn a_read_only_volume_reports_the_volume_kind() {
    use std::os::unix::fs::PermissionsExt;
    let w = world();
    let p = plan(&w);
    let imgs = w.lib.path().join("ROMS/GBA/Imgs");
    fs::create_dir_all(&imgs).unwrap();
    fs::set_permissions(&imgs, fs::Permissions::from_mode(0o555)).unwrap();
    let r = apply(
        &w,
        &p,
        &ApplyOptions {
            concurrency: 1,
            ..ApplyOptions::default()
        },
        false,
    );
    fs::set_permissions(&imgs, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(r.pause_kind, Some(PauseKind::Volume));
    // The item that met the read-only folder is retried on resume.
    assert!(r.resumable_items().contains(&0));
}

/// Moves the library root away (an ejected volume) and back on drop.
struct Ejected {
    root: std::path::PathBuf,
    away: std::path::PathBuf,
}

impl Ejected {
    fn new(root: &std::path::Path) -> Ejected {
        let away = root.with_extension("ejected");
        Ejected {
            root: root.to_path_buf(),
            away,
        }
    }

    fn eject(&self) {
        if self.root.exists() {
            fs::rename(&self.root, &self.away).unwrap();
        }
    }
}

impl Drop for Ejected {
    fn drop(&mut self) {
        if self.away.exists() {
            let _ = fs::rename(&self.away, &self.root);
        }
    }
}

#[test]
fn an_ejected_volume_pauses_the_job_and_every_item_stays_resumable() {
    let w = world();
    let p = plan(&w);
    let wanted: Vec<usize> = p
        .items
        .iter()
        .enumerate()
        .filter(|(_, i)| !matches!(i.action, PlanAction::None { .. }))
        .map(|(n, _)| n)
        .collect();
    let ejected = Ejected::new(w.lib.path());
    ejected.eject();
    let r = apply(
        &w,
        &p,
        &ApplyOptions {
            concurrency: 1,
            ..ApplyOptions::default()
        },
        false,
    );
    drop(ejected);
    assert_eq!(r.pause_kind, Some(PauseKind::Volume), "{r:?}");
    assert!(r.paused.as_deref().unwrap_or("").contains("gone"), "{r:?}");
    assert_eq!(r.failed, 0, "{r:?}");
    assert_eq!(r.resumable_items(), wanted);
}

/// Ejects the library volume while the first download is in flight.
struct EjectOnFetch<'a> {
    inner: LibretroSource<'a>,
    ejected: &'a Ejected,
}

impl ArtSource for EjectOnFetch<'_> {
    fn id(&self) -> &str {
        self.inner.id()
    }
    fn candidates(
        &self,
        q: &coverly_core::sources::ArtQuery,
    ) -> Result<Vec<coverly_core::sources::Candidate>, coverly_core::sources::SourceError> {
        self.inner.candidates(q)
    }
    fn has_name(
        &self,
        system: &coverly_core::systems::System,
        media: Media,
        name: &str,
    ) -> Result<bool, coverly_core::sources::SourceError> {
        self.inner.has_name(system, media, name)
    }
    fn fetch(
        &self,
        c: &coverly_core::sources::Candidate,
    ) -> Result<Vec<u8>, coverly_core::sources::SourceError> {
        let bytes = self.inner.fetch(c);
        self.ejected.eject();
        bytes
    }
}

#[test]
fn a_volume_ejected_mid_write_pauses_and_the_item_is_resumable() {
    let w = world();
    let p = plan(&w);
    let ejected = Ejected::new(w.lib.path());
    let src = EjectOnFetch {
        inner: libretro(&w),
        ejected: &ejected,
    };
    let sources: Vec<&dyn ArtSource> = vec![&src];
    let store = ArtStore::new(w.cache_dir.path(), &w.cache);
    let r = apply_plan(
        &p,
        &common::profile("anbernic-stock"),
        &sources,
        &store,
        w.data.path(),
        &ApplyOptions {
            concurrency: 1,
            ..ApplyOptions::default()
        },
        &NoProgress,
        &AtomicBool::new(false),
    )
    .unwrap();
    drop(ejected);
    assert_eq!(r.pause_kind, Some(PauseKind::Volume), "{r:?}");
    assert!(
        matches!(
            status(&r, "001"),
            ItemStatus::Failed {
                kind: ItemErrorKind::VolumeGone,
                ..
            }
        ),
        "{:?}",
        status(&r, "001")
    );
    assert!(r.resumable_items().contains(&0), "{r:?}");
    assert_eq!(status(&r, "004"), &ItemStatus::NotAttempted);
}

#[test]
fn a_one_shot_apply_that_writes_nothing_leaves_no_job() {
    let w = world();
    let p = plan(&w);
    let missing = p.subset(&[2]);
    let one_shot = ApplyOptions {
        concurrency: 1,
        discard_empty: true,
        ..ApplyOptions::default()
    };
    let r = apply(&w, &missing, &one_shot, false);
    assert!(
        matches!(status(&r, "003"), ItemStatus::Failed { .. }),
        "{r:?}"
    );
    assert_eq!(r.job_id, None);
    assert!(list_jobs(w.data.path()).unwrap().is_empty());

    let path = format!(
        "/{}/{BOX}/{}",
        encode_segment(GBA),
        encode_segment("Golden Sun (USA, Europe).png")
    );
    w.server
        .mock(&path, MockResponse::status(429).header("Retry-After", "0"));
    let r = apply(&w, &p.subset(&[0]), &one_shot, false);
    assert_eq!(r.pause_kind, Some(PauseKind::RateLimit), "{r:?}");
    assert_eq!(r.job_id, None);
    assert!(list_jobs(w.data.path()).unwrap().is_empty());

    // A fill job keeps its journal (it may resume into it).
    let r = apply(
        &w,
        &missing,
        &ApplyOptions {
            concurrency: 1,
            ..ApplyOptions::default()
        },
        false,
    );
    assert!(r.job_id.is_some());
    assert_eq!(list_jobs(w.data.path()).unwrap().len(), 1);
}

// ── The app told us the drive left (A.2 D56) ─────────────────────────

fn wanted_items(p: &Plan) -> Vec<usize> {
    p.items
        .iter()
        .enumerate()
        .filter(|(_, i)| !matches!(i.action, PlanAction::None { .. }))
        .map(|(n, _)| n)
        .collect()
}

#[test]
fn volume_lost_pauses_before_any_write() {
    let w = world();
    let p = plan(&w);
    let flag = std::sync::Arc::new(AtomicBool::new(true));
    let r = apply(
        &w,
        &p,
        &ApplyOptions {
            volume_lost: Some(flag),
            ..ApplyOptions::default()
        },
        false,
    );
    assert_eq!(r.pause_kind, Some(PauseKind::Volume), "{r:?}");
    assert!(
        r.paused.as_deref().unwrap_or("").contains("disconnected"),
        "{r:?}"
    );
    assert_eq!(r.resumable_items(), wanted_items(&p));
    assert!(!img(&w, "001 Golden Sun").exists());
    // The journal is there to resume into, with nothing written yet.
    let jobs = list_jobs(w.data.path()).unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(Some(jobs[0].job.clone()), r.job_id);
    assert_eq!(jobs[0].entries, 0, "{jobs:?}");
}

/// Sets the flag when the second apply item begins.
struct LoseOnSecond(std::sync::Arc<AtomicBool>);

impl coverly_core::progress::ProgressSink for LoseOnSecond {
    fn event(&self, e: coverly_core::progress::ProgressEvent) {
        if let coverly_core::progress::ProgressEvent::Item { done: 1, .. } = e {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

#[test]
fn volume_lost_set_mid_run_stops_after_current_item() {
    let w = world();
    let p = plan(&w);
    let flag = std::sync::Arc::new(AtomicBool::new(false));
    let src = libretro(&w);
    let sources: Vec<&dyn ArtSource> = vec![&src];
    let store = ArtStore::new(w.cache_dir.path(), &w.cache);
    let r = apply_plan(
        &p,
        &common::profile("anbernic-stock"),
        &sources,
        &store,
        w.data.path(),
        &ApplyOptions {
            concurrency: 1,
            volume_lost: Some(flag.clone()),
            ..ApplyOptions::default()
        },
        &LoseOnSecond(flag),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(r.pause_kind, Some(PauseKind::Volume), "{r:?}");
    let wanted = wanted_items(&p);
    let attempted = wanted.len() - r.resumable_items().len();
    assert_eq!(attempted, 1, "{r:?}");
    assert_eq!(r.resumable_items(), wanted[1..].to_vec());
}

/// Cancels the job while its first image is on its way.
struct CancelOnFetch<'a> {
    inner: LibretroSource<'a>,
    cancel: &'a AtomicBool,
}

impl ArtSource for CancelOnFetch<'_> {
    fn id(&self) -> &str {
        self.inner.id()
    }
    fn candidates(&self, q: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        self.inner.candidates(q)
    }
    fn has_name(&self, s: &System, m: Media, n: &str) -> Result<bool, SourceError> {
        self.inner.has_name(s, m, n)
    }
    fn fetch(&self, c: &Candidate) -> Result<Vec<u8>, SourceError> {
        let bytes = self.inner.fetch(c);
        self.cancel.store(true, Ordering::SeqCst);
        bytes
    }
}

#[test]
fn an_image_that_arrives_after_the_cancel_is_not_written() {
    let w = world();
    let p = plan(&w);
    let cancel = AtomicBool::new(false);
    let src = CancelOnFetch {
        inner: libretro(&w),
        cancel: &cancel,
    };
    let store = ArtStore::new(w.cache_dir.path(), &w.cache);
    let r = apply_plan(
        &p,
        &common::profile("anbernic-stock"),
        &[&src],
        &store,
        w.data.path(),
        &ApplyOptions {
            concurrency: 1,
            ..ApplyOptions::default()
        },
        &NoProgress,
        &cancel,
    )
    .unwrap();
    assert!(r.cancelled);
    assert_eq!((r.filled, r.replaced, r.failed), (0, 0, 0), "{r:?}");
    assert!(!w.lib.path().join("ROMS/GBA/Imgs").exists());
}

/// What each image came to, as it was told.
#[derive(Default)]
struct Told(std::sync::Mutex<Vec<(usize, Ending)>>);

impl ProgressSink for Told {
    fn event(&self, e: ProgressEvent) {
        if let ProgressEvent::Ended { done, ending, .. } = e {
            self.0.lock().unwrap().push((done, ending));
        }
    }
}

fn apply_telling(
    w: &World,
    p: &Plan,
    opts: &ApplyOptions,
    stop: bool,
) -> (JobReport, Vec<(usize, Ending)>) {
    let src = libretro(w);
    let sources: Vec<&dyn ArtSource> = vec![&src];
    let store = ArtStore::new(w.cache_dir.path(), &w.cache);
    let told = Told::default();
    let r = apply_plan(
        p,
        &common::profile("anbernic-stock"),
        &sources,
        &store,
        w.data.path(),
        opts,
        &told,
        &AtomicBool::new(stop),
    )
    .unwrap();
    (r, told.0.into_inner().unwrap())
}

#[test]
fn each_image_tells_what_it_came_to_once_it_is_over() {
    let w = world();
    let p = plan(&w);
    let (r, mut told) = apply_telling(&w, &p, &ApplyOptions::default(), false);
    told.sort_by_key(|t| t.0);
    let n = wanted_items(&p).len();
    assert_eq!(
        told.iter().map(|t| t.0).collect::<Vec<_>>(),
        (1..=n).collect::<Vec<_>>()
    );
    let mut tally = Tally::default();
    told.iter().for_each(|t| tally.count(t.1));
    assert!(r.filled > 0 && r.no_art > 0, "both kinds: {r:?}");
    assert_eq!(
        (tally.filled, tally.replaced, tally.failed, tally.no_art),
        (r.filled, r.replaced, r.failed, r.no_art)
    );
}

#[test]
fn an_image_that_was_not_tried_tells_nothing() {
    let w = world();
    let p = plan(&w);
    let lost = ApplyOptions {
        volume_lost: Some(std::sync::Arc::new(AtomicBool::new(true))),
        ..ApplyOptions::default()
    };
    assert!(apply_telling(&w, &p, &lost, false).1.is_empty());
    assert!(apply_telling(&w, &p, &ApplyOptions::default(), true)
        .1
        .is_empty());
}

/// It is tried again when the job goes on, so it did not come to an end.
#[cfg(unix)]
#[test]
fn an_image_that_pauses_the_job_is_not_told_as_failed() {
    use std::os::unix::fs::PermissionsExt;
    let w = world();
    let p = plan(&w);
    let imgs = w.lib.path().join("ROMS/GBA/Imgs");
    fs::create_dir_all(&imgs).unwrap();
    fs::set_permissions(&imgs, fs::Permissions::from_mode(0o555)).unwrap();
    let opts = ApplyOptions {
        concurrency: 1,
        ..ApplyOptions::default()
    };
    let (r, told) = apply_telling(&w, &p, &opts, false);
    fs::set_permissions(&imgs, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!((r.failed, r.resumable_items().is_empty()), (1, false));
    assert_eq!(told, []);
}
