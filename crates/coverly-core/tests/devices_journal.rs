//! What the computer keeps of a copy to a device (devices spec V44): enough
//! to go on with it, to undo it, and to know the card without its row.

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use coverly_core::devices::journal::{
    device_job, DeviceJournal, DeviceTag, GameState, OpenFile, OpenGame, ReadyFile,
};
use coverly_core::devices::lease::StorageLease;
use coverly_core::devices::plan::{PlannedFile, PlannedGame};
use coverly_core::devices::DeviceError;
use coverly_core::library::new_id;
use coverly_core::write::{
    group_members, list_jobs, new_group_id, prune_jobs_at, undo_group, undo_job,
    undo_jobs_in_order, undo_last, JobKind, JobMeta, JournalTag, OverwritePolicy, WriteError,
    Writer,
};
use pair::Pair;
use tempfile::TempDir;

fn tag(storage: &str) -> DeviceTag {
    DeviceTag {
        device: new_id(),
        storage: storage.into(),
        nickname: "Mi consola".into(),
        volume_id: "uuid:CARD".into(),
        volume_weak: false,
        serial: Some(7),
        label: Some("CARD".into()),
        rel_path: String::new(),
        card_id: None,
        library: new_id(),
    }
}

fn planned(n: usize) -> PlannedGame {
    PlannedGame {
        in_list: None,
        of: Default::default(),
        game: format!("game-{n}"),
        title: format!("Game {n}"),
        system: "snes".into(),
        files: vec![PlannedFile {
            root_id: "root".into(),
            from: format!("snes/{n}.sfc"),
            to: format!("roms/snes/{n}.sfc"),
            size: 10,
            mtime_ns: 1,
            entry: None,
        }],
        new_folder: None,
        renamed: None,
        warn: Vec::new(),
    }
}

fn open(j: &DeviceJournal, n: usize) -> OpenGame {
    let g = planned(n);
    OpenGame {
        in_list: None,
        of: Default::default(),
        game: g.game,
        title: g.title,
        system: g.system,
        files: (g.files.into_iter())
            .map(|f| OpenFile {
                temp: format!("roms/snes/.coverly-{}-{n}.tmp", j.job()),
                root_id: f.root_id,
                from: f.from,
                to: f.to,
                size: f.size,
                mtime_ns: f.mtime_ns,
                entry: f.entry,
            })
            .collect(),
        folder: None,
        dirs: Vec::new(),
    }
}

fn ready() -> Vec<ReadyFile> {
    vec![ReadyFile {
        crc32: "0A0B0C0D".into(),
        sha1: "AB".repeat(20),
        mtime_ns: 2,
    }]
}

/// The folders of a card and of the data of Coverly.
fn places() -> (TempDir, std::path::PathBuf, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let (card, data) = (base.join("card"), base.join("data"));
    std::fs::create_dir_all(card.join("roms/snes")).unwrap();
    (tmp, card, data)
}

fn begin(card: &Path, data: &Path, group: Option<&str>, games: usize) -> DeviceJournal {
    let games: Vec<PlannedGame> = (0..games).map(planned).collect();
    let group = group.map(str::to_string);
    DeviceJournal::begin(card, data, tag(&new_id()), group, &games).unwrap()
}

/// A job that copied one game of two, and was cut.
fn cut(card: &Path, data: &Path, group: Option<&str>) -> String {
    cut_here(begin(card, data, group, 2))
}

fn cut_here(mut j: DeviceJournal) -> String {
    let game = open(&j, 0);
    j.open(0, game).unwrap();
    j.ready(0, ready()).unwrap();
    j.done(0).unwrap();
    let game = open(&j, 1);
    j.open(1, game).unwrap();
    j.job().to_string()
}

fn journal(data: &Path, job: &str) -> std::path::PathBuf {
    data.join("jobs").join(format!("{job}.jsonl"))
}

#[test]
fn it_says_what_was_done_and_what_was_planned() {
    let (_tmp, card, data) = places();
    let tag = tag(&new_id());
    let games = [planned(0), planned(1)];
    let job = cut_here(DeviceJournal::begin(&card, &data, tag.clone(), None, &games).unwrap());
    let read = device_job(&data, &job).unwrap();
    assert_eq!(
        (&read.tag, &*read.root, read.complete),
        (&tag, &*card, false)
    );
    assert_eq!(read.planned, games);
    let states: Vec<GameState> = read.games.iter().map(|g| g.state.clone()).collect();
    assert_eq!(states, [GameState::Done, GameState::Open]);
    assert_eq!(read.games[0].ready.as_deref(), Some(&*ready()));
    let listed = list_jobs(&data).unwrap().remove(0);
    assert_eq!((listed.kind, listed.entries), (JobKind::Device, 1));
    assert_eq!(listed.device, Some(tag));
    assert!(!listed.complete && !listed.undone);

    // Taken up again, that game is another one, and an undone one is not
    // counted.
    let mut j = DeviceJournal::resume(&card, &data, &job).unwrap();
    let mut game = open(&j, 1);
    game.dirs = vec!["roms/new".into()];
    j.open(1, game).unwrap();
    j.dropped(1, "changed").unwrap();
    j.undone(0).unwrap();
    j.finish().unwrap();
    let read = device_job(&data, &job).unwrap();
    assert!(read.complete);
    assert_eq!(read.games.len(), 2);
    assert_eq!(read.games[0].state, GameState::Undone);
    let why = GameState::Dropped("changed".into());
    assert_eq!((&read.games[1].state, read.games[1].item), (&why, 1));
    assert_eq!(list_jobs(&data).unwrap()[0].entries, 0);
}

#[test]
fn an_undo_of_another_kind_refuses_it_whole() {
    let (_tmp, card, data) = places();
    let library = data.with_file_name("library");
    std::fs::create_dir_all(&library).unwrap();
    let group = new_group_id();
    let meta = JobMeta {
        tag: JournalTag {
            group: Some(group.clone()),
            ..JournalTag::default()
        },
        ..JobMeta::default()
    };
    let mut w = Writer::begin_with(&library, &data, meta).unwrap();
    let art = library.join("a.png");
    w.write(&art, b"art", OverwritePolicy::Never).unwrap();
    let fill = w.finish().unwrap();
    let job = cut(&card, &data, Some(&group));
    assert_eq!(group_members(&data, &job).unwrap().len(), 2);

    let before = std::fs::read(journal(&data, &job)).unwrap();
    let refused = |r: Result<(), WriteError>| {
        assert!(
            matches!(&r, Err(WriteError::DeviceJob(j)) if *j == job),
            "{r:?}"
        );
        assert!(art.is_file());
    };
    refused(undo_job(&data, &job).map(drop));
    refused(undo_last(&data).map(drop));
    refused(undo_group(&data, &fill).map(drop));
    refused(undo_group(&data, &job).map(drop));
    refused(undo_jobs_in_order(&data, &[fill.clone(), job.clone()]).map(drop));
    assert_eq!(std::fs::read(journal(&data, &job)).unwrap(), before);
    undo_job(&data, &fill).unwrap();
    assert!(!art.exists());
}

/// A journal of 0.6.1, as it is on the disk of whoever updates.
#[test]
fn todays_journals_can_still_be_undone() {
    let (_tmp, card, data) = places();
    let art = card.join("a.png");
    std::fs::write(&art, b"art").unwrap();
    let job = "20261224T100000Z-0001-0000";
    let sha1 = coverly_core::write::sha1_hex(b"art");
    let lines = [
        serde_json::json!({"type": "header", "job": job, "root": card, "kind": "fill",
            "created_at": "2026-12-24T10:00:00Z", "group": "g", "location":
            {"library_id": "l", "root_id": "r"}, "disks": {"root": {"id": "uuid:X"}}}),
        serde_json::json!({"type": "entry", "target": art, "op": {"kind": "created"},
            "sha1": sha1}),
        serde_json::json!({"type": "done"}),
    ];
    std::fs::create_dir_all(data.join("jobs")).unwrap();
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    std::fs::write(journal(&data, job), text).unwrap();
    assert_eq!(list_jobs(&data).unwrap()[0].device, None);
    assert_eq!(
        undo_last(&data).unwrap().removed,
        std::slice::from_ref(&art)
    );
    assert!(!art.exists());
}

#[test]
fn a_torn_last_line_is_cut() {
    let (_tmp, card, data) = places();
    let job = cut(&card, &data, None);
    let path = journal(&data, &job);
    let whole = std::fs::read(&path).unwrap();
    // Half a line that would say that the second game is there.
    let mut torn = whole.clone();
    torn.extend(br#"{"type":"entry","target":"roms/snes/1.sfc","op":{"kind":"game-re"#);
    std::fs::write(&path, &torn).unwrap();
    assert_eq!(
        device_job(&data, &job).unwrap().games[1].state,
        GameState::Open
    );
    let mut j = DeviceJournal::resume(&card, &data, &job).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), whole);
    j.ready(1, ready()).unwrap();
    assert_eq!(
        device_job(&data, &job).unwrap().games[1].state,
        GameState::Ready
    );
}

/// Cut right before its newline, a line reads as whole. Whoever reads the
/// journal and whoever goes on with it say the same: it is not there.
#[test]
fn a_last_line_without_its_newline_is_torn_for_all() {
    let (_tmp, card, data) = places();
    let mut j = begin(&card, &data, None, 1);
    let game = open(&j, 0);
    j.open(0, game).unwrap();
    j.ready(0, ready()).unwrap();
    let job = j.job().to_string();
    drop(j);
    let path = journal(&data, &job);
    let mut bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes.pop(), Some(b'\n'));
    std::fs::write(&path, bytes).unwrap();
    let read = device_job(&data, &job).unwrap();
    assert_eq!(read.games[0].state, GameState::Open);
    drop(DeviceJournal::resume(&card, &data, &job).unwrap());
    assert_eq!(device_job(&data, &job).unwrap(), read);
}

#[test]
fn a_paused_job_is_never_pruned() {
    let (_tmp, card, data) = places();
    let paused = cut(&card, &data, None);
    let ended: Vec<String> = (0..3)
        .map(|_| {
            let mut j = begin(&card, &data, None, 1);
            j.dropped(0, "missing").unwrap();
            j.finish().unwrap()
        })
        .collect();
    let left = |keep, days, at| {
        prune_jobs_at(&data, keep, days, at).unwrap();
        let jobs = list_jobs(&data).unwrap();
        jobs.into_iter().map(|j| j.job).collect::<Vec<_>>()
    };
    let now = SystemTime::now();
    assert_eq!(left(1, 90, now).len(), 4);
    let later = now + Duration::from_secs(400 * 86_400);
    assert_eq!(left(1, 90, later), [ended[2].clone(), paused.clone()]);
    assert_eq!(left(0, 0, later), std::slice::from_ref(&paused));
    // With what it was going to copy.
    assert_eq!(device_job(&data, &paused).unwrap().planned.len(), 2);
}

/// The newest member of a group does not decide for the others.
#[test]
fn a_group_is_kept_for_any_of_its_members() {
    let (_tmp, card, data) = places();
    let group = new_group_id();
    let paused = cut(&card, &data, Some(&group));
    for of in [Some(group), None] {
        let meta = JobMeta {
            tag: JournalTag {
                group: of,
                ..JournalTag::default()
            },
            ..JobMeta::default()
        };
        let mut w = Writer::begin_with(&card, &data, meta).unwrap();
        w.write(&card.join("a.png"), b"a", OverwritePolicy::Backup)
            .unwrap();
        w.finish().unwrap();
    }
    prune_jobs_at(&data, 0, 0, SystemTime::now()).unwrap();
    let jobs = list_jobs(&data).unwrap();
    let kinds: Vec<JobKind> = jobs.iter().map(|j| j.kind).collect();
    assert_eq!(kinds, [JobKind::Fill, JobKind::Device]);
    assert_eq!(jobs[1].job, paused);
}

const HOLDS: &str = "COVERLY_TEST_HOLDS_LEASE";

/// Not a test of its own: the program that holds a lease, when it is asked.
#[test]
fn holds_a_lease() {
    let Ok(at) = std::env::var(HOLDS) else {
        return;
    };
    let (dir, storage) = at.split_once('|').unwrap();
    let _lease = StorageLease::take(Path::new(dir), storage).unwrap();
    std::fs::write(Path::new(dir).join("holding"), b"").unwrap();
    std::thread::sleep(Duration::from_secs(60));
}

#[test]
fn the_lease_is_free_when_its_program_dies() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, storage) = (tmp.path(), new_id());
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["holds_a_lease", "--exact", "--nocapture"])
        .env(HOLDS, format!("{}|{storage}", dir.display()))
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..500 {
        if dir.join("holding").exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let busy = StorageLease::take(dir, &storage);
    assert!(matches!(busy, Err(DeviceError::Working)), "{busy:?}");
    // Another card is not in its way.
    StorageLease::take(dir, &new_id()).unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    let mine = StorageLease::take(dir, &storage).unwrap();
    assert!(StorageLease::take(dir, &storage).is_err());
    drop(mine);
    StorageLease::take(dir, &storage).unwrap();
}

#[test]
fn a_lease_is_of_a_storage_and_of_no_other_file() {
    let tmp = tempfile::tempdir().unwrap();
    for id in ["", "../../x", "a/b"] {
        assert!(StorageLease::take(tmp.path(), id).is_err(), "{id}");
    }
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
}

#[test]
fn a_forgotten_device_keeps_its_undo() {
    let mut p = Pair::new(&[("snes/A.sfc", b"a game")]);
    let d = p.add("console");
    let data = p.path("data");
    let own = DeviceTag::of(&p.f.db, &d.storages[0].id).unwrap();
    assert_eq!(
        (&*own.nickname, &*own.volume_id),
        ("console", "uuid:console")
    );
    let games = [planned(0), planned(1)];
    let begun = DeviceJournal::begin(&p.path("console"), &data, own.clone(), None, &games);
    let job = cut_here(begun.unwrap());
    p.f.db.forget_device(&d.id).unwrap();
    assert!(p.f.db.device(&d.id).is_err());
    let read = device_job(&data, &job).unwrap();
    assert_eq!((read.tag, read.games.len()), (own, 2));
    assert!(list_jobs(&data).unwrap()[0].undoable);
}

/// It took nothing from the library and put nothing in it: undoing an older
/// job there does not have to undo a copy first.
#[test]
fn it_is_not_a_later_job_of_the_library() {
    let (_tmp, card, data) = places();
    let mut w = Writer::begin(&card, &data).unwrap();
    w.write(&card.join("a.png"), b"art", OverwritePolicy::Never)
        .unwrap();
    let fill = w.finish().unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    let copy = cut(&card, &data, None);
    let all: Vec<String> = (list_jobs(&data).unwrap().into_iter())
        .map(|j| j.job)
        .collect();
    assert_eq!(all, [copy, fill.clone()]);
    assert!(coverly_core::write::later_jobs(&data, &fill)
        .unwrap()
        .is_empty());
}
