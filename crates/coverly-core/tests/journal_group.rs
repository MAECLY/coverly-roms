//! Journal tags (`group`, `location`), group undo, the missing-root
//! refusal for every kind and pruning groups whole (library A.2, D30–D31).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use coverly_core::write::*;
use tempfile::TempDir;

fn tag(group: &str, root_id: &str) -> JournalTag {
    JournalTag {
        group: Some(group.to_string()),
        location: Some(LocationTag {
            library_id: "L".into(),
            root_id: root_id.into(),
        }),
        disks: None,
        held: None,
    }
}

/// Writes one file `name` under `root` in a fill job tagged `tag`.
fn fill_job(root: &Path, data: &Path, name: &str, tag: JournalTag) -> (String, PathBuf) {
    let meta = JobMeta {
        tag,
        ..JobMeta::default()
    };
    let mut w = Writer::begin_with(root, data, meta).unwrap();
    let target = root.join(name);
    w.write(&target, b"art", OverwritePolicy::Never).unwrap();
    (w.finish().unwrap(), target)
}

fn roots(n: usize) -> (TempDir, Vec<PathBuf>, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let mut out = Vec::new();
    for i in 0..n {
        let r = tmp.path().join(format!("root{i}"));
        fs::create_dir_all(&r).unwrap();
        out.push(r);
    }
    let data = tmp.path().join("data");
    (tmp, out, data)
}

#[test]
fn header_tag_round_trips() {
    let (_t, r, data) = roots(1);
    let (job, _) = fill_job(&r[0], &data, "a.png", tag("g1", "R"));
    let jobs = list_jobs(&data).unwrap();
    assert_eq!(jobs[0].job, job);
    assert_eq!(jobs[0].group.as_deref(), Some("g1"));
    assert_eq!(
        jobs[0].location,
        Some(LocationTag {
            library_id: "L".into(),
            root_id: "R".into()
        })
    );
}

#[test]
fn untagged_header_writes_no_tag_fields() {
    let (_t, r, data) = roots(1);
    let (job, _) = fill_job(&r[0], &data, "a.png", JournalTag::default());
    let text = fs::read_to_string(data.join("jobs").join(format!("{job}.jsonl"))).unwrap();
    let first = text.lines().next().unwrap();
    assert!(
        !first.contains("group") && !first.contains("location"),
        "{first}"
    );
}

#[test]
fn old_header_parses_without_tag() {
    let (_t, r, data) = roots(1);
    let jobs = data.join("jobs");
    fs::create_dir_all(&jobs).unwrap();
    let root = serde_json::to_string(&r[0]).unwrap();
    fs::write(
        jobs.join("20261201T000000Z-0001-0001.jsonl"),
        format!(
            "{{\"type\":\"header\",\"job\":\"20261201T000000Z-0001-0001\",\"root\":{root},\"kind\":\"fill\",\"created_at\":\"2026-12-01T00:00:00Z\"}}\n{{\"type\":\"done\"}}\n"
        ),
    )
    .unwrap();
    let listed = list_jobs(&data).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].group, None);
    assert_eq!(listed[0].location, None);
    assert!(listed[0].undoable);
}

#[test]
fn fill_undo_refused_when_root_missing() {
    let (t, r, data) = roots(1);
    let (job, target) = fill_job(&r[0], &data, "a.png", JournalTag::default());
    let away = t.path().join("away");
    fs::rename(&r[0], &away).unwrap();
    match undo_job(&data, &job) {
        Err(WriteError::Denied(p)) => assert_eq!(p, r[0]),
        other => panic!("expected Denied, got {other:?}"),
    }
    let listed = list_jobs(&data).unwrap();
    assert!(!listed[0].undone, "a refused undo is not marked done");
    fs::rename(&away, &r[0]).unwrap();
    undo_job(&data, &job).unwrap();
    assert!(!target.exists());
}

#[test]
fn group_members_newest_first() {
    let (_t, r, data) = roots(2);
    let (first, _) = fill_job(&r[0], &data, "a.png", tag("g", "A"));
    let (second, _) = fill_job(&r[1], &data, "b.png", tag("g", "B"));
    let (third, _) = fill_job(&r[0], &data, "c.png", JournalTag::default());
    let members: Vec<String> = group_members(&data, &first)
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect();
    assert_eq!(members, [second.clone(), first.clone()]);
    let alone: Vec<String> = group_members(&data, &third)
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect();
    assert_eq!(alone, [third]);
}

#[test]
fn group_members_of_unknown_job_is_nothing_to_undo() {
    let (_t, _r, data) = roots(1);
    assert!(matches!(
        group_members(&data, "20261201T000000Z-0001-0001"),
        Err(WriteError::NothingToUndo)
    ));
}

/// An undo that stopped halfway goes on with the same job id, whichever
/// member it was and however far it got.
#[test]
fn an_undone_member_answers_with_the_rest_of_its_group() {
    let (_t, r, data) = roots(2);
    let (first, _) = fill_job(&r[0], &data, "a.png", tag("g", "A"));
    let (second, _) = fill_job(&r[1], &data, "b.png", tag("g", "B"));
    undo_job(&data, &second).unwrap();
    let members = group_members(&data, &second).unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].job, first);
    undo_job(&data, &first).unwrap();
    for job in [&first, &second] {
        assert!(matches!(
            group_members(&data, job),
            Err(WriteError::NothingToUndo)
        ));
    }
}

#[test]
fn undo_group_refuses_whole_when_one_root_missing() {
    let (t, r, data) = roots(2);
    let (first, a_file) = fill_job(&r[0], &data, "a.png", tag("g", "A"));
    let (_second, _) = fill_job(&r[1], &data, "b.png", tag("g", "B"));
    fs::rename(&r[1], t.path().join("pulled")).unwrap();
    match undo_group(&data, &first) {
        Err(WriteError::Denied(p)) => assert_eq!(p, r[1]),
        other => panic!("expected Denied(B), got {other:?}"),
    }
    assert!(a_file.exists(), "nothing of the group is undone");
    assert!(list_jobs(&data).unwrap().iter().all(|j| !j.undone));
}

#[test]
fn undo_group_undoes_both() {
    let (_t, r, data) = roots(2);
    let (first, a) = fill_job(&r[0], &data, "a.png", tag("g", "A"));
    let (second, b) = fill_job(&r[1], &data, "b.png", tag("g", "B"));
    let reports = undo_group(&data, &first).unwrap();
    let jobs: Vec<&str> = reports.iter().map(|r| r.job.as_str()).collect();
    assert_eq!(jobs, [second.as_str(), first.as_str()]);
    assert!(!a.exists() && !b.exists());
    for job in [&first, &second] {
        assert!(data
            .join("jobs")
            .join(format!("{job}.undone.jsonl"))
            .exists());
    }
}

#[test]
fn prune_keeps_or_drops_group_whole() {
    // Group older than an ungrouped job: with keep = 1 the group goes whole.
    let (_t, r, data) = roots(2);
    let (g1, _) = fill_job(&r[0], &data, "a.png", tag("g", "A"));
    let (g2, _) = fill_job(&r[1], &data, "b.png", tag("g", "B"));
    let (newer, _) = fill_job(&r[0], &data, "c.png", JournalTag::default());
    prune_jobs_at(&data, 1, KEEP_ORGANIZE_DAYS, SystemTime::now()).unwrap();
    let left: Vec<String> = list_jobs(&data)
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect();
    assert_eq!(left, [newer]);
    assert!(!left.contains(&g1) && !left.contains(&g2));

    // The group newest: both of its journals are kept.
    let (_t, r, data) = roots(2);
    let (older, _) = fill_job(&r[0], &data, "c.png", JournalTag::default());
    let (g1, _) = fill_job(&r[0], &data, "a.png", tag("h", "A"));
    let (g2, _) = fill_job(&r[1], &data, "b.png", tag("h", "B"));
    prune_jobs_at(&data, 1, KEEP_ORGANIZE_DAYS, SystemTime::now()).unwrap();
    let mut left: Vec<String> = list_jobs(&data)
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect();
    left.sort();
    let mut want = vec![g1, g2];
    want.sort();
    assert_eq!(left, want);
    assert!(!left.contains(&older));
}

#[test]
fn structure_journal_pruned_like_organise() {
    let (_t, r, data) = roots(1);
    let sys = r[0].join("SNES");
    fs::create_dir(&sys).unwrap();
    let meta = JobMeta {
        kind: JobKind::Structure,
        created_roots: vec![sys.clone()],
        ..JobMeta::default()
    };
    let w = Writer::begin_with(&r[0], &data, meta).unwrap();
    let job = w.finish().unwrap();
    prune_jobs_at(&data, 0, KEEP_ORGANIZE_DAYS, SystemTime::now()).unwrap();
    let listed = list_jobs(&data).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].job, job);
    assert_eq!(listed[0].kind, JobKind::Structure);
    // Undo removes the empty system folder, keeps the location.
    let report = undo_job(&data, &job).unwrap();
    assert_eq!(report.dirs_removed, std::slice::from_ref(&sys));
    assert!(!sys.exists() && r[0].is_dir());
}

#[test]
fn new_group_id_is_a_job_id_shape() {
    let a = new_group_id();
    let b = new_group_id();
    assert_ne!(a, b);
    assert!(a.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'));
}
