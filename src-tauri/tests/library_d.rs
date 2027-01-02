//! Tanda D in the app: RetroAchievements, the library check and the
//! library copy. Every RetroAchievements answer comes from a local mock
//! server with recorded answers; no test talks to RetroAchievements.

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

use common::write;
use coverly_core::cache::DatRow;
use coverly_core::credentials::{CredentialError, CredentialKey, CredentialStore, MemoryStore};
use coverly_core::fill::Endpoints;
use coverly_core::identify::dat::dat_sources;
use coverly_core::identify::hash::{hash_stream, HeaderRule};
use coverly_core::identify::rahash::{algo_of, hash_buffer, ra_console};
use coverly_core::library::export::ExportParts;
use coverly_core::net::testing::{MockResponse, MockServer};
use coverly_core::net::NetConfig;
use coverly_core::sources::retroachievements::forget_cached;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::library::integrity::{
    CheckDoneEvent, CheckEvents, CheckProgressEvent, ScopeArg,
};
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
            gametdb: base.clone(),
            gametdb_art: base.clone(),
            wikidata: base.clone(),
            wikidata_sparql: base.clone(),
            x360db: base.clone(),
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

    assert!(f.server.requests().is_empty());

    // With an account the pass hashes in the background, then asks for
    // the console's list and the person's progress (spec T4).
    f.ra_answers();
    f.connect(&st);
    let told = Arc::new(Mutex::new(0));
    let count = told.clone();
    st.on_achievements_changed(Arc::new(move || *count.lock().unwrap() += 1));
    st.open_my_library(&mut |_| {}).unwrap();
    st.wait_ra_pass();
    assert_eq!(cache.paths_with_ra_hash(&rom_hash()).unwrap().len(), 1);
    assert_eq!(f.server.requests().len(), 2);
    assert_eq!(*told.lock().unwrap(), 1);
    let facts = serde_json::to_value(st.library_game_facts().unwrap()).unwrap();
    let ra = facts.as_object().unwrap().values().next().unwrap()["ra"].clone();
    assert_eq!(ra["state"], "has-achievements");
    assert_eq!(ra["pending"], true);
}

/// «Comprobar la biblioteca» with «Logros»: every game ends resolved and
/// with its progress, without opening its sheet.
#[test]
fn a_check_with_achievements_resolves_every_game() {
    let f = Fx::new();
    f.ra_answers();
    let (st, game) = f.library();
    f.connect(&st);
    enable(&st);
    let events = Arc::new(Recorder::default());
    st.start_library_check(ScopeArg::All, false, true, false, events.clone())
        .unwrap();
    st.wait_library_check();
    let done = events.done.lock().unwrap();
    assert_eq!((done[0].summary.checked, done[0].ra_error), (1, None));
    let v = st.game_achievements(&game).unwrap();
    assert_eq!(v.state, "has-achievements");
    assert_eq!((v.total, v.earned), (Some(22), Some(12)));
    assert!(v.hashed);
    assert_eq!(f.server.requests().len(), 2);
}

#[test]
fn a_check_says_why_achievements_are_missing() {
    let f = Fx::new();
    f.server.mock_prefix("/API/", MockResponse::status(401));
    let (st, game) = f.library();
    f.connect(&st);
    enable(&st);
    let events = Arc::new(Recorder::default());
    st.start_library_check(ScopeArg::All, false, true, false, events.clone())
        .unwrap();
    st.wait_library_check();
    assert_eq!(events.done.lock().unwrap()[0].ra_error, Some("bad-key"));
    // The hash is kept for the next time.
    let v = st.game_achievements(&game).unwrap();
    assert_eq!((v.state.as_str(), v.hashed), ("not-hashed", true));
}

/// Another account: the first person's progress is not the second's.
#[test]
fn connecting_another_account_clears_the_progress() {
    let f = Fx::new();
    f.ra_answers();
    f.server.mock_prefix(
        "/API/API_GetUserProfile.php",
        MockResponse::ok(fixture("profile.json")),
    );
    let (st, game) = f.library();
    st.ra_connect("a", KEY).unwrap();
    enable(&st);
    st.refresh_achievements(&game).unwrap();
    assert_eq!(st.game_achievements(&game).unwrap().earned, Some(12));
    // The same person again (a new key): it stays.
    st.ra_connect("a", "AnotherKeyNotReal").unwrap();
    assert_eq!(st.game_achievements(&game).unwrap().earned, Some(12));
    f.server.mock_prefix(
        "/API/API_GetUserProfile.php",
        MockResponse::ok(r#"{"User":"B","ULID":"00003EMFWR7XB8SDPEHB3K56ZR"}"#),
    );
    st.ra_connect("b", KEY).unwrap();
    let v = st.game_achievements(&game).unwrap();
    assert_eq!(
        (v.earned, v.last_unlock, v.achievements),
        (None, None, None)
    );
}

/// Nothing of the person is left: no progress in the library, no cached
/// answer.
fn assert_forgotten(st: &AppState, game: &str, when: &str) {
    let v = st.game_achievements(game).unwrap();
    assert_eq!(
        (v.earned, v.progress_at, v.last_unlock, v.achievements),
        (None, None, None, None),
        "{when}"
    );
    assert_eq!(forget_cached(&st.cache().unwrap()).unwrap(), 0, "{when}");
}

const ENDPOINTS: [&str; 3] = [
    "/API/API_GetGameList.php",
    "/API/API_GetUserProgress.php",
    "/API/API_GetGameInfoAndUserProgress.php",
];

/// «Olvidar credenciales» while «Actualizar logros» waits for an answer:
/// that answer is not stored.
#[test]
fn forgetting_during_a_refresh_leaves_nothing() {
    for endpoint in ENDPOINTS {
        let f = Fx::new();
        f.ra_answers();
        let (st, game) = f.library();
        let st = Arc::new(st);
        f.connect(&st);
        enable(&st);
        let app = st.clone();
        f.server.during(endpoint, move || {
            app.forget_integration("retroachievements").unwrap();
        });
        let out = st.refresh_achievements(&game);
        assert_forgotten(&st, &game, endpoint);
        assert_eq!(out.unwrap_err(), IpcError::NoRaAccount, "{endpoint}");
    }
}

/// The same with a background check under way.
#[test]
fn forgetting_during_a_check_leaves_nothing() {
    for endpoint in &ENDPOINTS[..2] {
        let f = Fx::new();
        f.ra_answers();
        let (st, game) = f.library();
        let st = Arc::new(st);
        f.connect(&st);
        enable(&st);
        let app = st.clone();
        f.server.during(endpoint, move || {
            app.forget_integration("retroachievements").unwrap();
        });
        let events = Arc::new(Recorder::default());
        st.start_library_check(ScopeArg::All, false, true, false, events.clone())
            .unwrap();
        st.wait_library_check();
        assert_forgotten(&st, &game, endpoint);
        // Stopped, not failed.
        assert_eq!(events.done.lock().unwrap()[0].ra_error, None);
    }
}

type Before = Box<dyn Fn() + Send + Sync>;

/// A keychain that runs something before each change.
#[derive(Default)]
struct WatchedStore {
    inner: MemoryStore,
    before: Mutex<Option<Before>>,
}

impl WatchedStore {
    fn tell(&self) {
        if let Some(f) = &*self.before.lock().unwrap() {
            f();
        }
    }
}

impl CredentialStore for WatchedStore {
    fn available(&self) -> bool {
        self.inner.available()
    }
    fn get(&self, key: CredentialKey) -> Result<Option<String>, CredentialError> {
        self.inner.get(key)
    }
    fn set(&self, key: CredentialKey, value: &str) -> Result<(), CredentialError> {
        self.tell();
        self.inner.set(key, value)
    }
    fn clear(&self, key: CredentialKey) -> Result<(), CredentialError> {
        self.tell();
        self.inner.clear(key)
    }
}

/// Connecting another person while the first one's achievements are asked
/// for, before each change of the keychain: nothing of the first stays.
#[test]
fn connecting_another_account_leaves_no_window_for_the_old_one() {
    let f = Fx::new();
    f.ra_answers();
    f.server.mock_prefix(
        "/API/API_GetUserProfile.php",
        MockResponse::ok(r#"{"User":"B","ULID":"00003EMFWR7XB8SDPEHB3K56ZR"}"#),
    );
    let (st, game) = f.library();
    let store = Arc::new(WatchedStore::default());
    let st = Arc::new(st.with_credentials(store.clone()));
    f.connect(&st);
    enable(&st);
    st.refresh_achievements(&game).unwrap();
    let (app, id) = (Arc::downgrade(&st), game.clone());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    *store.before.lock().unwrap() = Some(Box::new(move || {
        let out = app.upgrade().unwrap().refresh_achievements(&id);
        seen.lock().unwrap().push(out.map(|_| ()));
    }));
    st.ra_connect("b", KEY).unwrap();
    *store.before.lock().unwrap() = None;
    assert_forgotten(&st, &game, "connected");
    // The old account worked until it was dropped, never after.
    let asked = asked.lock().unwrap();
    assert_eq!(asked[0], Ok(()));
    assert!(asked.len() > 1);
    assert!(asked[1..].iter().all(|r| *r == Err(IpcError::NoRaAccount)));
}

/// Makes the library refuse to change: its daily backup, taken before the
/// progress is cleared, has no folder to go to. Gives the file in the way.
fn block_backups(st: &AppState) -> PathBuf {
    let dir = st.library_dir().join("backups");
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::write(&dir, b"in the way").unwrap();
    dir
}

/// The first person's data cannot be cleared: the second is not stored
/// over it, and the next try clears it.
#[test]
fn data_that_cannot_be_cleared_lets_nobody_else_connect() {
    let f = Fx::new();
    f.ra_answers();
    f.server.mock_prefix(
        "/API/API_GetUserProfile.php",
        MockResponse::ok(r#"{"User":"B","ULID":"00003EMFWR7XB8SDPEHB3K56ZR"}"#),
    );
    let (st, game) = f.library();
    f.connect(&st);
    enable(&st);
    st.refresh_achievements(&game).unwrap();
    let blocked = block_backups(&st);
    for _ in 0..2 {
        assert!(st.ra_connect("b", KEY).is_err());
        assert_eq!(
            f.store.get(CredentialKey::RetroachievementsUser).unwrap(),
            None
        );
        assert_eq!(
            st.refresh_achievements(&game).map(|_| ()),
            Err(IpcError::NoRaAccount)
        );
    }
    fs::remove_file(blocked).unwrap();
    st.ra_connect("b", KEY).unwrap();
    assert_forgotten(&st, &game, "connected");
}

/// Forgetting says so when the data stays; the credentials and the cached
/// answers go anyway, and forgetting again ends it.
#[test]
fn forgetting_says_when_the_data_stays() {
    type Forget = fn(&AppState) -> Result<(), IpcError>;
    let ways: [Forget; 2] = [
        |st| st.forget_integration("retroachievements").map(|_| ()),
        |st| st.clear_credential("retroachievements-user").map(|_| ()),
    ];
    for forget in ways {
        let f = Fx::new();
        f.ra_answers();
        let (st, game) = f.library();
        f.connect(&st);
        enable(&st);
        st.refresh_achievements(&game).unwrap();
        let blocked = block_backups(&st);
        assert!(forget(&st).is_err());
        assert_eq!(
            f.store.get(CredentialKey::RetroachievementsUser).unwrap(),
            None
        );
        assert_eq!(forget_cached(&st.cache().unwrap()).unwrap(), 0);
        fs::remove_file(blocked).unwrap();
        forget(&st).unwrap();
        assert_forgotten(&st, &game, "forgotten again");
    }
}

/// The old account cannot be dropped: it stays whole, with its data.
#[test]
fn a_keychain_that_refuses_keeps_the_account_and_its_data() {
    struct Stuck(MemoryStore);
    impl CredentialStore for Stuck {
        fn available(&self) -> bool {
            true
        }
        fn get(&self, key: CredentialKey) -> Result<Option<String>, CredentialError> {
            self.0.get(key)
        }
        fn set(&self, _: CredentialKey, _: &str) -> Result<(), CredentialError> {
            Err(CredentialError::Locked)
        }
        fn clear(&self, _: CredentialKey) -> Result<(), CredentialError> {
            Err(CredentialError::Locked)
        }
    }
    let f = Fx::new();
    f.ra_answers();
    f.server.mock_prefix(
        "/API/API_GetUserProfile.php",
        MockResponse::ok(r#"{"User":"B","ULID":"00003EMFWR7XB8SDPEHB3K56ZR"}"#),
    );
    let (st, game) = f.library();
    let inner = MemoryStore::default();
    inner
        .set(CredentialKey::RetroachievementsUser, ULID)
        .unwrap();
    inner
        .set(CredentialKey::RetroachievementsApiKey, KEY)
        .unwrap();
    let st = st.with_credentials(Arc::new(Stuck(inner)));
    enable(&st);
    st.refresh_achievements(&game).unwrap();
    assert!(st.ra_connect("b", KEY).is_err());
    assert_eq!(st.game_achievements(&game).unwrap().earned, Some(12));
}

#[test]
fn badges_come_through_coverly_and_only_while_on() {
    let f = Fx::new();
    let png = coverly_core::net::testing::png_bytes(2, 2);
    f.server
        .mock_prefix("/Badge/00138.png", MockResponse::ok(png.clone()));
    f.server
        .mock_prefix("/Badge/00139.png", MockResponse::ok("not an image"));
    let st = f.state();
    let url = |b: &str| format!("https://media.retroachievements.org/Badge/{b}.png");
    // Off, then without an account: no request.
    assert!(st.achievement_badge(&url("00138")).is_err());
    enable(&st);
    assert_eq!(
        st.achievement_badge(&url("00138")).unwrap_err(),
        IpcError::NoRaAccount
    );
    f.connect(&st);
    for other in [
        "https://example.com/Badge/00138.png",
        "https://media.retroachievements.org/Images/000001.png",
        "https://media.retroachievements.org/Badge/../x.png",
    ] {
        assert!(st.achievement_badge(other).is_err());
    }
    assert!(f.server.requests().is_empty());
    assert_eq!(st.achievement_badge(&url("00138")).unwrap(), png);
    // Kept: not asked twice.
    assert_eq!(st.achievement_badge(&url("00138")).unwrap(), png);
    assert_eq!(f.server.requests().len(), 1);
    assert!(st.achievement_badge(&url("00139")).is_err());
}

#[test]
fn a_system_retroachievements_lacks_is_said_without_an_account() {
    let f = Fx::new();
    let (st, game) = f.library();
    coverly_core::library::LibraryDb::open(st.library_dir())
        .unwrap()
        .conn()
        .execute("UPDATE games SET system_id = 'switch'", [])
        .unwrap();
    let v = st.game_achievements(&game).unwrap();
    assert_eq!((v.account, v.state.as_str()), (false, "unknown-system"));
}

#[test]
fn a_completed_export_name_never_replaces() {
    use coverly_roms_lib::library::export::export_dest;
    let tmp = TempDir::new().unwrap();
    let there = tmp.path().join("backup.coverly-library");
    fs::write(&there, b"old").unwrap();
    assert_eq!(export_dest(there.clone()), (there.clone(), true));
    assert_eq!(
        export_dest(tmp.path().join("backup")),
        (there.clone(), false)
    );
    let new = tmp.path().join("new.coverly-library");
    assert_eq!(export_dest(new.clone()), (new, false));
}

// ------------------------------------------------------------ the check

/// Records a check's events; with a gate, the first progress event waits
/// until the test opens it (the check is then surely running).
#[derive(Default)]
struct Recorder {
    progress: Mutex<Vec<CheckProgressEvent>>,
    done: Mutex<Vec<CheckDoneEvent>>,
    gate: Mutex<Option<Receiver<()>>>,
    entered: Mutex<Option<Sender<()>>>,
}

impl Recorder {
    /// A recorder whose first progress event blocks; the returned pair
    /// tells when the check is inside it and opens it.
    fn gated() -> (Arc<Recorder>, Receiver<()>, Sender<()>) {
        let (open_tx, open_rx) = channel();
        let (in_tx, in_rx) = channel();
        let r = Recorder {
            gate: Mutex::new(Some(open_rx)),
            entered: Mutex::new(Some(in_tx)),
            ..Recorder::default()
        };
        (Arc::new(r), in_rx, open_tx)
    }
}

impl CheckEvents for Recorder {
    fn progress(&self, event: CheckProgressEvent) {
        self.progress.lock().unwrap().push(event);
        let gate = self.gate.lock().unwrap().take();
        if let Some(gate) = gate {
            if let Some(tx) = self.entered.lock().unwrap().take() {
                let _ = tx.send(());
            }
            let _ = gate.recv();
        }
    }

    fn done(&self, event: CheckDoneEvent) {
        self.done.lock().unwrap().push(event);
    }
}

fn crc_of(bytes: &[u8]) -> String {
    hash_stream(bytes, bytes.len() as u64, HeaderRule::Plain)
        .unwrap()
        .full
        .crc32
}

/// The SNES DAT, cached, naming the test ROM with `crc`.
fn snes_dat(st: &AppState, crc: &str) {
    let sys = SystemDb::builtin();
    let dat = dat_sources(sys.get("snes").unwrap())[0].clone();
    st.cache()
        .unwrap()
        .replace_dat(
            &dat,
            &[DatRow {
                game: "Chrono Test (USA)".into(),
                rom_name: "Chrono Test (USA).sfc".into(),
                size: Some(rom().len() as u64),
                crc32: Some(crc.into()),
                md5: None,
                sha1: None,
                serial: None,
            }],
        )
        .unwrap();
}

fn check(st: &AppState) -> CheckDoneEvent {
    let events = Arc::new(Recorder::default());
    st.start_library_check(ScopeArg::All, true, false, false, events.clone())
        .unwrap();
    st.wait_library_check();
    let done = events.done.lock().unwrap();
    assert_eq!(done.len(), 1);
    done[0]
}

#[test]
fn check_emits_progress_and_done() {
    let f = Fx::new();
    let (st, game) = f.library();
    snes_dat(&st, &crc_of(&rom()));
    let events = Arc::new(Recorder::default());
    let started = st
        .start_library_check(ScopeArg::All, true, false, false, events.clone())
        .unwrap();
    st.wait_library_check();
    assert!(!events.progress.lock().unwrap().is_empty());
    assert!(events
        .progress
        .lock()
        .unwrap()
        .iter()
        .all(|p| p.task == started.task));
    let done = events.done.lock().unwrap();
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].task, started.task);
    assert_eq!((done[0].summary.checked, done[0].summary.good), (1, 1));
    let view = st.game_integrity(&game).unwrap();
    assert_eq!(view.status, Some("good"));
    assert!(view.files.iter().all(|f| f.state == "ok"));
    assert!(f.server.requests().is_empty());
    // The check never writes to the location.
    assert!(fs::read_dir(f.main().join("SFC")).unwrap().count() == 1);
}

#[test]
fn second_check_is_busy() {
    let f = Fx::new();
    let (st, _) = f.library();
    let (events, entered, open) = Recorder::gated();
    st.start_library_check(ScopeArg::All, true, false, false, events.clone())
        .unwrap();
    entered.recv().unwrap();
    let other = Arc::new(Recorder::default());
    assert_eq!(
        st.start_library_check(ScopeArg::All, true, false, false, other)
            .unwrap_err(),
        IpcError::Busy
    );
    open.send(()).unwrap();
    st.wait_library_check();
    // Once done, another may start.
    check(&st);
}

#[test]
fn cancel_stops_and_reports_cancelled() {
    let f = Fx::new();
    // Two games: a check stops between two games.
    write(&f.main(), "SFC/Another Test (USA).sfc", &[7u8; 4096]);
    let (st, _) = f.library();
    snes_dat(&st, &crc_of(&rom()));
    let (events, entered, open) = Recorder::gated();
    let started = st
        .start_library_check(ScopeArg::All, true, false, false, events.clone())
        .unwrap();
    entered.recv().unwrap();
    st.cancel_library_check(started.task + 100);
    st.cancel_library_check(started.task);
    open.send(()).unwrap();
    st.wait_library_check();
    let done = events.done.lock().unwrap();
    assert!(done[0].summary.cancelled);
    assert_eq!(done[0].summary.checked, 1, "the game under way ends");
}

#[test]
fn facts_carry_ra_and_integrity() {
    let f = Fx::new();
    f.ra_answers();
    let (st, game) = f.library();
    f.connect(&st);
    enable(&st);
    snes_dat(&st, &crc_of(&rom()));
    check(&st);
    st.refresh_achievements(&game).unwrap();
    let facts = serde_json::to_value(st.library_game_facts().unwrap()).unwrap();
    assert_eq!(facts[&game]["integrity"]["status"], "good");
    assert_eq!(facts[&game]["ra"]["state"], "has-achievements");
    assert_eq!(facts[&game]["ra"]["pending"], true);
}

#[test]
fn integrity_view_shapes() {
    let f = Fx::new();
    let (st, game) = f.library();
    // Never checked: every file unknown, no status.
    let never = st.game_integrity(&game).unwrap();
    assert_eq!(never.status, None);
    assert_eq!(never.files.len(), 1);
    assert_eq!(never.files[0].state, "unknown");
    // Bad: the DAT names other bytes.
    snes_dat(&st, "deadbeef");
    let done = check(&st);
    assert_eq!(done.summary.bad, 1);
    let bad = st.game_integrity(&game).unwrap();
    assert_eq!(bad.status, Some("bad"));
    assert_eq!(bad.reason, Some("dat-mismatch"));
    assert_eq!(bad.files[0].state, "mismatch");
    let crc = |v: &Option<String>| v.as_deref().unwrap_or_default().to_ascii_lowercase();
    assert_eq!(crc(&bad.files[0].expected_crc32), "deadbeef");
    assert_eq!(
        crc(&bad.files[0].crc32),
        crc_of(&rom()).to_ascii_lowercase()
    );
    assert!(!bad.stale);
    // Stale: the file changed and a scan saw it.
    let mut other = rom();
    other.push(0);
    write(&f.main(), "SFC/Chrono Test (USA).sfc", &other);
    st.open_my_library(&mut |_| {}).unwrap();
    let stale = st.game_integrity(&game).unwrap();
    assert!(stale.stale);
    assert_eq!(stale.files[0].state, "changed");
    assert_eq!(
        st.game_integrity("nope").unwrap_err(),
        IpcError::UnknownGame("nope".into())
    );
}

// ------------------------------------------------------------ the copy

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

const ART: ExportParts = ExportParts {
    art: true,
    devices: false,
};

/// A library with one game, exported beside the temp folder's locations.
fn exported(f: &Fx) -> (AppState, PathBuf) {
    let (st, _) = f.library();
    let dest = f.base.join("out").join("Mi biblioteca.coverly-library");
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    assert!(st.library_export_size(ART).unwrap() > 0);
    let report = st.export_library(&dest, ART, false).unwrap();
    assert_eq!(report.games, 1);
    assert!(dest.is_file());
    // Never replaced without asking: a numbered name instead.
    let second = st.export_library(&dest, ART, false).unwrap();
    assert!(second.path.ends_with("Mi biblioteca (2).coverly-library"));
    (st, dest)
}

#[test]
fn export_then_import_into_fresh_app_state() {
    let f = Fx::new();
    let (_st, file) = exported(&f);
    let g = Fx::new();
    let fresh = g.state();
    let preview = fresh.inspect_library_import(&file).unwrap();
    assert_eq!(preview.library_name, "Mi biblioteca");
    assert_eq!(preview.counts.games, 1);
    assert_eq!(preview.locations.len(), 1);
    assert_eq!(preview.art_bad, 0);
    // The preview changes nothing.
    assert!(fresh.library_home().unwrap().library.is_none());
    let applied = fresh.apply_library_import(&preview.token).unwrap();
    assert_eq!(applied.art_skipped, 0);
    assert_eq!(applied.aside, None);
    let home = fresh.library_home().unwrap();
    assert_eq!(home.library.unwrap().name, "Mi biblioteca");
    assert_eq!(home.roots.len(), 1);
    // A token is used once.
    assert_eq!(
        fresh.apply_library_import(&preview.token).unwrap_err(),
        IpcError::ImportExpired
    );
    // With nothing set aside there is nothing to undo.
    assert_eq!(
        fresh.undo_library_import().unwrap_err(),
        IpcError::UndoExpired
    );
}

#[test]
fn import_refused_when_not_empty() {
    let f = Fx::new();
    let (st, file) = exported(&f);
    assert_eq!(
        st.inspect_library_import(&file).unwrap_err(),
        IpcError::LibraryNotEmpty
    );
    assert_eq!(st.library_home().unwrap().systems.len(), 1);
}

#[test]
fn expired_token() {
    let f = Fx::new();
    let (_st, file) = exported(&f);
    let g = Fx::new();
    let fresh = g.state();
    let preview = fresh.inspect_library_import(&file).unwrap();
    assert_eq!(
        fresh
            .apply_library_import_at(&preview.token, now() + 601)
            .unwrap_err(),
        IpcError::ImportExpired
    );
    assert_eq!(
        fresh.apply_library_import("not-a-token").unwrap_err(),
        IpcError::ImportExpired
    );
    assert!(fresh.library_home().unwrap().library.is_none());
}

#[test]
fn undo_restores_previous_home() {
    let f = Fx::new();
    let (_st, file) = exported(&f);
    let g = Fx::new();
    let st = g.state();
    st.create_library(
        "Vacía",
        "coverly-library",
        &[g.main().display().to_string()],
    )
    .unwrap();
    let preview = st.inspect_library_import(&file).unwrap();
    let applied = st.apply_library_import(&preview.token).unwrap();
    let aside = PathBuf::from(applied.aside.expect("the empty library set aside"));
    assert!(aside.is_file());
    assert_eq!(
        st.library_home().unwrap().library.unwrap().name,
        "Mi biblioteca"
    );
    let home = st.undo_library_import().unwrap();
    assert_eq!(home.library.unwrap().name, "Vacía");
    // Nothing was deleted: the imported database is aside now.
    let names: Vec<String> = fs::read_dir(aside.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().any(|n| n.contains(".replaced-")), "{names:?}");
    // Once.
    assert_eq!(st.undo_library_import().unwrap_err(), IpcError::UndoExpired);
}

/// Two events a game would flood the webview: a second run (all memo)
/// sends a handful.
#[test]
fn progress_is_throttled() {
    let f = Fx::new();
    for i in 0..300 {
        write(
            &f.main(),
            &format!("SFC/Game {i:03} (USA).sfc"),
            &[i as u8; 64],
        );
    }
    let (st, _) = f.library();
    check(&st);
    let events = Arc::new(Recorder::default());
    let start = std::time::Instant::now();
    st.start_library_check(ScopeArg::All, true, false, false, events.clone())
        .unwrap();
    st.wait_library_check();
    let most = 3 + start.elapsed().as_millis() as usize / 100;
    let sent = events.progress.lock().unwrap();
    assert!(sent.len() <= most, "{} events, {most} at most", sent.len());
    let last = sent.last().unwrap();
    assert_eq!((last.done, last.total), (301, 301));
}
