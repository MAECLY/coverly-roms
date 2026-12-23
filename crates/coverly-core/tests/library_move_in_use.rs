//! Moves between disks as they go in a house: a game played while it is
//! copied, a disk that leaves, folders spelled another way, a move stopped
//! and the game sent elsewhere, another game in its old place.
mod move_fx;
use coverly_core::write::{set_copy_fault, CopyStage};
use move_fx::{across, fx, tree, Fx};
use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};

type Act = (CopyStage, Box<dyn FnMut(&Path) -> bool>);

thread_local! {
    static ACT: RefCell<Option<Act>> = const { RefCell::new(None) };
}

fn hook(stage: CopyStage, p: &Path) -> Option<io::Error> {
    let a = ACT.with(|a| a.borrow_mut().take());
    if let Some((s, mut f)) = a {
        if s == stage && f(p) {
        } else {
            ACT.with(|a| *a.borrow_mut() = Some((s, f)));
        }
    }
    across(stage, p)
}
/// Once `f` says true it is not called again.
fn when(stage: CopyStage, f: impl FnMut(&Path) -> bool + 'static) {
    ACT.with(|a| *a.borrow_mut() = Some((stage, Box::new(f))));
    set_copy_fault(Some(hook));
}
fn names(f: &Fx, d: &str) -> Vec<String> {
    tree(&f.root(d)).into_iter().map(|t| t.0).collect()
}
fn everywhere(f: &Fx) -> Vec<(String, Vec<u8>)> {
    ["A", "B", "C"]
        .iter()
        .flat_map(|d| {
            tree(&f.root(d))
                .into_iter()
                .map(move |(p, b)| (format!("{d}/{p}"), b))
        })
        .collect()
}
fn tag(f: &mut Fx, g: &str, t: &str) {
    let lib = f.db.library().unwrap().unwrap().id;
    f.db.conn_mut().execute_batch(&format!("INSERT INTO tags VALUES ('{t}','{lib}','{t}','{t}',1,1); INSERT INTO game_tags VALUES ('{g}','{t}',1);")).unwrap();
}
fn tags(f: &Fx, g: &str) -> Vec<String> {
    let mut s =
        f.db.conn()
            .prepare("SELECT tag_id FROM game_tags WHERE game_id=?1 ORDER BY 1")
            .unwrap();
    let v = s
        .query_map([g], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    v
}

/// The user plays a folder game while it is being copied to another disk:
/// its save was already copied when the emulator writes it again.
fn played(sys: &str, save: &'static str, rom: &'static str, extra: Option<&'static str>) {
    let mut f = fx(&["A", "B", "C"]);
    let dir = format!("{sys}/Aurora");
    f.put("A", &format!("{dir}/{save}"), b"old save");
    f.put("A", &format!("{dir}/{rom}"), &[1u8; 5000]);
    if let Some(e) = extra {
        f.put("A", &format!("{dir}/{e}"), &[2u8; 5000]);
    }
    f.rescan("A", 10);
    let g = f.game("A", &format!("{dir}/{rom}"));
    let leg = f.plan(&[&g], "B").unwrap().legs.remove(0);
    let s = f.root("A").join(&dir).join(save);
    let last = extra.unwrap_or(rom);
    when(CopyStage::Verify, move |p| {
        p.ends_with(last) && {
            std::fs::write(&s, b"NEW save, 3 hours later").unwrap();
            true
        }
    });
    f.apply(&leg, 20).unwrap();
    set_copy_fault(None);
    f.settle(21);
    let all = everywhere(&f);
    assert!(
        all.iter().any(|(_, b)| b.starts_with(b"NEW save")),
        "the new save is lost"
    );
}
#[test]
fn save_written_during_the_copy_n64() {
    played("N64", "Aurora.sra", "Aurora.z64", None);
}
/// The save is written after the last look, as the first file goes.
#[test]
fn save_written_while_the_originals_go() {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", "N64/Aurora/Aurora.a64", &[1; 5000]);
    f.put("A", "N64/Aurora/Aurora.sra", b"old save");
    f.put("A", "N64/Aurora/Aurora.z64", &[1; 5000]);
    f.rescan("A", 10);
    let g = f.game("A", "N64/Aurora/Aurora.z64");
    let leg = f.plan(&[&g], "B").unwrap().legs.remove(0);
    let save = f.root("A").join("N64/Aurora/Aurora.sra");
    when(CopyStage::Delete, move |_| {
        std::fs::write(&save, b"NEW save").unwrap();
        true
    });
    f.apply(&leg, 20).unwrap();
    set_copy_fault(None);
    f.settle(21);
    let all = everywhere(&f);
    assert!(all
        .iter()
        .any(|(p, b)| p == "A/N64/Aurora/Aurora.sra" && b == b"NEW save"));
    assert!(all.iter().any(|(p, _)| p == "B/N64/Aurora/Aurora.z64"));
}

/// A file that never stops changing: the game stays whole where it was.
#[test]
fn a_save_that_keeps_changing_keeps_the_game() {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", "N64/Aurora/Aurora.sra", b"save 0");
    f.put("A", "N64/Aurora/Aurora.z64", &[1; 5000]);
    f.rescan("A", 10);
    let g = f.game("A", "N64/Aurora/Aurora.z64");
    let leg = f.plan(&[&g], "B").unwrap().legs.remove(0);
    let save = f.root("A").join("N64/Aurora/Aurora.sra");
    let mut n = 0;
    when(CopyStage::Verify, move |_| {
        n += 1;
        std::fs::write(&save, format!("save {n}")).unwrap();
        false
    });
    let r = f.apply(&leg, 20).unwrap();
    ACT.with(|a| *a.borrow_mut() = None);
    set_copy_fault(None);
    f.settle(21);
    assert_eq!((r.moved, r.failed), (0, 1));
    let at: Vec<_> = everywhere(&f).into_iter().map(|(p, _)| p).collect();
    assert_eq!(at, ["A/N64/Aurora/Aurora.sra", "A/N64/Aurora/Aurora.z64"]);
    assert_eq!(f.row(&g).0, f.id("A"));
}

#[test]
fn save_written_during_the_copy_snes() {
    played("SNES", "Aurora.sav", "Aurora.sfc", None);
}

/// Two games go from A to B; A is pulled after the first; the user moves
/// the first one on to C and then A comes back.
// Windows does not rename a folder with an open file.
#[cfg(unix)]
#[test]
fn a_batch_paused_by_its_source_then_a_moved_game_goes_on() {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", "SNES/M.sfc", &[1; 1000]);
    f.put("A", "SNES/N.sfc", &[2; 1000]);
    for d in ["A", "B", "C"] {
        f.rescan(d, 10);
    }
    let (m, n) = (f.game("A", "SNES/M.sfc"), f.game("A", "SNES/N.sfc"));
    tag(&mut f, &m, "mine");
    let leg = f.plan(&[&m, &n], "B").unwrap().legs.remove(0);
    let base = f.base.clone();
    when(CopyStage::Verify, move |p| {
        p.ends_with("N.sfc") && {
            std::fs::rename(base.join("A"), base.join("A-away")).unwrap();
            true
        }
    });
    f.apply(&leg, 20).unwrap();
    f.fake.unmount(&f.base.join("A"));
    f.settle(21);
    f.rescan("B", 22);
    let seen = f.game("B", "SNES/M.sfc");
    let leg = f.plan(&[&seen], "C").unwrap().legs.remove(0);
    f.apply(&leg, 30).unwrap();
    f.settle(31);
    f.rescan("B", 32);
    f.rescan("C", 33);
    f.plug("A");
    f.settle(40);
    for d in ["A", "B", "C"] {
        f.rescan(d, 41);
    }
    f.settle(50);
    set_copy_fault(None);
    let now = f.game("C", "SNES/M.sfc");
    assert_eq!(tags(&f, &now), ["mine"], "the game lost its tag");
}

#[test]
fn a_save_written_during_the_copy_when_loose() {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", "SNES/N.sfc", &[1; 5000]);
    f.put("A", "SNES/N.srm", b"old save");
    f.rescan("A", 10);
    let g = f.game("A", "SNES/N.sfc");
    let leg = f.plan(&[&g], "B").unwrap().legs.remove(0);
    let save = f.root("A").join("SNES/N.srm");
    when(CopyStage::Verify, move |p| {
        p.ends_with("N.sfc") && {
            std::fs::write(&save, b"NEW save").unwrap();
            true
        }
    });
    f.apply(&leg, 20).unwrap();
    set_copy_fault(None);
    f.settle(21);
    assert!(
        everywhere(&f)
            .iter()
            .any(|(_, b)| b.starts_with(b"NEW save")),
        "the new save is lost"
    );
}

/// The move ends, the source disk leaves (or the app dies and opens
/// without it); the game is moved on; the disk comes back.
fn away(retag: bool) -> (Vec<String>, Vec<(String, String, bool)>) {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", "SNES/N.sfc", &[1; 1000]);
    for d in ["A", "B", "C"] {
        f.rescan(d, 10);
    }
    let g = f.game("A", "SNES/N.sfc");
    tag(&mut f, &g, "mine");
    let leg = f.plan(&[&g], "B").unwrap().legs.remove(0);
    set_copy_fault(Some(across));
    f.apply(&leg, 20).unwrap();
    f.unplug("A");
    f.settle(21);
    f.rescan("B", 22);
    let seen = f.game("B", "SNES/N.sfc");
    if retag {
        tag(&mut f, &seen, "again");
    }
    let leg = f.plan(&[&seen], "C").unwrap().legs.remove(0);
    f.apply(&leg, 30).unwrap();
    f.settle(31);
    f.rescan("B", 32);
    f.rescan("C", 33);
    f.plug("A");
    f.settle(40);
    for d in ["A", "B", "C"] {
        f.rescan(d, 41);
    }
    f.settle(50);
    set_copy_fault(None);
    let now = f.game("C", "SNES/N.sfc");
    (tags(&f, &now), [g, seen].iter().filter_map(|g| f.db.conn().query_row("SELECT root_id, rel_path, missing_since IS NOT NULL FROM games WHERE id=?1", [g], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).ok()).collect())
}
#[test]
fn the_source_disk_is_away_when_the_move_is_settled() {
    let r = away(false);
    assert_eq!(r.0, ["mine"], "the game lost its tag");
}
fn folder_case(date: bool, first: &[(&str, &str)], g: (&str, &str)) {
    let mut f = fx(&["A", "B", "C"]);
    let stamp = |p: PathBuf, s: u64| {
        std::fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(s))
            .unwrap()
    };
    for (i, (d, p)) in first.iter().enumerate() {
        let p = f.put(d, p, &[i as u8 + 9; 1000]);
        stamp(p, if date { 1000 } else { 2000 + i as u64 });
    }
    let p = f.put(g.0, g.1, &[1; 1000]);
    stamp(p, 1000);
    for d in ["A", "B", "C"] {
        f.rescan(d, 10);
    }
    let id = f.game(g.0, g.1);
    tag(&mut f, &id, "mine");
    set_copy_fault(Some(across));
    let leg = f.plan(&[&id], "A").unwrap().legs.remove(0);
    f.apply(&leg, 20).unwrap();
    f.settle(21);
    f.rescan("A", 22);
    f.rescan(g.0, 23);
    set_copy_fault(None);
    let now: Vec<_> =
        f.db.game_ids_by_path(&f.id("A"))
            .unwrap()
            .into_iter()
            .map(|(p, i)| (p, tags(&f, &i.0)))
            .collect();
    assert!(
        now.iter().any(|(_, t)| t == &["mine"]) && !f.row(&id).2,
        "the game lost its tag"
    );
}
#[test]
fn folder_case_plain() {
    folder_case(true, &[("A", "SNES/Aurora.sfc")], ("B", "snes/N.sfc"));
}
#[test]
fn folder_case_sub() {
    folder_case(true, &[("A", "SNES/Aurora.sfc")], ("B", "snes/RPG/N.sfc"));
}
#[test]
fn folder_case_sub_there() {
    folder_case(
        true,
        &[("A", "SNES/rpg/Aurora.sfc")],
        ("B", "snes/RPG/N.sfc"),
    );
}
#[test]
fn folder_case_sub_there_other_dates() {
    folder_case(
        false,
        &[("A", "SNES/rpg/Aurora.sfc"), ("A", "SNES/rpg/M.sfc")],
        ("B", "snes/RPG/N.sfc"),
    );
}

/// A disc whose accents are written composed in the cue and split on disk
/// (what HFS+ does with every name, and the Finder with many).
fn accents(nfd: bool) {
    let mut f = fx(&["A", "B", "C"]);
    let stem = if nfd {
        "Poke\u{301}mon"
    } else {
        "Pok\u{e9}mon"
    };
    f.put(
        "A",
        &format!("PS/{stem}.cue"),
        "FILE \"Pok\u{e9}mon.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n"
            .as_bytes(),
    );
    f.put("A", &format!("PS/{stem}.bin"), &[1; 2352]);
    f.rescan("A", 10);
    let map = f.db.game_ids_by_path(&f.id("A")).unwrap();
    let id = map
        .iter()
        .find(|(p, _)| p.ends_with(".cue"))
        .unwrap()
        .1
         .0
        .clone();
    let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
    set_copy_fault(Some(across));
    f.apply(&leg, 20).unwrap();
    set_copy_fault(None);
    f.settle(21);
    assert!(names(&f, "A").is_empty(), "the disc is split");
}
#[test]
fn accents_composed() {
    accents(false);
}
#[test]
fn accents_split_on_disk() {
    accents(true);
}

/// Two games of one size and date go to a disk whose genre folder is
/// spelled with other case. Several games, `undo`: then the move is undone
/// after a scan.
fn genre(there: &str, from: &str, undo: bool, same: bool) {
    let mut f = fx(&["A", "B", "C"]);
    let stamp = |p: PathBuf, s: u64| {
        std::fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(s))
            .unwrap()
    };
    stamp(
        f.put("A", &format!("SNES/{there}/Aurora.sfc"), &[9; 1000]),
        1000,
    );
    for (i, n) in ["M", "N", "O"].iter().enumerate() {
        stamp(
            f.put("B", &format!("SNES/{from}/{n}.sfc"), &[i as u8; 1000]),
            if same { 1000 } else { 1000 + i as u64 * 100 },
        );
    }
    for d in ["A", "B", "C"] {
        f.rescan(d, 10);
    }
    let ids: Vec<String> = ["M", "N", "O"]
        .iter()
        .map(|n| {
            f.db.game_ids_by_path(&f.id("B"))
                .unwrap()
                .into_iter()
                .find(|(p, _)| p.ends_with(&format!("{n}.sfc")))
                .unwrap()
                .1
                 .0
        })
        .collect();
    for (i, id) in ids.iter().enumerate() {
        tag(&mut f, id, &format!("t{i}"));
    }
    set_copy_fault(Some(across));
    let leg = f
        .plan(&[&ids[0], &ids[1], &ids[2]], "A")
        .unwrap()
        .legs
        .remove(0);
    f.apply(&leg, 20).unwrap();
    f.settle(21);
    f.rescan("A", 22);
    f.rescan("B", 23);
    let show = |f: &Fx, d: &str| {
        f.db.game_ids_by_path(&f.id(d))
            .unwrap()
            .into_iter()
            .filter(|(_, i)| !f.row(&i.0).2)
            .map(|(p, i)| (p, tags(f, &i.0)))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    if undo {
        f.undo(30);
        f.settle(31);
        f.rescan("A", 32);
        f.rescan("B", 33);
    }
    set_copy_fault(None);
    let now = show(&f, if undo { "B" } else { "A" });
    for (i, n) in ["M", "N", "O"].iter().enumerate() {
        let t = now
            .iter()
            .find(|(p, _)| p.ends_with(&format!("{n}.sfc")))
            .unwrap()
            .1;
        assert_eq!(t, &[format!("t{i}")], "{n} lost its tag");
    }
}
#[test]
fn genre_case() {
    genre("rpg", "RPG", false, true);
}
#[test]
fn genre_case_undo_other_dates() {
    genre("rpg", "RPG", true, false);
}
#[test]
fn genre_same_undo() {
    genre("RPG", "RPG", true, true);
}
#[test]
fn genre_accent() {
    genre("Acci\u{f3}n", "Accio\u{301}n", false, true);
}

/// A move is killed at its `n`th `stage`; the user moves the game to
/// another disk, and later resumes the first move.
fn resumed_after(stage: CopyStage, n: usize, shape: usize, resume: bool) -> Result<(), String> {
    let mut f = fx(&["A", "B", "C"]);
    let main = match shape {
        0 => {
            for (p, b) in [
                ("PS/N/N.bin", [1u8; 2352].as_slice()),
                (
                    "PS/N/N.cue",
                    b"FILE \"N.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n",
                ),
                ("PS/N/N.srm", b"save"),
            ] {
                f.put("A", p, b);
            }
            "PS/N/N.cue"
        }
        1 => {
            for (p, b) in [
                ("PS/N.bin", [1u8; 2352].as_slice()),
                (
                    "PS/N.cue",
                    b"FILE \"N.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n",
                ),
                ("PS/N.srm", b"save"),
            ] {
                f.put("A", p, b);
            }
            "PS/N.cue"
        }
        _ => {
            f.put("A", "SNES/N.sfc", &[1; 1000]);
            f.put("A", "SNES/N.srm", b"save");
            "SNES/N.sfc"
        }
    };
    for d in ["A", "B", "C"] {
        f.rescan(d, 10);
    }
    let id = f.game("A", main);
    tag(&mut f, &id, "mine");
    let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
    let mut k = 0;
    when(stage, move |_| {
        k += 1;
        if k == n {
            std::panic::panic_any("killed")
        }
        false
    });
    let died =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f.apply(&leg, 20))).is_err();
    ACT.with(|a| *a.borrow_mut() = None);
    set_copy_fault(Some(across));
    if !died {
        return Ok(());
    }
    let data = f.data();
    let job = coverly_core::write::list_jobs(&data).unwrap()[0]
        .job
        .clone();
    f.db.settle_interrupted(&|i, j| coverly_core::library::import::resumable_job(&data, i, j))
        .unwrap();
    f.settle(21);
    for d in ["A", "B", "C"] {
        f.rescan(d, 22);
    }
    let vis = |f: &Fx| -> Vec<(String, String, Vec<String>)> {
        ["A", "B", "C"]
            .iter()
            .flat_map(|d| {
                f.db.game_ids_by_path(&f.id(d))
                    .unwrap()
                    .into_iter()
                    .filter(|(_, i)| !f.row(&i.0).2)
                    .map(|(p, i)| (d.to_string(), p, tags(f, &i.0)))
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let mut say = format!("after the crash {:?}\n", vis(&f));
    let plan = f.plan(&[&id], "C").map_err(|e| e.to_string())?;
    let Some(leg) = plan.legs.into_iter().next() else {
        return Ok(());
    };
    let r = f.apply(&leg, 30).unwrap();
    say += &format!("to C moved {} failed {}\n", r.moved, r.failed);
    f.settle(31);
    for d in ["A", "B", "C"] {
        f.rescan(d, 32);
    }
    say += &format!("{:?}\n", vis(&f));
    if resume {
        let row = f.db.import_by_job(&job).unwrap().unwrap();
        let lease = f.db.reclaim_import(&row.id).unwrap();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let trash = coverly_core::write::trash::FakeTrash::new(f.base.join("trash"));
        let r = coverly_core::organize::resume_organize(
            &job,
            &coverly_core::organize::ApplyEnv {
                data_dir: &data,
                progress: &|_| {},
                cancel: &cancel,
                trash: &trash,
                tools: None,
                overrides_dir: None,
                tag: Default::default(),
                volume_lost: None,
            },
        );
        let st = match &r {
            Ok(r) if r.paused.is_some() => coverly_core::library::import::ImportStatus::Paused,
            Ok(_) => coverly_core::library::import::ImportStatus::Done,
            Err(_) => coverly_core::library::import::ImportStatus::Failed,
        };
        say += &format!(
            "resume {:?}\n",
            r.map(|r| r.items.into_iter().map(|i| i.status).collect::<Vec<_>>())
                .map_err(|e| e.to_string())
        );
        f.db.finish_import(&row.id, st, &Default::default(), 40)
            .unwrap();
        drop(lease);
        f.settle(41);
        for d in ["A", "B", "C"] {
            f.rescan(d, 42);
        }
    }
    set_copy_fault(None);
    let v = vis(&f);
    say += &format!(
        "end {v:?}\nfiles {:?}\n",
        everywhere(&f).iter().map(|x| &x.0).collect::<Vec<_>>()
    );
    if v.iter()
        .filter(|x| x.0 == "C" && x.1 == main)
        .any(|x| x.2 == ["mine"])
    {
        Ok(())
    } else {
        Err(format!(
            "=== shape {shape} {stage:?} {n} resume {resume}\n{say}"
        ))
    }
}
#[test]
fn stopped_then_moved_then_resumed() {
    let mut bad = vec![];
    for shape in 0..3 {
        for resume in [false, true] {
            for stage in [CopyStage::Rename, CopyStage::Verify, CopyStage::Delete] {
                for n in 1..5 {
                    if let Err(e) = resumed_after(stage, n, shape, resume) {
                        bad.push(e);
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Two locations on one disk (a folder goes by one rename): the game moves
/// on, and another one of the same name, size and date takes its place.
fn twin(folder: bool) {
    let mut f = fx(&["A", "B", "C"]);
    let rel = if folder { "SNES/N/N.sfc" } else { "SNES/N.sfc" };
    let put = |f: &Fx, d: &str, b: u8| {
        let p = f.put(d, rel, &[b; 1000]);
        std::fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000))
            .unwrap();
    };
    put(&f, "A", 1);
    f.rescan("A", 10);
    let id = f.game("A", rel);
    tag(&mut f, &id, "first");
    for (to, at) in [("B", 20), ("C", 30)] {
        let leg = f.plan(&[&id], to).unwrap().legs.remove(0);
        f.apply(&leg, at).unwrap();
        f.settle(at + 1);
        for d in ["A", "B", "C"] {
            f.rescan(d, at + 2);
        }
    }
    put(&f, "B", 2);
    f.rescan("B", 40);
    let id2 = f.game("B", rel);
    tag(&mut f, &id2, "second");
    let data = f.data();
    let jobs: Vec<String> = coverly_core::write::list_jobs(&data)
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect();
    let trash = coverly_core::write::trash::FakeTrash::new(f.base.join("trash"));
    let (r, _) = coverly_core::write::undo_jobs_until_error(&data, &jobs, &trash);
    for r in &r {
        f.db.mark_undone(&r.job, 50).unwrap();
    }
    f.settle(51);
    for d in ["A", "B", "C"] {
        f.rescan(d, 52);
    }
    let all: Vec<_> = everywhere(&f).into_iter().map(|(p, b)| (p, b[0])).collect();
    assert!(
        all.contains(&(format!("B/{rel}"), 2)),
        "the undo took another game"
    );
}
#[test]
fn twin_file() {
    twin(false);
}
#[test]
fn twin_folder() {
    twin(true);
}

/// Some emulators name the save after the whole file name.
#[test]
fn a_save_named_after_the_whole_file_goes_along() {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", "GBA/Aria.gba", &[1; 1000]);
    f.put("A", "GBA/Aria.gba.sav", b"save");
    f.rescan("A", 10);
    let id = f.game("A", "GBA/Aria.gba");
    let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
    f.apply(&leg, 20).unwrap();
    let at: Vec<_> = everywhere(&f).into_iter().map(|(p, _)| p).collect();
    assert_eq!(at, ["B/GBA/Aria.gba", "B/GBA/Aria.gba.sav"]);
}
