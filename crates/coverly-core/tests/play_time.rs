//! Local times and play durations (tanda C spec §6.5): strict parsing,
//! explicit UTC offsets, no byte slicing of untrusted text.

use coverly_core::library::play::time::{
    local_offset_secs, parse_local, parse_runtime, parse_utc_offset, CivilTime,
};

#[test]
fn parses_both_shapes() {
    let want = CivilTime {
        y: 2026,
        mo: 1,
        d: 2,
        h: 10,
        mi: 0,
        s: 0,
    };
    assert_eq!(parse_local("20260102T100000"), Some(want));
    assert_eq!(parse_local("2026-01-02 10:00:00"), Some(want));
    assert_eq!(parse_local(" 2026-01-02 10:00:00 "), Some(want));
    assert_eq!(parse_local("2024-02-29 23:59:59").unwrap().d, 29);
}

#[test]
fn rejects_bad_dates() {
    for bad in [
        "20261340T256161",
        "2026-02-30 10:00:00",
        "2026-13-40 25:61:61",
        "2025-02-29 10:00:00",
        "２０２６０１０２T１００００0",
        "2026-01-02 10:00:00Z",
        "2026-01-02T10:00:00",
        "20260102 100000",
        "1969-12-31 23:59:59",
        "2101-01-01 00:00:00",
        "",
        "é026-01-02 10:00:00",
    ] {
        assert_eq!(parse_local(bad), None, "{bad}");
    }
}

#[test]
fn offset_applies() {
    let t = parse_local("2026-01-02 10:00:00").unwrap();
    assert_eq!(t.to_unix(3600), 1_767_344_400);
    assert_eq!(t.to_unix(0), 1_767_348_000);
    assert_eq!(t.to_unix(-5 * 3600), 1_767_366_000);
    assert_eq!(parse_local("19700101T000000").unwrap().to_unix(0), 0);
}

#[test]
fn runtime() {
    assert_eq!(parse_runtime("1:05:09"), Some(3909));
    assert_eq!(parse_runtime("0:00:00"), Some(0));
    assert_eq!(parse_runtime("12:40:00"), Some(45_600));
    assert_eq!(parse_runtime("100000:00:00"), Some(360_000_000));
    for bad in [
        "0:60:00",
        "0:00:60",
        "99999999:00:00",
        "100001:00:00",
        "1:5:09",
        "1:05",
        "1:05:09:00",
        ":05:09",
        "-1:05:09",
        "１:05:09",
        "",
    ] {
        assert_eq!(parse_runtime(bad), None, "{bad}");
    }
}

#[test]
fn utc_offsets() {
    assert_eq!(parse_utc_offset("+00:00"), Some(0));
    assert_eq!(parse_utc_offset("+01:00"), Some(3600));
    assert_eq!(parse_utc_offset("-05:30"), Some(-19_800));
    assert_eq!(parse_utc_offset("+0545"), Some(20_700));
    assert_eq!(parse_utc_offset("Z"), Some(0));
    assert_eq!(parse_utc_offset("+14:00"), Some(50_400));
    for bad in [
        "+15:00",
        "01:00",
        "+1:00",
        "+01:60",
        "+01:00:00",
        "＋01:00",
        "",
    ] {
        assert_eq!(parse_utc_offset(bad), None, "{bad}");
    }
}

#[test]
fn local_offset_is_bounded() {
    if let Some(o) = local_offset_secs() {
        assert!(o.abs() <= 14 * 3600);
    }
}

#[test]
fn person_dates_and_play_times() {
    use coverly_core::library::play::time::{civil_date, parse_date, parse_play_time};
    let midnight = parse_date("2026-12-02").unwrap().to_unix(0);
    assert_eq!(midnight, 1_796_169_600);
    assert_eq!(civil_date(midnight, 0), (2026, 12, 2));
    assert_eq!(civil_date(midnight - 1, 0), (2026, 12, 1));
    assert_eq!(civil_date(midnight - 1, 3600), (2026, 12, 2));
    assert_eq!(civil_date(951_782_400, 0), (2000, 2, 29));
    assert_eq!(parse_date("2026-02-30"), None);
    assert_eq!(parse_date("2026-12-2"), None);
    assert_eq!(parse_date("２０２６-12-02"), None);
    assert_eq!(parse_play_time("12:40"), Some(45_600));
    assert_eq!(parse_play_time("0:05:30"), Some(330));
    assert_eq!(parse_play_time("12:60"), None);
    assert_eq!(parse_play_time("12"), None);
    assert_eq!(parse_play_time("1:2:3:4"), None);
}
