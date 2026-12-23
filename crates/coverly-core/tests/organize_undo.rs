//! Undo of organise jobs, later-jobs checks and kind-aware pruning (plan
//! Task 20).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use coverly_core::identify::overrides::{remember_manual, Overrides, OVERRIDES_FILE};
use coverly_core::write::*;
use tempfile::TempDir;

/// `<tmp>/S` (source pile), `<tmp>/T` (library root), `<tmp>/d` (app data).
fn setup() -> (TempDir, PathBuf, PathBuf, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let (src, root, data) = (
        tmp.path().join("S"),
        tmp.path().join("T"),
        tmp.path().join("d"),
    );
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&root).unwrap();
    (tmp, src, root, data)
}

fn organise_job(root: &Path, data: &Path, source: &Path) -> Writer {
    Writer::begin_with(
        root,
        data,
        JobMeta {
            kind: JobKind::Organize,
            source_root: Some(source.to_path_buf()),
            ..JobMeta::default()
        },
    )
    .unwrap()
}

fn json_path(p: &Path) -> String {
    serde_json::to_string(p.to_str().unwrap()).unwrap()
}

/// Writes a journal by hand: an organise header plus `entries` (JSON
/// lines) and `done`.
fn hand_journal(data: &Path, job: &str, root: &Path, source: &Path, entries: &[String]) {
    let jobs = data.join("jobs");
    fs::create_dir_all(&jobs).unwrap();
    let mut text = format!(
        "{{\"type\":\"header\",\"job\":\"{job}\",\"root\":{},\"source_root\":{},\"kind\":\"organize\",\"created_at\":\"2026-10-17T10:00:00Z\"}}\n",
        json_path(root),
        json_path(source)
    );
    for e in entries {
        text.push_str(e);
        text.push('\n');
    }
    text.push_str("{\"type\":\"done\"}\n");
    fs::write(jobs.join(format!("{job}.jsonl")), text).unwrap();
}

/// Moves the files `names` (created in `src` with their name as bytes)
/// into `root/ROMS/GB`; returns the job id.
fn move_into_gb(src: &Path, root: &Path, data: &Path, names: &[&str]) -> String {
    let mut w = organise_job(root, data, src);
    for name in names {
        let from = src.join(name);
        fs::write(&from, name.as_bytes()).unwrap();
        w.move_file(
            &from,
            &root.join("ROMS/GB").join(name),
            Collision::Rename,
            None,
        )
        .unwrap();
    }
    w.finish().unwrap()
}

#[test]
fn undo_moves_back_and_removes_created_folders() {
    let (_tmp, src, root, data) = setup();
    let job = move_into_gb(&src, &root, &data, &["Tetris.gb", "Dr. Mario.gb"]);
    assert!(root.join("ROMS/GB/Tetris.gb").exists());
    assert!(!src.join("Tetris.gb").exists());

    let report = undo_job(&data, &job).unwrap();
    assert_eq!(fs::read(src.join("Tetris.gb")).unwrap(), b"Tetris.gb");
    assert_eq!(fs::read(src.join("Dr. Mario.gb")).unwrap(), b"Dr. Mario.gb");
    assert!(!root.join("ROMS").exists());
    let mut restored = report.restored.clone();
    restored.sort();
    assert_eq!(restored, [src.join("Dr. Mario.gb"), src.join("Tetris.gb")]);
    assert_eq!(
        report.dirs_removed,
        [root.join("ROMS/GB"), root.join("ROMS")]
    );
    assert!(report.skipped_modified.is_empty() && report.skipped_occupied.is_empty());
    assert!(list_jobs(&data).unwrap()[0].undone);
}

#[test]
fn undo_moves_back_in_place_and_keeps_the_mtime() {
    let (_tmp, _src, root, data) = setup();
    let from = root.join("Tetris.gb");
    fs::write(&from, b"GB").unwrap();
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    fs::File::options()
        .write(true)
        .open(&from)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let mut w = organise_job(&root, &data, &root);
    w.move_file(
        &from,
        &root.join("ROMS/GB/Tetris.gb"),
        Collision::Rename,
        None,
    )
    .unwrap();
    w.finish().unwrap();

    undo_last(&data).unwrap();
    assert_eq!(fs::read(&from).unwrap(), b"GB");
    assert_eq!(fs::metadata(&from).unwrap().modified().unwrap(), old);
    assert!(!root.join("ROMS").exists());
}

#[test]
fn undo_keeps_a_moved_file_that_was_changed() {
    let (_tmp, src, root, data) = setup();
    let job = move_into_gb(&src, &root, &data, &["Tetris.gb"]);
    let target = root.join("ROMS/GB/Tetris.gb");
    let mut f = fs::OpenOptions::new().append(true).open(&target).unwrap();
    io::Write::write_all(&mut f, b"+save").unwrap();
    drop(f);

    let report = undo_job(&data, &job).unwrap();
    assert_eq!(report.skipped_modified, std::slice::from_ref(&target));
    assert!(report.restored.is_empty());
    assert_eq!(fs::read(&target).unwrap(), b"Tetris.gb+save");
    assert!(!src.join("Tetris.gb").exists());
    // The folder still holds the user's file: kept.
    assert!(root.join("ROMS/GB").is_dir());
    assert!(report.dirs_removed.is_empty());
}

#[test]
fn undo_accepts_a_touched_but_identical_copy_by_crc() {
    let (_tmp, src, root, data) = setup();
    let from = src.join("Tetris.gb");
    fs::write(&from, b"TETRIS").unwrap();
    let mut w = organise_job(&root, &data, &src);
    let target = root.join("ROMS/GB/Tetris.gb");
    w.copy_file(&from, &target, Collision::Rename, None)
        .unwrap();
    let job = w.finish().unwrap();
    // Same bytes, new mtime: the CRC proves it is still the copy.
    let later = SystemTime::now() + Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(&target)
        .unwrap()
        .set_modified(later)
        .unwrap();

    let report = undo_job(&data, &job).unwrap();
    assert_eq!(report.removed, std::slice::from_ref(&target));
    assert!(!target.exists());
}

#[test]
fn undo_does_not_overwrite_a_reoccupied_source() {
    let (_tmp, src, root, data) = setup();
    let job = move_into_gb(&src, &root, &data, &["Tetris.gb"]);
    fs::write(src.join("Tetris.gb"), b"another file").unwrap();

    let report = undo_job(&data, &job).unwrap();
    let target = root.join("ROMS/GB/Tetris.gb");
    assert_eq!(report.skipped_occupied, std::slice::from_ref(&target));
    assert_eq!(fs::read(&target).unwrap(), b"Tetris.gb");
    assert_eq!(fs::read(src.join("Tetris.gb")).unwrap(), b"another file");
}

#[test]
fn undo_never_writes_over_a_case_twin_at_the_source() {
    let (_tmp, src, root, data) = setup();
    let job = move_into_gb(&src, &root, &data, &["Tetris.gb"]);
    fs::write(src.join("TETRIS.GB"), b"another file").unwrap();

    // Where case tells names apart the place is free.
    let free = !src.join("Tetris.gb").exists();
    let target = root.join("ROMS/GB/Tetris.gb");
    let report = undo_job(&data, &job).unwrap();
    assert_eq!(report.skipped_occupied.is_empty(), free);
    assert_eq!(target.exists(), !free);
    assert!(src.join("Tetris.gb").exists());
    assert_eq!(fs::read(src.join("TETRIS.GB")).unwrap(), b"another file");
}

#[test]
fn undo_after_a_crash_between_copy_and_delete_removes_the_copy() {
    let (_tmp, src, root, data) = setup();
    let from = src.join("Tetris.gb");
    let target = root.join("ROMS/GB/Tetris.gb");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&from, b"TETRIS").unwrap();
    fs::write(&target, b"TETRIS").unwrap();
    // A crash-left temp of the job next to the target.
    let job = "20261017T100000Z-0001-0000";
    let temp = root.join("ROMS/GB").join(format!(".coverly-{job}-9.tmp"));
    fs::write(&temp, b"TET").unwrap();
    hand_journal(
        &data,
        job,
        &root,
        &src,
        &[
            format!(
                "{{\"type\":\"entry\",\"target\":{},\"op\":{{\"kind\":\"dir-created\"}}}}",
                json_path(&root.join("ROMS"))
            ),
            format!(
                "{{\"type\":\"entry\",\"target\":{},\"op\":{{\"kind\":\"dir-created\"}}}}",
                json_path(&root.join("ROMS/GB"))
            ),
            format!(
                "{{\"type\":\"entry\",\"target\":{},\"op\":{{\"kind\":\"moved\",\"from\":{},\"via\":\"copy\"}}}}",
                json_path(&target),
                json_path(&from)
            ),
        ],
    );

    let report = undo_job(&data, job).unwrap();
    assert!(!target.exists());
    assert_eq!(report.restored, std::slice::from_ref(&from));
    assert_eq!(fs::read(&from).unwrap(), b"TETRIS");
    assert!(!temp.exists(), "the job's temp is cleaned with its folder");
    assert!(!root.join("ROMS").exists());
}

#[test]
fn an_intent_without_a_copy_is_a_noop() {
    let (_tmp, src, root, data) = setup();
    let from = src.join("Tetris.gb");
    fs::write(&from, b"TETRIS").unwrap();
    let target = root.join("Tetris.gb");
    // Someone else's different file at the target: never deleted.
    fs::write(&target, b"OTHER!").unwrap();
    let job = "20261017T100000Z-0001-0001";
    hand_journal(
        &data,
        job,
        &root,
        &src,
        &[format!(
            "{{\"type\":\"entry\",\"target\":{},\"op\":{{\"kind\":\"copied\",\"from\":{}}}}}",
            json_path(&target),
            json_path(&from)
        )],
    );
    let report = undo_job(&data, job).unwrap();
    assert!(report.removed.is_empty() && report.restored.is_empty());
    assert_eq!(fs::read(&target).unwrap(), b"OTHER!");
    assert_eq!(fs::read(&from).unwrap(), b"TETRIS");
}

#[test]
fn undo_of_a_cross_volume_move_streams_the_file_back() {
    let (_tmp, src, root, data) = setup();
    let from = src.join("Tetris.gb");
    fs::write(&from, b"TETRIS").unwrap();
    let target = root.join("ROMS/GB/Tetris.gb");
    let mut w = organise_job(&root, &data, &src);
    w.move_file(&from, &target, Collision::Rename, None)
        .unwrap();
    let job = w.finish().unwrap();

    // The rename back fails as if the volumes differed.
    set_copy_fault(Some(|stage, _| match stage {
        CopyStage::Rename => Some(io::Error::from_raw_os_error(if cfg!(windows) {
            17
        } else {
            18
        })),
        _ => None,
    }));
    let report = undo_job(&data, &job);
    set_copy_fault(None);
    let report = report.unwrap();
    assert_eq!(report.restored, std::slice::from_ref(&from));
    assert_eq!(fs::read(&from).unwrap(), b"TETRIS");
    assert!(!target.exists());
    assert!(!root.join("ROMS").exists());
    let litter: Vec<_> = fs::read_dir(&src)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .filter(|n| n != "Tetris.gb")
        .collect();
    assert!(litter.is_empty(), "{litter:?}");
}

#[test]
fn undo_of_a_copy_deletes_only_an_unchanged_target() {
    let (_tmp, src, root, data) = setup();
    let mut w = organise_job(&root, &data, &src);
    let (a, b) = (src.join("a.gb"), src.join("b.gb"));
    fs::write(&a, b"AAAA").unwrap();
    fs::write(&b, b"BBBB").unwrap();
    let (ta, tb) = (root.join("GB/a.gb"), root.join("GB/b.gb"));
    w.copy_file(&a, &ta, Collision::Rename, None).unwrap();
    w.copy_file(&b, &tb, Collision::Rename, None).unwrap();
    let job = w.finish().unwrap();
    fs::write(&tb, b"BBBB but edited").unwrap();

    let report = undo_job(&data, &job).unwrap();
    assert_eq!(report.removed, std::slice::from_ref(&ta));
    assert_eq!(report.skipped_modified, std::slice::from_ref(&tb));
    assert!(!ta.exists() && tb.exists());
    assert_eq!(fs::read(&a).unwrap(), b"AAAA");
    assert_eq!(fs::read(&b).unwrap(), b"BBBB");
    assert!(root.join("GB").is_dir(), "still holds the edited file");
}

#[test]
fn a_folder_with_macos_litter_is_still_removed() {
    let (_tmp, src, root, data) = setup();
    let job = move_into_gb(&src, &root, &data, &["Tetris.gb"]);
    fs::write(root.join("ROMS/GB/.DS_Store"), b"finder").unwrap();
    fs::write(root.join("ROMS/GB/._Tetris.gb"), [0u8, 5, 22, 7, 0, 0]).unwrap();
    fs::write(root.join("ROMS/._GB"), [0u8, 5, 22, 7, 1]).unwrap();

    let report = undo_job(&data, &job).unwrap();
    assert!(!root.join("ROMS").exists());
    assert_eq!(report.dirs_removed.len(), 2);
}

#[test]
fn a_folder_with_user_files_is_kept() {
    let (_tmp, src, root, data) = setup();
    let job = move_into_gb(&src, &root, &data, &["Tetris.gb"]);
    fs::write(root.join("ROMS/GB/notes.txt"), b"mine").unwrap();
    fs::write(root.join("ROMS/GB/.DS_Store"), b"finder").unwrap();

    let report = undo_job(&data, &job).unwrap();
    assert!(src.join("Tetris.gb").exists());
    assert_eq!(fs::read(root.join("ROMS/GB/notes.txt")).unwrap(), b"mine");
    assert!(
        root.join("ROMS/GB/.DS_Store").exists(),
        "nothing is cleaned in a kept folder"
    );
    assert!(report.dirs_removed.is_empty());
    // Reported as kept, innermost first.
    assert_eq!(report.dirs_kept, [root.join("ROMS/GB"), root.join("ROMS")]);
}

#[test]
fn undo_needs_the_source_volume() {
    let (tmp, src, root, data) = setup();
    let job = move_into_gb(&src, &root, &data, &["Tetris.gb"]);
    let away = tmp.path().join("ejected");
    fs::rename(&src, &away).unwrap();

    assert!(matches!(
        undo_job(&data, &job),
        Err(WriteError::Denied(p)) if p == src
    ));
    assert!(root.join("ROMS/GB/Tetris.gb").exists());
    assert!(!list_jobs(&data).unwrap()[0].undone);

    // Plugged back in: the undo works.
    fs::rename(&away, &src).unwrap();
    undo_job(&data, &job).unwrap();
    assert!(src.join("Tetris.gb").exists());
}

#[test]
fn undo_needs_the_target_volume() {
    let (tmp, src, root, data) = setup();
    let job = move_into_gb(&src, &root, &data, &["Tetris.gb"]);
    let away = tmp.path().join("ejected");
    fs::rename(&root, &away).unwrap();
    assert!(matches!(
        undo_job(&data, &job),
        Err(WriteError::Denied(p)) if p == root
    ));
    assert!(!list_jobs(&data).unwrap()[0].undone);
}

#[test]
fn undo_refuses_when_later_jobs_wrote_under_the_target() {
    let (_tmp, src, root, data) = setup();
    let organise = move_into_gb(&src, &root, &data, &["Tetris.gb"]);
    let mut fill = Writer::begin(&root, &data).unwrap();
    fill.write(
        &root.join("ROMS/GB/Imgs/Tetris.png"),
        b"art",
        OverwritePolicy::Never,
    )
    .unwrap();
    let fill = fill.finish().unwrap();
    // A job elsewhere is not a later job of this target.
    let other_root = src.join("elsewhere");
    fs::create_dir_all(&other_root).unwrap();
    Writer::begin(&other_root, &data).unwrap().finish().unwrap();

    let later: Vec<String> = later_jobs(&data, &organise)
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect();
    assert_eq!(later, std::slice::from_ref(&fill));
    assert!(later_jobs(&data, &fill).unwrap().is_empty());

    let reports = undo_jobs_in_order(&data, &[organise.clone(), fill.clone()]).unwrap();
    assert_eq!(
        reports.iter().map(|r| r.job.clone()).collect::<Vec<_>>(),
        [fill.clone(), organise.clone()],
        "newest first"
    );
    assert!(src.join("Tetris.gb").exists());
    assert!(!root.join("ROMS").exists());
    assert!(later_jobs(&data, &organise).unwrap().is_empty());
}

#[test]
fn undo_jobs_in_order_checks_every_job_first() {
    let (_tmp, src, root, data) = setup();
    let organise = move_into_gb(&src, &root, &data, &["Tetris.gb"]);
    assert!(matches!(
        undo_jobs_in_order(
            &data,
            &[organise.clone(), "20990101T000000Z-0000-0000".into()]
        ),
        Err(WriteError::NothingToUndo)
    ));
    assert!(root.join("ROMS/GB/Tetris.gb").exists());
}

#[test]
fn undo_restores_moved_identity_overrides() {
    let (_tmp, src, root, data) = setup();
    let from = src.join("Tetris 2.zip");
    let to = root.join("ROMS/GB/Tetris 2.zip");
    remember_manual(&data, &to, "Tetris 2 (USA)", "libretro").unwrap();
    let job = "20261017T100000Z-0001-0002";
    hand_journal(
        &data,
        job,
        &root,
        &src,
        &[format!(
            "{{\"type\":\"entry\",\"target\":{},\"op\":{{\"kind\":\"override-moved\",\"from\":{},\"to\":{}}}}}",
            json_path(&to),
            json_path(&from),
            json_path(&to)
        )],
    );
    undo_job(&data, job).unwrap();
    let o = Overrides::read(&data.join(OVERRIDES_FILE));
    assert_eq!(o.get(&from).unwrap().name, "Tetris 2 (USA)");
    assert!(o.get(&to).is_none());
}

/// A journal named `job` of `kind` with no entries.
fn empty_journal(data: &Path, job: &str, kind: &str) {
    let jobs = data.join("jobs");
    fs::create_dir_all(&jobs).unwrap();
    fs::write(
        jobs.join(format!("{job}.jsonl")),
        format!(
            "{{\"type\":\"header\",\"job\":\"{job}\",\"root\":\"/lib\",\"kind\":\"{kind}\",\"created_at\":\"x\"}}\n{{\"type\":\"done\"}}\n"
        ),
    )
    .unwrap();
}

fn job_at(day: u32, n: u32) -> String {
    format!("202607{day:02}T0000{n:02}Z-0000-0000")
}

#[test]
fn organise_journals_survive_thirty_fill_jobs() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path();
    // 2026-10-17: 91 days after 2026-07-18.
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_792_195_200);
    // 21 organise journals: one 91 days old, twenty younger than 90 days
    // but still "older" in id order than the fills.
    let old_organise = job_at(18, 0);
    empty_journal(data, &old_organise, "organize");
    fs::write(
        data.join("jobs").join(format!("{old_organise}.plan.json")),
        "{}",
    )
    .unwrap();
    fs::create_dir_all(data.join("backups").join(&old_organise)).unwrap();
    let mut young = Vec::new();
    for n in 0..20 {
        let job = format!("202609{:02}T000000Z-0000-0000", n + 1);
        empty_journal(data, &job, "organize");
        young.push(job);
    }
    // 30 fill journals, the newest.
    let mut fills = Vec::new();
    for n in 0..30 {
        let job = format!("20261016T0000{n:02}Z-0000-0000");
        empty_journal(data, &job, "fill");
        fills.push(job);
    }

    prune_jobs_at(data, 20, 90, now).unwrap();
    let left: Vec<String> = list_jobs(data)
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect();
    for job in &young {
        assert!(left.contains(job), "{job} kept");
    }
    assert_eq!(left.iter().filter(|j| fills.contains(j)).count(), 20);
    assert!(left.contains(&fills[29]) && !left.contains(&fills[0]));
    assert!(!left.contains(&old_organise));
    assert!(!data
        .join("jobs")
        .join(format!("{old_organise}.plan.json"))
        .exists());
    assert!(!data.join("backups").join(&old_organise).exists());
}

#[test]
fn a_young_organise_journal_beyond_the_count_is_kept() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path();
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_792_195_200); // 2026-10-17
    let (a, b, c) = (job_at(20, 0), job_at(20, 1), job_at(10, 0));
    for job in [&a, &b, &c] {
        empty_journal(data, job, "organize");
    }
    // keep 1: `b` is the newest; `a` is younger than 90 days; `c` is not.
    prune_jobs_at(data, 1, 90, now).unwrap();
    let left: Vec<String> = list_jobs(data)
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect();
    assert_eq!(left, [b, a]);
}

#[test]
fn prune_jobs_keeps_both_kinds() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path();
    empty_journal(data, "20200101T000000Z-0000-0000", "organize");
    for n in 0..3 {
        empty_journal(data, &format!("20261016T00000{n}Z-0000-0000"), "fill");
    }
    prune_jobs(data, 2).unwrap();
    let kinds: Vec<JobKind> = list_jobs(data)
        .unwrap()
        .into_iter()
        .map(|j| j.kind)
        .collect();
    assert_eq!(kinds, [JobKind::Fill, JobKind::Fill, JobKind::Organize]);
}

#[test]
fn a_manual_identity_stays_with_a_file_that_was_not_moved_back() {
    let (_tmp, src, root, data) = setup();
    let from = src.join("Tetris 2.zip");
    let to = root.join("ROMS/GB/Tetris 2.zip");
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    // Changed after the job (size differs from the fingerprint): it stays.
    fs::write(&to, b"changed").unwrap();
    remember_manual(&data, &to, "Tetris 2 (USA)", "libretro").unwrap();
    let job = "20261017T100000Z-0001-0003";
    hand_journal(
        &data,
        job,
        &root,
        &src,
        &[
            format!(
                "{{\"type\":\"entry\",\"target\":{},\"op\":{{\"kind\":\"moved\",\"from\":{},\"via\":\"rename\"}},\"fp\":{{\"size\":999,\"mtime_ns\":0}}}}",
                json_path(&to),
                json_path(&from)
            ),
            format!(
                "{{\"type\":\"entry\",\"target\":{},\"op\":{{\"kind\":\"override-moved\",\"from\":{},\"to\":{}}}}}",
                json_path(&to),
                json_path(&from),
                json_path(&to)
            ),
        ],
    );
    let report = undo_job(&data, job).unwrap();
    assert_eq!(report.skipped_modified, std::slice::from_ref(&to));
    let o = Overrides::read(&data.join(OVERRIDES_FILE));
    assert_eq!(o.get(&to).unwrap().name, "Tetris 2 (USA)");
    assert!(o.get(&from).is_none());
}

#[test]
fn a_later_organise_of_the_target_is_a_later_job() {
    let (tmp, src, root, data) = setup();
    let first = move_into_gb(&src, &root, &data, &["Tetris.gb"]);
    // Organise the organised tree again, somewhere unrelated.
    let elsewhere = tmp.path().join("U");
    fs::create_dir_all(&elsewhere).unwrap();
    let mut w = organise_job(&elsewhere, &data, &root);
    w.move_file(
        &root.join("ROMS/GB/Tetris.gb"),
        &elsewhere.join("GB/Tetris.gb"),
        Collision::Rename,
        None,
    )
    .unwrap();
    let second = w.finish().unwrap();
    let later: Vec<String> = later_jobs(&data, &first)
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect();
    assert_eq!(later, std::slice::from_ref(&second));
    undo_jobs_in_order(&data, &[first, second]).unwrap();
    assert!(src.join("Tetris.gb").exists());
}

#[test]
fn manual_writes_keep_organise_journals_as_long_as_the_settings_say() {
    use coverly_core::fill::{remove_art, ManualOptions};
    let (_tmp, _src, root, data) = setup();
    // Two organise journals from 2025: older than 90 days, younger than
    // ten years. With one kept by count, `old` only survives by age.
    let old = "20250101T000000Z-0000-0000";
    empty_journal(&data, old, "organize");
    empty_journal(&data, "20250201T000000Z-0000-0000", "organize");
    let art = root.join("a.png");
    fs::write(&art, b"x").unwrap();
    let mut s = coverly_core::settings::Settings::default();
    s.safety.undo_depth = 1;
    s.organize.keep_organize_journals_days = 3650;
    let opts = s.manual_options();
    assert_eq!(opts.keep_organize_days, 3650);
    remove_art(&root, &art, &data, &opts).unwrap();
    let left: Vec<String> = list_jobs(&data)
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect();
    assert!(left.contains(&old.to_string()), "{left:?}");

    // The default keeps it only 90 days.
    fs::write(&art, b"x").unwrap();
    remove_art(
        &root,
        &art,
        &data,
        &ManualOptions {
            keep_jobs: 1,
            ..ManualOptions::default()
        },
    )
    .unwrap();
    let left: Vec<String> = list_jobs(&data)
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect();
    assert!(!left.contains(&old.to_string()), "{left:?}");
}

#[test]
fn dedupe_job_undo_moves_files_back() {
    let tmp = TempDir::new().unwrap();
    let (root, data) = (tmp.path().join("T"), tmp.path().join("d"));
    let gb = root.join("ROMS/GB");
    fs::create_dir_all(&gb).unwrap();
    let from = gb.join("Tetris (1).gb");
    fs::write(&from, b"tetris").unwrap();
    let quarantine = root.join("_Duplicados/GB");
    let mut w = Writer::begin_with(
        &root,
        &data,
        JobMeta {
            kind: JobKind::Dedupe,
            source_root: None,
            ..JobMeta::default()
        },
    )
    .unwrap();
    w.ensure_dir(&quarantine).unwrap();
    let to = quarantine.join("Tetris (1).gb");
    w.move_file(&from, &to, Collision::Rename, Some(0)).unwrap();
    let job = w.finish().unwrap();
    assert!(to.exists() && !from.exists());

    let trash = coverly_core::write::trash::FakeTrash::new(tmp.path().join("trash"));
    let report = undo_job_with(&data, &job, &trash).unwrap();
    assert_eq!(report.restored, std::slice::from_ref(&from));
    assert_eq!(fs::read(&from).unwrap(), b"tetris");
    assert!(!root.join("_Duplicados").exists());
    assert_eq!(report.dirs_removed.len(), 2);
}

/// `<src>/Zelda/d/a.bin`.
fn game_folder(src: &Path) -> PathBuf {
    let game = src.join("Zelda");
    fs::create_dir_all(game.join("d")).unwrap();
    fs::write(game.join("d").join("a.bin"), b"A").unwrap();
    game
}

#[test]
fn move_dir_with_skip_leaves_a_taken_name_alone() {
    let (_tmp, src, root, data) = setup();
    let game = game_folder(&src);
    let taken = root.join("GB").join("zelda");
    fs::create_dir_all(&taken).unwrap();
    let mut w = organise_job(&root, &data, &src);
    let out = w
        .move_dir(
            &game,
            &root.join("GB").join("Zelda"),
            Collision::Skip,
            None,
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(
        out,
        DirOutcome::SkippedExists {
            existing: taken.clone()
        }
    );
    assert!(game.join("d").join("a.bin").is_file());
    assert_eq!(fs::read_dir(&taken).unwrap().count(), 0);
    w.discard().unwrap();
}

#[test]
fn a_folder_never_goes_inside_itself() {
    let (_tmp, src, _root, data) = setup();
    let game = game_folder(&src);
    // The library inside the game folder: a copy would never end.
    let mut w = organise_job(&game, &data, &src);
    let err = w
        .copy_dir(
            &game,
            &game.join("GB").join("Zelda"),
            Collision::Rename,
            None,
            &mut |_| {},
        )
        .unwrap_err();
    assert!(matches!(err, WriteError::Io(_)), "{err:?}");
    assert!(!game.join("GB").exists());
    w.discard().unwrap();
}

#[test]
fn undo_of_a_folder_copy_keeps_files_changed_since() {
    let (_tmp, src, root, data) = setup();
    let game = game_folder(&src);
    fs::write(game.join("b.bin"), b"B").unwrap();
    let to = root.join("GB").join("Zelda");
    let mut w = organise_job(&root, &data, &src);
    let out = w
        .copy_dir(&game, &to, Collision::Rename, Some(0), &mut |_| {})
        .unwrap();
    assert_eq!(
        out,
        DirOutcome::Copied {
            to: to.clone(),
            renamed: false
        }
    );
    let job = w.finish().unwrap();
    fs::write(to.join("b.bin"), b"CHANGED").unwrap();
    let report = undo_job(&data, &job).unwrap();
    assert_eq!(report.removed, [to.join("d").join("a.bin")]);
    assert_eq!(report.skipped_modified, [to.join("b.bin")]);
    assert_eq!(fs::read(to.join("b.bin")).unwrap(), b"CHANGED");
    assert!(game.join("d").join("a.bin").is_file());
}

#[cfg(unix)]
#[test]
fn a_refused_folder_copy_leaves_no_empty_folder_behind() {
    let (_tmp, src, root, data) = setup();
    let game = game_folder(&src);
    std::os::unix::fs::symlink("/", game.join("d").join("root")).unwrap();
    let to = root.join("GB").join("Zelda");
    let mut w = organise_job(&root, &data, &src);
    let err = w
        .copy_dir(&game, &to, Collision::Rename, Some(0), &mut |_| {})
        .unwrap_err();
    assert!(matches!(err, WriteError::NotAFile(_)), "{err:?}");
    assert!(!to.exists(), "the refused copy left its top folder");
    assert!(game.join("d").join("a.bin").is_file());
    // The folders it made are journaled: undo tidies the rest.
    let job = w.finish().unwrap();
    undo_job(&data, &job).unwrap();
    assert!(!root.join("GB").exists());
}

/// An organise job of `src` into `root` that may also write into `emu`.
fn organise_job_with_extra(root: &Path, data: &Path, source: &Path, emu: &Path) -> Writer {
    Writer::begin_with(
        root,
        data,
        JobMeta {
            kind: JobKind::Organize,
            source_root: Some(source.to_path_buf()),
            extra_roots: vec![emu.to_path_buf()],
            ..JobMeta::default()
        },
    )
    .unwrap()
}

#[test]
fn a_move_into_an_extra_root_undoes_back_to_the_source() {
    let (tmp, src, root, data) = setup();
    let emu = tmp.path().join("duckstation");
    fs::create_dir_all(&emu).unwrap();
    let from = src.join("SLUS-00594.cht");
    fs::write(&from, b"cheat").unwrap();
    let to = emu.join("cheats/SLUS-00594.cht");

    // Without the extra root the emulator's folder is out of bounds.
    let mut plain = organise_job(&root, &data, &src);
    let err = plain
        .move_file(&from, &to, Collision::Rename, None)
        .unwrap_err();
    assert!(matches!(err, WriteError::OutsideRoot(_)), "{err}");
    plain.discard().unwrap();

    let mut w = organise_job_with_extra(&root, &data, &src, &emu);
    w.move_file(&from, &to, Collision::Rename, None).unwrap();
    let job = w.finish().unwrap();
    assert_eq!(fs::read(&to).unwrap(), b"cheat");
    assert!(!from.exists());

    // A resumed run keeps the extra root from the header.
    let from2 = src.join("SLUS-00595.cht");
    fs::write(&from2, b"cheat2").unwrap();
    let mut w = Writer::resume(&root, &data, &job).unwrap();
    w.move_file(
        &from2,
        &emu.join("cheats/SLUS-00595.cht"),
        Collision::Rename,
        None,
    )
    .unwrap();
    w.finish().unwrap();

    let report = undo_job(&data, &job).unwrap();
    assert_eq!(fs::read(&from).unwrap(), b"cheat");
    assert_eq!(fs::read(&from2).unwrap(), b"cheat2");
    assert!(!emu.join("cheats").exists(), "the created folder goes");
    assert!(emu.is_dir(), "the emulator's own folder stays");
    assert_eq!(report.restored.len(), 2);
    assert!(report.skipped_modified.is_empty() && report.skipped_occupied.is_empty());
}

/// The exFAT of macOS deletes a file only under the spelling it was last
/// opened with: listed decomposed, and asked for as the journal has it.
#[cfg(target_os = "macos")]
#[test]
fn an_accent_listed_in_another_spelling_is_deleted_all_the_same() {
    use unicode_normalization::UnicodeNormalization;
    fn only_decomposed(path: &Path) -> Option<io::Error> {
        let name = path.file_name()?.to_str()?;
        (name.nfd().collect::<String>() != name).then(|| io::Error::from(io::ErrorKind::NotFound))
    }
    let (_tmp, src, root, data) = setup();
    let mut w = organise_job(&root, &data, &src);
    let from = src.join("Pok\u{e9} 0 (Disc 1).iso");
    fs::write(&from, b"disc").unwrap();
    let game = root.join("ROMS/PS/Pok\u{e9} 0");
    let to = game.join("Pok\u{e9} 0 (Disc 1).iso");
    w.move_file(&from, &to, Collision::Rename, None).unwrap();
    w.write(
        &game.join("Pok\u{e9} 0.m3u"),
        b"x\n",
        OverwritePolicy::Never,
    )
    .unwrap();
    let job = w.finish().unwrap();

    set_remove_fault(Some(only_decomposed));
    let report = undo_job(&data, &job);
    set_remove_fault(None);
    report.unwrap();
    assert_eq!(fs::read(&from).unwrap(), b"disc");
    assert!(!root.join("ROMS").exists());
    assert!(list_jobs(&data).unwrap()[0].undone);
}

/// Undo stops at nothing but a disk that left: what fails is named, the
/// rest goes back, and the job can be undone again.
mod one_that_fails {
    use super::*;

    /// Copies `names` of `S` to `T/ROMS/GB`, and writes a playlist there.
    fn job_with_playlist(
        src: &Path,
        root: &Path,
        data: &Path,
        names: &[&str],
    ) -> (String, PathBuf) {
        let mut w = organise_job(root, data, src);
        let gb = root.join("ROMS/GB");
        for name in names {
            let from = src.join(name);
            fs::write(&from, name.as_bytes()).unwrap();
            w.move_file(&from, &gb.join(name), Collision::Rename, None)
                .unwrap();
        }
        let list = gb.join("Pok\u{e9} 0.m3u");
        w.write(
            &list,
            b"Pok\xc3\xa9 0 (Disc 1).iso\n",
            OverwritePolicy::Never,
        )
        .unwrap();
        (w.finish().unwrap(), list)
    }

    fn missing(path: &Path) -> Option<io::Error> {
        path.to_string_lossy()
            .ends_with(".m3u")
            .then(|| io::Error::from(io::ErrorKind::NotFound))
    }

    #[test]
    fn a_file_that_cannot_go_does_not_stop_the_rest() {
        let (_tmp, src, root, data) = setup();
        let names = ["Dr. Mario.gb", "Tetris.gb"];
        let (job, list) = job_with_playlist(&src, &root, &data, &names);
        fs::write(root.join("ROMS/GB/mine.txt"), b"mine").unwrap();

        // The playlist is the newest line of the job: the first undone.
        set_remove_fault(Some(missing));
        let first = undo_job(&data, &job);
        set_remove_fault(None);
        let error = first.unwrap_err();
        for name in names {
            assert_eq!(fs::read(src.join(name)).unwrap(), name.as_bytes());
        }
        assert!(list.is_file());
        let WriteError::Unfinished { done, left, .. } = &error else {
            panic!("{error:?}");
        };
        assert_eq!((*done, left.len()), (2, 1));
        assert_eq!(left[0].0, list);
        let said = error.to_string();
        assert!(said.contains(list.to_str().unwrap()), "{said}");
        assert!(!list_jobs(&data).unwrap()[0].undone);

        let again = undo_job(&data, &job).unwrap();
        assert_eq!(again.removed, std::slice::from_ref(&list));
        assert!(again.skipped_modified.is_empty() && again.skipped_occupied.is_empty());
        assert!(!list.exists());
        assert_eq!(fs::read(root.join("ROMS/GB/mine.txt")).unwrap(), b"mine");
        assert!(list_jobs(&data).unwrap()[0].undone);
    }

    fn other_disk(stage: CopyStage, path: &Path) -> Option<io::Error> {
        match stage {
            CopyStage::Rename => Some(io::Error::from(io::ErrorKind::CrossesDevices)),
            CopyStage::Delete if path.ends_with("Tetris.gb") => {
                Some(io::Error::from(io::ErrorKind::NotFound))
            }
            _ => None,
        }
    }

    /// The copy went back, but the file it was copied from could not be
    /// deleted: neither is lost, and the next undo ends with one.
    #[test]
    fn a_copy_that_stays_behind_is_named_and_not_called_done() {
        let (_tmp, src, root, data) = setup();
        set_copy_fault(Some(|stage, _| {
            (stage == CopyStage::Rename).then(|| io::Error::from(io::ErrorKind::CrossesDevices))
        }));
        let job = move_into_gb(&src, &root, &data, &["Dr. Mario.gb", "Tetris.gb"]);
        set_copy_fault(Some(other_disk));
        let first = undo_job(&data, &job);
        set_copy_fault(None);
        assert!(
            matches!(first, Err(WriteError::Unfinished { .. })),
            "{first:?}"
        );
        assert!(src.join("Dr. Mario.gb").is_file() && src.join("Tetris.gb").is_file());
        assert!(root.join("ROMS/GB/Tetris.gb").is_file());
        assert!(!root.join("ROMS/GB/Dr. Mario.gb").exists());

        undo_job(&data, &job).unwrap();
        assert!(src.join("Tetris.gb").is_file() && !root.join("ROMS").exists());
        assert!(list_jobs(&data).unwrap()[0].undone);
    }

    fn tetris_stays(stage: CopyStage, path: &Path) -> Option<io::Error> {
        (stage == CopyStage::Rename && path.ends_with("Tetris.gb"))
            .then(|| io::Error::from(io::ErrorKind::NotFound))
    }

    /// `name` of `src` to `to`, as one part of the group `group`.
    fn part(src: &Path, to: &Path, data: &Path, group: Option<&str>, name: &str) -> String {
        for dir in [src, to] {
            fs::create_dir_all(dir).unwrap();
        }
        let meta = JobMeta {
            kind: JobKind::Organize,
            source_root: Some(src.to_path_buf()),
            tag: JournalTag {
                group: group.map(str::to_string),
                ..JournalTag::default()
            },
            ..JobMeta::default()
        };
        let mut w = Writer::begin_with(to, data, meta).unwrap();
        fs::write(src.join(name), name).unwrap();
        w.move_file(&src.join(name), &to.join(name), Collision::Skip, Some(0))
            .unwrap();
        w.finish().unwrap()
    }

    /// The games of two locations moved in one go are two journals: a file
    /// that fails in one does not hold the other. Jobs that only follow each
    /// other do: the older one is under what the newer one left.
    #[test]
    fn a_file_that_fails_does_not_stop_the_other_parts_of_its_job() {
        for group in [Some("g1"), None] {
            let (tmp, _, root, data) = setup();
            let (a, b) = (tmp.path().join("A"), tmp.path().join("B"));
            let older = part(&a, &root, &data, group, "Dr. Mario.gb");
            let newer = part(&b, &root, &data, group, "Tetris.gb");
            set_copy_fault(Some(tetris_stays));
            let trash = coverly_core::write::trash::FakeTrash::new(tmp.path().join("trash"));
            let ids = [older.clone(), newer.clone()];
            let (reports, stop) = undo_jobs_until_error(&data, &ids, &trash);
            set_copy_fault(None);
            let Some(WriteError::Unfinished { left, .. }) = &stop else {
                panic!("{stop:?}");
            };
            assert_eq!(left.len(), 1);
            assert_eq!(a.join("Dr. Mario.gb").is_file(), group.is_some());
            assert_eq!(reports.len(), usize::from(group.is_some()));
            assert!(root.join("Tetris.gb").is_file());

            let left = undo_group_with(&data, &newer, &trash).unwrap();
            assert_eq!(left.len(), 1);
            assert!(b.join("Tetris.gb").is_file());
        }
    }

    /// The part of the group that needs the place of the file left waits: it
    /// would find it taken, and be called undone.
    #[test]
    fn a_part_whose_place_is_not_free_waits() {
        let (tmp, _, _, data) = setup();
        let (a, b) = (tmp.path().join("A"), tmp.path().join("B"));
        let older = part(&a, &b.join("GB"), &data, Some("g1"), "Tetris.gb");
        let newer = part(&b, &a, &data, Some("g1"), "Tetris.gb");
        set_copy_fault(Some(tetris_stays));
        let trash = coverly_core::write::trash::FakeTrash::new(tmp.path().join("trash"));
        let (reports, stop) = undo_jobs_until_error(&data, &[older, newer], &trash);
        set_copy_fault(None);
        assert!(matches!(stop, Some(WriteError::Unfinished { .. })));
        assert!(reports.is_empty(), "{reports:?}");
        assert!(list_jobs(&data).unwrap().iter().all(|j| !j.undone));
    }
}
