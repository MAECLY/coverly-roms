//! `coverly device import`, `device sync --both-ways` and the undo of what
//! came, on folders that play the part of cards.

mod common;
#[path = "../../coverly-core/tests/devices_fx/mod.rs"]
mod devices_fx;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use devices_fx::{noise, put, tree, Entry, T};
use predicates::prelude::PredicateBooleanExt;
use predicates::str::contains;
use serde_json::Value;
use tempfile::TempDir;

const YES: &str = "--yes-this-card";

struct Cards {
    _tmp: TempDir,
    base: PathBuf,
    id: String,
}

impl Cards {
    /// The library has `A` and `Same`. The card has `Same`, eight games of its
    /// own with a save, and a licence.
    fn new() -> Cards {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let mut c = Cards {
            _tmp: tmp,
            base,
            id: String::new(),
        };
        c.put("Library", "gba/A.gba", 500);
        c.put("Library", "gba/Same.gba", 600);
        c.put("Uno", "roms/gba/Same.gba", 600);
        for i in 0..8 {
            c.put("Uno", &format!("roms/gba/Game {i}.gba"), 700 + i);
        }
        c.put("Uno", "roms/gba/Game 0.srm", 64);
        std::fs::create_dir_all(c.card().join("system")).unwrap();
        std::fs::write(c.card().join("system/batocera.conf"), "").unwrap();
        (c.run(&["library", "create", "--name", "Mi biblioteca"]))
            .arg("--location")
            .arg(c.library())
            .assert()
            .success();
        c.run(&["library", "scan"]).assert().success();
        let card = c.card();
        let added = c.json(&["add", card.to_str().unwrap(), "--name", "Uno"]);
        c.id = added["device"]["id"].as_str().unwrap().into();
        c
    }

    fn volume(&self, name: &str) -> PathBuf {
        self.base.join("volumes").join(name)
    }

    fn card(&self) -> PathBuf {
        self.volume("Uno")
    }

    fn library(&self) -> PathBuf {
        self.volume("Library")
    }

    fn put(&self, volume: &str, rel: &str, size: usize) {
        put(&self.volume(volume), rel, &noise(size), T);
    }

    fn run(&self, args: &[&str]) -> Command {
        let mut cmd = common::coverly();
        cmd.env("COVERLY_TEST_VOLUMES", self.base.join("volumes"))
            .args(args)
            .arg("--library-dir")
            .arg(self.base.join("app/library"));
        if args[0] == "device" {
            cmd.arg("--cache-dir").arg(self.base.join("app/cache"));
        }
        cmd
    }

    fn json(&self, args: &[&str]) -> Value {
        let out = (self.run(&[&["device"], args].concat()).arg("--json"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// With the journals beside the library.
    fn writes(&self, args: &[&str]) -> Command {
        let mut cmd = self.run(args);
        cmd.arg("--data-dir").arg(self.base.join("app/data"));
        cmd
    }

    fn import(&self, more: &[&str]) -> Command {
        self.writes(&[&["device", "import", &self.id], more].concat())
    }

    fn sync(&self, more: &[&str]) -> Command {
        let both = ["device", "sync", &self.id, "--both-ways"];
        self.writes(&[&both, more].concat())
    }

    fn value(mut cmd: Command) -> Value {
        let out = cmd.arg("--json").output().unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn undo(&self, job: &str) -> Command {
        self.writes(&["undo", "--job", job])
    }

    fn unplug(&self) {
        std::fs::rename(self.card(), self.base.join("Uno")).unwrap();
    }

    fn plug(&self) {
        std::fs::rename(self.base.join("Uno"), self.card()).unwrap();
    }

    fn state(&self) -> [BTreeMap<String, Entry>; 2] {
        [tree(&self.card()), tree(&self.library())]
    }

    /// The games of the library, by their names.
    fn games(&self) -> Vec<String> {
        let all = tree(&self.library()).into_keys();
        let names = all.filter_map(|n| Some(n.rsplit('/').next()?.to_string()));
        names.filter(|n| n.ends_with(".gba")).collect()
    }
}

fn job_of(done: &Value) -> String {
    let jobs = done["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 1, "{done:#}");
    jobs[0].as_str().unwrap().into()
}

const GAME: &str = "roms/gba/Game 0.gba";

#[test]
fn it_lists_what_is_only_on_the_card_and_writes_nothing() {
    let c = Cards::new();
    let before = c.state();
    (c.import(&[]).assert().success()).stdout(
        contains("8 games would be brought from Uno")
            .and(contains("These stay on Uno: saved games (1)"))
            .and(contains("Nothing was written; use --apply")),
    );
    let plan = Cards::value(c.import(&[]));
    assert_eq!(plan["games"].as_array().unwrap().len(), 8);
    assert_eq!(plan["written"], false);
    assert_eq!(plan["stays"]["saves"], 1);
    let one = Cards::value(c.import(&["--game", GAME]));
    assert_eq!(one["games"][0]["from"], GAME);
    assert_eq!(one["games"].as_array().unwrap().len(), 1);
    assert!(c.state() == before);
}

#[test]
fn it_brings_what_is_said_and_the_undo_takes_it_back() {
    let c = Cards::new();
    let before = c.state();
    let done = Cards::value(c.import(&["--game", GAME, "--apply"]));
    assert_eq!(done["brought"][0]["title"], "Game 0", "{done:#}");
    assert!(tree(&c.card()) == before[0]);
    assert_eq!(c.games().len(), 3);
    assert!(!tree(&c.library()).into_keys().any(|n| n.ends_with(".srm")));
    // It is not offered again, and it is one of the library.
    let again = Cards::value(c.import(&[]));
    assert_eq!(again["games"].as_array().unwrap().len(), 7);
    let job = job_of(&done);
    (c.writes(&["undo", "--list"]).assert().success())
        .stdout(contains(&*job).and(contains("brought from Uno")));
    (c.undo(&job).assert().success()).stdout(contains("1 game removed from the library"));
    assert_eq!(c.games(), ["A.gba", "Same.gba"]);
    assert!(tree(&c.card()) == before[0]);
    c.undo(&job).assert().code(1);

    (c.import(&["--all", "--apply"]).assert().success())
        .stdout(contains("Brought 8 games from Uno"));
    assert_eq!(c.games().len(), 10);
}

/// Without its card, the undo cannot know that the games are there too.
#[test]
fn an_undo_without_the_card_waits() {
    let c = Cards::new();
    let job = job_of(&Cards::value(c.import(&["--all", "--apply"])));
    c.unplug();
    (c.undo(&job).assert().code(3)).stderr(contains("8 games not undone: connect Uno"));
    assert_eq!(c.games().len(), 10);
    c.plug();
    c.undo(&job).assert().success();
    assert_eq!(c.games().len(), 2);
}

#[test]
fn the_only_copy_stays() {
    let c = Cards::new();
    let job = job_of(&Cards::value(c.import(&["--all", "--apply"])));
    std::fs::remove_file(c.card().join(GAME)).unwrap();
    (c.undo(&job).assert().success())
        .stdout(contains("7 games removed").and(contains("kept Game 0: it is the only copy")));
    assert!(c.games().contains(&"Game 0.gba".to_string()));
}

#[test]
fn exit_codes() {
    let c = Cards::new();
    let before = c.state();
    for wrong in [
        &["--apply"][..],
        &["--all", "--game", GAME],
        &["--game", "nope"],
        &["--large", "--all"],
        &["--resume", "x"],
        &["--apply", "--resume", "x"],
        &["--apply", "--resume", "x", "--all"],
    ] {
        c.import(wrong).assert().code(2);
    }
    // All of them stay.
    let same = ["--game", "roms/gba/Same.gba", "--apply"];
    (c.import(&same).assert().code(1)).stderr(contains("1 game not brought"));
    let big = ["--all", "--apply"];
    (c.import(&big)
        .env("COVERLY_TEST_LARGE_TRANSFER", "10")
        .assert())
    .code(1);
    assert!(c.state() == before);
    // Nothing is left to bring, and nothing went wrong.
    let job = job_of(&Cards::value(c.import(&big)));
    (c.import(&big).assert().success()).stdout(contains("Nothing would be brought"));
    Cards::value(c.import(&big));
    let ended = ["--apply", "--resume", &job];
    (c.import(&ended).assert().code(1)).stderr(
        contains("ended already")
            .and(contains(format!("coverly undo --job {job}")))
            .and(contains("damaged").not()),
    );
    c.unplug();
    c.import(&[]).assert().code(3);
    c.import(&["--all", "--apply"]).assert().code(3);
}

#[test]
fn a_taken_name_gets_another_if_it_is_said() {
    let c = Cards::new();
    let to = Cards::value(c.import(&["--game", GAME]))["games"][0]["to"].clone();
    c.put("Library", to.as_str().unwrap(), 9000);
    let args = ["--game", GAME, "--apply"];
    (c.import(&args).assert().code(1)).stdout(contains("already; --other-name"));
    let done = Cards::value(c.import(&["--other-name", GAME, "--apply"]));
    assert_eq!(done["brought"].as_array().unwrap().len(), 1);
    assert!(
        c.games().iter().any(|n| n.contains("(Uno)")),
        "{:?}",
        c.games()
    );
    assert_eq!(
        std::fs::read(c.library().join(to.as_str().unwrap())).unwrap(),
        noise(9000)
    );
}

/// The advice leads somewhere: that command reads what is in doubt.
#[test]
fn what_may_be_there_is_told_for_sure_after_a_check() {
    let c = Cards::new();
    c.put("Uno", "roms/gba/Same copy.gba", 600);
    let copy = ["--game", "roms/gba/Same copy.gba"];
    c.json(&["compare", &c.id]);
    (c.import(&copy).assert().success()).stdout(contains("compare --check"));
    (c.run(&["device", "compare", &c.id, "--check"]).assert())
        .success()
        .stderr(contains("Same copy").and(contains("Game 0").not()));
    (c.import(&copy).assert().success()).stdout(contains("the library has it: gba/Same.gba"));
}

/// The ones that the library has already are no failure: they would be one
/// every time. Any other that does not come is.
#[test]
fn what_did_not_come_is_told_at_the_end() {
    let c = Cards::new();
    c.put("Uno", "roms/dos/GO/GO.EXE", 5000);
    c.put("Uno", "roms/dos/GO/GO.DAT", 9000);
    c.put("Uno", "roms/gba/Same copy.gba", 600);
    let all = ["--all", "--apply"];
    // One comes, and what stays is told too.
    let some = ["--game", GAME, "--game", "roms/dos/GO/GO.EXE", "--apply"];
    let out = c.import(&some).arg("--json").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let done: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(done["brought"].as_array().unwrap().len(), 1);
    assert_eq!(done["left"][0]["title"], "GO", "{done:#}");
    c.undo(&job_of(&done)).assert().success();
    (c.import(&some).assert().code(1))
        .stdout(contains("Brought 1 game").and(contains("GO (dos): its folder has 1 file")))
        .stderr(contains("1 game not brought"));

    // Only what the library has is left.
    std::fs::remove_dir_all(c.card().join("roms/dos")).unwrap();
    c.import(&all).assert().code(1); // It may have the copy: nobody read it.
    (c.run(&["device", "compare", &c.id, "--check"]).assert()).success();
    let left = Cards::value(c.import(&all));
    assert_eq!(left["left"].as_array().unwrap().len(), 1, "{left:#}");
    (c.import(&all).assert().success()).stdout(contains("the library has it"));
    // With another that comes, too, in both ways of bringing.
    c.put("Uno", "roms/gba/New.gba", 1600);
    (c.import(&all).assert().success()).stdout(contains("Brought 1 game"));
    c.put("Uno", "roms/gba/Newer.gba", 1700);
    let both = ["--answer", "only-device=bring", "--apply", YES];
    (c.sync(&both).assert().success()).stdout(contains("Brought 1 game"));
    // And one that cannot come is told there too.
    c.put("Uno", "roms/gba/Last.gba", 1800);
    c.put("Uno", "roms/dos/GO/GO.EXE", 5000);
    c.put("Uno", "roms/dos/GO/GO.DAT", 9000);
    let out = c.sync(&both).arg("--json").output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let done: Value = serde_json::from_slice(&out.stdout).unwrap();
    let told: Vec<&Value> = [&done["left"], &done["bring"]["left"]]
        .into_iter()
        .flat_map(|l| l.as_array().unwrap())
        .filter(|g| g["title"] == "GO")
        .collect();
    assert_eq!(told.len(), 1, "{done:#}");
}

/// The location is scanned as the settings say.
#[test]
fn an_import_does_not_lose_the_hidden_games() {
    let c = Cards::new();
    c.put("Library", "gba/.Hidden.gba", 1500);
    let file = c.base.join("settings.json");
    let mut settings = coverly_core::settings::Settings::default();
    settings.library.include_hidden = true;
    std::fs::write(&file, serde_json::to_string(&settings).unwrap()).unwrap();
    let listed = || {
        let db = coverly_core::library::LibraryDb::open(&c.base.join("app/library")).unwrap();
        let sql = "SELECT count(*) FROM games WHERE rel_path LIKE '%.Hidden.gba'
                     AND missing_since IS NULL";
        db.conn()
            .query_row(sql, [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    let set = |mut cmd: Command| {
        cmd.env("COVERLY_SETTINGS", &file);
        cmd
    };
    let done = Cards::value(set(c.import(&["--game", GAME, "--apply"])));
    assert_eq!(listed(), 1);
    set(c.undo(&job_of(&done))).assert().success();
    assert_eq!(listed(), 1);
}

/// What was copied is told, also when what comes after it cannot be planned.
#[test]
fn a_copy_is_told_when_the_import_after_it_fails() {
    let c = Cards::new();
    wants_all(&c);
    let db = coverly_core::library::LibraryDb::open(&c.base.join("app/library")).unwrap();
    db.conn()
        .execute_batch(
            "CREATE TRIGGER broken AFTER INSERT ON device_left BEGIN
               UPDATE files SET size = 'x' WHERE rel_path LIKE '%Same.gba';
             END",
        )
        .unwrap();
    drop(db);
    let all = ["--answer", "only-device=bring", "--apply", YES];
    let out = c.sync(&all).output().unwrap();
    assert!(c.card().join("roms/gba/A.gba").exists(), "{out:?}");
    assert!(!out.status.success(), "{out:?}");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(text.contains("To undo it"), "{out:?}");
    assert!(!text.contains("Nothing to bring"), "{out:?}");
    assert!(!out.stderr.is_empty());
}

#[test]
fn a_game_without_its_data_is_told() {
    let c = Cards::new();
    c.put("Uno", "roms/dos/QUAKE/QUAKE.EXE", 5000);
    c.put("Uno", "roms/dos/QUAKE/ID1/PAK0.PAK", 9000);
    (c.import(&["--all"]).assert().success()).stdout(contains(
        "QUAKE (dos): its folder has 1 file that Coverly does not know",
    ));
    let done = c.import(&["--all", "--apply"]).output().unwrap();
    assert_eq!(done.status.code(), Some(1), "{done:?}");
    assert_eq!(size_of(&c.library(), "QUAKE"), 0);
}

/// Windows does not let a file have such a name.
#[cfg(unix)]
#[test]
fn titles_are_one_line() {
    let c = Cards::new();
    c.put("Uno", "roms/gba/Bad\u{1b}[2J\nBrought.gba", 4000);
    c.json(&["compare", &c.id]);
    for args in [&[][..], &["--all", "--apply"]] {
        let out = c.import(args).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(!text.contains('\u{1b}'), "{text}");
        assert!(
            !text.lines().any(|l| l.starts_with("Brought.gba")),
            "{text}"
        );
    }
}

fn size_of(dir: &Path, name: &str) -> u64 {
    (tree(dir).into_iter())
        .filter(|(rel, _)| rel.contains(name))
        .filter_map(|(rel, _)| Some(dir.join(rel).metadata().ok()?.len()))
        .max()
        .unwrap_or(0)
}

/// An import killed in the middle of a big game.
fn cut() -> (Cards, String) {
    let c = Cards::new();
    let to = c.base.join("app/data");
    let job = cut_in(&c, &to, |cmd| {
        cmd.arg("--data-dir").arg(&to);
    });
    (c, job)
}

/// The same, with its journal in `data`, which `say` tells.
fn cut_in(c: &Cards, data: &Path, say: impl Fn(&mut std::process::Command)) -> String {
    c.put("Uno", "roms/gba/Long.gba", 64 << 20);
    c.json(&["compare", &c.id]);
    let mut cmd = common::coverly_child();
    cmd.env("COVERLY_TEST_VOLUMES", c.base.join("volumes"))
        .args(["device", "import", &c.id, "--all", "--apply"])
        .arg("--library-dir")
        .arg(c.base.join("app/library"))
        .arg("--cache-dir")
        .arg(c.base.join("app/cache"))
        .stdout(std::process::Stdio::null());
    say(&mut cmd);
    let mut child = cmd.spawn().unwrap();
    let since = std::time::Instant::now();
    let big = |c: &Cards| {
        let all = walk(&c.library());
        all.iter()
            .any(|p| p.metadata().is_ok_and(|m| m.len() > 1 << 20))
    };
    while !big(c) {
        assert!(child.try_wait().unwrap().is_none(), "it ended before");
        assert!(since.elapsed().as_secs() < 60, "it never got there");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    let jobs = std::fs::read_dir(data.join("jobs")).unwrap();
    let names = jobs.map(|e| e.unwrap().file_name().into_string().unwrap());
    let mut jobs = names.filter_map(|n| Some(n.strip_suffix(".jsonl")?.to_string()));
    jobs.next().unwrap()
}

/// Without `--data-dir`, the journals are in the folder that the settings
/// say, which is the one of the app: `the_jobs_are_in_the_folder_of_the_user`,
/// in its tests.
#[test]
fn the_jobs_are_in_the_folder_of_the_settings() {
    for back in [false, true] {
        let c = Cards::new();
        let (file, folder) = (c.base.join("settings.json"), c.base.join("Backups"));
        let mut settings = coverly_core::settings::Settings::default();
        settings.safety.backup_dir = Some(folder.clone());
        std::fs::write(&file, serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(settings.data_dir(Path::new("other")), folder);
        let job = cut_in(&c, &folder, |cmd| {
            cmd.env("COVERLY_SETTINGS", &file);
        });
        let set = |args: &[&str]| {
            let mut cmd = c.run(args);
            cmd.env("COVERLY_SETTINGS", &file);
            cmd
        };
        if !back {
            set(&["device", "import", &c.id, "--apply", "--resume", &job])
                .assert()
                .success();
            assert_eq!(c.games().len(), 11);
        }
        set(&["undo", "--job", &job]).assert().success();
        assert_eq!(c.games(), ["A.gba", "Same.gba"]);
    }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match e.path().is_dir() {
            true => out.extend(walk(&e.path())),
            false => out.push(e.path()),
        }
    }
    out
}

#[test]
fn one_that_was_cut_goes_on_or_back() {
    for back in [false, true] {
        let (c, job) = cut();
        let card = tree(&c.card());
        (c.import(&["--all", "--apply"]).assert().code(1))
            .stderr(contains(format!("--resume {job}")));
        let forget = ["device", "forget", &c.id];
        let import = format!("device import {} --apply --resume {job}", c.id);
        (c.writes(&forget).assert().code(1)).stderr(contains(import));
        // The ways of other jobs say which one is its own.
        let sync = ["device", "sync", &c.id, "--apply", "--resume", &job, YES];
        (c.writes(&sync).assert().code(2)).stderr(contains("device import ID --apply --resume"));
        let mut organize = common::coverly();
        (organize
            .arg("organize")
            .arg(c.card())
            .arg("--resume")
            .arg(&job))
        .arg("--data-dir")
        .arg(c.base.join("app/data"))
        .arg("--library-dir")
        .arg(c.base.join("app/library"));
        (organize.assert().code(2)).stderr(contains("device import").and(contains(&*job)));
        if back {
            c.undo(&job).assert().success();
            assert_eq!(c.games(), ["A.gba", "Same.gba"]);
        } else {
            let done = Cards::value(c.import(&["--apply", "--resume", &job]));
            assert_eq!(job_of(&done), job);
            assert_eq!(c.games().len(), 11);
            assert_eq!(size_of(&c.library(), "Long.gba"), 64 << 20);
            c.undo(&job).assert().success();
            assert_eq!(c.games().len(), 2);
        }
        assert!(tree(&c.card()) == card);
    }
}

/// A newer import over the same folder goes first, and only if it is said.
#[test]
fn newer_jobs_are_undone_first_if_it_is_said() {
    let c = Cards::new();
    let first = job_of(&Cards::value(c.import(&["--game", GAME, "--apply"])));
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let other = ["--game", "roms/gba/Game 1.gba", "--apply"];
    let second = job_of(&Cards::value(c.import(&other)));
    let games = c.games();
    (c.undo(&first).assert().code(1)).stderr(contains(&*second).and(contains("--include-later")));
    assert_eq!(c.games(), games);
    c.undo(&first).arg("--include-later").assert().success();
    assert_eq!(c.games(), ["A.gba", "Same.gba"]);
}

/// An import of a folder of this computer, with a newer one of a card over it:
/// each is undone its own way.
#[test]
fn an_older_job_of_another_kind_goes_after_the_import() {
    let c = Cards::new();
    let mut nes = noise(16 + (1 << 14) + (1 << 13));
    nes[..16].copy_from_slice(b"NES\x1a\x01\x01\0\0\0\0\0\0\0\0\0\0");
    put(&c.base.join("Loose"), "nes/Loose.nes", &nes, T);
    let has_loose = || size_of(&c.library(), "Loose.nes") > 0;
    let loose = c.base.join("Loose");
    let args = ["library", "import", loose.to_str().unwrap(), "--apply"];
    let out = c.writes(&args).output().unwrap();
    assert!(has_loose(), "{out:?}");
    let jobs = std::fs::read_dir(c.base.join("app/data/jobs")).unwrap();
    let names = jobs.map(|e| e.unwrap().file_name().into_string().unwrap());
    let mut jobs = names.filter_map(|n| Some(n.strip_suffix(".jsonl")?.to_string()));
    let older = jobs.next().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let newer = job_of(&Cards::value(c.import(&["--all", "--apply"])));
    let games = c.games();
    (c.undo(&older).assert().code(1)).stderr(contains(&*newer));
    // Without the card the import waits, and the older one is not touched.
    c.unplug();
    c.undo(&older).arg("--include-later").assert().code(3);
    assert!(has_loose() && c.games() == games);
    c.plug();
    c.undo(&older).arg("--include-later").assert().success();
    assert!(!has_loose());
    assert_eq!(c.games(), ["A.gba", "Same.gba"]);
}

/// The newer one cannot go whole: the older one is not touched.
#[test]
fn an_undo_stops_at_the_one_that_waits() {
    let c = Cards::new();
    let first = job_of(&Cards::value(c.import(&["--game", GAME, "--apply"])));
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let other = ["--game", "roms/gba/Game 1.gba", "--apply"];
    Cards::value(c.import(&other));
    c.unplug();
    c.undo(&first).arg("--include-later").assert().code(3);
    assert_eq!(c.games().len(), 4);
    c.plug();
    std::fs::remove_file(c.card().join("roms/gba/Game 1.gba")).unwrap();
    // One that stays, whole and told, stops nothing.
    (c.undo(&first).arg("--include-later").assert().success())
        .stdout(contains("kept Game 1: it is the only copy"));
    assert_eq!(c.games(), ["A.gba", "Game 1.gba", "Same.gba"]);
}

/// Nor does it stop the undo of the older ones later.
#[test]
fn an_import_that_kept_a_game_is_not_in_the_way() {
    let c = Cards::new();
    let first = job_of(&Cards::value(c.import(&["--game", GAME, "--apply"])));
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let other = ["--game", "roms/gba/Game 1.gba", "--apply"];
    let second = job_of(&Cards::value(c.import(&other)));
    std::fs::remove_file(c.card().join("roms/gba/Game 1.gba")).unwrap();
    c.undo(&second).assert().success();
    // The last one that can be undone is the older one now.
    (c.writes(&["undo"]).assert().code(1)).stderr(contains(format!("coverly undo --job {first}")));
    c.undo(&first).assert().success();
    assert_eq!(c.games(), ["A.gba", "Game 1.gba", "Same.gba"]);
    c.put("Uno", "roms/gba/Game 1.gba", 701);
    c.undo(&second).assert().success();
    assert_eq!(c.games(), ["A.gba", "Same.gba"]);
}

/// Undoing the last job never takes what came from a card in silence.
#[test]
fn a_plain_undo_names_the_job() {
    let c = Cards::new();
    let job = job_of(&Cards::value(c.import(&["--all", "--apply"])));
    (c.writes(&["undo"]).assert().code(1)).stderr(contains(&*job));
    assert_eq!(c.games().len(), 10);
}

/// Every game of the library goes to the card.
fn wants_all(c: &Cards) {
    let args = ["device", "pick", &c.id, "--system", "gba"];
    c.run(&args).assert().success();
}

#[test]
fn both_ways_tells_and_does_nothing_without_answers() {
    let c = Cards::new();
    wants_all(&c);
    let before = c.state();
    (c.sync(&[]).assert().success()).stdout(
        contains("To the device")
            .and(contains("To the library"))
            .and(contains("only-device"))
            .and(contains("leave, bring"))
            .and(contains("Nothing was written")),
    );
    let plan = Cards::value(c.sync(&[]));
    assert_eq!(plan["copy"]["games"].as_array().unwrap().len(), 1);
    assert_eq!(plan["bring"]["games"].as_array().unwrap().len(), 0);
    assert_eq!(plan["conflicts"].as_array().unwrap().len(), 8);
    assert!(c.state() == before);
}

#[test]
fn both_ways_copies_and_then_brings() {
    let c = Cards::new();
    wants_all(&c);
    let leave = format!("{GAME}=leave");
    let done = Cards::value(c.sync(&[
        "--answer",
        "only-device=bring",
        "--answer-game",
        &leave,
        "--apply",
        YES,
    ]));
    assert_eq!(
        done["copy"]["done"].as_array().unwrap().len(),
        1,
        "{done:#}"
    );
    assert_eq!(done["bring"]["brought"].as_array().unwrap().len(), 7);
    assert!(c.card().join("roms/gba/A.gba").exists());
    assert!(!c.games().contains(&"Game 0.gba".to_string()));
    assert_eq!(c.games().len(), 9);
    // Each one is undone by its own.
    let bring = job_of(&done["bring"]);
    c.undo(&bring).assert().success();
    assert_eq!(c.games().len(), 2);
    assert!(c.card().join("roms/gba/A.gba").exists());
}

/// One that cannot come is told, and the others of its kind come.
#[test]
fn both_ways_brings_the_ones_of_a_kind_that_can_come() {
    let c = Cards::new();
    c.put("Uno", "roms/dos/GO/GO.EXE", 5000);
    c.put("Uno", "roms/dos/GO/GO.DAT", 9000);
    let all = ["--answer", "only-device=bring"];
    let why = "GO (dos): its folder has 1 file that Coverly does not know";
    (c.sync(&all).assert().success()).stdout(contains("Not to be brought").and(contains(why)));
    assert_eq!(Cards::value(c.sync(&all))["left"][0]["title"], "GO");
    (c.sync(&[&all[..], &["--apply", YES]].concat()).assert())
        .code(1)
        .stdout(contains(why))
        .stderr(contains("1 game not brought"));
    assert_eq!(c.games().len(), 10);
}

/// A card that takes nothing stops the copy, and then nothing comes.
#[cfg(unix)]
#[test]
fn a_copy_that_stops_brings_nothing() {
    use std::os::unix::fs::PermissionsExt;
    for answer in ["bring", "leave"] {
        let c = Cards::new();
        wants_all(&c);
        let gba = c.card().join("roms/gba");
        let mode = |m| std::fs::set_permissions(&gba, std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o555);
        if std::fs::write(gba.join("probe"), "").is_ok() {
            return; // Of root, nothing is locked.
        }
        let answer_of_all = format!("only-device={answer}");
        let out = (c.sync(&["--answer", &answer_of_all, "--apply", YES]))
            .output()
            .unwrap();
        mode(0o755);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(text.contains("To undo it"), "{text}");
        // With nothing to bring, nothing is said of it.
        let said = text.contains("Nothing was brought to the library: the copy");
        assert_eq!(said, answer == "bring", "{text}");
        assert_eq!(c.games(), ["A.gba", "Same.gba"]);
    }
}

#[test]
fn a_wrong_answer_changes_nothing() {
    let c = Cards::new();
    wants_all(&c);
    let before = c.state();
    for wrong in [
        "nope=bring",
        "only-device=nope",
        "only-device",
        "only-device=put-back",
    ] {
        c.sync(&["--answer", wrong, "--apply", YES])
            .assert()
            .code(2);
    }
    let twice = [
        "--answer",
        "only-device=bring",
        "--answer",
        "only-device=leave",
    ];
    c.sync(&twice).assert().code(2);
    c.sync(&["--answer-game", "nope=bring"]).assert().code(2);
    let alone = ["device", "sync", &c.id, "--answer", "only-device=bring"];
    c.writes(&alone).assert().code(2);
    assert!(c.state() == before);
}

/// The ones with their own preview are only named.
#[test]
fn putting_back_says_its_command() {
    let c = Cards::new();
    wants_all(&c);
    let copied = ["device", "sync", &c.id, "--apply", YES];
    c.writes(&copied).assert().success();
    put(&c.card(), "roms/gba/A.gba", &noise(5500), T + 1000);
    let before = tree(&c.card());
    (c.sync(&["--answer", "changed=put-back"]).assert().success())
        .stdout(contains(format!("coverly device change {} --game", c.id)));
    c.sync(&["--answer", "changed=put-back", "--apply", YES])
        .assert()
        .success();
    assert!(tree(&c.card()) == before);
}
