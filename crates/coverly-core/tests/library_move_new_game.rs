//! A game was left at both places by a move, its original was deleted, and a
//! new game took that name: nothing said about the new one passes to the game
//! that moved, and nothing of either is lost.
mod move_fx;
use coverly_core::art::choices::{ArtChoice, ArtChoices, CHOICES_FILE};
use coverly_core::identify::overrides::{ManualIdentity, Overrides, OVERRIDES_FILE};
use coverly_core::profiles::Media;
use coverly_core::write::set_copy_fault;
use move_fx::{across, fx, Fx};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const DISKS: [&str; 3] = ["A", "B", "C"];
const NIGHT: &str = "SNES/Night.sfc";
const DATE: u64 = 851_385_600;
/// What the library keeps about a game, by the column that says whose it is.
const KINDS: [(&str, &str); 13] = [
    ("game_tags", "tag_id"),
    ("collection_members", "substr(collection_id, 3)"),
    ("game_play", "value"),
    ("game_fields", "value"),
    ("game_ext_ids", "value"),
    ("game_variants", "value"),
    ("game_sheet_state", "refresh_note"),
    ("art_assets", "store_sha1"),
    ("device_picks", "device_id"),
    ("device_rules", "device_id"),
    ("device_item_rules", "device_id"),
    ("device_left", "storage_id"),
    ("device_held", "storage_id"),
];

fn look(f: &mut Fx, now: i64) {
    f.settle(now);
    for d in DISKS {
        if f.root(d).exists() {
            f.rescan(d, now + 1);
        }
    }
}

fn dated(path: &Path, secs: u64) {
    let file = File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
        .unwrap();
}

/// Everything the user can say about game `id` at `path`, all of it `word`.
fn say(f: &mut Fx, id: &str, path: &Path, word: &str) {
    let lib = f.db.library().unwrap().unwrap().id;
    let sql = format!(
        "INSERT INTO tags VALUES ('{word}','{lib}','{word}','{word}',1,1);
         INSERT INTO game_tags VALUES ('{id}','{word}',1);
         INSERT INTO collections (id,library_id,kind,name,name_norm,position,created_at,updated_at)
           VALUES ('c-{word}','{lib}','manual','{word}','{word}',5,1,1);
         INSERT INTO collection_members VALUES ('c-{word}','{id}',1,1);
         INSERT INTO game_play VALUES ('{id}','notes','user','{word}',1);
         INSERT INTO game_fields VALUES ('{id}','title','','user','{word}',1);
         INSERT INTO game_ext_ids VALUES ('{id}','igdb','user','{word}',1);
         INSERT INTO game_variants VALUES ('{id}','user','{word}',1);
         INSERT INTO game_sheet_state VALUES ('{id}',1,1,'{word}');
         INSERT INTO art_assets (game_id,slot,store_sha1,source,chosen,added_at)
           VALUES ('{id}','cover','{word}','user',1,1);
         INSERT INTO devices (id,library_id,position,nickname,icon,profile_id,added_at)
           VALUES ('{word}','{lib}',0,'{word}','handheld','batocera',1);
         INSERT INTO device_storages (id,device_id,position,kind,volume_id,volume_weak,rel_path,last_path)
           VALUES ('{word}','{word}',0,'path','v',0,'','');
         INSERT INTO device_left VALUES ('{word}','a','{id}','base',1,1,'','',1,'j');
         INSERT INTO device_held VALUES ('{word}','{id}',1);
         INSERT INTO device_picks (device_id,game_id,take) VALUES ('{word}','{id}',1);
         INSERT INTO device_rules (device_id,game_id,part,take) VALUES ('{word}','{id}','dlc',0);
         INSERT INTO device_item_rules VALUES ('{word}','{id}','DLC/{word}.nsp',1);"
    );
    f.db.conn_mut().execute_batch(&sql).unwrap();
    let choices = f.data().join(CHOICES_FILE);
    let mut all = ArtChoices::load_for_update(&choices);
    let choice = ArtChoice {
        source: "user".into(),
        asset_id: None,
        url: String::new(),
        style: None,
        size: None,
        animated: false,
        author: Some(word.into()),
        language: None,
        sha1: None,
        ext: None,
        chosen_at: 1,
        previous: None,
        job: None,
    };
    all.pin(path, Media::Cover, choice);
    all.save(&choices).unwrap();
    let overrides = f.data().join(OVERRIDES_FILE);
    let mut all = Overrides::load_for_update(&overrides);
    let identity = ManualIdentity {
        name: word.into(),
        source: "user".into(),
        set_at: 1,
    };
    assert!(all.set(path, identity));
    all.save(&overrides).unwrap();
}

/// Every word said about game `id`, and in how many kinds.
fn rows_of(f: &Fx, id: &str) -> (usize, BTreeSet<String>) {
    let mut kinds = 0;
    let mut words = BTreeSet::new();
    for (table, column) in KINDS {
        let sql = format!("SELECT {column} FROM {table} WHERE game_id = ?1");
        let mut stmt = f.db.conn().prepare(&sql).unwrap();
        let rows = stmt.query_map([id], |r| r.get::<_, String>(0)).unwrap();
        let rows: Vec<String> = rows.map(Result::unwrap).collect();
        kinds += usize::from(!rows.is_empty());
        words.extend(rows);
    }
    (kinds, words)
}

/// The art and the name chosen by hand for what is at `path`.
fn by_hand(f: &Fx, path: &Path) -> [Option<String>; 2] {
    let choices = ArtChoices::load_for_update(&f.data().join(CHOICES_FILE));
    let overrides = Overrides::load_for_update(&f.data().join(OVERRIDES_FILE));
    [
        (choices.slot(path, Media::Cover)).and_then(|c| c.author.clone()),
        overrides.get(path).map(|o| o.name.clone()),
    ]
}

/// Night and Zelda went from A to B in one move with the saves of `open` in
/// use: those games are at both places. With `said`, Night had data before.
fn left_at_both(open: &[&str], said: bool) -> (Fx, String) {
    let mut f = fx(&DISKS);
    for (n, game) in ["Night", "Zelda"].iter().enumerate() {
        let body = vec![7 + u8::try_from(n).unwrap(); 4000];
        dated(&f.put("A", &format!("SNES/{game}.sfc"), &body), DATE);
        dated(&f.put("A", &format!("SNES/{game}.srm"), b"the save"), DATE);
    }
    DISKS.iter().for_each(|d| f.rescan(d, 10));
    let ids = ["Night", "Zelda"].map(|n| f.game("A", &format!("SNES/{n}.sfc")));
    if said {
        let path = f.root("A").join(NIGHT);
        say(&mut f, &ids[0], &path, "old");
    }
    let leg = f.plan(&[&ids[0], &ids[1]], "B").unwrap().legs.remove(0);
    let held: Vec<File> = open
        .iter()
        .map(|n| f.root("A").join(format!("SNES/{n}.srm")))
        .map(|p| File::options().read(true).write(true).open(p).unwrap())
        .collect();
    set_copy_fault(Some(across));
    f.apply(&leg, 20).unwrap();
    set_copy_fault(None);
    drop(held);
    look(&mut f, 21);
    look(&mut f, 24);
    let [night, _] = ids;
    assert_eq!(f.game("B", NIGHT), night);
    (f, night)
}

fn delete_original(f: &Fx) {
    for ext in ["sfc", "srm"] {
        fs::remove_file(f.root("A").join(format!("SNES/Night.{ext}"))).unwrap();
    }
}

/// A new game where the original was; with `twin`, of its size and date.
fn new_game(f: &Fx, twin: bool) -> PathBuf {
    let (size, date) = if twin {
        (4000, DATE)
    } else {
        (7777, DATE + 90_000_000)
    };
    let path = f.put("A", NIGHT, &vec![9; size]);
    dated(&path, date);
    path
}

/// The new game is renamed or deleted, and all is looked at again.
fn goes(f: &mut Fx, path: &Path, renamed: bool) {
    if renamed {
        fs::rename(path, f.root("A").join("SNES/Metroid.sfc")).unwrap();
    } else {
        fs::remove_file(path).unwrap();
    }
    look(f, 40);
}

/// Each game has all that was said about it and nothing of the other.
fn each_has_its_own(f: &Fx, night: &str, new: &str, said: bool, what: &str) {
    assert_eq!(f.game("B", NIGHT), night, "{what}");
    let (kinds, words) = rows_of(f, night);
    let old = said.then(|| "old".to_string());
    assert_eq!(words, old.iter().cloned().collect(), "{what}: moved");
    assert_eq!(kinds, if said { KINDS.len() } else { 0 }, "{what}");
    let at_b = by_hand(f, &f.root("B").join(NIGHT));
    assert_eq!(at_b, [old.clone(), old], "{what}: moved, by hand");
    let (kinds, words) = rows_of(f, new);
    assert_eq!(words, BTreeSet::from(["new".to_string()]), "{what}: new");
    assert_eq!(kinds, KINDS.len(), "{what}: new");
    let at_a = by_hand(f, &f.root("A").join(NIGHT));
    let word = Some("new".to_string());
    assert_eq!(at_a, [word.clone(), word], "{what}: new, by hand");
}

fn cases() -> impl Iterator<Item = (bool, bool, bool, String)> {
    (0..8).map(|n| {
        let (twin, renamed, said) = (n & 1 > 0, n & 2 > 0, n & 4 > 0);
        let what = format!("twin {twin}, renamed {renamed}, said {said}");
        (twin, renamed, said, what)
    })
}

#[test]
fn a_new_game_at_the_old_place_keeps_its_data() {
    for (twin, renamed, said, what) in cases() {
        let (mut f, night) = left_at_both(&["Night"], said);
        delete_original(&f);
        let path = new_game(&f, twin);
        look(&mut f, 30);
        let new = f.game("A", NIGHT);
        say(&mut f, &new, &path, "new");
        goes(&mut f, &path, renamed);
        look(&mut f, 44);
        each_has_its_own(&f, &night, &new, said, &what);
    }
}

#[test]
fn a_new_game_keeps_its_data_with_the_other_disk_away() {
    for (twin, renamed, said, what) in cases() {
        let (mut f, night) = left_at_both(&["Night"], said);
        f.unplug("B");
        delete_original(&f);
        look(&mut f, 28);
        let path = new_game(&f, twin);
        look(&mut f, 30);
        let new = f.game("A", NIGHT);
        say(&mut f, &new, &path, "new");
        goes(&mut f, &path, renamed);
        f.plug("B");
        look(&mut f, 50);
        look(&mut f, 54);
        each_has_its_own(&f, &night, &new, said, &what);
    }
}

#[test]
fn a_new_game_keeps_its_data_while_another_of_the_move_is_at_both() {
    for (twin, renamed, said, what) in cases() {
        let (mut f, night) = left_at_both(&["Night", "Zelda"], said);
        delete_original(&f);
        look(&mut f, 28);
        let path = new_game(&f, twin);
        look(&mut f, 30);
        look(&mut f, 34);
        let new = f.game("A", NIGHT);
        say(&mut f, &new, &path, "new");
        goes(&mut f, &path, renamed);
        look(&mut f, 44);
        each_has_its_own(&f, &night, &new, said, &what);
    }
}

#[test]
fn a_new_game_keeps_its_data_after_an_undo() {
    for (twin, renamed, said, what) in cases() {
        let (mut f, night) = left_at_both(&["Night"], said);
        delete_original(&f);
        let path = new_game(&f, twin);
        look(&mut f, 30);
        let new = f.game("A", NIGHT);
        say(&mut f, &new, &path, "new");
        f.undo(35);
        look(&mut f, 36);
        goes(&mut f, &path, renamed);
        look(&mut f, 44);
        each_has_its_own(&f, &night, &new, said, &what);
    }
}

/// It came and went between two looks at the move: nobody saw that it was
/// not the original, and nothing proves that it was.
#[test]
fn a_new_game_only_a_scan_saw_keeps_its_data() {
    for (twin, renamed, said, what) in cases() {
        let (mut f, night) = left_at_both(&["Night"], said);
        delete_original(&f);
        let path = new_game(&f, twin);
        f.rescan("A", 30);
        let new = f.game("A", NIGHT);
        say(&mut f, &new, &path, "new");
        goes(&mut f, &path, renamed);
        look(&mut f, 44);
        each_has_its_own(&f, &night, &new, said, &what);
    }
}

/// Night went whole from A to B, in its own folder with `folder`, in one move
/// with Zelda, whose save was open: Zelda is at both places. Night has art and
/// a name chosen by hand. Returns its path below a location, too.
fn with_one_left(folder: bool) -> (Fx, String, String) {
    let mut f = fx(&DISKS);
    let dir = if folder { "SNES/Night" } else { "SNES" };
    let rel = format!("{dir}/Night.sfc");
    let path = f.put("A", &rel, &[7; 4000]);
    f.put("A", &format!("{dir}/Night.srm"), b"the save");
    f.put("A", "SNES/Zelda.sfc", &[8; 4000]);
    let save = f.put("A", "SNES/Zelda.srm", b"the save");
    DISKS.iter().for_each(|d| f.rescan(d, 10));
    let night = f.game("A", &rel);
    let zelda = f.game("A", "SNES/Zelda.sfc");
    say(&mut f, &night, &path, "old");
    let held = File::options().read(true).write(true).open(save).unwrap();
    goes_to(&mut f, &[&night, &zelda], "B", 20);
    drop(held);
    assert!(!path.exists() && f.root("A").join("SNES/Zelda.sfc").exists());
    (f, night, rel)
}

fn goes_to(f: &mut Fx, games: &[&str], disk: &str, now: i64) {
    let leg = f.plan(games, disk).unwrap().legs.remove(0);
    set_copy_fault(Some(across));
    f.apply(&leg, now).unwrap();
    set_copy_fault(None);
    look(f, now + 1);
    look(f, now + 4);
}

/// Its art and name are where `night` is, and nowhere else.
fn by_hand_is_at(f: &Fx, night: &str, disk: &str, rel: &str, what: &str) {
    assert_eq!(f.game(disk, rel), night, "{what}");
    for d in DISKS {
        let word = (d == disk).then(|| "old".to_string());
        let found = by_hand(f, &f.root(d).join(rel));
        assert_eq!(found, [word.clone(), word], "{what}: in {d}");
    }
}

/// The move is still watched because of Zelda; Night goes back and forth.
#[test]
fn what_was_chosen_by_hand_follows_a_game_that_left_whole() {
    for folder in [false, true] {
        for undo_back in [false, true] {
            let what = format!("folder {folder}, undone {undo_back}");
            let (mut f, night, rel) = with_one_left(folder);
            by_hand_is_at(&f, &night, "B", &rel, &what);
            goes_to(&mut f, &[&night], "A", 30);
            by_hand_is_at(&f, &night, "A", &rel, &what);
            if undo_back {
                set_copy_fault(Some(across));
                f.undo(40);
                set_copy_fault(None);
                look(&mut f, 41);
            } else {
                goes_to(&mut f, &[&night], "B", 40);
            }
            by_hand_is_at(&f, &night, "B", &rel, &what);
            goes_to(&mut f, &[&night], "A", 50);
            by_hand_is_at(&f, &night, "A", &rel, &what);
        }
    }
}

/// The move itself is undone, Zelda stays because it was played, and Night
/// goes to B again.
#[test]
fn what_was_chosen_by_hand_follows_after_an_undo_that_left_one() {
    for folder in [false, true] {
        let what = format!("folder {folder}");
        let (mut f, night, rel) = with_one_left(folder);
        f.put("B", "SNES/Zelda.srm", b"played on");
        set_copy_fault(Some(across));
        f.undo(30);
        set_copy_fault(None);
        look(&mut f, 31);
        look(&mut f, 34);
        by_hand_is_at(&f, &night, "A", &rel, &what);
        for (to, now) in [("B", 40), ("A", 50), ("B", 60)] {
            goes_to(&mut f, &[&night], to, now);
            by_hand_is_at(&f, &night, to, &rel, &format!("{what}, to {to}"));
        }
    }
}

/// A new game at the old place of one that left whole, while the move is
/// watched because of another: what is chosen for it stays with its path.
#[test]
fn a_new_game_where_one_left_whole_gives_it_nothing() {
    for (folder, renamed) in [(false, false), (false, true), (true, false), (true, true)] {
        let what = format!("folder {folder}, renamed {renamed}");
        let (mut f, night, rel) = with_one_left(folder);
        // Night has nothing by hand any more: a leak would show.
        for file in [CHOICES_FILE, OVERRIDES_FILE] {
            fs::remove_file(f.data().join(file)).unwrap();
        }
        let path = f.put("A", &rel, &[9; 5000]);
        look(&mut f, 30);
        let new = f.game("A", &rel);
        say(&mut f, &new, &path, "new");
        goes(&mut f, &path, renamed);
        look(&mut f, 44);
        let at = |d: &str| by_hand(&f, &f.root(d).join(&rel));
        assert_eq!(at("B"), [None, None], "{what}");
        assert_eq!(at("A"), [Some("new".into()), Some("new".into())], "{what}");
        assert_eq!(rows_of(&f, &night).1, BTreeSet::from(["old".into()]));
        assert_eq!(rows_of(&f, &new).1, BTreeSet::from(["new".into()]));
    }
}

/// Undoes the last move that was not undone yet, and looks.
fn undo_last(f: &mut Fx, now: i64) {
    let rows = f.db.recent_imports(9).unwrap();
    let last = rows.into_iter().find(|r| r.undone_at.is_none()).unwrap();
    let job = last.job_id.unwrap();
    set_copy_fault(Some(across));
    f.undo_job(&job);
    set_copy_fault(None);
    assert!(f.db.mark_undone(&job, now).unwrap());
    look(f, now + 1);
    look(f, now + 4);
}

/// Night, Aurora and Zelda went from A to B whole and to C with Zelda's save
/// open: Zelda is at B and C. The first two have art and a name by hand.
fn two_moves(folder: bool) -> (Fx, [String; 3], [String; 3]) {
    let mut f = fx(&DISKS);
    let rels = ["Night", "Aurora", "Zelda"].map(|n| {
        let dir = if folder {
            format!("SNES/{n}")
        } else {
            "SNES".into()
        };
        format!("{dir}/{n}.sfc")
    });
    for (n, rel) in rels.iter().enumerate() {
        f.put("A", rel, &vec![7 + u8::try_from(n).unwrap(); 4000]);
        f.put("A", &rel.replace(".sfc", ".srm"), b"the save");
    }
    DISKS.iter().for_each(|d| f.rescan(d, 10));
    let ids = rels.clone().map(|rel| f.game("A", &rel));
    for n in 0..2 {
        let path = f.root("A").join(&rels[n]);
        say(&mut f, &ids[n], &path, ["old", "dawn"][n]);
    }
    let all: Vec<&str> = ids.iter().map(String::as_str).collect();
    goes_to(&mut f, &all, "B", 20);
    let save = f.root("B").join(rels[2].replace(".sfc", ".srm"));
    let held = File::options().read(true).write(true).open(save).unwrap();
    goes_to(&mut f, &all, "C", 30);
    drop(held);
    assert!(f.root("B").join(&rels[2]).exists() && f.root("C").join(&rels[2]).exists());
    (f, ids, rels)
}

/// The two games that went whole are at `disk`, each with its own.
fn both_are_at(f: &Fx, ids: &[String; 3], rels: &[String; 3], disk: &str, what: &str) {
    for (n, word) in ["old", "dawn"].into_iter().enumerate() {
        assert_eq!(f.game(disk, &rels[n]), ids[n], "{what}");
        for d in DISKS {
            let word = (d == disk).then(|| word.to_string());
            let found = by_hand(f, &f.root(d).join(&rels[n]));
            assert_eq!(found, [word.clone(), word], "{what}: {} in {d}", rels[n]);
        }
    }
}

#[test]
fn what_was_chosen_by_hand_follows_two_undos() {
    for folder in [false, true] {
        for played in ["", "B", "C"] {
            let what = format!("folder {folder}, played in {played:?}");
            let (mut f, ids, rels) = two_moves(folder);
            if !played.is_empty() {
                f.put(played, &rels[2].replace(".sfc", ".srm"), b"played on");
            }
            both_are_at(&f, &ids, &rels, "C", &what);
            undo_last(&mut f, 40);
            both_are_at(&f, &ids, &rels, "B", &what);
            undo_last(&mut f, 50);
            both_are_at(&f, &ids, &rels, "A", &what);
            // And there and back again.
            for (to, now) in [("C", 60), ("B", 70), ("A", 80)] {
                goes_to(&mut f, &[&ids[0], &ids[1]], to, now);
                both_are_at(&f, &ids, &rels, to, &format!("{what}, to {to}"));
            }
        }
    }
}

/// A game at both places: what is chosen for it after the move goes with its
/// row when the copy it is of is deleted, whichever of the two is.
#[test]
fn what_was_chosen_by_hand_follows_the_copy_the_user_keeps() {
    for keep in ["A", "B"] {
        for others in [&["Night"][..], &["Night", "Zelda"]] {
            let what = format!("keeps {keep}, open {others:?}");
            let (mut f, night) = left_at_both(others, true);
            // Chosen again now that it is at both places.
            for file in [CHOICES_FILE, OVERRIDES_FILE] {
                fs::remove_file(f.data().join(file)).unwrap();
            }
            for (table, _) in KINDS {
                let sql = format!("DELETE FROM {table} WHERE game_id = ?1");
                f.db.conn_mut().execute(&sql, [&night]).unwrap();
            }
            let path = f.root("B").join(NIGHT);
            say(&mut f, &night, &path, "later");
            let gone = if keep == "A" { "B" } else { "A" };
            for ext in ["sfc", "srm"] {
                fs::remove_file(f.root(gone).join(format!("SNES/Night.{ext}"))).unwrap();
            }
            look(&mut f, 30);
            look(&mut f, 34);
            assert_eq!(f.game(keep, NIGHT), night, "{what}");
            let word = Some("later".to_string());
            let found = by_hand(&f, &f.root(keep).join(NIGHT));
            assert_eq!(found, [word.clone(), word], "{what}");
        }
    }
}

/// Named again while it is at both places, and the move undone: the game has
/// the last name, not the one its original had when it was moved.
#[test]
fn an_undo_takes_what_was_chosen_since_the_move() {
    let (mut f, night) = left_at_both(&["Night"], true);
    let path = f.root("B").join(NIGHT);
    let overrides = f.data().join(OVERRIDES_FILE);
    let mut all = Overrides::load_for_update(&overrides);
    let identity = ManualIdentity {
        name: "later".into(),
        source: "user".into(),
        set_at: 2,
    };
    assert!(all.set(&path, identity));
    all.save(&overrides).unwrap();
    undo_last(&mut f, 40);
    assert!(!path.exists());
    assert_eq!(f.game("A", NIGHT), night);
    let found = by_hand(&f, &f.root("A").join(NIGHT));
    assert_eq!(found, [Some("old".into()), Some("later".into())]);
}

/// A device had it: a read writes that by itself, and the user said nothing.
#[test]
fn a_pick_as_is_does_not_count_as_said() {
    let games = |pick: Option<u8>| {
        let (mut f, night) = left_at_both(&["Night"], false);
        delete_original(&f);
        let path = new_game(&f, true);
        look(&mut f, 30);
        let new = f.game("A", NIGHT);
        if let Some(as_is) = pick {
            let lib = f.db.library().unwrap().unwrap().id;
            let sql = format!(
                "INSERT INTO devices (id,library_id,position,nickname,icon,profile_id,added_at)
                   VALUES ('d','{lib}',0,'d','handheld','batocera',1);
                 INSERT INTO device_picks (device_id,game_id,take,as_is) VALUES ('d','{new}',1,{as_is});"
            );
            f.db.conn_mut().execute_batch(&sql).unwrap();
        }
        goes(&mut f, &path, false);
        look(&mut f, 44);
        let sql = "SELECT count(*) FROM games";
        let n: i64 = f.db.conn().query_row(sql, [], |r| r.get(0)).unwrap();
        let sql = "SELECT count(*) FROM device_picks WHERE game_id = ?1";
        let on: i64 = f.db.conn().query_row(sql, [&night], |r| r.get(0)).unwrap();
        (n, on)
    };
    let (alone, _) = games(None);
    assert_eq!(games(Some(1)), (alone, 1));
    assert_eq!(games(Some(0)), (alone + 1, 0));
}
