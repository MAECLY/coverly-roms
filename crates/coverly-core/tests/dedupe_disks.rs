//! A duplicates job is undone and resumed only on the disk it was done on.
//! On another card at the same place every file looks gone, and the job
//! would be marked undone with nothing put back.

mod dedupe_fx;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use coverly_core::dedupe::*;
use coverly_core::identify::sniff::fixtures as fx;
use coverly_core::organize::apply::ApplyError;
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::{list_jobs, set_disk_hook, undo_job_with, UndoReport, WriteError};
use dedupe_fx::{fx_new, Fx};

/// A card says which one it is in a file; `path:` when it has no identity.
fn disk(path: &Path) -> Option<String> {
    let card = path.ancestors().find(|p| p.join(".card").is_file())?;
    fs::read_to_string(card.join(".card")).ok()
}

fn named(f: &Fx, id: &str) {
    f.put("A", ".card", id.as_bytes());
    set_disk_hook(Some(disk));
}

fn bin(f: &Fx) -> FakeTrash {
    FakeTrash::new(f.base.join("trash"))
}

fn undo(f: &Fx, job: &str) -> Result<UndoReport, WriteError> {
    undo_job_with(&f.base.join("data"), job, &bin(f))
}

/// The card is taken out, and `other` put in its place.
fn swap(f: &Fx, out: &str, back: Option<&str>) {
    fs::rename(f.root(), f.base.join(out)).unwrap();
    match back {
        Some(name) => fs::rename(f.base.join(name), f.root()).unwrap(),
        None => fs::create_dir(f.root()).unwrap(),
    }
}

fn games(f: &Fx) -> Vec<PathBuf> {
    vec![
        f.put("A", "GBA/Wario.gba", &fx::gba()),
        f.put("A", "GBA/Wario (copy).gba", &fx::gba()),
        f.put("A", "GBA/Other.gba", &fx::gba_tagged(3)),
    ]
}

#[test]
fn undo_on_another_disk_does_nothing_and_works_on_its_own() {
    for (mine, other) in [("uuid:1", "uuid:2"), ("path:/card", "path:/card")] {
        for trash in [false, true] {
            let what = format!("{mine}, trash {trash}");
            let f = fx_new();
            named(&f, mine);
            let all = games(&f);
            let job = f.apply(&f.plan_with(trash)).job.unwrap();
            assert_eq!(all.iter().filter(|p| p.is_file()).count(), 2, "{what}");

            swap(&f, "first", None);
            named(&f, other);
            f.put("A", "GBA/Mine.gba", &fx::gba_tagged(8));
            let refused = undo(&f, &job);
            assert!(
                matches!(&refused, Err(WriteError::OtherDisk(p)) if *p == f.root()),
                "{what}: {refused:?}"
            );
            assert!(!list_jobs(&f.base.join("data")).unwrap()[0].undone);

            swap(&f, "second", Some("first"));
            let report = undo(&f, &job).unwrap();
            assert!(all.iter().all(|p| p.is_file()), "{what}: {report:#?}");
        }
    }
    set_disk_hook(None);
}

#[test]
fn resume_on_another_disk_does_nothing() {
    for (mine, other) in [("uuid:1", "uuid:2"), ("path:/card", "path:/card")] {
        let f = fx_new();
        named(&f, mine);
        let mut all = games(&f);
        all.push(f.put("A", "GB/Tetris.gb", &[5; 4096]));
        all.push(f.put("A", "GB/Tetris (copy).gb", &[5; 4096]));
        let plan = f.plan_with(false);
        static STOP: AtomicBool = AtomicBool::new(false);
        STOP.store(false, Ordering::SeqCst);
        let trash = bin(&f);
        let job = f
            .env(&trash, |e| {
                let env = DedupeApplyEnv {
                    cancel: &STOP,
                    data_dir: e.data_dir,
                    trash: e.trash,
                    cache: e.cache,
                    progress: e.progress,
                };
                coverly_core::write::set_copy_fault(Some(|_, _| {
                    STOP.store(true, Ordering::SeqCst);
                    None
                }));
                let report = apply_dedupe(&plan, &DedupeDecisions::default(), &env);
                coverly_core::write::set_copy_fault(None);
                report.unwrap()
            })
            .job
            .unwrap();

        // The other card has the same two games.
        swap(&f, "first", None);
        named(&f, other);
        let theirs = [
            f.put("A", "GBA/Wario.gba", &fx::gba()),
            f.put("A", "GBA/Wario (copy).gba", &fx::gba()),
        ];
        let refused = f.env(&trash, |e| resume_dedupe(&job, e));
        assert!(
            matches!(&refused, Err(ApplyError::Write(WriteError::OtherDisk(_)))),
            "{mine}: {refused:?}"
        );
        assert!(theirs.iter().all(|p| p.is_file()));

        swap(&f, "second", Some("first"));
        let report = f.env(&trash, |e| resume_dedupe(&job, e)).unwrap();
        assert!(report.resumable.is_empty(), "{report:#?}");
        assert_eq!(all.iter().filter(|p| p.is_file()).count(), 3);
        undo(&f, &job).unwrap();
        assert!(all.iter().all(|p| p.is_file()));
    }
    set_disk_hook(None);
}

/// What the user does with a card without an identity after the job, and
/// what a later job does, does not make it another one.
#[test]
fn a_card_that_was_used_since_is_the_same() {
    let f = fx_new();
    named(&f, "path:/card");
    let all = games(&f);
    let first = f.apply(&f.plan_with(false)).job.unwrap();
    // The one job after it takes most of what the first one knew.
    let more = [
        f.put("A", "GBA/Other (copy).gba", &fx::gba_tagged(3)),
        f.put("A", "GB/Tetris.gb", &[5; 4096]),
        f.put("A", "GB/Tetris (copy).gb", &[5; 4096]),
    ];
    let second = f.apply(&f.plan_with(true)).job.unwrap();
    fs::write(f.at("A", "GBA/Wario.sav"), b"new").unwrap();
    undo(&f, &second).unwrap();
    assert!(more.iter().all(|p| p.is_file()));
    undo(&f, &first).unwrap();
    assert!(all.iter().all(|p| p.is_file()));
    set_disk_hook(None);
}

/// Every volume is known only by its place, as a network share is.
fn only_a_place(_: &Path) -> Option<String> {
    Some("path:/card".into())
}

/// Of a few games, one that the user deletes is much of what a card without
/// an identity is known by: what the job put in its Trash says it is that
/// card, and another one at its place does not have it.
#[test]
fn a_small_card_is_known_by_what_is_in_its_trash() {
    set_disk_hook(Some(only_a_place));
    let f = fx_new();
    let all = games(&f);
    let job = f.apply(&f.plan_with(true)).job.unwrap();
    let kept = all[..2].iter().find(|p| p.is_file()).unwrap();
    let gone = all[..2].iter().find(|p| !p.is_file()).unwrap();
    fs::remove_file(kept).unwrap();

    swap(&f, "first", None);
    fs::rename(f.base.join("trash"), f.base.join("its trash")).unwrap();
    f.put("A", "GBA/Mine.gba", &fx::gba_tagged(8));
    let refused = undo(&f, &job);
    assert!(
        matches!(refused, Err(WriteError::OtherDisk(_))),
        "{refused:?}"
    );

    swap(&f, "second", Some("first"));
    fs::rename(f.base.join("its trash"), f.base.join("trash")).unwrap();
    let report = undo(&f, &job).unwrap();
    assert!(gone.is_file(), "{report:#?}");
    set_disk_hook(None);
}

/// The quarantine is on the computer: that it is as the job left it says
/// nothing of the card.
#[test]
fn a_quarantine_on_another_disk_does_not_say_which_card_it_is() {
    let f = fx_new();
    named(&f, "path:/card");
    let all = games(&f);
    let path = f.base.join("quarantine");
    let plan = f.plan_to(Some(QuarantineChoice::Folder { path }));
    let job = f.apply(&plan).job.unwrap();
    let gone = all.iter().find(|p| !p.is_file()).unwrap();

    swap(&f, "first", None);
    named(&f, "path:/card");
    f.put("A", "GBA/Mine.gba", &fx::gba_tagged(8));
    let refused = undo(&f, &job);
    assert!(
        matches!(&refused, Err(WriteError::OtherDisk(p)) if *p == f.root()),
        "{refused:?}"
    );
    assert!(!gone.exists());

    swap(&f, "second", Some("first"));
    undo(&f, &job).unwrap();
    assert!(gone.is_file());
    set_disk_hook(None);
}
