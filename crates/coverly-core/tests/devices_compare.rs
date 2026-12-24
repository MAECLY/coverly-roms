//! Which game is which, on paper (devices spec V12 to V14 and V51).

use std::collections::HashSet;

use coverly_core::devices::compare::{
    compare, GamePair, PairHints, PairState, Proof, SideFile, SideGame, Whole,
};
use coverly_core::devices::evidence::Evidence;
use coverly_core::library::snapshot::{FileRole, GameKind};
use PairState::*;

fn full(crc32: u32) -> Evidence {
    Evidence::Full { crc32, read_at: 0 }
}
fn listed(crc32: u32, size: u64) -> Evidence {
    Evidence::Listed { crc32, size }
}
fn start(crc32: u32) -> Evidence {
    Evidence::Prefix { crc32 }
}
fn title(id: &str, version: Option<&str>) -> Evidence {
    Evidence::Title {
        id: id.into(),
        version: version.map(String::from),
    }
}
fn serial(id: &str) -> Evidence {
    Evidence::Serial {
        id: id.into(),
        disc: None,
    }
}
fn whole() -> Evidence {
    Evidence::Whole { yes: true }
}

fn file(rel: &str, role: FileRole, size: u64, evidence: &[Evidence]) -> SideFile {
    SideFile {
        rel_path: rel.into(),
        role,
        size,
        evidence: evidence.to_vec(),
    }
}

/// A one-file game whose key is its path.
fn rom<const N: usize>(name: &str, size: u64, evidence: [Evidence; N]) -> SideGame {
    SideGame {
        key: name.into(),
        system_id: "gba".into(),
        title: name.rsplit_once('.').unwrap().0.into(),
        rel_path: name.into(),
        kind: GameKind::Base,
        files: vec![file(name, FileRole::Rom, size, &evidence)],
        odd_sheet: false,
        catalogue: None,
    }
}

fn cat(name: &str, evidence: Evidence) -> SideGame {
    SideGame {
        catalogue: Some(name.into()),
        ..rom("a.gba", 8, [evidence])
    }
}

fn pairs(lib: &[SideGame], dev: &[SideGame]) -> Vec<GamePair> {
    compare(lib, dev, &PairHints::default())
}

fn one(lib: &SideGame, dev: &SideGame) -> GamePair {
    let mut all = pairs(std::slice::from_ref(lib), std::slice::from_ref(dev));
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0)
}

/// `library`, `device` and state of each pair.
fn told(pairs: &[GamePair]) -> Vec<(&str, &str, PairState)> {
    (pairs.iter())
        .map(|p| {
            let side = |s: &'_ Option<String>| s.as_deref().map_or("-", |s| s).to_string();
            (
                side(&p.library).leak() as &str,
                side(&p.device).leak() as &str,
                p.state,
            )
        })
        .collect()
}

#[test]
fn states() {
    let v0 = || title("0100", Some("0"));
    for (name, lib, dev, want) in [
        (
            "whole",
            rom("A.gba", 8, [full(1)]),
            rom("A.gba", 8, [full(1)]),
            Same(Proof::Full),
        ),
        (
            "whole beats start",
            rom("A.gba", 8, [full(1), start(9)]),
            rom("A.gba", 8, [full(2), start(9)]),
            Unsure,
        ),
        (
            "listed",
            rom("A.zip", 5, [listed(1, 8)]),
            rom("A.zip", 5, [listed(1, 8)]),
            Same(Proof::Declared),
        ),
        (
            "compressed again",
            rom("A.zip", 5, [listed(1, 8), full(1)]),
            rom("A.zip", 6, [listed(1, 8), full(2)]),
            OtherFormat,
        ),
        (
            "start",
            rom("A.gba", 8, [start(9)]),
            rom("B.gba", 8, [start(9)]),
            Same(Proof::Prefix),
        ),
        (
            "start, other size",
            rom("A.gba", 8, [start(9)]),
            rom("A.gba", 9, [start(9)]),
            Unsure,
        ),
        (
            "zip and loose",
            rom("A.gba", 8, [full(1)]),
            rom("A.zip", 5, [listed(1, 8)]),
            OtherFormat,
        ),
        (
            "title and version",
            rom("A.nsp", 8, [v0()]),
            rom("B.nsp", 8, [v0()]),
            Same(Proof::Title),
        ),
        (
            "title, other size",
            rom("A.nsp", 8, [v0()]),
            rom("B.nsp", 9, [v0()]),
            Unsure,
        ),
        (
            "title, other size, both whole",
            rom("A.nsp", 8, [v0(), whole()]),
            rom("B.nsz", 5, [v0(), whole()]),
            Same(Proof::Title),
        ),
        (
            "title, but its bytes differ",
            rom("A.nsp", 8, [v0(), full(1)]),
            rom("A.nsp", 8, [v0(), full(2)]),
            Unsure,
        ),
        (
            "other version",
            rom("A.nsp", 8, [v0()]),
            rom("A.nsp", 9, [title("0100", Some("65536"))]),
            OtherVersion,
        ),
        (
            "title, no version",
            rom("A.nsp", 8, [title("0100", None)]),
            rom("A.nsp", 9, [title("0100", None)]),
            Unsure,
        ),
        (
            "other title, same start",
            rom("A.nsp", 8, [title("0100", None), start(9)]),
            rom("A.nsp", 8, [title("0200", None), start(9)]),
            Unsure,
        ),
        (
            "serial, other container",
            rom("A.pbp", 8, [serial("SLUS-00001")]),
            rom("A.bin", 9, [serial("SLUS-00001")]),
            OtherFormat,
        ),
        (
            "serial, same container",
            rom("A.bin", 8, [serial("SLUS-00001")]),
            rom("A.bin", 9, [serial("SLUS-00001")]),
            Unsure,
        ),
        (
            "catalogue",
            cat("A (USA)", full(1)),
            cat("A (Europe)", full(2)),
            OtherVersion,
        ),
        (
            "only the name",
            rom("A (USA).gba", 8, []),
            rom("A (Europe).gba", 9, []),
            Unsure,
        ),
    ] {
        assert_eq!(one(&lib, &dev).state, want, "{name}");
        assert_eq!(one(&dev, &lib).state, want, "{name}, the other way round");
    }
}

#[test]
fn systems_never_mix() {
    let lib = rom("A.gb", 8, [start(9)]);
    let dev = SideGame {
        system_id: "gbc".into(),
        ..lib.clone()
    };
    let states: Vec<_> = pairs(&[lib], &[dev]).iter().map(|p| p.state).collect();
    assert_eq!(states, [OnlyDevice, OnlyLibrary]);
}

#[test]
fn one_game_pairs_once() {
    let lib = [
        rom("A (Europe).gba", 8, [start(1)]),
        rom("A (Japan).gba", 8, [start(2)]),
        rom("A (USA).gba", 8, [start(3)]),
    ];
    let dev = [rom("A.gba", 8, [start(2)])];
    let all = pairs(&lib, &dev);
    assert_eq!(
        told(&all),
        [
            ("A (Japan).gba", "A.gba", Same(Proof::Prefix)),
            ("A (Europe).gba", "-", OnlyLibrary),
            ("A (USA).gba", "-", OnlyLibrary)
        ]
    );
}

#[test]
fn the_best_evidence_wins_over_the_name() {
    let lib = [rom("A.gba", 8, [start(1)]), rom("Z.gba", 8, [start(2)])];
    let dev = [rom("A.gba", 8, [start(2)])];
    let all = pairs(&lib, &dev);
    assert_eq!(told(&all)[0], ("Z.gba", "A.gba", Same(Proof::Prefix)));
    // Among equals, the one with its name.
    let lib = [rom("B.gba", 8, [start(1)]), rom("C.gba", 8, [start(1)])];
    let dev = [rom("C.gba", 8, [start(1)])];
    assert_eq!(told(&pairs(&lib, &dev))[0].0, "C.gba");
}

#[test]
fn names_pair_across_unicode_forms() {
    let lib = rom("Pok\u{e9}mon.gba", 8, []);
    let dev = rom("Poke\u{301}mon.gba", 9, []);
    assert_eq!(one(&lib, &dev).state, Unsure);
}

/// A cue with two tracks, whose sheet has its own bytes on each side.
fn disc(name: &str, tracks: [u32; 2]) -> SideGame {
    let cue = format!("{name}.cue");
    let sheet = u32::try_from(name.len()).unwrap();
    let mut game = rom(&cue, 100, [start(sheet)]);
    game.system_id = "psx".into();
    for (i, crc) in tracks.into_iter().enumerate() {
        let track = format!("{name} (Track {i}).bin");
        game.files
            .push(file(&track, FileRole::DiscMember, 9, &[start(crc)]));
    }
    game
}

#[test]
fn all_the_discs_count() {
    let lib = disc("A", [1, 2]);
    assert_eq!(
        one(&lib, &disc("A renamed", [1, 2])).state,
        Same(Proof::Prefix)
    );
    assert_eq!(
        one(&lib, &disc("B", [2, 1])).state,
        Same(Proof::Prefix),
        "in another order"
    );
    assert_eq!(one(&lib, &disc("A", [1, 3])).state, Unsure);
    let mut short = disc("A", [1, 2]);
    short.files.pop();
    assert_eq!(one(&lib, &short).state, Unsure);
}

fn folder(name: &str, inside: &[(&str, u32)]) -> SideGame {
    let mut game = rom(&format!("{name}.x"), 0, []);
    game.rel_path = name.into();
    game.kind = GameKind::Folder;
    game.files = (inside.iter())
        .map(|(rel, crc)| file(&format!("{name}/{rel}"), FileRole::Rom, 9, &[start(*crc)]))
        .collect();
    game
}

#[test]
fn a_folder_game_needs_all_its_files() {
    let lib = folder("A", &[("a", 1), ("b", 2)]);
    let state = |dev: &SideGame| one(&lib, dev).state;
    assert_eq!(
        state(&folder("A", &[("b", 2), ("a", 1)])),
        Same(Proof::Prefix)
    );
    assert_eq!(state(&folder("A", &[("a", 1), ("b", 2), ("c", 3)])), Unsure);
    assert_eq!(state(&folder("A", &[("a", 1), ("c", 2)])), Unsure);
    // What a licence says is never compared.
    let mut with_licence = folder("A", &[("a", 1), ("b", 2)]);
    let licence = file("A/x.rap", FileRole::Rom, 16, &[]);
    with_licence.files.push(licence);
    assert_eq!(state(&with_licence), Same(Proof::Prefix));
}

/// The base can match while the device lacks an update.
#[test]
fn an_update_is_a_part_of_its_own() {
    let mut lib = rom("A.nsp", 8, [start(1)]);
    lib.files
        .push(file("A/Updates/u.nsp", FileRole::Update, 3, &[start(5)]));
    let dev = rom("A.nsp", 8, [start(1)]);
    assert_eq!(one(&lib, &dev).state, Same(Proof::Prefix));
}

#[test]
fn equal_is_not_whole() {
    let cut = || rom("A.gba", 8, [full(1), Evidence::Whole { yes: false }]);
    let wholes = |lib: &SideGame, dev: &SideGame| {
        let pair = one(lib, dev);
        assert_eq!(pair.state, Same(Proof::Full));
        (pair.library_whole, pair.device_whole)
    };
    assert_eq!(wholes(&cut(), &cut()), (Whole::No, Whole::No));
    let plain = rom("A.gba", 8, [full(1)]);
    assert_eq!(wholes(&plain, &plain), (Whole::Unknown, Whole::Unknown));
    let named = SideGame {
        catalogue: Some("A".into()),
        ..plain.clone()
    };
    let odd = SideGame {
        odd_sheet: true,
        ..named.clone()
    };
    assert_eq!(wholes(&named, &odd), (Whole::Yes, Whole::No));
    let known = rom("A.gba", 8, [full(1), whole()]);
    assert_eq!(wholes(&known, &plain), (Whole::Yes, Whole::Unknown));
}

#[test]
fn the_user_decides() {
    let lib = [rom("A.gba", 8, [start(1)]), rom("B.gba", 8, [start(2)])];
    let dev = [rom("X.gba", 8, [start(3)]), rom("B2.gba", 8, [start(2)])];
    let hints = PairHints {
        same: vec![("A.gba".into(), "X.gba".into())],
        alone: HashSet::from(["B2.gba".to_string()]),
    };
    let all = compare(&lib, &dev, &hints);
    assert_eq!(
        told(&all),
        [
            ("A.gba", "X.gba", Unsure),
            ("-", "B2.gba", OnlyDevice),
            ("B.gba", "-", OnlyLibrary)
        ]
    );
    let by_user: Vec<bool> = all.iter().map(|p| p.by_user).collect();
    assert_eq!(by_user, [true, true, false]);
    let hints = PairHints {
        same: vec![("B.gba".into(), "B2.gba".into())],
        ..PairHints::default()
    };
    let all = compare(&lib, &dev, &hints);
    assert_eq!(all[1].state, Same(Proof::Prefix));
    assert!(all[1].by_user);
}

#[test]
fn updates_alone_do_not_pair_with_games() {
    let game = rom("A.nsp", 8, [title("0100", Some("0")), start(1)]);
    let update = SideGame {
        kind: GameKind::Unknown,
        ..game.clone()
    };
    assert_eq!(pairs(&[game], std::slice::from_ref(&update)).len(), 2);
    assert_eq!(one(&update, &update).state, Same(Proof::Title));
}

#[test]
fn a_name_does_not_pair_a_demo_with_its_game() {
    let demo = SideGame {
        kind: GameKind::Demo,
        ..rom("A (Demo).gba", 8, [])
    };
    assert_eq!(pairs(&[rom("A.gba", 8, [])], &[demo]).len(), 2);
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) % n
    }
}

#[test]
fn it_is_the_same_the_other_way_round() {
    let mut dice = Dice(42);
    for round in 0..200 {
        let mut side = |who: &str| -> Vec<SideGame> {
            (0..dice.roll(12))
                .map(|i| {
                    let mut evidence = vec![start(dice.roll(4) as u32)];
                    if dice.roll(3) == 0 {
                        evidence.push(full(dice.roll(4) as u32));
                    }
                    if dice.roll(3) == 0 {
                        let version = ["0", "1"][dice.roll(2) as usize];
                        evidence.push(title(&dice.roll(3).to_string(), Some(version)));
                    }
                    if dice.roll(4) == 0 {
                        evidence = vec![listed(dice.roll(4) as u32, 8)];
                    }
                    let name = ["A", "B", "A (USA)", "C (Japan)"][dice.roll(4) as usize];
                    let mut game = rom(&format!("{name}.gba"), 8, []);
                    game.files[0].evidence = evidence;
                    game.key = format!("{who}{i}");
                    game
                })
                .collect()
        };
        let (a, b) = (side("a"), side("b"));
        let mut there: Vec<_> = (pairs(&a, &b).into_iter())
            .map(|p| (p.library, p.device, format!("{:?}", p.state)))
            .collect();
        let mut back: Vec<_> = (pairs(&b, &a).into_iter())
            .map(|p| {
                let state = match p.state {
                    OnlyLibrary => OnlyDevice,
                    OnlyDevice => OnlyLibrary,
                    other => other,
                };
                (p.device, p.library, format!("{state:?}"))
            })
            .collect();
        there.sort();
        back.sort();
        assert_eq!(there, back, "round {round}");
    }
}

#[test]
#[ignore = "timing, in release"]
fn twelve_thousand_in_half_a_second() {
    let side = |from: u32| -> Vec<SideGame> {
        (from..from + 12_000)
            .map(|i| {
                let mut game = rom(
                    &format!("Some Long Game Name {i} (USA) (Rev 1).gba"),
                    u64::from(i),
                    [start(i / 2), whole()],
                );
                game.system_id = format!("system{}", i % 20);
                game
            })
            .collect()
    };
    let (lib, dev) = (side(0), side(3_000));
    let clock = std::time::Instant::now();
    let all = pairs(&lib, &dev);
    let took = clock.elapsed();
    println!("12,000 against 12,000 in {took:?}");
    assert_eq!(all.len(), 15_000);
    assert!(took.as_millis() < 500, "{took:?}");
}
