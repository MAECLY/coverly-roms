//! RetroAchievements client (tanda D spec T3, T4, T7) on recorded answers
//! only: no test here talks to RetroAchievements.

use std::time::{SystemTime, UNIX_EPOCH};

use coverly_core::cache::Cache;
use coverly_core::credentials::Secret;
use coverly_core::identify::rahash::RaConsole;
use coverly_core::net::testing::{MockResponse, MockServer};
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
use coverly_core::sources::retroachievements::{
    badge_url, forget_cached, parse_game_hashes, parse_game_info, parse_game_list, parse_profile,
    parse_progress, parse_ra_date, RaAccount, RaClient, RaError,
};
use serde_json::Value;

const ULID: &str = "00003EMFWR7XB8SDPEHB3K56ZQ";
const KEY: &str = "S3cretKeyValue";

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/retroachievements/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn json(name: &str) -> Value {
    serde_json::from_str(&fixture(name)).unwrap()
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn http() -> PoliteHttp<UreqHttp> {
    let cfg = NetConfig {
        retries: 0,
        ..NetConfig::default()
    };
    PoliteHttp::new(UreqHttp::new(&cfg), &cfg)
}

fn account() -> RaAccount {
    RaAccount {
        ulid: Secret::new(ULID),
        key: Secret::new(KEY),
    }
}

fn api(server: &MockServer) -> String {
    server.url("/API/")
}

#[test]
fn parses_each_fixture() {
    let p = parse_profile(&json("profile.json")).unwrap();
    assert_eq!((p.user.as_str(), p.ulid.as_str()), ("MaxMilyin", ULID));

    let list = parse_game_list(&json("gamelist-7.json")).unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].id, 1446);
    assert_eq!(list[0].title, "Super Mario Bros.");
    assert_eq!((list[0].achievements, list[0].points), (32, 340));
    assert_eq!(list[0].icon.as_deref(), Some("/Images/066438.png"));
    // Upper-case hashes are lowered.
    assert_eq!(
        list[0].hashes,
        [
            "811b027eaf99c2def7b933c5208636de",
            "8e3630186e35d477231bf8fd50e54cdd"
        ]
    );
    assert_eq!(list[1].achievements, 0);
    assert!(list[2].hashes.is_empty());

    let hashes = parse_game_hashes(&json("gamehashes-1.json")).unwrap();
    assert_eq!(hashes.len(), 2);
    assert_eq!(hashes[1].name, "Sonic The Hedgehog (USA, Europe).md");
    assert_eq!(hashes[0].labels, ["nointro", "rapatches"]);

    let progress = parse_progress(&json("progress.json")).unwrap();
    let two = progress[&2];
    assert_eq!(
        (
            two.total,
            two.earned,
            two.earned_hardcore,
            two.points_earned
        ),
        (22, 12, 8, 150)
    );

    let detail = parse_game_info(&json("game-info.json")).unwrap();
    assert_eq!(detail.id, 1);
    assert_eq!(detail.achievements.len(), 2);
    assert_eq!(detail.achievements[0].title, "That Was Easy");
    assert_eq!(detail.achievements[0].badge, "250336");
    assert_eq!(detail.achievements[0].earned_at, Some(1_457_804_849));
    assert_eq!(detail.achievements[1].earned_at, None);
    assert_eq!((detail.earned, detail.earned_hardcore), (1, 1));
    assert_eq!(
        badge_url("250336").as_deref(),
        Some("https://media.retroachievements.org/Badge/250336.png")
    );
    assert_eq!(badge_url("../x"), None);
    assert_eq!(badge_url(""), None);
}

#[test]
fn memaddr_and_patchurl_never_kept() {
    let server = MockServer::start();
    server.mock_prefix(
        "/API/API_GetGameInfoAndUserProgress.php",
        MockResponse::ok(fixture("game-info.json")),
    );
    server.mock_prefix(
        "/API/API_GetGameHashes.php",
        MockResponse::ok(fixture("gamehashes-1.json")),
    );
    let cache = Cache::in_memory().unwrap();
    let h = http();
    let acc = account();
    let ra = RaClient::new(&h, &cache, Some(&acc)).with_base(api(&server));
    let detail = ra.game_progress(1, now()).unwrap();
    let hashes = ra.game_hashes(1, now()).unwrap();
    let shown = format!(
        "{}{}",
        serde_json::to_string(&detail).unwrap(),
        serde_json::to_string(&hashes).unwrap()
    );
    let cached = format!(
        "{}{}",
        serde_json::to_string(
            &cache
                .get_json::<Value>("ra-game", &format!("{ULID}:1"))
                .unwrap()
                .unwrap()
                .value
        )
        .unwrap(),
        serde_json::to_string(
            &cache
                .get_json::<Value>("ra-hashes", "1")
                .unwrap()
                .unwrap()
                .value
        )
        .unwrap(),
    );
    for text in [shown, cached] {
        for banned in [
            "MemAddr",
            "22c9d5e2cd7571df18a1a1b43dfe1fea",
            "0xH00fe10",
            "PatchUrl",
            "patchUrl",
            "github.com",
            "1-Sonic1-Russian.zip",
        ] {
            assert!(!text.contains(banned), "{banned} in {text}");
        }
    }
}

#[test]
fn no_account_makes_no_request() {
    let server = MockServer::start();
    server.mock_prefix("/API/", MockResponse::ok("[]"));
    let cache = Cache::in_memory().unwrap();
    let h = http();
    let ra = RaClient::new(&h, &cache, None).with_base(api(&server));
    assert_eq!(ra.game_list(RaConsole(7), now()), Err(RaError::NoAccount));
    assert_eq!(ra.progress(&[1, 2], now()), Err(RaError::NoAccount));
    assert_eq!(ra.game_progress(1, now()).unwrap_err(), RaError::NoAccount);
    assert_eq!(ra.game_hashes(1, now()), Err(RaError::NoAccount));
    assert_eq!(ra.profile("someone"), Err(RaError::NoAccount));
    // An empty key is no account either.
    let empty = RaAccount {
        ulid: Secret::new(ULID),
        key: Secret::new(""),
    };
    let ra = RaClient::new(&h, &cache, Some(&empty)).with_base(api(&server));
    assert_eq!(ra.game_list(RaConsole(7), now()), Err(RaError::NoAccount));
    assert!(server.requests().is_empty());
}

#[test]
fn progress_batches_by_100() {
    let server = MockServer::start();
    server.mock_prefix(
        "/API/API_GetUserProgress.php",
        MockResponse::ok(fixture("progress.json")),
    );
    let cache = Cache::in_memory().unwrap();
    let h = http();
    let acc = account();
    let ra = RaClient::new(&h, &cache, Some(&acc)).with_base(api(&server));
    let ids: Vec<u32> = (1..=250).collect();
    let got = ra.progress(&ids, now()).unwrap();
    let reqs = server.requests();
    assert_eq!(reqs.len(), 3);
    for r in &reqs {
        assert!(r.path.contains(&format!("u={ULID}")), "{}", r.path);
        assert!(!r.path.contains("MaxMilyin"));
        assert!(r.path.contains(&format!("y={KEY}")));
        let list = r
            .path
            .split("i=")
            .nth(1)
            .unwrap()
            .split('&')
            .next()
            .unwrap();
        assert!(list.split(',').count() <= 100);
    }
    // Only the ids asked for come back (1, 2, 3 from the first batch).
    assert_eq!(got.len(), 3);
}

#[test]
fn lists_cached_30_days_progress_6_hours() {
    let server = MockServer::start();
    server.mock_prefix(
        "/API/API_GetGameList.php",
        MockResponse::ok(fixture("gamelist-7.json")),
    );
    server.mock_prefix(
        "/API/API_GetUserProgress.php",
        MockResponse::ok(fixture("progress.json")),
    );
    let cache = Cache::in_memory().unwrap();
    let h = http();
    let acc = account();
    let ra = RaClient::new(&h, &cache, Some(&acc)).with_base(api(&server));
    let t = now();
    ra.game_list(RaConsole(7), t).unwrap();
    ra.game_list(RaConsole(7), t + 29 * 86_400).unwrap();
    assert_eq!(server.requests().len(), 1);
    ra.game_list(RaConsole(7), t + 31 * 86_400).unwrap();
    assert_eq!(server.requests().len(), 2);

    ra.progress(&[1, 2, 3], t).unwrap();
    ra.progress(&[3, 2, 1], t + 5 * 3600).unwrap();
    assert_eq!(server.requests().len(), 3);
    ra.progress(&[1, 2, 3], t + 7 * 3600).unwrap();
    assert_eq!(server.requests().len(), 4);
    assert!(server.requests()[0].path.contains("i=7&h=1"));
}

#[test]
fn status_error_carries_no_key() {
    let server = MockServer::start();
    server.mock_prefix("/API/API_GetUserProfile.php", MockResponse::status(401));
    server.mock_prefix("/API/API_GetGameList.php", MockResponse::status(429));
    server.mock_prefix("/API/API_GetGameHashes.php", MockResponse::status(500));
    let cache = Cache::in_memory().unwrap();
    let h = http();
    let acc = account();
    let ra = RaClient::new(&h, &cache, Some(&acc)).with_base(api(&server));
    assert_eq!(ra.profile("MaxMilyin"), Err(RaError::BadKey));
    assert_eq!(ra.game_list(RaConsole(7), now()), Err(RaError::RateLimited));
    let e = ra.game_hashes(1, now()).unwrap_err();
    assert!(matches!(e, RaError::Net(_)), "{e:?}");
    for text in [e.to_string(), format!("{e:?}")] {
        assert!(!text.contains(KEY), "{text}");
        assert!(!text.contains("y="), "{text}");
    }
    assert_eq!(e.code(), "net");
}

#[test]
fn hostile_answers() {
    let server = MockServer::start();
    server.mock_prefix("/API/API_GetGameList.php", MockResponse::ok("<html>nope"));
    server.mock_prefix(
        "/API/API_GetUserProfile.php",
        MockResponse::ok(fixture("error.json")),
    );
    let cache = Cache::in_memory().unwrap();
    let h = http();
    let acc = account();
    let ra = RaClient::new(&h, &cache, Some(&acc)).with_base(api(&server));
    assert_eq!(ra.game_list(RaConsole(7), now()), Err(RaError::Format));
    assert_eq!(ra.profile("x"), Err(RaError::Format));
    assert_eq!(RaError::Format.code(), "ra-format");

    let list: Value = serde_json::json!([
        { "ID": 5, "Title": "Bad\u{0007}Name\u{202E}", "NumAchievements": "7", "Points": -3,
          "ImageIcon": "https://evil.example/x.png",
          "Hashes": ["zz", "0123456789abcdef0123456789ABCDEF", 5, "../../etc"] },
        { "ID": 0, "Title": "zero id" },
        { "ID": 6 },
        "not an object"
    ]);
    let games = parse_game_list(&list).unwrap();
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].title, "BadName");
    assert_eq!(games[0].achievements, 7);
    assert_eq!(games[0].points, 0);
    assert_eq!(games[0].icon, None);
    assert_eq!(games[0].hashes, ["0123456789abcdef0123456789abcdef"]);

    let progress: Value = serde_json::json!({
        "9": { "NumPossibleAchievements": 10, "PossibleScore": 50, "NumAchieved": 99,
               "ScoreAchieved": 500, "NumAchievedHardcore": 11, "ScoreAchievedHardcore": 51 },
        "abc": {}, "-1": {}
    });
    let p = parse_progress(&progress).unwrap();
    assert_eq!(p.len(), 1);
    let nine = p[&9];
    assert_eq!(
        (
            nine.earned,
            nine.points_earned,
            nine.earned_hardcore,
            nine.points_earned_hardcore
        ),
        (10, 50, 10, 50)
    );

    let profile: Value = serde_json::json!({ "User": "x", "ULID": "not-a-ulid" });
    assert_eq!(parse_profile(&profile), Err(RaError::Format));
    let info: Value = serde_json::json!({
        "ID": 3, "Title": "T", "NumAwardedToUser": 50,
        "Achievements": { "1": { "ID": 1, "Title": "a\u{0000}b", "BadgeName": "../../x",
                                 "DateEarned": "garbage" } }
    });
    let d = parse_game_info(&info).unwrap();
    assert_eq!(d.earned, 1, "clamped to the achievements listed");
    assert_eq!(d.achievements[0].title, "ab");
    assert_eq!(d.achievements[0].badge, "");
    assert_eq!(d.achievements[0].earned_at, None);
}

#[test]
fn dates_parsed_by_char_positions() {
    assert_eq!(parse_ra_date("2016-03-12 17:47:29"), Some(1_457_804_849));
    assert_eq!(parse_ra_date("1970-01-01 00:00:00"), Some(0));
    assert_eq!(parse_ra_date("2024-02-29 00:00:00"), Some(1_709_164_800));
    assert_eq!(parse_ra_date("2023-02-29 00:00:00"), None);
    assert_eq!(parse_ra_date("2016-13-40 25:61:61"), None);
    assert_eq!(parse_ra_date("2016-03-12"), None);
    assert_eq!(parse_ra_date("２０１６-03-12 17:47:29"), None);
    assert_eq!(parse_ra_date("2016-03-12 17:47:2é"), None);
    assert_eq!(parse_ra_date("ñññññññññññññññññññ"), None);
    assert_eq!(parse_ra_date(""), None);
}

#[test]
fn forget_cached_purges_ra_namespaces() {
    let cache = Cache::in_memory().unwrap();
    for ns in ["ra-gamelist", "ra-hashes", "ra-progress", "ra-game"] {
        cache.put_json(ns, "k", &1, None).unwrap();
    }
    cache.put_json("other", "k", &1, None).unwrap();
    assert_eq!(forget_cached(&cache).unwrap(), 4);
    assert!(cache.get_json::<i32>("ra-game", "k").unwrap().is_none());
    assert!(cache.get_json::<i32>("other", "k").unwrap().is_some());
}
