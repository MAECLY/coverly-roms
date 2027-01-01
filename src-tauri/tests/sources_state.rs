mod common;

use std::sync::Arc;

use coverly_core::credentials::{CredentialKey, CredentialStore, MemoryStore};
use coverly_core::net::testing::{MockResponse, MockServer};
use coverly_core::sources::steamgriddb::search_path;
use coverly_core::sources::KeyCheck;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::state::AppState;

fn state(server: &MockServer, store: Arc<MemoryStore>) -> (AppState, tempfile::TempDir) {
    let dir = tempfile::TempDir::new().unwrap();
    let mut base = FillConfig::new(dir.path().join("cache"), dir.path().join("data"));
    base.endpoints.steamgriddb = server.url("/sgdb");
    // Never the real one: whether it is up is not for a test to say.
    base.endpoints.libretro = server.url("/libretro");
    base.endpoints.libretro_raw = server.url("/libretro-raw");
    base.net.retries = 0;
    (
        AppState::new(dir.path().join("config"), base).with_credentials(store),
        dir,
    )
}

#[test]
fn sources_info_tells_what_this_build_has_and_what_is_ready() {
    let server = MockServer::start();
    let store = Arc::new(MemoryStore::default());
    let (st, _d) = state(&server, store.clone());
    let info = st.sources_info();
    let get = |id: &str| info.iter().find(|i| i.id == id).unwrap();
    assert!(get("libretro").built && get("libretro").ready);
    assert!(get("steamgriddb").built && !get("steamgriddb").ready);
    assert_eq!(get("steamgriddb").needs, [CredentialKey::SteamgriddbApiKey]);
    st.set_credential("steamgriddb-api-key", "sk").unwrap();
    assert!(
        st.sources_info()
            .iter()
            .find(|i| i.id == "steamgriddb")
            .unwrap()
            .ready
    );
    let ss = st
        .sources_info()
        .into_iter()
        .find(|i| i.id == "screenscraper")
        .unwrap();
    assert_eq!(
        ss.built,
        coverly_core::credentials::DevCredentials::from_build().is_some()
    );
}

#[test]
fn test_source_key_never_returns_the_key() {
    let server = MockServer::start();
    let store = Arc::new(MemoryStore::default());
    let (st, _d) = state(&server, store.clone());
    assert_eq!(
        st.test_source_key("steamgriddb").unwrap(),
        KeyCheck::Missing
    );
    st.set_credential("steamgriddb-api-key", "sk-SECRET")
        .unwrap();
    server.serve_json(
        &format!("/sgdb{}", search_path("mario")),
        r#"{"success":true,"data":[]}"#,
    );
    let ok = st.test_source_key("steamgriddb").unwrap();
    assert_eq!(ok, KeyCheck::Ok);
    assert!(!serde_json::to_string(&ok).unwrap().contains("sk-SECRET"));
    assert_eq!(
        server.requests()[0].header("Authorization"),
        Some("Bearer sk-SECRET")
    );
    server.mock(
        &format!("/sgdb{}", search_path("mario")),
        MockResponse::status(401),
    );
    assert_eq!(
        st.test_source_key("steamgriddb").unwrap(),
        KeyCheck::Invalid
    );
    // No key, but a server: this one has no libretro folders.
    assert_eq!(
        st.test_source_key("libretro").unwrap(),
        KeyCheck::Unavailable
    );
    assert!(st.test_source_key("nope").is_err());
}

#[test]
fn an_unreachable_server_reads_as_offline() {
    let server = MockServer::start();
    let store = Arc::new(MemoryStore::default());
    store.set(CredentialKey::SteamgriddbApiKey, "sk").unwrap();
    let dir = tempfile::TempDir::new().unwrap();
    let mut base = FillConfig::new(dir.path().join("cache"), dir.path().join("data"));
    base.endpoints.steamgriddb = "http://127.0.0.1:1".into();
    base.net.retries = 0;
    let st = AppState::new(dir.path().join("config"), base).with_credentials(store);
    assert_eq!(
        st.test_source_key("steamgriddb").unwrap(),
        KeyCheck::Offline
    );
    drop(server);
}

#[test]
fn a_job_snapshots_the_keys_it_started_with() {
    let server = MockServer::start();
    let store = Arc::new(MemoryStore::default());
    store.set(CredentialKey::SteamgriddbApiKey, "sk").unwrap();
    let (st, _d) = state(&server, store.clone());
    let cfg = st.fill_config();
    store.clear(CredentialKey::SteamgriddbApiKey).unwrap();
    assert!(cfg.keys.steamgriddb.is_some());
    assert!(!format!("{cfg:?}").contains("\"sk\""));
}

fn sgdb_ready(st: &AppState) -> bool {
    st.sources_info()
        .into_iter()
        .find(|i| i.id == "steamgriddb")
        .unwrap()
        .ready
}

#[test]
fn a_stored_value_the_fill_would_not_send_is_not_ready() {
    let server = MockServer::start();
    for bad in ["   ".to_string(), "k".repeat(600), "a\u{7}b".to_string()] {
        let store = Arc::new(MemoryStore::default());
        store.set(CredentialKey::SteamgriddbApiKey, &bad).unwrap();
        let (st, _d) = state(&server, store);
        assert!(!sgdb_ready(&st));
        assert!(st.fill_config().keys.steamgriddb.is_none());
        assert_eq!(
            st.test_source_key("steamgriddb").unwrap(),
            KeyCheck::Missing
        );
    }
    assert!(server.requests().is_empty());
}

#[test]
fn the_keychain_is_read_once_until_a_credential_changes() {
    let server = MockServer::start();
    let store = Arc::new(MemoryStore::default());
    let (st, _d) = state(&server, store.clone());
    let per_read = CredentialKey::ALL.len();
    // Thumbnails, history and the sources list all take the same snapshot.
    for _ in 0..20 {
        let _ = st.fill_config();
    }
    let _ = st.sources_info();
    assert_eq!(store.reads(), per_read);
    st.set_credential("steamgriddb-api-key", "sk").unwrap();
    let after_save = store.reads();
    assert!(st.fill_config().keys.steamgriddb.is_some());
    assert!(sgdb_ready(&st));
    let _ = st.fill_config();
    assert_eq!(store.reads(), after_save + per_read);
    st.clear_credential("steamgriddb-api-key").unwrap();
    assert!(st.fill_config().keys.steamgriddb.is_none());
    assert!(!sgdb_ready(&st));
}

#[test]
fn a_failing_keychain_read_is_not_remembered() {
    let server = MockServer::start();
    let store = Arc::new(MemoryStore::unavailable());
    let (st, _d) = state(&server, store.clone());
    let _ = st.fill_config();
    let first = store.reads();
    assert!(first > 0);
    let _ = st.fill_config();
    assert_eq!(
        store.reads(),
        2 * first,
        "asked again: it may be unlocked now"
    );
}

#[test]
fn test_key_uses_a_short_timeout() {
    use coverly_core::net::key_check_net;
    use coverly_core::net::NetConfig;
    use std::time::Duration;
    let long = NetConfig {
        timeout: Duration::from_secs(120),
        retries: 3,
        ..NetConfig::default()
    };
    let net = key_check_net(&long);
    assert_eq!(net.timeout, Duration::from_secs(10));
    assert_eq!(net.retries, 0);
    let short = NetConfig {
        timeout: Duration::from_secs(5),
        ..NetConfig::default()
    };
    assert_eq!(key_check_net(&short).timeout, Duration::from_secs(5));
}

#[test]
fn sources_info_needs_come_from_the_integrations_registry() {
    use coverly_core::integrations::for_source;
    use coverly_core::settings::KNOWN_SOURCES;
    let server = MockServer::start();
    let (st, _d) = state(&server, Arc::new(MemoryStore::default()));
    let info = st.sources_info();
    for id in KNOWN_SOURCES {
        let want: Vec<CredentialKey> = for_source(id)
            .map(|e| e.fields.iter().map(|f| f.key).collect())
            .unwrap_or_default();
        let got = &info.iter().find(|i| i.id == id).unwrap().needs;
        assert_eq!(got, &want, "{id}");
    }
    let ss = info.iter().find(|i| i.id == "screenscraper").unwrap();
    assert_eq!(
        ss.needs,
        [
            CredentialKey::ScreenscraperUser,
            CredentialKey::ScreenscraperPassword
        ]
    );
    assert!(!ss.ready, "no account stored");
}

// --- IGDB with the person's own Twitch app (tanda B Task 17) ---

fn igdb_state(server: &MockServer, store: Arc<MemoryStore>) -> (AppState, tempfile::TempDir) {
    let (st, dir) = state(server, store);
    let st = st.with_igdb_config(coverly_core::metadata::igdb::IgdbConfig {
        base: server.url("/v4"),
        token_url: server.url("/oauth2/token"),
        ..Default::default()
    });
    (st, dir)
}

#[test]
fn igdb_keys_round_trip_in_memory_store() {
    let server = MockServer::start();
    let store = Arc::new(MemoryStore::default());
    let (st, _d) = igdb_state(&server, store.clone());
    st.set_credential("igdb-client-id", "client-ABC").unwrap();
    st.set_credential("igdb-client-secret", "secret-XYZ")
        .unwrap();
    assert_eq!(
        store.get(CredentialKey::IgdbClientId).unwrap().unwrap(),
        "client-ABC"
    );
    let status = serde_json::to_string(&st.credential_status()).unwrap();
    assert!(status.contains("igdb-client-id"));
    assert!(!status.contains("client-ABC") && !status.contains("secret-XYZ"));
    st.clear_credential("igdb-client-secret").unwrap();
    assert!(store
        .get(CredentialKey::IgdbClientSecret)
        .unwrap()
        .is_none());
}

#[test]
fn igdb_info_off_by_default() {
    let server = MockServer::start();
    let (st, _d) = igdb_state(&server, Arc::new(MemoryStore::default()));
    assert!(!st.settings().sources.metadata.igdb);
    // IGDB is a sheet source, never one of the art sources.
    assert!(st.sources_info().iter().all(|s| s.id != "igdb"));
    assert_eq!(st.test_source_key("igdb").unwrap(), KeyCheck::Missing);
    assert!(server.requests().is_empty());
}

#[test]
fn test_igdb_key_uses_token_endpoint_only() {
    let server = MockServer::start();
    let (st, _d) = igdb_state(&server, Arc::new(MemoryStore::default()));
    st.set_credential("igdb-client-id", "client-ABC").unwrap();
    st.set_credential("igdb-client-secret", "secret-XYZ")
        .unwrap();
    server.serve_json(
        "/oauth2/token",
        r#"{"access_token":"tok-123","expires_in":5000000,"token_type":"bearer"}"#,
    );
    assert_eq!(st.test_source_key("igdb").unwrap(), KeyCheck::Ok);
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].path, "/oauth2/token");
    assert_eq!(requests[0].method, "POST");
}

#[test]
fn secret_never_in_ipc_errors() {
    let server = MockServer::start();
    let (st, _d) = igdb_state(&server, Arc::new(MemoryStore::default()));
    st.set_credential("igdb-client-id", "client-ABC").unwrap();
    st.set_credential("igdb-client-secret", "secret-XYZ")
        .unwrap();
    server.mock("/oauth2/token", MockResponse::status(400));
    let check = st.test_source_key("igdb").unwrap();
    assert_eq!(check, KeyCheck::Invalid);
    let json = serde_json::to_string(&check).unwrap();
    assert!(!json.contains("secret-XYZ") && !json.contains("client-ABC"));
    let err = st.test_source_key("nope").unwrap_err();
    assert!(!format!("{err:?}").contains("secret-XYZ"));
}
