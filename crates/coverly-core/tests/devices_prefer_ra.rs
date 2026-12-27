//! «Prefer the version compatible with RetroAchievements» (devices spec V31):
//! off by default, and it uses only what the library knows already.

#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use copying::Copying;
use coverly_core::devices::answers::answers;
use coverly_core::devices::choice::{prefer_ra, GameAnswer};
use coverly_core::devices::plan::ByRa;
use coverly_core::devices::space::Versions;
use coverly_core::devices::view::{RowsQuery, Will};
use coverly_core::settings::Settings;
use devices_fx::{noise, put, T};
use pair::{all, pick_games};

const A: &str = "snes/Star (USA).sfc";
const B: &str = "snes/Star (USA) (Rev 1).sfc";

/// Two versions in the library, and a card without them. All goes.
fn both(on: bool) -> Copying {
    let mut c = Copying::of("batocera", "roms", &[(A, noise(500)), (B, noise(501))], &[]);
    prefer_ra(&mut c.p.f.db, &c.d.id, on).unwrap();
    c
}

/// What the library knows of the game `rel`.
fn knows(c: &Copying, rel: &str, state: &str, compatible: Option<&str>) {
    let id = library_fx::ids(&c.p.f, &[rel]).remove(0);
    let sql = "INSERT OR REPLACE INTO game_achievements (game_id, state, compatible, resolved_at)
               VALUES (?1, ?2, ?3, 1)";
    (c.p.f.db.conn())
        .execute(sql, rusqlite::params![id, state, compatible])
        .unwrap();
}

fn goes(c: &Copying) -> Vec<String> {
    let games = c.plan().games;
    games.iter().map(|g| g.files[0].from.clone()).collect()
}

#[test]
fn it_is_off_until_the_user_says_so() {
    let mut c = both(false);
    knows(&c, A, "has-achievements", None);
    assert!(!answers(&c.p.f.db, &c.d.id).unwrap().prefer_ra);
    assert_eq!(goes(&c), [B]);
    assert!(c.plan().by_ra.is_empty());
    prefer_ra(&mut c.p.f.db, &c.d.id, true).unwrap();
    assert!(answers(&c.p.f.db, &c.d.id).unwrap().prefer_ra);
    assert_eq!(goes(&c), [A]);
}

#[test]
fn the_plan_names_each_game_that_it_changes() {
    let c = both(true);
    knows(&c, A, "has-achievements", None);
    knows(&c, B, "unsupported-version", None);
    let plan = c.plan();
    let id = library_fx::ids(&c.p.f, &[A]).remove(0);
    let want = ByRa {
        game: id,
        title: "Star (USA)".into(),
        system: "snes".into(),
        instead_of: "Star (USA) (Rev 1)".into(),
    };
    assert_eq!(plan.by_ra, [want]);
    // One that goes anyway is no change.
    knows(&c, A, "unsupported-version", None);
    knows(&c, B, "has-achievements", None);
    assert_eq!(goes(&c), [B]);
    assert!(c.plan().by_ra.is_empty());
}

/// The names that RetroAchievements gives for a version that it does not know.
#[test]
fn a_version_that_the_other_one_names_is_compatible() {
    let c = both(true);
    // As it gives them: with the extension of the file, or without it.
    for name in ["Star (USA).sfc", "star (usa)", "Star (USA).smc"] {
        let names = format!(r#"["Star (Japan).sfc", "{name}"]"#);
        knows(&c, B, "unsupported-version", Some(&names));
        assert_eq!(goes(&c), [A], "{name}");
    }
    knows(
        &c,
        B,
        "unsupported-version",
        Some(r#"["Star (Japan).sfc"]"#),
    );
    assert_eq!(goes(&c), [B]);
}

#[test]
fn without_information_nothing_changes() {
    let c = both(true);
    assert_eq!(goes(&c), [B]);
    for state in ["no-achievements", "not-hashed", "unsupported"] {
        knows(&c, A, state, None);
        assert_eq!(goes(&c), [B], "{state}");
    }
    // Both are: the newest, as always.
    knows(&c, A, "has-achievements", None);
    knows(&c, B, "has-achievements", None);
    assert_eq!(goes(&c), [B]);
    assert!(c.plan().by_ra.is_empty());
}

#[test]
fn what_the_user_chose_goes_first() {
    let mut c = both(true);
    knows(&c, A, "has-achievements", None);
    // In the library, for every device.
    let mut settings = Settings::default();
    let root = c.p.root();
    settings.set_revision_default(&root, "snes:star (usa)", B);
    let roots = [(&*c.p.f.root, &*root)];
    let q = RowsQuery {
        versions: Versions::of(&settings, roots.into_iter()),
        ..all()
    };
    let copied = |c: &Copying, q: &RowsQuery| -> Vec<String> {
        let rows = c.p.page(&c.d, q).rows;
        let going = rows.into_iter().filter(|r| r.will == Will::Copy);
        going.map(|r| r.library.unwrap().title).collect()
    };
    assert_eq!(copied(&c, &q), ["Star (USA) (Rev 1)"]);
    assert_eq!(copied(&c, &all()), ["Star (USA)"]);
    // For this one, by hand.
    let b = library_fx::ids(&c.p.f, &[B]);
    pick_games(&mut c.p.f.db, &c.d.id, &b, true, &GameAnswer::default()).unwrap();
    assert_eq!(copied(&c, &all()), ["Star (USA) (Rev 1)"]);
}

#[test]
fn one_that_is_there_stays() {
    let mut c = both(true);
    knows(&c, A, "has-achievements", None);
    put(&c.card(), &format!("roms/{B}"), &noise(501), T);
    c.p.read(&c.d);
    c.p.gather(&c.d, coverly_core::devices::gather::Again::Changed);
    assert!(goes(&c).is_empty(), "{:?}", goes(&c));
}
