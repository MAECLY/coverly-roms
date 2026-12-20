//! Play data from RetroArch and ES-DE (tanda C spec C9–C11): readers that
//! drop bad fields one by one, refuse hostile files and never write; the
//! preview that matches with the 3.3 matcher; apply that mirrors a source
//! and undo that restores it; the person's rows never touched.

mod library_fx;

use std::path::{Path, PathBuf};

use coverly_core::library::collections::exchange::MatchMethod;
use coverly_core::library::play::import::{
    read_gamelist_play, read_history, read_lrtl, read_play_import, scan_esde, scan_lrtl_folder,
    PlayImportKind, PlayRecord,
};
use coverly_core::library::play::time::parse_local;
use coverly_core::library::play::{PlayField, PlaySource, PlayStatus, PlayValue};
use coverly_core::profiles::{builtin_profiles, Profile};
use coverly_core::systems::SystemDb;
use library_fx::{fx, game, ids, sync, Fx};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/play")
}

fn esde() -> Profile {
    builtin_profiles()
        .into_iter()
        .find(|p| p.id == "esde")
        .unwrap()
}

fn by_label<'a>(recs: &'a [PlayRecord], l: &str) -> &'a PlayRecord {
    recs.iter()
        .find(|r| r.label == l)
        .unwrap_or_else(|| panic!("{l} in {recs:?}"))
}

fn local(s: &str) -> i64 {
    parse_local(s).unwrap().to_unix(0)
}

#[cfg(unix)]
fn set_mode(p: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(not(unix))]
fn set_mode(_: &Path, _: u32) {}

// ---- RetroArch runtime logs (Task 6) ----

#[test]
fn lrtl_aggregate_and_per_core() {
    let (recs, skipped) = scan_lrtl_folder(&fixtures().join("logs"), 0).unwrap();
    assert_eq!(skipped, 0);
    assert_eq!(recs.len(), 3);
    let chrono = by_label(&recs, "Chrono Trigger (USA)");
    assert_eq!(chrono.core, None);
    assert_eq!(chrono.play_time, Some(45_600));
    assert_eq!(chrono.last_played, Some(local("2026-12-02 21:15:09")));
    let metroid = by_label(&recs, "Super Metroid (Japan, USA) (En,Ja)");
    assert_eq!(metroid.core.as_deref(), Some("Snes9x"));
    assert_eq!(metroid.play_time, Some(3909));
    assert_eq!(metroid.play_count, Some(4));
}

#[test]
fn lrtl_bad_fields_drop_only_that_field() {
    let (recs, _) = scan_lrtl_folder(&fixtures().join("logs"), 0).unwrap();
    let bad = by_label(&recs, "bad");
    assert_eq!(bad.play_time, None);
    assert_eq!(bad.last_played, Some(local("2026-11-29 08:30:00")));
    // Nothing valid: no record.
    assert_eq!(
        read_lrtl(
            r#"{"runtime":"x","last_played":"2026-13-40 25:61:61"}"#,
            "x",
            None,
            0
        ),
        None
    );
    assert_eq!(read_lrtl("not json", "x", None, 0), None);
    assert_eq!(read_lrtl("[1,2]", "x", None, 0), None);
    // Numbers are read leniently, the offset is applied.
    let r = read_lrtl(
        r#"{"runtime":"0:10:00","last_played":"2026-01-02 10:00:00","play_count":2}"#,
        "y",
        None,
        3600,
    )
    .unwrap();
    assert_eq!(r.play_count, Some(2));
    assert_eq!(r.last_played, Some(1_767_344_400));
}

#[test]
fn lrtl_limits() {
    let tmp = tempfile::tempdir().unwrap();
    let logs = tmp.path().join("logs");
    std::fs::create_dir_all(logs.join("core/deeper")).unwrap();
    let ok = r#"{"runtime":"0:01:00","last_played":"2026-01-02 10:00:00"}"#;
    std::fs::write(logs.join("ok.lrtl"), ok).unwrap();
    // Too large: skipped and counted.
    let big = format!(
        r#"{{"runtime":"0:01:00","pad":"{}"}}"#,
        "x".repeat(70 * 1024)
    );
    std::fs::write(logs.join("big.lrtl"), big).unwrap();
    // Too deep: never seen.
    std::fs::write(logs.join("core/deeper/deep.lrtl"), ok).unwrap();
    // A key file in the folder is never opened.
    let keys = logs.join("prod.keys");
    std::fs::write(&keys, "secret").unwrap();
    set_mode(&keys, 0o000);
    // A symlink to outside the folder is not followed.
    let outside = tmp.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("leak.lrtl"), ok).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, logs.join("link")).unwrap();
        std::os::unix::fs::symlink(outside.join("leak.lrtl"), logs.join("leak.lrtl")).unwrap();
    }
    let (recs, skipped) = scan_lrtl_folder(&logs, 0).unwrap();
    let labels: Vec<&str> = recs.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(labels, vec!["ok"]);
    assert_eq!(skipped, 1);
    // A file is not a logs folder.
    assert_eq!(
        scan_lrtl_folder(&logs.join("ok.lrtl"), 0)
            .unwrap_err()
            .code(),
        "import-format"
    );
    set_mode(&keys, 0o600);
}

// ---- History and gamelists (Task 7) ----

#[test]
fn history_order() {
    let text = std::fs::read_to_string(fixtures().join("content_history.lpl")).unwrap();
    let recs = read_history(&text, &SystemDb::builtin()).unwrap();
    let ranks: Vec<Option<u32>> = recs.iter().map(|r| r.history_rank).collect();
    assert_eq!(ranks, vec![Some(0), Some(1), Some(2)]);
    assert_eq!(
        recs[0].path.as_deref(),
        Some("/Users/me/ROMs/SFC/Super Metroid (Japan, USA) (En,Ja).zip")
    );
    assert_eq!(recs[0].system_id.as_deref(), Some("snes"));
    assert_eq!(recs[1].system_id.as_deref(), Some("gba"));
    assert!(recs
        .iter()
        .all(|r| r.play_time.is_none() && r.last_played.is_none()));
}

#[test]
fn gamelist_play_reads_count_last_and_gametime() {
    let text = std::fs::read_to_string(fixtures().join("esde/snes/gamelist.xml")).unwrap();
    let recs = read_gamelist_play(&text, "snes", &SystemDb::builtin(), &esde(), 0).unwrap();
    // The untouched game has no play data and is left out.
    assert_eq!(recs.len(), 2);
    let c = by_label(&recs, "Chrono Trigger");
    assert_eq!(c.play_count, Some(9));
    assert_eq!(c.last_played, Some(local("2026-12-02 21:15:09")));
    assert_eq!(c.play_time, None);
    assert_eq!(c.rel_in_system.as_deref(), Some("Chrono Trigger (USA).sfc"));
    assert_eq!(c.system_id.as_deref(), Some("snes"));
    let m = by_label(&recs, "Super Metroid");
    assert_eq!(m.play_time, Some(5400));
}

#[test]
fn gamelist_play_hostile_values() {
    let text = std::fs::read_to_string(fixtures().join("hostile/gamelist-values.xml")).unwrap();
    let recs = read_gamelist_play(&text, "snes", &SystemDb::builtin(), &esde(), 0).unwrap();
    // A: every value bad → left out. B: count dropped, date kept. C: date
    // dropped, count kept.
    assert_eq!(recs.len(), 2);
    let b = by_label(&recs, "B (USA)");
    assert_eq!(b.play_count, None);
    assert_eq!(b.last_played, Some(local("2026-12-01 10:00:00")));
    let c = by_label(&recs, "C (USA)");
    assert_eq!(c.play_count, Some(3));
    assert_eq!(c.last_played, None);
    let doctype = std::fs::read_to_string(fixtures().join("hostile/doctype-gamelist.xml")).unwrap();
    let e = read_gamelist_play(&doctype, "snes", &SystemDb::builtin(), &esde(), 0).unwrap_err();
    assert_eq!(e.code(), "import-format");
    let e = read_gamelist_play("<other/>", "snes", &SystemDb::builtin(), &esde(), 0).unwrap_err();
    assert_eq!(e.code(), "import-format");
}

#[test]
fn esde_folder_scan() {
    let systems = SystemDb::builtin();
    let (recs, skipped) = scan_esde(&fixtures().join("esde"), &systems, &esde(), 0).unwrap();
    assert_eq!(skipped, 0);
    assert_eq!(recs.len(), 3);
    let sonic = by_label(&recs, "Sonic & friends");
    assert!(sonic.system_id.is_some());
    assert_ne!(sonic.system_id.as_deref(), Some("snes"));
    // One file works too.
    let (one, _) = scan_esde(
        &fixtures().join("esde/snes/gamelist.xml"),
        &systems,
        &esde(),
        0,
    )
    .unwrap();
    assert_eq!(one.len(), 2);
}

#[test]
fn key_file_path_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let keys = tmp.path().join("prod.keys");
    std::fs::write(&keys, "secret").unwrap();
    set_mode(&keys, 0o000);
    for kind in [
        PlayImportKind::Esde,
        PlayImportKind::RetroarchHistory,
        PlayImportKind::RetroarchLogs,
    ] {
        let e = read_play_import(&keys, kind, &SystemDb::builtin(), &esde(), 0).unwrap_err();
        assert_eq!(e.code(), "import-format", "{kind:?}");
    }
    set_mode(&keys, 0o600);
}

// ---- Preview, apply, undo (Task 8) ----

const NOW: i64 = 1_797_000_000;

fn library() -> (Fx, Vec<String>) {
    let mut f = fx();
    sync(
        &mut f,
        vec![
            game("snes", "SFC/Chrono Trigger (USA).sfc", 10, 1),
            game("snes", "SFC/Super Metroid (Japan, USA) (En,Ja).sfc", 20, 2),
            game("gba", "GBA/Metroid Fusion (USA).gba", 30, 3),
            game("gba", "GBA/Tetris (USA).gba", 30, 3),
            game("gb", "GB/Tetris (USA).gb", 30, 3),
        ],
        100,
    );
    let g = ids(
        &f,
        &[
            "SFC/Chrono Trigger (USA).sfc",
            "SFC/Super Metroid (Japan, USA) (En,Ja).sfc",
            "GBA/Metroid Fusion (USA).gba",
        ],
    );
    (f, g)
}

fn roots(f: &Fx) -> Vec<coverly_core::library::RootStatus> {
    f.db.roots(&f.fake).unwrap()
}

#[test]
fn lrtl_matches_by_name_unticked() {
    let (f, g) = library();
    let (recs, _) = scan_lrtl_folder(&fixtures().join("logs"), 0).unwrap();
    let items =
        f.db.preview_play_import(&recs, &roots(&f), &SystemDb::builtin(), NOW)
            .unwrap();
    let chrono = items
        .iter()
        .find(|i| i.record.label == "Chrono Trigger (USA)")
        .unwrap();
    assert_eq!(chrono.game_id.as_deref(), Some(g[0].as_str()));
    assert_eq!(chrono.method, Some(MatchMethod::Name));
    assert!(!chrono.ticked);
    let bad = items.iter().find(|i| i.record.label == "bad").unwrap();
    assert_eq!(bad.game_id, None);
}

#[test]
fn history_and_gamelist_match_by_path_ticked() {
    let (f, g) = library();
    let r = f.card.join("R");
    let lpl = serde_json::json!({ "items": [
        { "path": r.join("SFC/Chrono Trigger (USA).sfc").to_string_lossy(), "label": "Chrono",
          "db_name": "Nintendo - Super Nintendo Entertainment System.lpl" },
        { "path": format!("{}#inner.gba", r.join("GBA/Metroid Fusion (USA).gba").to_string_lossy()),
          "label": "Fusion" }
    ]});
    let recs = read_history(&lpl.to_string(), &SystemDb::builtin()).unwrap();
    let items =
        f.db.preview_play_import(&recs, &roots(&f), &SystemDb::builtin(), NOW)
            .unwrap();
    assert_eq!(items[0].game_id.as_deref(), Some(g[0].as_str()));
    assert_eq!(items[0].method, Some(MatchMethod::Path));
    assert!(items[0].ticked);
    assert_eq!(items[1].game_id.as_deref(), Some(g[2].as_str()));
    let text = std::fs::read_to_string(fixtures().join("esde/snes/gamelist.xml")).unwrap();
    let recs = read_gamelist_play(&text, "snes", &SystemDb::builtin(), &esde(), 0).unwrap();
    let items =
        f.db.preview_play_import(&recs, &roots(&f), &SystemDb::builtin(), NOW)
            .unwrap();
    assert_eq!(items.len(), 2);
    assert!(items
        .iter()
        .all(|i| i.ticked && i.method == Some(MatchMethod::Path)));
}

#[test]
fn ambiguous_name_unmatched() {
    let (f, _) = library();
    let recs = vec![PlayRecord {
        label: "Tetris (USA)".into(),
        play_time: Some(60),
        ..PlayRecord::default()
    }];
    let items =
        f.db.preview_play_import(&recs, &roots(&f), &SystemDb::builtin(), NOW)
            .unwrap();
    assert_eq!(items[0].game_id, None);
}

#[test]
fn duplicates_in_one_import_merge() {
    let (f, g) = library();
    let recs = vec![
        PlayRecord {
            label: "Chrono Trigger (USA)".into(),
            play_time: Some(100),
            last_played: Some(5000),
            ..PlayRecord::default()
        },
        PlayRecord {
            label: "Chrono Trigger (USA)".into(),
            core: Some("Snes9x".into()),
            play_time: Some(300),
            last_played: Some(4000),
            play_count: Some(2),
            ..PlayRecord::default()
        },
    ];
    let items =
        f.db.preview_play_import(&recs, &roots(&f), &SystemDb::builtin(), NOW)
            .unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].game_id.as_deref(), Some(g[0].as_str()));
    assert_eq!(items[0].record.play_time, Some(300));
    assert_eq!(items[0].record.last_played, Some(5000));
    assert_eq!(items[0].record.play_count, Some(2));
}

#[test]
fn future_last_played_is_dropped() {
    let (f, _) = library();
    let recs = vec![
        PlayRecord {
            label: "Chrono Trigger (USA)".into(),
            last_played: Some(NOW + 365 * 86_400),
            play_time: Some(60),
            ..PlayRecord::default()
        },
        PlayRecord {
            label: "Metroid Fusion (USA)".into(),
            last_played: Some(NOW + 365 * 86_400),
            ..PlayRecord::default()
        },
    ];
    let items =
        f.db.preview_play_import(&recs, &roots(&f), &SystemDb::builtin(), NOW)
            .unwrap();
    // The first keeps its time; the second had only the bad date: gone.
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].record.last_played, None);
    assert_eq!(items[0].record.play_time, Some(60));
}

fn resolved(f: &Fx, g: &str) -> coverly_core::library::play::ResolvedPlay {
    f.db.all_play().unwrap().remove(g).unwrap_or_default()
}

fn rec(play_time: Option<u64>, last_played: Option<i64>) -> PlayRecord {
    PlayRecord {
        label: "x".into(),
        play_time,
        last_played,
        ..PlayRecord::default()
    }
}

#[test]
fn apply_twice_replaces_and_undo_restores() {
    let (mut f, g) = library();
    let first = vec![(g[0].clone(), rec(Some(3600), Some(1000)))];
    let (applied, offline, _u1) =
        f.db.apply_play_import(PlayImportKind::RetroarchLogs, &first, &f.fake, 10)
            .unwrap();
    assert_eq!((applied, offline), (1, 0));
    let second = vec![(g[0].clone(), rec(Some(7200), None))];
    let (_, _, u2) =
        f.db.apply_play_import(PlayImportKind::RetroarchLogs, &second, &f.fake, 20)
            .unwrap();
    let r = resolved(&f, &g[0]);
    // Replaced, not added: the old last played went with the old rows.
    assert_eq!(r.play_time, Some((7200, PlaySource::Retroarch)));
    assert_eq!(r.last_played, None);
    f.db.undo_play_import(u2).unwrap();
    let r = resolved(&f, &g[0]);
    assert_eq!(r.play_time, Some((3600, PlaySource::Retroarch)));
    assert_eq!(r.last_played, Some((1000, PlaySource::Retroarch)));
    assert_eq!(
        f.db.undo_play_import(u2).unwrap_err().code(),
        "undo-expired"
    );
}

#[test]
fn user_rows_never_touched() {
    let (mut f, g) = library();
    f.db.set_user_play(
        &g[0],
        PlayField::Status,
        Some(PlayValue::Status(PlayStatus::Completed)),
        &f.fake,
        1,
    )
    .unwrap();
    f.db.set_user_play(
        &g[0],
        PlayField::Rating,
        Some(PlayValue::Int(4)),
        &f.fake,
        1,
    )
    .unwrap();
    let mut item = rec(Some(60), None);
    item.history_rank = Some(0);
    let items = vec![(g[0].clone(), item)];
    for _ in 0..2 {
        let (_, _, u) =
            f.db.apply_play_import(PlayImportKind::RetroarchHistory, &items, &f.fake, 10)
                .unwrap();
        let r = resolved(&f, &g[0]);
        assert_eq!(r.status, PlayStatus::Completed);
        assert_eq!(r.status_source, Some(PlaySource::User));
        assert_eq!(r.rating, Some((4, PlaySource::User)));
        f.db.undo_play_import(u).unwrap();
        let r = resolved(&f, &g[0]);
        assert_eq!(r.status, PlayStatus::Completed);
        assert_eq!(r.rating, Some((4, PlaySource::User)));
    }
}

#[test]
fn history_marks_played() {
    let (mut f, g) = library();
    let mut item = rec(None, None);
    item.history_rank = Some(0);
    f.db.apply_play_import(
        PlayImportKind::RetroarchHistory,
        &[(g[2].clone(), item)],
        &f.fake,
        10,
    )
    .unwrap();
    let r = resolved(&f, &g[2]);
    assert_eq!(r.status, PlayStatus::Played);
    assert_eq!(r.status_source, Some(PlaySource::RetroarchHistory));
}

#[test]
fn offline_games_skipped_and_counted() {
    let (mut f, g) = library();
    f.fake.unmount(&f.card);
    let recs = vec![PlayRecord {
        label: "Chrono Trigger (USA)".into(),
        play_time: Some(60),
        ..PlayRecord::default()
    }];
    let preview =
        f.db.preview_play_import(&recs, &roots(&f), &SystemDb::builtin(), NOW)
            .unwrap();
    assert!(preview[0].offline);
    let (applied, offline, _) =
        f.db.apply_play_import(
            PlayImportKind::RetroarchLogs,
            &[(g[0].clone(), rec(Some(60), None))],
            &f.fake,
            10,
        )
        .unwrap();
    assert_eq!((applied, offline), (0, 1));
    assert!(f.db.play_rows(&g[0]).unwrap().is_empty());
}

#[test]
fn gone_games_skipped_and_counted() {
    let (mut f, g) = library();
    // A game removed between the preview and the apply (its location was
    // removed): the rest applies, the gone one is counted.
    let items = vec![
        ("no-such-game".to_string(), rec(Some(60), None)),
        (g[0].clone(), rec(Some(120), None)),
    ];
    let (applied, skipped, _) =
        f.db.apply_play_import(PlayImportKind::RetroarchLogs, &items, &f.fake, 10)
            .unwrap();
    assert_eq!((applied, skipped), (1, 1));
    assert!(!f.db.play_rows(&g[0]).unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn unreadable_subfolder_is_skipped() {
    // Root ignores permissions, so the test means nothing there.
    if unsafe { libc_geteuid() } == 0 {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let ok = r#"{"runtime":"0:01:00","last_played":"2026-01-02 10:00:00"}"#;
    let logs = tmp.path().join("logs");
    std::fs::create_dir_all(logs.join("good")).unwrap();
    std::fs::create_dir_all(logs.join("locked")).unwrap();
    std::fs::write(logs.join("good/a.lrtl"), ok).unwrap();
    std::fs::write(logs.join("locked/b.lrtl"), ok).unwrap();
    set_mode(&logs.join("locked"), 0o000);
    let lrtl = scan_lrtl_folder(&logs, 0);
    set_mode(&logs.join("locked"), 0o755);
    let (recs, skipped) = lrtl.unwrap();
    assert_eq!(recs.len(), 1);
    assert_eq!(skipped, 1);

    let esde_dir = tmp.path().join("gamelists");
    std::fs::create_dir_all(esde_dir.join("snes")).unwrap();
    std::fs::create_dir_all(esde_dir.join("locked")).unwrap();
    std::fs::copy(
        fixtures().join("esde/snes/gamelist.xml"),
        esde_dir.join("snes/gamelist.xml"),
    )
    .unwrap();
    set_mode(&esde_dir.join("locked"), 0o000);
    let scanned = scan_esde(&esde_dir, &SystemDb::builtin(), &esde(), 0);
    set_mode(&esde_dir.join("locked"), 0o755);
    let (recs, skipped) = scanned.unwrap();
    assert_eq!(recs.len(), 2);
    assert_eq!(skipped, 1);
}

#[cfg(unix)]
extern "C" {
    #[link_name = "geteuid"]
    fn libc_geteuid() -> u32;
}

type Snap = Vec<(PathBuf, Vec<u8>, std::time::SystemTime)>;

fn snapshot(dir: &Path) -> Snap {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            let m = std::fs::symlink_metadata(&p).unwrap();
            if m.is_dir() {
                stack.push(p);
            } else {
                out.push((p.clone(), std::fs::read(&p).unwrap(), m.modified().unwrap()));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

#[test]
fn files_untouched() {
    let (mut f, _) = library();
    let copy = f.base.join("play-copy");
    copy_dir(&fixtures(), &copy);
    let before = snapshot(&copy);
    let systems = SystemDb::builtin();
    for (kind, path) in [
        (PlayImportKind::RetroarchLogs, copy.join("logs")),
        (
            PlayImportKind::RetroarchHistory,
            copy.join("content_history.lpl"),
        ),
        (PlayImportKind::Esde, copy.join("esde")),
    ] {
        let (recs, _) = read_play_import(&path, kind, &systems, &esde(), 0).unwrap();
        let items =
            f.db.preview_play_import(&recs, &roots(&f), &systems, NOW)
                .unwrap();
        let chosen: Vec<(String, PlayRecord)> = items
            .into_iter()
            .filter_map(|i| Some((i.game_id?, i.record)))
            .collect();
        f.db.apply_play_import(kind, &chosen, &f.fake, 10).unwrap();
    }
    assert_eq!(snapshot(&copy), before);
}
