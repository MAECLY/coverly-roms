//! «Liberar espacio» (storage spec S28, S29): old updates and demos of
//! games that are here, reviewed one by one, set aside and undone.

mod move_fx;

use coverly_core::library::reclaim::{reclaim_plans, suggest, ReclaimItem, ReclaimKind};
use coverly_core::library::LibraryDbError;
use coverly_core::organize::OrganizeReport;
use move_fx::{fx, tree, Fx};

const Q: &str = "_Duplicados";

/// `Switch/Game/Game.nsp` with one update per name.
fn updates(f: &Fx, disk: &str, system: &str, ext: &str, names: &[&str]) {
    f.put(disk, &format!("{system}/Game/Game.{ext}"), b"base game");
    for name in names {
        f.put(
            disk,
            &format!("{system}/Game/Updates/{name}.{ext}"),
            name.as_bytes(),
        );
    }
}

fn found(f: &Fx) -> Vec<ReclaimItem> {
    suggest(&f.db, &f.fake).unwrap()
}

fn files(f: &Fx) -> Vec<String> {
    found(f).into_iter().flat_map(|i| i.files).collect()
}

fn run(f: &mut Fx, trash: bool, now: i64) -> OrganizeReport {
    let ids: Vec<String> = found(f).into_iter().map(|i| i.id).collect();
    let plans = reclaim_plans(&f.db, &f.fake, &ids, trash, Q).unwrap();
    assert_eq!(plans.len(), 1);
    let report = f.apply_plan(&plans[0].1).unwrap();
    f.rescan("A", now);
    report
}

#[test]
fn only_older_updates_are_suggested() {
    let mut f = fx(&["A"]);
    let names = ["Game [v65536]", "Game [v131072]", "Game [v196608]"];
    updates(&f, "A", "Switch", "nsp", &names);
    f.rescan("A", 1);
    let items = found(&f);
    assert_eq!(
        files(&f),
        [
            "Switch/Game/Updates/Game [v131072].nsp",
            "Switch/Game/Updates/Game [v65536].nsp"
        ]
    );
    let old = &items[1];
    assert_eq!(old.kind, ReclaimKind::OldUpdate);
    assert_eq!(old.version.as_deref(), Some("65536"));
    assert_eq!(old.kept, "Switch/Game/Updates/Game [v196608].nsp");
    assert_eq!(old.bytes, names[0].len() as u64);
    assert_eq!(
        (old.title.as_str(), old.system_id.as_str()),
        ("Game", "switch")
    );
    assert_eq!(old.root_id, f.id("A"));
    assert_ne!(items[0].id, items[1].id);
}

#[test]
fn versions_that_cannot_be_compared_suggest_nothing() {
    for names in [
        // One without a version, one that is not a number.
        ["Game [v65536]", "Game", "Game [v131072]"],
        ["Game [v65536]", "Game [v1a]", "Game [v131072]"],
        // Two ways of counting.
        ["Game [v1.1.0]", "Game [v1.2.0]", "Game [v131072]"],
        // Not the same title, or another edition.
        ["Game [v65536]", "Other [v131072]", "Game [v196608]"],
        [
            "Game [0100000000010800][v65536]",
            "Game [0100000000020800][v131072]",
            "Game [0100000000010800][v196608]",
        ],
    ] {
        let mut f = fx(&["A"]);
        updates(&f, "A", "Switch", "nsp", &names);
        f.rescan("A", 1);
        assert_eq!(files(&f), [""; 0], "{names:?}");
    }
}

#[test]
fn both_ways_of_writing_a_version_in_one_name_are_read() {
    let mut f = fx(&["A"]);
    updates(
        &f,
        "A",
        "Switch",
        "nsp",
        &["Game [1.1.0][v65536]", "Game [1.2.0][v131072]"],
    );
    f.rescan("A", 1);
    assert_eq!(files(&f), ["Switch/Game/Updates/Game [1.1.0][v65536].nsp"]);
}

#[test]
fn equal_versions_suggest_nothing() {
    let mut f = fx(&["A"]);
    updates(
        &f,
        "A",
        "Switch",
        "nsp",
        &["Game [v65536]", "Game (v65536)"],
    );
    f.rescan("A", 1);
    assert_eq!(files(&f), [""; 0]);
}

#[test]
fn updates_that_are_not_cumulative_are_never_suggested() {
    let mut f = fx(&["A"]);
    updates(&f, "A", "PS3", "pkg", &["Game (v1.01)", "Game (v1.02)"]);
    updates(&f, "A", "3DS", "cia", &["Game (v1.1)", "Game (v1.2)"]);
    f.rescan("A", 1);
    assert_eq!(files(&f), ["3DS/Game/Updates/Game (v1.1).cia"]);
}

#[test]
fn demo_only_with_its_full_game_present() {
    let mut f = fx(&["A", "B"]);
    f.put("A", "SFC/Night (USA).sfc", b"full");
    f.put("A", "SFC/Night (USA) (Demo).sfc", b"demo!");
    f.put("A", "SFC/Alone (USA) (Demo).sfc", b"demo!");
    f.put("A", "SFC/Away (USA) (Demo).sfc", b"demo!");
    f.put("B", "SFC/Away (USA).sfc", b"full");
    f.rescan("A", 1);
    f.rescan("B", 1);
    let items = found(&f);
    assert_eq!(files(&f), ["SFC/Night (USA) (Demo).sfc"]);
    assert_eq!(items[0].kind, ReclaimKind::Demo);
    assert_eq!(items[0].kept, "SFC/Night (USA).sfc");
    assert_eq!((items[0].bytes, items[0].version.as_ref()), (5, None));
    // Its full game left.
    std::fs::remove_file(f.root("A").join("SFC/Night (USA).sfc")).unwrap();
    f.rescan("A", 2);
    assert_eq!(files(&f), [""; 0]);
}

#[test]
fn a_disk_that_is_away_has_no_suggestions() {
    let mut f = fx(&["A", "B"]);
    updates(&f, "B", "Switch", "nsp", &["Game [v1]", "Game [v2]"]);
    f.rescan("B", 1);
    assert_eq!(files(&f).len(), 1);
    f.unplug("B");
    assert_eq!(files(&f), [""; 0]);
}

#[test]
fn apply_sets_aside_and_undo_restores() {
    for trash in [false, true] {
        let mut f = fx(&["A"]);
        updates(&f, "A", "Switch", "nsp", &["Game [v1]", "Game [v2]"]);
        f.put("A", "SFC/Night (USA).sfc", b"full");
        f.put("A", "SFC/Night (USA) (Demo).sfc", b"demo!");
        f.rescan("A", 1);
        let before = tree(&f.root("A"));
        let report = run(&mut f, trash, 2);
        assert_eq!(report.set_aside, 2, "{report:?}");
        let old = f.root("A").join("Switch/Game/Updates/Game [v1].nsp");
        assert!(!old.exists());
        let aside = f
            .root("A")
            .join(Q)
            .join("Switch/Game/Updates/Game [v1].nsp");
        assert_eq!(aside.exists(), !trash);
        assert!(f
            .root("A")
            .join("Switch/Game/Updates/Game [v2].nsp")
            .exists());
        assert_eq!(files(&f), [""; 0]);
        f.undo_job(report.job.as_deref().unwrap());
        assert_eq!(tree(&f.root("A")), before);
        f.rescan("A", 3);
        assert_eq!(files(&f).len(), 2);
    }
}

#[test]
fn a_folder_demo_goes_whole() {
    let mut f = fx(&["A"]);
    for (dir, cat) in [("Night", "DG"), ("Night (Demo)", "DG")] {
        f.put("A", &format!("PS3/{dir}/PS3_GAME/USRDIR/x.bin"), &[1; 50]);
        coverly_core::consoles::testing::ps3_jb(
            &f.root("A").join("PS3").join(dir),
            "BLUS30443",
            cat,
        );
    }
    f.rescan("A", 1);
    let before = tree(&f.root("A"));
    let items = found(&f);
    assert_eq!(items.len(), 1);
    assert!(items[0].folder);
    let report = run(&mut f, true, 2);
    assert_eq!(report.set_aside, 1, "{report:?}");
    assert!(!f.root("A").join("PS3/Night (Demo)").exists());
    assert!(f.root("A").join(Q).join("PS3/Night (Demo)").is_dir());
    f.undo_job(report.job.as_deref().unwrap());
    assert_eq!(tree(&f.root("A")), before);
}

#[test]
fn what_stays_is_looked_at_again_before_anything_goes() {
    let mut f = fx(&["A"]);
    updates(&f, "A", "Switch", "nsp", &["Game [v1]", "Game [v2]"]);
    f.rescan("A", 1);
    let ids: Vec<String> = found(&f).into_iter().map(|i| i.id).collect();
    let newest = f.root("A").join("Switch/Game/Updates/Game [v2].nsp");
    std::fs::write(&newest, b"cut").unwrap();
    assert!(reclaim_plans(&f.db, &f.fake, &ids, true, Q)
        .unwrap()
        .is_empty());
    std::fs::remove_file(&newest).unwrap();
    assert!(reclaim_plans(&f.db, &f.fake, &ids, true, Q)
        .unwrap()
        .is_empty());
}

#[test]
fn stale_id_is_refused() {
    let mut f = fx(&["A"]);
    updates(&f, "A", "Switch", "nsp", &["Game [v1]", "Game [v2]"]);
    f.rescan("A", 1);
    let ids: Vec<String> = found(&f).into_iter().map(|i| i.id).collect();
    std::fs::remove_file(f.root("A").join("Switch/Game/Updates/Game [v2].nsp")).unwrap();
    f.rescan("A", 2);
    assert!(matches!(
        reclaim_plans(&f.db, &f.fake, &ids, true, Q),
        Err(LibraryDbError::NotFound)
    ));
}

/// The folder of a demo may hold its licence, which never leaves: neither
/// does the demo, and the list says why.
#[test]
fn a_folder_demo_with_a_licence_stays() {
    let mut f = fx(&["A"]);
    for (dir, cat) in [("Night", "DG"), ("Night (Demo)", "DG")] {
        coverly_core::consoles::testing::ps3_jb(
            &f.root("A").join("PS3").join(dir),
            "BLUS30443",
            cat,
        );
    }
    let rap = "PS3/Night (Demo)/PS3_GAME/LICDIR/EP0001-BLUS30443_00-NIGHT00000000000.rap";
    f.put("A", rap, &[7; 16]);
    f.rescan("A", 1);
    let before = tree(&f.root("A"));
    let items = found(&f);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].licences, [rap]);
    for trash in [false, true] {
        let plans = reclaim_plans(&f.db, &f.fake, &[items[0].id.clone()], trash, Q).unwrap();
        assert!(plans.is_empty());
    }
    assert_eq!(tree(&f.root("A")), before);
    // One put there after the list was made counts too.
    std::fs::remove_file(f.root("A").join(rap)).unwrap();
    let items = found(&f);
    assert!(items[0].licences.is_empty());
    f.put("A", rap, &[7; 16]);
    let plans = reclaim_plans(&f.db, &f.fake, &[items[0].id.clone()], false, Q).unwrap();
    assert!(plans.is_empty());
}
