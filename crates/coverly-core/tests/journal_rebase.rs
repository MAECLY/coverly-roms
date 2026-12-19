//! Rebasing a paused job's journal onto a drive that came back at another
//! mount point (library A.2 Part 3 §29): the written-file sample, the
//! rewrite of every path under the old root, and undo at the new path.

use std::fs;
use std::path::{Path, PathBuf};

use coverly_core::write::*;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    old: PathBuf,
    new: PathBuf,
    data: PathBuf,
}

/// A paused (not finished) fill job under `<tmp>/Card/Arcade` that wrote
/// one file and replaced another; the card is then "remounted" at
/// `<tmp>/Card 1/Arcade`.
fn paused_then_moved() -> (Fx, String) {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let old = base.join("Card").join("Arcade");
    let data = base.join("data");
    fs::create_dir_all(old.join("GBA/media")).unwrap();
    fs::write(old.join("GBA/media/b.png"), b"before").unwrap();
    let mut w = Writer::begin(&old, &data).unwrap();
    w.write(
        &old.join("GBA/media/a.png"),
        b"art-a",
        OverwritePolicy::Never,
    )
    .unwrap();
    w.write(
        &old.join("GBA/media/b.png"),
        b"art-b",
        OverwritePolicy::Backup,
    )
    .unwrap();
    let job = w.job_id().to_string();
    // Paused: the writer is dropped without `finish`.
    drop(w);
    fs::rename(base.join("Card"), base.join("Card 1")).unwrap();
    let new = base.join("Card 1").join("Arcade");
    (
        Fx {
            _tmp: tmp,
            old,
            new,
            data,
        },
        job,
    )
}

/// `text` as it appears inside a JSON string (a Windows path's `\\` is
/// doubled there).
fn json_inner(text: &str) -> String {
    let quoted = serde_json::to_string(text).unwrap();
    quoted
        .strip_prefix('"')
        .and_then(|q| q.strip_suffix('"'))
        .unwrap()
        .to_string()
}

/// `path` as it appears inside a JSON string, optionally followed by the
/// platform separator.
fn json_path(path: &Path, trailing_separator: bool) -> String {
    let mut text = path.display().to_string();
    if trailing_separator {
        text.push(std::path::MAIN_SEPARATOR);
    }
    json_inner(&text)
}

fn journal(data: &Path, job: &str) -> String {
    fs::read_to_string(data.join("jobs").join(format!("{job}.jsonl"))).unwrap()
}

#[test]
fn written_sample_finds_the_files_at_the_new_root() {
    let (f, job) = paused_then_moved();
    assert_eq!(
        journal_written_sample(&f.data, &job, &f.old, &f.new, 200).unwrap(),
        (2, 2)
    );
    // A changed file does not count.
    fs::write(f.new.join("GBA/media/a.png"), b"other").unwrap();
    assert_eq!(
        journal_written_sample(&f.data, &job, &f.old, &f.new, 200).unwrap(),
        (1, 2)
    );
}

#[test]
fn written_sample_of_a_journal_with_nothing_written_is_empty() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("r");
    fs::create_dir_all(&root).unwrap();
    let data = tmp.path().join("data");
    let w = Writer::begin(&root, &data).unwrap();
    let job = w.job_id().to_string();
    drop(w);
    let other = tmp.path().join("s");
    assert_eq!(
        journal_written_sample(&data, &job, &root, &other, 200).unwrap(),
        (0, 0)
    );
}

#[test]
fn rebase_rewrites_paths_under_the_old_root_only() {
    let (f, job) = paused_then_moved();
    let before = journal(&f.data, &job);
    let changed = rebase_journal(&f.data, &job, &f.old, &f.new).unwrap();
    assert_eq!(changed, 3, "root + two targets");
    let after = journal(&f.data, &job);
    assert!(
        !after.contains(&format!("{}\"", json_path(&f.old, false))),
        "{after}"
    );
    assert!(!after.contains(&json_path(&f.old, true)), "{after}");
    assert!(after.contains(&json_path(&f.new, false)), "{after}");
    // The backup lives in the data folder: untouched.
    let backups = json_path(&f.data.join("backups"), false);
    assert!(before.contains(&backups) && after.contains(&backups));
    assert_eq!(before.lines().count(), after.lines().count());
    // It now belongs to the new root: resume and list see it there.
    let jobs = list_jobs(&f.data).unwrap();
    assert_eq!(jobs[0].root, f.new);
    assert!(Writer::resume(&f.new, &f.data, &job).is_ok());
}

#[test]
fn rebased_journal_undoes_at_the_new_root() {
    let (f, job) = paused_then_moved();
    rebase_journal(&f.data, &job, &f.old, &f.new).unwrap();
    let report = undo_job(&f.data, &job).unwrap();
    assert_eq!(report.removed, [f.new.join("GBA/media/a.png")]);
    assert_eq!(report.restored, [f.new.join("GBA/media/b.png")]);
    assert_eq!(fs::read(f.new.join("GBA/media/b.png")).unwrap(), b"before");
    assert!(!f.new.join("GBA/media/a.png").exists());
}

#[test]
fn rebase_refuses_a_journal_of_another_root() {
    let (f, job) = paused_then_moved();
    let before = journal(&f.data, &job);
    let elsewhere = f.new.parent().unwrap().join("Other");
    assert!(rebase_journal(&f.data, &job, &elsewhere, &f.new).is_err());
    assert!(rebase_journal(&f.data, &job, Path::new("rel"), &f.new).is_err());
    assert!(rebase_journal(&f.data, &job, &f.old, Path::new("rel")).is_err());
    assert_eq!(journal(&f.data, &job), before, "nothing rewritten");
}

#[test]
fn rebase_refuses_an_undone_journal() {
    let (f, job) = paused_then_moved();
    rebase_journal(&f.data, &job, &f.old, &f.new).unwrap();
    undo_job(&f.data, &job).unwrap();
    let back = f.old.clone();
    assert!(rebase_journal(&f.data, &job, &f.new, &back).is_err());
}

#[test]
fn rebase_keeps_unknown_fields_and_drops_a_torn_tail() {
    let (f, job) = paused_then_moved();
    let path = f.data.join("jobs").join(format!("{job}.jsonl"));
    let text = fs::read_to_string(&path).unwrap();
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    // A field from a newer Coverly on the header, and a torn last line.
    lines[0] = lines[0].replacen('{', "{\"future\":\"kept\",", 1);
    let torn = format!("{}\n{{\"type\":\"entry\",\"tar", lines.join("\n"));
    fs::write(&path, torn).unwrap();
    rebase_journal(&f.data, &job, &f.old, &f.new).unwrap();
    let after = journal(&f.data, &job);
    assert!(after.contains("\"future\":\"kept\""), "{after}");
    assert!(after.ends_with('\n'));
    assert_eq!(after.lines().count(), lines.len());
}

#[test]
fn rebase_is_component_wise() {
    // `<old> extra` starts with the old root as text but is not under it.
    let (f, job) = paused_then_moved();
    let path = f.data.join("jobs").join(format!("{job}.jsonl"));
    let text = fs::read_to_string(&path).unwrap();
    let sibling = json_inner(&format!("{} extra", f.old.display()));
    let header = text.lines().next().unwrap().replacen(
        '{',
        &format!("{{\"extra_roots\":[\"{sibling}\"],"),
        1,
    );
    let rest: Vec<&str> = text.lines().skip(1).collect();
    fs::write(&path, format!("{header}\n{}\n", rest.join("\n"))).unwrap();
    rebase_journal(&f.data, &job, &f.old, &f.new).unwrap();
    assert!(journal(&f.data, &job).contains(&sibling));
}
