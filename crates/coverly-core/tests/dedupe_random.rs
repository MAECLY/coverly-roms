//! Random locations with copies, links, saves and pictures, cleaned with
//! stops and changes in between, against a judge that knows only the files:
//! no game loses its last good copy, no byte is destroyed, no link breaks,
//! what stays keeps its files, and an undo brings everything back.
#![cfg(unix)]

mod dedupe_fx;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use coverly_core::dedupe::*;
use coverly_core::disc::testing as dt;
use coverly_core::identify::sniff::fixtures as fx;
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::undo_job_with;
use dedupe_fx::{fx_new, Fx};
use sha1::{Digest, Sha1};

struct R(u64);
impl R {
    fn n(&mut self, m: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % m as u64) as usize
    }
    fn p(&mut self, pc: usize) -> bool {
        self.n(100) < pc
    }
}
fn h(b: &[u8]) -> String {
    Sha1::digest(b)[..6]
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn zipped(name: &str, b: &[u8], method: bool) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default().compression_method(if method {
        zip::CompressionMethod::Stored
    } else {
        zip::CompressionMethod::Deflated
    });
    z.start_file(name, o).unwrap();
    z.write_all(b).unwrap();
    z.finish().unwrap().into_inner()
}
/// The game inside a file, by hash.
fn game(b: &[u8]) -> String {
    if b.starts_with(b"PK") {
        if let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(b)) {
            let mut e = z.by_index(0).unwrap();
            let mut v = vec![];
            if e.read_to_end(&mut v).is_ok() {
                return h(&v);
            }
        }
    }
    h(b)
}
/// path -> (is link, raw hash, game hash), links to files read through; folders that are links are not entered twice.
fn state(root: &Path) -> BTreeMap<PathBuf, (bool, String, String)> {
    let mut out = BTreeMap::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with("._") || n == ".fseventsd" || n == ".Spotlight-V100" || n == ".Trashes"
            {
                continue;
            }
            let link = e.file_type().unwrap().is_symlink();
            if p.is_dir() {
                if !link {
                    todo.push(p)
                } else {
                    out.insert(p, (true, "dir".into(), "dir".into()));
                }
                continue;
            }
            match fs::read(&p) {
                Ok(b) => {
                    out.insert(p, (link, h(&b), game(&b)));
                }
                Err(_) => {
                    out.insert(p, (link, "dangling".into(), "dangling".into()));
                }
            }
        }
    }
    out
}
fn is_q(p: &Path) -> bool {
    p.components().any(|c| {
        c.as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case("_Duplicados")
    })
}
fn is_game(p: &Path) -> bool {
    matches!(
        p.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .as_deref(),
        Some("gba" | "zip" | "bin")
    )
}

fn cd(fill: usize) -> Vec<u8> {
    disc(&format!("SCUS_9{:02}.{:02}", fill, fill), fill as u8)
}
fn disc(serial: &str, fill: u8) -> Vec<u8> {
    dt::IsoBuilder::new("PLAYSTATION")
        .file(
            "SYSTEM.CNF;1",
            format!("BOOT = cdrom:\\{serial};1\r\nTCB = 4\r\nEVENT = 10\r\nSTACK = 801FFFF0\r\n")
                .as_bytes(),
        )
        .raw(true)
        .licence(dt::PSX_LICENCE)
        .file("DATA.BIN;1", &vec![fill; 60_000])
        .build()
}
fn caseish(r: &mut R, s: &str) -> String {
    match r.n(6) {
        0 => s.to_uppercase(),
        1 => s.to_lowercase(),
        _ => s.into(),
    }
}

fn round(seed: u64, log: &mut Vec<String>) -> Vec<String> {
    let mut r = R(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
    for _ in 0..5 {
        r.n(3);
    }
    let mut f = fx_new();
    f.follow = r.p(50);
    let disks: Vec<&str> = if r.p(70) { vec!["A", "B"] } else { vec!["A"] };
    for d in &disks {
        fs::create_dir_all(f.base.join(d)).unwrap();
    }
    let names = ["Aria", "Bolt", "Bolt.v2", "Cube", "Dune (Disc 1)", "Été"];
    let dirs = ["GBA", "GBA/Fav", "GBA/Más"];
    let mut made: Vec<(String, String)> = vec![];
    for _ in 0..r.n(9) + 3 {
        let d = disks[r.n(disks.len())];
        let nm = {
            let x = names[r.n(names.len())];
            caseish(&mut r, x)
        };
        let dir = dirs[r.n(3)];
        let stem = format!("{dir}/{nm}");
        let c = r.n(4) as u8;
        let rom = fx::gba_tagged(c);
        let (rel, bytes) = if r.p(35) {
            (
                format!("{stem}.zip"),
                zipped(&format!("{nm}.gba"), &rom, r.p(50)),
            )
        } else {
            (format!("{stem}.gba"), rom)
        };
        if fs::symlink_metadata(f.at(d, &rel)).is_ok() {
            continue;
        }
        // a link or a hard link to an earlier one
        let from = (!made.is_empty()).then(|| made[r.n(made.len())].clone());
        let k = r.n(100);
        if k < 12 {
            if let Some((fd, fr)) = from {
                let p = f.at(d, &rel.replace(".zip", ".gba"));
                if fs::symlink_metadata(&p).is_err() {
                    fs::create_dir_all(p.parent().unwrap()).unwrap();
                    let _ = std::os::unix::fs::symlink(f.at(&fd, &fr), &p);
                    log.push(format!("{d}/{rel} -> {fd}/{fr}"));
                }
            }
        } else if k < 22 {
            if let Some((fd, fr)) = from {
                let ext = fr.rsplit('.').next().unwrap();
                let p = f.at(d, &format!("{stem}.{ext}"));
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                if fs::hard_link(f.at(&fd, &fr), &p).is_ok() {
                    log.push(format!("{d}/{stem}.{ext} == {fd}/{fr}"));
                    made.push((d.into(), format!("{stem}.{ext}")));
                }
            }
        } else {
            f.put(d, &rel, &bytes);
            log.push(format!("{d}/{rel} c{c}"));
            made.push((d.into(), rel.clone()));
        }
        for (x, pc) in [
            ("sav", 30),
            ("state1", 10),
            ("cht", 15),
            ("ips", 6),
            ("txt", 6),
        ] {
            if r.p(pc) {
                let p = format!("{stem}.{}", caseish(&mut r, x));
                if fs::symlink_metadata(f.at(d, &p)).is_err() {
                    if r.p(15) && !made.is_empty() {
                        let (fd, fr) = made[r.n(made.len())].clone();
                        let t = f.at(&fd, &format!("{}.sav", &fr[..fr.rfind('.').unwrap()]));
                        let _ = std::os::unix::fs::symlink(&t, f.at(d, &p));
                        log.push(format!("{d}/{p} -> {}", t.display()));
                    } else {
                        let v = r.n(3) as u8 + 1;
                        f.put(d, &p, &[v; 64]);
                        log.push(format!("{d}/{p} v{v}"));
                    }
                }
            }
        }
        if r.p(35) {
            let p = format!("{dir}/.media/{nm}.png");
            if fs::symlink_metadata(f.at(d, &p)).is_err() {
                let v = r.n(3) as u8;
                f.put(d, &p, &[0x89, v, v, v]);
                log.push(format!("{d}/{p}"));
            }
        }
    }
    if r.p(30) {
        // a linked folder of games, or of pictures
        let (a, b) = (disks[r.n(disks.len())], disks[r.n(disks.len())]);
        let (what, at) = if r.p(50) {
            ("GBA/Fav", "GBA/Link")
        } else {
            ("GBA/Fav/.media", "GBA/Más/.media")
        };
        if f.at(a, what).is_dir() && fs::symlink_metadata(f.at(b, at)).is_err() {
            fs::create_dir_all(f.at(b, at).parent().unwrap()).unwrap();
            let _ = std::os::unix::fs::symlink(f.at(a, what), f.at(b, at));
            log.push(format!("{b}/{at} -> {a}/{what}"));
        }
    }
    for _ in 0..r.n(3) {
        // discs
        let d = disks[r.n(disks.len())];
        let g = r.n(2) + 1;
        let nm = ["Disc X", "Disc Y"][r.n(2)];
        let dir = ["PS1", "PS1/sub"][r.n(2)];
        if f.at(d, &format!("{dir}/{nm}.cue")).exists() {
            continue;
        }
        f.put(
            d,
            &format!("{dir}/{nm}.cue"),
            format!("FILE \"{nm}.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n")
                .as_bytes(),
        );
        f.put(d, &format!("{dir}/{nm}.bin"), &cd(g));
        log.push(format!("{d}/{dir}/{nm} disc{g}"));
    }
    if r.p(20) {
        f.settings.dedupe.one_game_one_rom = true;
    }

    let trash = r.p(40);
    let plan = f.plan_with(&disks, trash);
    let mut dec = DedupeDecisions::default();
    for g in &plan.groups {
        if g.action == GroupAction::Act && r.p(20) {
            dec.keepers.push((g.id, r.n(g.members.len())));
        }
    }
    let plan = match with_decisions(&plan, &dec, &f.cache) {
        Ok(p) => p,
        Err(e) => {
            log.push(format!("decide {e}"));
            plan
        }
    };
    for g in &plan.groups {
        log.push(format!(
            "G {:?} keep {} of {:?}",
            g.action,
            g.members[g.keeper].unit.primary.display(),
            g.members
                .iter()
                .map(|m| m.unit.primary.strip_prefix(&f.base).unwrap().to_owned())
                .collect::<Vec<_>>()
        ));
    }

    // Something changes before apply.
    let mutate = |r: &mut R, log: &mut Vec<String>, when: &str| {
        if plan.groups.is_empty() || !r.p(25) {
            return;
        }
        let g = &plan.groups[r.n(plan.groups.len())];
        let m = &g.members[if r.p(60) {
            g.keeper
        } else {
            r.n(g.members.len())
        }];
        let p = &m.unit.primary;
        if !p.exists() || fs::symlink_metadata(p).unwrap().file_type().is_symlink() {
            return;
        }
        match r.n(3) {
            0 => {
                let _ = fs::remove_file(p);
                log.push(format!("{when}: removed {}", p.display()));
            }
            1 => {
                let _ = fs::write(p, b"other");
                log.push(format!("{when}: rewrote {}", p.display()));
            }
            _ => {
                let to = p.with_file_name("Moved away.gba");
                if !to.exists() {
                    let _ = fs::rename(p, &to);
                    log.push(format!("{when}: renamed {}", p.display()));
                }
            }
        }
    };
    mutate(&mut r, log, "before apply");
    let snap = |f: &Fx| -> BTreeMap<PathBuf, (bool, String, String)> {
        disks.iter().flat_map(|d| state(&f.base.join(d))).collect()
    };
    let mut before = snap(&f);
    let t = FakeTrash::new(f.base.join("trash"));
    let mut need: Option<BTreeSet<String>> = None;
    let mut jobs = vec![];
    for (_, part) in split_by_location(&plan) {
        let cancel = AtomicBool::new(false);
        let stop = r.p(40).then(|| r.n(3));
        let data = f.base.join("data");
        fs::create_dir_all(&data).unwrap();
        let calls = AtomicUsize::new(0);
        let prog = |_: usize, _: usize| {
            if Some(calls.fetch_add(1, Ordering::SeqCst)) == stop {
                cancel.store(true, Ordering::SeqCst);
            }
        };
        let env = DedupeApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            data_dir: &data,
            trash: &t,
            cache: &f.cache,
            progress: &prog,
            cancel: &cancel,
        };
        let mut rep = match apply_dedupe(&part, &DedupeDecisions::default(), &env) {
            Ok(x) => x,
            Err(e) => {
                log.push(format!("apply: {e}"));
                continue;
            }
        };
        if !rep.resumable.is_empty() && rep.job.is_some() {
            let c = snap(&f);
            mutate(&mut r, log, "before resume");
            let c2 = snap(&f);
            {
                let g: BTreeSet<String> = c2
                    .iter()
                    .filter(|(p, v)| is_game(p) && !is_q(p) && v.1 != "dangling")
                    .map(|(_, v)| v.2.clone())
                    .collect();
                need = Some(match need.take() {
                    Some(n) => n.intersection(&g).cloned().collect(),
                    None => g,
                });
            }
            for (k, v) in &c {
                if c2.get(k) != Some(v) {
                    before.remove(k);
                }
            } // the user's own change
            for (k, v) in &c2 {
                if c.get(k) != Some(v) {
                    before.insert(k.clone(), v.clone());
                }
            }
            cancel.store(false, Ordering::SeqCst);
            rep = match resume_dedupe(
                rep.job.as_ref().unwrap(),
                &DedupeApplyEnv {
                    progress: &|_, _| {},
                    ..env
                },
            ) {
                Ok(x) => x,
                Err(e) => {
                    log.push(format!("resume: {e}"));
                    continue;
                }
            };
        }
        for o in &rep.outcomes {
            log.push(format!("  {:?} {:?}", (o.group % 1000, o.member), o.status));
        }
        jobs.extend(rep.job);
    }
    let after = snap(&f);
    let intrash: Vec<(PathBuf, (bool, String, String))> =
        state(&f.base.join("trash")).into_iter().collect();
    let mut bad = vec![];
    // Every game still has a good copy at a place of its own.
    let games = |s: &BTreeMap<PathBuf, (bool, String, String)>| -> BTreeSet<String> {
        s.iter()
            .filter(|(p, v)| is_game(p) && !is_q(p) && v.1 != "dangling")
            .map(|(_, v)| v.2.clone())
            .collect()
    };
    for g in games(&before).difference(&games(&after)) {
        if need.as_ref().is_some_and(|n| !n.contains(g)) {
            continue;
        }
        bad.push(format!("game {g} has no copy left"));
    }
    // Nothing is destroyed.
    let have: BTreeSet<&String> = after
        .values()
        .chain(intrash.iter().map(|x| &x.1))
        .map(|v| &v.1)
        .collect();
    for (p, v) in &before {
        if v.1 != "dangling" && !have.contains(&v.1) && !p.to_string_lossy().ends_with(".xml") {
            bad.push(format!("bytes of {} are gone", p.display()));
        }
    }
    // What stays and is a link still leads somewhere.
    for (p, v) in &after {
        if v.0 && v.1 == "dangling" && before.get(p).is_some_and(|b| b.1 != "dangling") {
            bad.push(format!("link {} broken", p.display()));
        }
    }
    // What stays keeps its files: a game still there with a save, patch or picture beside it before.
    for (p, v) in &before {
        if !is_game(p) || is_q(p) || after.get(p) != Some(v) {
            continue;
        }
        let stem = p.file_stem().unwrap().to_string_lossy().to_lowercase();
        for (q, w) in &before {
            if is_game(q) || q.extension().is_some_and(|e| e == "cue") || w.1 == "dangling" {
                continue;
            }
            let near = q.parent() == p.parent()
                || q.parent()
                    .is_some_and(|d| d.ends_with(".media") && d.parent() == p.parent());
            if near
                && q.file_stem().unwrap().to_string_lossy().to_lowercase() == stem
                && after.get(q) != Some(w)
            {
                bad.push(format!("{} stays without {}", p.display(), q.display()));
            }
        }
    }
    // Undo.
    for j in jobs.iter().rev() {
        match undo_job_with(&f.base.join("data"), j, &t) {
            Ok(u) => {
                if !u.skipped_occupied.is_empty() || !u.skipped_modified.is_empty() {
                    log.push(format!("undo {u:?}"));
                }
            }
            Err(e) => bad.push(format!("undo: {e}")),
        }
    }
    let end = snap(&f);
    for (p, v) in &before {
        if end.get(p) != Some(v) && !is_q(p) {
            bad.push(format!(
                "after undo {} is {:?}, was {v:?}",
                p.display(),
                end.get(p)
            ));
        }
    }
    bad
}

/// SEED and SECS look for more; ONE stops after that seed.
#[test]
fn random_locations() {
    let env = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let mut seeds: Vec<u64> = vec![936122078, 463207068, 463207054];
    seeds.extend(1..=60);
    if let Some(seed) = env("SEED") {
        seeds = (seed..seed + if env("ONE").is_some() { 1 } else { 1 << 40 })
            .take(1 << 20)
            .collect();
    }
    let end = Instant::now() + Duration::from_secs(env("SECS").unwrap_or(60));
    let (mut rounds, mut acted, mut fails) = (0, 0, Vec::new());
    for seed in seeds {
        if Instant::now() > end {
            break;
        }
        let mut log = Vec::new();
        let bad = round(seed, &mut log);
        rounds += 1;
        acted += log
            .iter()
            .filter(|l| l.contains("Quarantined") || l.contains("Trashed"))
            .count();
        if !bad.is_empty() {
            if fails.len() < 4 {
                println!(
                    "### seed {seed}\n  {}\n  BAD {}",
                    log.join("\n  "),
                    bad.join("\n  BAD ")
                );
            }
            fails.push(seed);
        }
    }
    println!("{rounds} rounds, {acted} set aside, bad seeds {fails:?}");
    assert!(fails.is_empty(), "{fails:?}");
    assert!(acted > rounds / 10, "nothing was set aside");
}
