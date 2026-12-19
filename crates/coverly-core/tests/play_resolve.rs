//! Player state (tanda C spec C7, C8, C12, C13): the person's edits win per
//! field, imported values never add up, status from any evidence of play,
//! bounds, offline games and rescans.

mod library_fx;

use coverly_core::library::play::{
    resolve_play, validate_play, PlayField, PlayRow, PlaySource, PlayStatus, PlayValue,
};
use library_fx::{fx, ids, rescan, three_games, write_file};

fn row(field: PlayField, source: PlaySource, value: Option<PlayValue>) -> PlayRow {
    PlayRow {
        field,
        source,
        value,
        updated_at: 1,
    }
}

fn int(n: i64) -> Option<PlayValue> {
    Some(PlayValue::Int(n))
}

#[test]
fn user_wins_per_field() {
    let rows = [
        row(PlayField::PlayTime, PlaySource::Retroarch, int(3600)),
        row(PlayField::PlayTime, PlaySource::User, int(60)),
        row(PlayField::LastPlayed, PlaySource::Esde, int(1000)),
    ];
    let r = resolve_play(&rows);
    assert_eq!(r.play_time, Some((60, PlaySource::User)));
    assert_eq!(r.last_played, Some((1000, PlaySource::Esde)));
}

#[test]
fn user_null_hides_sources() {
    let rows = [
        row(PlayField::PlayTime, PlaySource::Retroarch, int(3600)),
        row(PlayField::PlayTime, PlaySource::User, None),
    ];
    let r = resolve_play(&rows);
    assert_eq!(r.play_time, None);
    // Nothing else says it was played.
    assert_eq!(r.status, PlayStatus::NotPlayed);
}

#[test]
fn last_played_is_latest_play_time_is_largest_never_summed() {
    let rows = [
        row(PlayField::PlayTime, PlaySource::Retroarch, int(3600)),
        row(PlayField::PlayTime, PlaySource::Esde, int(1800)),
        row(PlayField::LastPlayed, PlaySource::Retroarch, int(100)),
        row(PlayField::LastPlayed, PlaySource::Esde, int(200)),
        row(PlayField::PlayCount, PlaySource::Esde, int(3)),
        row(PlayField::PlayCount, PlaySource::Retroarch, int(5)),
    ];
    let r = resolve_play(&rows);
    assert_eq!(r.play_time, Some((3600, PlaySource::Retroarch)));
    assert_eq!(r.last_played, Some((200, PlaySource::Esde)));
    assert_eq!(r.play_count, Some((5, PlaySource::Retroarch)));
    assert_eq!(r.status, PlayStatus::Played);
}

#[test]
fn status_played_from_any_evidence() {
    let rows = [row(
        PlayField::Status,
        PlaySource::RetroarchHistory,
        Some(PlayValue::Status(PlayStatus::Played)),
    )];
    let r = resolve_play(&rows);
    assert_eq!(r.status, PlayStatus::Played);
    assert_eq!(r.status_source, Some(PlaySource::RetroarchHistory));
    // A zero count or time is no evidence.
    let rows = [
        row(PlayField::PlayCount, PlaySource::Esde, int(0)),
        row(PlayField::PlayTime, PlaySource::Retroarch, int(0)),
    ];
    assert_eq!(resolve_play(&rows).status, PlayStatus::NotPlayed);
}

#[test]
fn no_rows_is_not_played() {
    let r = resolve_play(&[]);
    assert_eq!(r.status, PlayStatus::NotPlayed);
    assert_eq!(r.status_source, None);
}

#[test]
fn validation_bounds() {
    for (field, v) in [
        (PlayField::Rating, PlayValue::Int(0)),
        (PlayField::Rating, PlayValue::Int(6)),
        (PlayField::Notes, PlayValue::Text("x".repeat(4001))),
        (PlayField::Notes, PlayValue::Text("  \u{7} ".into())),
        (PlayField::PlayTime, PlayValue::Int(-1)),
        (PlayField::PlayTime, PlayValue::Int(360_000_001)),
        (PlayField::LastPlayed, PlayValue::Int(4_102_444_801)),
        (PlayField::PlayCount, PlayValue::Int(1_000_001)),
        (PlayField::Status, PlayValue::Text("abandoned".into())),
        (PlayField::Status, PlayValue::Int(1)),
        (PlayField::Rating, PlayValue::Text("4".into())),
    ] {
        let e = validate_play(field, v.clone()).unwrap_err();
        assert_eq!(e.code(), "bad-play-value", "{field:?} {v:?}");
    }
    assert_eq!(
        validate_play(PlayField::Notes, PlayValue::Text(" a\r\nb\u{7} ".into())).unwrap(),
        PlayValue::Text("a\nb".into())
    );
    assert_eq!(
        validate_play(PlayField::Notes, PlayValue::Text("é".repeat(4000))).unwrap(),
        PlayValue::Text("é".repeat(4000))
    );
    assert_eq!(
        validate_play(PlayField::Status, PlayValue::Text("completed".into())).unwrap(),
        PlayValue::Status(PlayStatus::Completed)
    );
}

#[test]
fn completed_does_not_touch_play_time() {
    let mut f = fx();
    let g = three_games(&mut f);
    f.db.set_user_play(
        &g[0],
        PlayField::PlayTime,
        Some(PlayValue::Int(45_600)),
        &f.fake,
        1,
    )
    .unwrap();
    f.db.set_user_play(
        &g[0],
        PlayField::Status,
        Some(PlayValue::Status(PlayStatus::Completed)),
        &f.fake,
        2,
    )
    .unwrap();
    let all = f.db.all_play().unwrap();
    let r = &all[&g[0]];
    assert_eq!(r.status, PlayStatus::Completed);
    assert_eq!(r.play_time, Some((45_600, PlaySource::User)));
    assert!(!all.contains_key(&g[1]));
}

#[test]
fn set_clear_revert() {
    let mut f = fx();
    let g = three_games(&mut f);
    f.db.conn()
        .execute(
            "INSERT INTO game_play (game_id, field, source, value, updated_at)
             VALUES (?1, 'play_time', 'retroarch', '3600', 1)",
            [&g[0]],
        )
        .unwrap();
    f.db.set_user_play(&g[0], PlayField::PlayTime, None, &f.fake, 2)
        .unwrap();
    assert_eq!(f.db.all_play().unwrap()[&g[0]].play_time, None);
    f.db.revert_user_play(&g[0], PlayField::PlayTime, &f.fake)
        .unwrap();
    assert_eq!(
        f.db.all_play().unwrap()[&g[0]].play_time,
        Some((3600, PlaySource::Retroarch))
    );
    // Notes that read like a status stay text.
    f.db.set_user_play(
        &g[0],
        PlayField::Notes,
        Some(PlayValue::Text("played".into())),
        &f.fake,
        3,
    )
    .unwrap();
    assert_eq!(
        f.db.all_play().unwrap()[&g[0]].notes,
        Some(("played".to_string(), PlaySource::User))
    );
    assert!(f
        .db
        .set_user_play(
            "nope",
            PlayField::Rating,
            Some(PlayValue::Int(3)),
            &f.fake,
            4
        )
        .is_err());
}

#[test]
fn offline_edit_refused() {
    let mut f = fx();
    let g = three_games(&mut f);
    f.fake.unmount(&f.card);
    let e =
        f.db.set_user_play(
            &g[0],
            PlayField::Rating,
            Some(PlayValue::Int(4)),
            &f.fake,
            1,
        )
        .unwrap_err();
    assert_eq!(e.code(), "location-offline");
    assert!(f.db.play_rows(&g[0]).unwrap().is_empty());
}

#[test]
fn play_survives_rename_and_rescan() {
    let mut f = fx();
    let r = f.card.join("R");
    write_file(&r, "SFC/Chrono.sfc", "chrono-bytes");
    rescan(&mut f, 100);
    let id = ids(&f, &["SFC/Chrono.sfc"]).remove(0);
    f.db.set_user_play(
        &id,
        PlayField::Status,
        Some(PlayValue::Status(PlayStatus::Completed)),
        &f.fake,
        1,
    )
    .unwrap();
    f.db.set_user_play(&id, PlayField::Rating, Some(PlayValue::Int(4)), &f.fake, 1)
        .unwrap();
    std::fs::rename(
        r.join("SFC/Chrono.sfc"),
        r.join("SFC/Chrono Trigger (USA).sfc"),
    )
    .unwrap();
    rescan(&mut f, 200);
    assert_eq!(ids(&f, &["SFC/Chrono Trigger (USA).sfc"])[0], id);
    let all = f.db.all_play().unwrap();
    assert_eq!(all[&id].status, PlayStatus::Completed);
    assert_eq!(all[&id].rating, Some((4, PlaySource::User)));
}
