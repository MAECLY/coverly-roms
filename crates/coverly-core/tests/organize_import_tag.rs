//! The import tag (library spec D23): set on a plan, written into the
//! journal header by apply, kept by a resume, read back for undo hooks.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use coverly_core::cache::Cache;
use coverly_core::dedupe::testing::pin_mtime;
use coverly_core::identify::sniff::fixtures as fx;
use coverly_core::library::import::resumable_job;
use coverly_core::organize::{
    apply_organize, plan_organize, ApplyEnv, ImportTag, MetaProbe, OrganizeEnv, OrganizeOptions,
    OrganizePlan, OrganizeReport, TransferMode,
};
use coverly_core::profiles::builtin_profiles;
use coverly_core::systems::SystemDb;
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::{job_for_import, job_import, Collision, JobKind, JobMeta, Writer};

struct NoCloud;

impl MetaProbe for NoCloud {
    fn cloud_only(&self, _: &Path, _: &fs::Metadata) -> bool {
        false
    }
}

fn put(root: &Path, rel: &str, bytes: &[u8], n: u64) -> PathBuf {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, bytes).unwrap();
    pin_mtime(&p, n);
    p
}

fn tag() -> ImportTag {
    ImportTag {
        library_id: "lib-1".into(),
        import_id: "imp-1".into(),
    }
}

fn plan_of(pile: &Path, target: &Path) -> OrganizePlan {
    let db = SystemDb::builtin();
    let profiles = builtin_profiles();
    let cache = Cache::in_memory().unwrap();
    let env = OrganizeEnv {
        db: &db,
        profiles: &profiles,
        cache: &cache,
        dats: None,
        probe: &NoCloud,
        online: None,
        titles: None,
        now: SystemTime::now(),
    };
    let opts = OrganizeOptions {
        layout: "anbernic-stock".into(),
        target: Some(target.to_path_buf()),
        mode: Some(TransferMode::Copy),
        offline: true,
        ..OrganizeOptions::default()
    };
    plan_organize(pile, &opts, &env, &|_| {}, &AtomicBool::new(false)).unwrap()
}

fn apply_with(plan: &OrganizePlan, data: &Path, cancel: &AtomicBool) -> OrganizeReport {
    apply_organize(
        plan,
        &ApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            overrides_dir: None,
            data_dir: data,
            progress: &|_| {},
            cancel,
            trash: &FakeTrash::unavailable("no-trash"),
            tools: Some(&[]),
        },
    )
    .unwrap()
}

#[test]
fn organize_apply_writes_tag() {
    let tmp = tempfile::tempdir().unwrap();
    let pile = tmp.path().join("pile");
    put(&pile, "Tetris (World).gb", &fx::gb_tagged(0x00, 41), 1);
    let target = tmp.path().join("lib");
    fs::create_dir_all(&target).unwrap();
    let plan = plan_of(&pile, &target);
    let data = tmp.path().join("data");
    let tag = coverly_core::write::JournalTag {
        group: Some("g".into()),
        location: Some(coverly_core::write::LocationTag {
            library_id: "L".into(),
            root_id: "R".into(),
        }),
        disks: None,
        held: None,
    };
    apply_organize(
        &plan,
        &ApplyEnv {
            volume_lost: None,
            tag: tag.clone(),
            overrides_dir: None,
            data_dir: &data,
            progress: &|_| {},
            cancel: &AtomicBool::new(false),
            trash: &FakeTrash::unavailable("no-trash"),
            tools: Some(&[]),
        },
    )
    .unwrap();
    let jobs = coverly_core::write::list_jobs(&data).unwrap();
    assert_eq!(jobs[0].group, tag.group);
    assert_eq!(jobs[0].location, tag.location);
}

#[test]
fn import_tag_reaches_journal_header() {
    let tmp = tempfile::tempdir().unwrap();
    let pile = tmp.path().join("pile");
    put(&pile, "Tetris (World).gb", &fx::gb_tagged(0x00, 41), 1);
    let target = tmp.path().join("lib");
    fs::create_dir_all(&target).unwrap();
    let mut plan = plan_of(&pile, &target);
    assert_eq!(plan.import, None);
    plan.import = Some(tag());
    let data = tmp.path().join("data");
    let report = apply_with(&plan, &data, &AtomicBool::new(false));
    let job = report.job.clone().expect("a job");
    assert_eq!(job_import(&data, &job).unwrap(), Some(tag()));
}

#[test]
fn journal_without_import_parses() {
    let tmp = tempfile::tempdir().unwrap();
    let pile = tmp.path().join("pile");
    put(&pile, "Tetris (World).gb", &fx::gb_tagged(0x00, 42), 1);
    let target = tmp.path().join("lib");
    fs::create_dir_all(&target).unwrap();
    let plan = plan_of(&pile, &target);
    // A plan saved before the field existed still loads.
    let mut json = serde_json::to_value(&plan).unwrap();
    assert!(json.get("import").is_none());
    json.as_object_mut().unwrap().remove("import");
    let back: OrganizePlan = serde_json::from_value(json).unwrap();
    assert_eq!(back.import, None);
    let data = tmp.path().join("data");
    let report = apply_with(&plan, &data, &AtomicBool::new(false));
    let job = report.job.clone().expect("a job");
    assert_eq!(job_import(&data, &job).unwrap(), None);
    let text = fs::read_to_string(data.join("jobs").join(format!("{job}.jsonl"))).unwrap();
    assert!(!text.lines().next().unwrap().contains("import"));
}

#[test]
fn resume_keeps_import_tag() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("lib");
    fs::create_dir_all(&root).unwrap();
    let data = tmp.path().join("data");
    let source = put(
        tmp.path(),
        "pile/Tetris (World).gb",
        &fx::gb_tagged(0x00, 43),
        1,
    );
    let job = {
        let mut w = Writer::begin_with(
            &root,
            &data,
            JobMeta {
                kind: JobKind::Organize,
                source_root: Some(tmp.path().join("pile")),
                import: Some(tag()),
                ..JobMeta::default()
            },
        )
        .unwrap();
        w.copy_file(
            &source,
            &root.join("GB/Tetris (World).gb"),
            Collision::Rename,
            Some(0),
        )
        .unwrap();
        w.job_id().to_string()
        // Dropped without `finish`: an interrupted job.
    };
    // A crash before the import row learned its job: the journal header
    // finds it, and it can be resumed (library spec §9).
    assert_eq!(job_for_import(&data, "imp-1").unwrap(), Some(job.clone()));
    assert_eq!(job_for_import(&data, "imp-2").unwrap(), None);
    assert_eq!(resumable_job(&data, "imp-1", None), Some(job.clone()));
    assert_eq!(resumable_job(&data, "imp-2", None), None);
    let resumed = Writer::resume(&root, &data, &job).unwrap();
    resumed.finish().unwrap();
    // Complete: nothing left to resume.
    assert_eq!(resumable_job(&data, "imp-1", None), None);
    assert_eq!(resumable_job(&data, "imp-1", Some(&job)), None);
    assert_eq!(job_import(&data, &job).unwrap(), Some(tag()));
    let text = fs::read_to_string(data.join("jobs").join(format!("{job}.jsonl"))).unwrap();
    assert_eq!(text.lines().filter(|l| l.contains("\"import\"")).count(), 1);
}
