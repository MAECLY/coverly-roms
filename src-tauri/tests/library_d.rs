//! Tanda D in the app: RetroAchievements, the library check and the
//! library copy. Every RetroAchievements answer comes from a local mock
//! server with recorded answers; no test talks to RetroAchievements.

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use common::write;
use coverly_core::credentials::{CredentialKey, CredentialStore, MemoryStore};
use coverly_core::fill::Endpoints;
use coverly_core::identify::rahash::{algo_of, hash_buffer, ra_console};
use coverly_core::net::testing::{MockResponse, MockServer};
use coverly_core::net::NetConfig;
use coverly_core::volumes::testing::FakeResolver;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::state::AppState;
use serde_json::json;
use tempfile::TempDir;

const ULID: &str = "00003EMFWR7XB8SDPEHB3K56ZQ";
const KEY: &str = "TestKeyNotReal123";

fn fixture(name: &str) -> String {
    fs::read_to_string(format!(
        "{}/../crates/coverly-core/tests/fixtures/retroachievements/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

/// A SNES ROM whose RA hash the console list below names.
fn rom() -> Vec<u8> {
    (0..64 * 1024).map(|i| (i % 251) as u8).collect()
}

fn rom_hash() -> String {
    let console = ra_console("snes").unwrap();
    hash_buffer(algo_of(console, "sfc").unwrap(), &rom())
        .hash()
        .unwrap()
        .to_string()
}

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    card: PathBuf,
    resolver: Arc<FakeResolver>,
    server: MockServer,
    store: Arc<MemoryStore>,
}

impl Fx {
    fn new() -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let card = base.join("CARD");
        fs::create_dir_all(card.join("ROMS")).unwrap();
        let resolver = Arc::new(FakeResolver::new([(base.as_path(), "uuid:DISK")]));
        resolver.mount(&card, "uuid:CARD");
        Fx {
            _tmp: tmp,
            base,
            card,
            resolver,
            server: MockServer::start(),
            store: Arc::new(MemoryStore::default()),
        }
    }

    fn main(&self) -> PathBuf {
        self.card.join("ROMS")
    }

    fn state(&self) -> AppState {
        let mut cfg = FillConfig::new(self.base.join("cache"), self.base.join("data"));
        let base = self.server.base();
        cfg.endpoints = Endpoints {
            libretro: base.clone(),
            libretro_raw: base.clone(),
            database: base.clone(),
            steamgriddb: base.clone(),
            screenscraper: base,
        };
        cfg.net = NetConfig {
            retries: 0,
            ..NetConfig::default()
        };
        AppState::new(self.base.join("config"), cfg)
            .with_volume_resolver(self.resolver.clone())
            .with_credentials(self.store.clone())
            .with_ra_base(self.server.url("/API/"))
    }

    /// A library with one SNES game, opened.
    fn library(&self) -> (AppState, String) {
        write(&self.main(), "SFC/Chrono Test (USA).sfc", &rom());
        let st = self.state();
        st.create_library(
            "Mi biblioteca",
            "coverly-library",
            &[self.main().display().to_string()],
        )
        .unwrap();
        let view = st.open_my_library(&mut |_| {}).unwrap();
        let id = st
            .game_sheet(view.generation, 0, 1)
            .unwrap()
            .game_id
            .unwrap();
        (st, id)
    }

    /// The account as «Guardar y probar» leaves it (the ULID, the key).
    fn connect(&self, st: &AppState) {
        st.set_credential("retroachievements-user", ULID).unwrap();
        st.set_credential("retroachievements-api-key", KEY).unwrap();
    }

    fn ra_answers(&self) {
        let list = json!([{
            "Title": "Chrono Test",
            "ID": 2,
            "ConsoleID": 3,
            "ImageIcon": "/Images/000002.png",
            "NumAchievements": 22,
            "Points": 320,
            "Hashes": [rom_hash()]
        }]);
        self.server.mock_prefix(
            "/API/API_GetGameList.php",
            MockResponse::ok(list.to_string()),
        );
        self.server.mock_prefix(
            "/API/API_GetUserProgress.php",
            MockResponse::ok(fixture("progress.json")),
        );
        let mut info: serde_json::Value = serde_json::from_str(&fixture("game-info.json")).unwrap();
        info["ID"] = 2.into();
        self.server.mock_prefix(
            "/API/API_GetGameInfoAndUserProgress.php",
            MockResponse::ok(info.to_string()),
        );
    }
}

fn enable(st: &AppState) {
    st.update_settings(&json!({ "sources": { "achievements": { "retroachievements": true } } }))
        .unwrap();
}

// ------------------------------------------------------------ achievements

#[test]
fn connect_stores_ulid_not_name() {
    let f = Fx::new();
    f.server.mock_prefix(
        "/API/API_GetUserProfile.php",
        MockResponse::ok(fixture("profile.json")),
    );
    let st = f.state();
    let out = st.ra_connect("SomeTypedName", KEY).unwrap();
    assert_eq!(out.name, "MaxMilyin");
    assert_eq!(
        f.store
            .get(CredentialKey::RetroachievementsUser)
            .unwrap()
            .as_deref(),
        Some(ULID)
    );
    assert_eq!(
        f.store
            .get(CredentialKey::RetroachievementsApiKey)
            .unwrap()
            .as_deref(),
        Some(KEY)
    );
    for k in CredentialKey::ALL {
        let v = f.store.get(k).unwrap().unwrap_or_default();
        assert!(!v.contains("SomeTypedName") && !v.contains("MaxMilyin"));
    }
}

#[test]
fn connect_failure_stores_nothing() {
    let f = Fx::new();
    f.server
        .mock_prefix("/API/API_GetUserProfile.php", MockResponse::status(401));
    let st = f.state();
    assert_eq!(st.ra_connect("someone", KEY).unwrap_err(), IpcError::BadKey);
    for k in CredentialKey::ALL {
        assert_eq!(f.store.get(k).unwrap(), None);
    }
}

#[test]
fn refresh_resolves_and_stores_progress() {
    let f = Fx::new();
    f.ra_answers();
    let (st, game) = f.library();
    f.connect(&st);
    enable(&st);
    let before = st.game_achievements(&game).unwrap();
    assert!(before.account && before.enabled && !before.offline);
    let v = st.refresh_achievements(&game).unwrap();
    assert_eq!(v.state, "has-achievements");
    assert_eq!(v.ra_game_id, Some(2));
    assert_eq!(v.source, Some("hash"));
    assert_eq!(
        (v.total, v.earned, v.earned_hardcore),
        (Some(22), Some(12), Some(8))
    );
    let list = v.achievements.as_ref().expect("the list");
    assert!(!list.is_empty());
    assert!(list.iter().any(|a| a.badge_url.is_some()));
    // The sheet reads it back without a request.
    let asked = f.server.requests().len();
    let again = st.game_achievements(&game).unwrap();
    assert_eq!(again.earned, Some(12));
    assert_eq!(again.achievements.as_ref().map(Vec::len), Some(list.len()));
    assert_eq!(f.server.requests().len(), asked);
    // Without badges, no image URL is handed to the webview.
    st.update_settings(&json!({ "sources": { "achievements": { "show_badges": false } } }))
        .unwrap();
    let plain = st.game_achievements(&game).unwrap();
    assert!(plain
        .achievements
        .unwrap()
        .iter()
        .all(|a| a.badge_url.is_none()));
}

#[test]
fn no_account_is_no_ra_account_and_no_request() {
    let f = Fx::new();
    let (st, game) = f.library();
    enable(&st);
    assert_eq!(
        st.refresh_achievements(&game).unwrap_err(),
        IpcError::NoRaAccount
    );
    let v = st.game_achievements(&game).unwrap();
    assert!(!v.account);
    assert_eq!(v.state, "not-hashed");
    assert!(f.server.requests().is_empty());
    // Off: nothing is asked even with an account.
    let f = Fx::new();
    let (st, game) = f.library();
    f.connect(&st);
    assert!(st.refresh_achievements(&game).is_err());
    assert!(f.server.requests().is_empty());
}

#[test]
fn offline_game_refresh_refused_location_offline() {
    let f = Fx::new();
    f.ra_answers();
    let (st, game) = f.library();
    f.connect(&st);
    enable(&st);
    f.resolver.unmount(&f.card);
    assert!(st.game_achievements(&game).unwrap().offline);
    assert!(matches!(
        st.refresh_achievements(&game).unwrap_err(),
        IpcError::LocationOffline { .. }
    ));
    assert!(f.server.requests().is_empty());
}

#[test]
fn forget_clears_progress() {
    let f = Fx::new();
    f.ra_answers();
    let (st, game) = f.library();
    f.connect(&st);
    enable(&st);
    st.refresh_achievements(&game).unwrap();
    st.forget_integration("retroachievements").unwrap();
    let v = st.game_achievements(&game).unwrap();
    assert!(!v.account);
    assert_eq!(v.earned, None);
    assert_eq!(v.last_unlock, None);
    assert_eq!(v.achievements, None);
    // The hash and the state stay (they are not personal).
    assert_eq!(v.state, "has-achievements");
    let cache = st.cache().unwrap();
    assert!(cache
        .get_json::<serde_json::Value>("ra-gamelist", "3")
        .unwrap()
        .is_none());
}

#[test]
fn post_scan_pass_off_without_account() {
    let f = Fx::new();
    write(&f.main(), "SFC/Chrono Test (USA).sfc", &rom());
    let st = f.state();
    enable(&st);
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[f.main().display().to_string()],
    )
    .unwrap();
    st.open_my_library(&mut |_| {}).unwrap();
    st.wait_ra_pass();
    let cache = st.cache().unwrap();
    assert!(cache.paths_with_ra_hash(&rom_hash()).unwrap().is_empty());

    // With an account the pass hashes in the background (no request).
    f.connect(&st);
    st.open_my_library(&mut |_| {}).unwrap();
    st.wait_ra_pass();
    assert_eq!(cache.paths_with_ra_hash(&rom_hash()).unwrap().len(), 1);
    assert!(f.server.requests().is_empty());
}
