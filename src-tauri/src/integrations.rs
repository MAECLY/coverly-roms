//! The «Integraciones» settings tab on the Rust side (integrations spec
//! D6, D9–D13, D21, D29): one view per working integration of the
//! registry, the connection test, «Olvidar credenciales» and the help
//! link. Values never leave Rust: the view carries presence flags, a
//! state and the quota numbers ScreenScraper reported, nothing else.
//!
//! Health (what the last test or job said) and the last quota live in
//! memory only (§12.4): a restart starts every card at `saved`.

pub(crate) mod board;

use std::collections::{BTreeMap, BTreeSet};

use coverly_core::credentials::{CredentialError, CredentialKey};
use coverly_core::gather::CATALOGUES_ID;
use coverly_core::integrations::status::{
    service_status, Observed, Origin, Seen, ServiceState, ServiceStatus, StatusInput,
};
use coverly_core::integrations::{
    self, Health, Integration, KeychainKind, Notice, Problem, Reason, SeenQuota, SsQuota, State,
    StateInput,
};
use coverly_core::settings::Settings;
use coverly_core::sources::screenscraper::AccountCheck;
use coverly_core::sources::{KeyCheck, SourceTrouble};
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::error::IpcError;
use crate::ipc::blocking;
use crate::state::{now_unix, AppState};

/// One credential field of a card: stored or not (never the value).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FieldView {
    pub key: CredentialKey,
    pub set: bool,
}

/// One card of the «Integraciones» tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct IntegrationView {
    pub id: String,
    pub enabled: bool,
    /// This build can use it (ScreenScraper needs developer credentials).
    pub built: bool,
    pub fields: Vec<FieldView>,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
    /// When the last test or job said what `state` shows (unix seconds).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quota: Option<SsQuota>,
    /// When `quota` was read or, without numbers, when the quota was
    /// seen used up (unix seconds).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quota_at: Option<i64>,
    /// How the service itself stands, from what was seen of it.
    pub status: ServiceStatus,
}

/// What «Comprobar» did. The answer itself is in the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ServiceCheck {
    /// It was asked now.
    pub asked: bool,
    /// Not asked: seconds until it may be.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait: Option<i64>,
}

/// Between two checks of one service.
const CHECK_REST: i64 = 60;

/// What «Probar conexión» found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TestResult {
    pub verdict: KeyCheck,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quota: Option<SsQuota>,
}

/// The in-memory health of the integrations, by integration id.
#[derive(Clone, Debug, Default)]
pub struct HealthBook {
    health: BTreeMap<String, Health>,
    /// The last ScreenScraper quota with numbers.
    quota: Option<SeenQuota>,
    /// When a job was told the daily quota is used up, by integration id
    /// (the service does not always send numbers with that answer).
    exhausted: BTreeMap<String, i64>,
    /// What was seen of each service, by its id.
    observed: BTreeMap<String, Observed>,
    /// When «Comprobar» last asked each one.
    checked: BTreeMap<String, i64>,
}

impl HealthBook {
    /// The credentials of `id` changed.
    fn forget(&mut self, id: &str) {
        if let Some(seen) = self.observed.get_mut(id) {
            seen.forget_account();
        }
        self.checked.remove(id);
        self.health.remove(id);
        self.exhausted.remove(id);
        if id == "screenscraper" {
            self.quota = None;
        }
    }

    fn note_quota(&mut self, quota: SsQuota, at: i64) {
        self.quota = Some(SeenQuota { quota, at });
    }
}

/// Why the keychain could not be read, without its message (D16).
pub fn keychain_kind(e: &CredentialError) -> KeychainKind {
    match e {
        CredentialError::Unavailable => KeychainKind::Unavailable,
        CredentialError::Locked => KeychainKind::Locked,
        CredentialError::Denied => KeychainKind::Denied,
        CredentialError::Failed(_) | CredentialError::BadValue => KeychainKind::Failed,
    }
}

/// The working entry `id`, or a bad request.
fn working(id: &str) -> Result<&'static Integration, IpcError> {
    integrations::working()
        .find(|e| e.id == id)
        .ok_or_else(|| IpcError::BadRequest(format!("`{id}` is not a working integration")))
}

/// The notices of an organise plan (spec D28, plan IP-2), from the cards
/// as they stand after its survey. ScreenScraper is named when it is
/// enabled in a build that can use it but has no account, or its quota is
/// used up: the online lookup was skipped. An offline plan never asks it,
/// so it says nothing there. The Switch catalogue is named when the pile
/// has Switch items and it is off: names come from the file instead.
pub fn organize_notices(view: &[IntegrationView], offline: bool, has_switch: bool) -> Vec<Notice> {
    let mut out = Vec::new();
    let card = |id: &str| view.iter().find(|v| v.id == id);
    if let Some(ss) = card("screenscraper").filter(|v| v.enabled && v.built && !offline) {
        let problem = match ss.state {
            State::NotConfigured => Some(Problem::Missing),
            State::Quota => Some(Problem::Quota),
            _ => None,
        };
        if let Some(problem) = problem {
            out.push(Notice {
                integration: ss.id.clone(),
                problem,
            });
        }
    }
    if let Some(sw) = card("switch-catalog").filter(|v| has_switch && !v.enabled) {
        out.push(Notice {
            integration: sw.id.clone(),
            problem: Problem::Off,
        });
    }
    out
}

/// The official account or API page of integration `id` (never a URL the
/// webview sends).
pub fn help_url(id: &str) -> Result<&'static str, IpcError> {
    integrations::get(id)
        .and_then(|e| e.help_url.as_deref())
        .ok_or_else(|| IpcError::BadRequest(format!("`{id}` has no help page")))
}

/// The log line of a connection test: the id and the verdict, never a value.
fn checked_line(id: &str, verdict: KeyCheck) -> String {
    format!("integration checked: {id} -> {verdict:?}")
}

/// The log line of «Olvidar credenciales».
fn forgotten_line(id: &str) -> String {
    format!("credentials forgotten: {id}")
}

/// A synthetic used-up quota, so [`integrations::state`] gives `quota`
/// when a job saw the quota exhausted without numbers.
fn used_up_at(at: i64) -> SeenQuota {
    SeenQuota {
        quota: SsQuota {
            requests_today: 1,
            max_requests_per_day: 1,
            max_threads: 0,
            ..SsQuota::default()
        },
        at,
    }
}

/// The quota the state is computed from: the last numbers, unless a job
/// said «used up» at the same time or later (organise notes both in the
/// same second, and the numbers it kept came from an earlier answer).
fn merged_quota(numbers: Option<SeenQuota>, exhausted: Option<i64>) -> Option<SeenQuota> {
    match (numbers, exhausted) {
        (Some(q), Some(at)) if at >= q.at => Some(used_up_at(at)),
        (Some(q), _) => Some(q),
        (None, Some(at)) => Some(used_up_at(at)),
        (None, None) => None,
    }
}

impl HealthBook {
    /// What the card shows of a run (D29): the account was accepted or
    /// refused, or its quota is used up. An outage, a wait or this build
    /// say nothing of the account.
    fn note_card(&mut self, id: &str, seen: Seen, at: i64) {
        let verdict = match seen {
            Seen::Answered | Seen::Partial { .. } => {
                self.exhausted.remove(id);
                KeyCheck::Ok
            }
            Seen::Refused => KeyCheck::Invalid,
            Seen::UsedUp => {
                self.exhausted.insert(id.to_string(), at);
                return;
            }
            _ => return,
        };
        self.health.insert(id.to_string(), Health { verdict, at });
    }

    /// Seconds until service `id` may be asked again, if it may not now.
    fn rest_of(&self, id: &str, now: i64) -> Option<i64> {
        let checked = self.checked.get(id).map(|at| at + CHECK_REST);
        let status = self.status(id, (State::Saved, None), self.quota_of(id));
        let asked_to_wait = matches!(
            status.state,
            ServiceState::Limited | ServiceState::LimitedDaily
        );
        let until = status.fresh_until.filter(|_| asked_to_wait);
        let wait = checked.max(until)? - now;
        (wait > 0).then_some(wait)
    }

    fn quota_of(&self, id: &str) -> Option<SeenQuota> {
        (id == "screenscraper").then_some(self.quota).flatten()
    }

    fn status(
        &self,
        id: &str,
        card: (State, Option<Reason>),
        quota: Option<SeenQuota>,
    ) -> ServiceStatus {
        let others = || {
            let all = self.observed.iter();
            all.filter(|(other, _)| *other != id).map(|(_, o)| o)
        };
        service_status(&StatusInput {
            card,
            observed: self.observed.get(id).copied().unwrap_or_default(),
            quota,
            others_answered: others().filter_map(Observed::answered_at).max(),
            others_offline: others().filter_map(Observed::offline_at).max(),
        })
    }

    /// The name catalogues of libretro: a server of their own, without a
    /// switch, a key or a card.
    fn catalogues(&self) -> IntegrationView {
        IntegrationView {
            id: CATALOGUES_ID.into(),
            enabled: true,
            built: true,
            fields: Vec::new(),
            state: State::Saved,
            reason: None,
            checked_at: None,
            quota: None,
            quota_at: None,
            status: self.status(CATALOGUES_ID, (State::Saved, None), None),
        }
    }
}

fn view_of(
    entry: &Integration,
    settings: &Settings,
    presence: &Result<Vec<(CredentialKey, bool)>, KeychainKind>,
    book: &HealthBook,
    now: i64,
) -> IntegrationView {
    let enabled = entry.enabled(settings);
    let built = entry.built();
    // An entry without fields never reads the keychain, so it never fails on it.
    let presence: Result<&[(CredentialKey, bool)], KeychainKind> = if entry.fields.is_empty() {
        Ok(&[])
    } else {
        presence.as_ref().map(Vec::as_slice).map_err(|k| *k)
    };
    let fields = entry
        .fields
        .iter()
        .map(|f| FieldView {
            key: f.key,
            set: presence.is_ok_and(|p| p.iter().any(|&(k, set)| k == f.key && set)),
        })
        .collect();
    let health = book.health.get(&entry.id).copied();
    let exhausted = book.exhausted.get(&entry.id).copied();
    let numbers = book.quota_of(&entry.id);
    let quota = merged_quota(numbers, exhausted);
    let card = integrations::state(&StateInput {
        entry,
        // A build that cannot use it cannot turn it on either: «not in
        // this build» is the truth, not «off» (every official build today).
        enabled: enabled || !built,
        built,
        presence,
        health,
        quota,
        now,
    });
    let (state, reason) = card;
    IntegrationView {
        id: entry.id.clone(),
        enabled,
        built,
        fields,
        state,
        reason,
        status: book.status(&entry.id, card, numbers),
        checked_at: health.map(|h| h.at),
        quota: numbers.map(|q| q.quota),
        // The numbers keep the time they were read: a later «used up»
        // without numbers does not make them fresh.
        quota_at: numbers.map(|q| q.at).or(exhausted),
    }
}

impl AppState {
    /// Every working integration as its card shows it: presence from the
    /// cached keychain read (no network, D9), settings and health.
    pub fn integrations_view(&self) -> Vec<IntegrationView> {
        let settings = self.settings();
        let presence = self.key_presence().map_err(|e| keychain_kind(&e));
        self.views(&settings, &presence)
    }

    /// The same for the status bar, which never reads the keychain: from
    /// what somebody else read of it. Until then nothing is said of a key.
    pub fn integrations_status(&self) -> Vec<IntegrationView> {
        let presence = match self.known_presence() {
            Some(p) => p.map_err(|e| keychain_kind(&e)),
            None => Ok(CredentialKey::ALL.map(|k| (k, true)).to_vec()),
        };
        self.views(&self.settings(), &presence)
    }

    fn views(
        &self,
        settings: &Settings,
        presence: &Result<Vec<(CredentialKey, bool)>, KeychainKind>,
    ) -> Vec<IntegrationView> {
        let book = self.integration_book().clone();
        let now = now_unix();
        integrations::working()
            .map(|e| view_of(e, settings, presence, &book, now))
            .chain([book.catalogues()])
            .collect()
    }

    /// «Comprobar»: the test of one service, at most once a minute and
    /// never while it asked to wait.
    pub fn check_service(&self, id: &str) -> Result<ServiceCheck, IpcError> {
        if working(id)?.test.is_none() {
            return Err(IpcError::BadRequest(format!(
                "`{id}` has no connection test"
            )));
        }
        let now = now_unix();
        if let Some(wait) = self.integration_book().rest_of(id, now) {
            return Ok(ServiceCheck {
                asked: false,
                wait: Some(wait),
            });
        }
        self.test_integration(id)?;
        self.integration_book().checked.insert(id.to_string(), now);
        Ok(ServiceCheck {
            asked: true,
            wait: None,
        })
    }

    /// Reports what is seen with the keys stored now.
    pub(crate) fn observer(&self) -> board::Observer {
        self.observer_since(self.key_generation())
    }

    /// «Probar conexión»: one cheap authenticated request with the stored
    /// keys. The verdict and any quota become the card's health.
    pub fn test_integration(&self, id: &str) -> Result<TestResult, IpcError> {
        let entry = working(id)?;
        if entry.test == Some(coverly_core::integrations::TestKind::Retroachievements) {
            // The profile of the stored ULID (tanda D §7.1).
            let started = self.key_generation();
            let verdict = self.check_ra()?;
            self.record_check(id, started, verdict, None);
            log::info!("{}", checked_line(id, verdict));
            return Ok(TestResult {
                verdict,
                quota: None,
            });
        }
        let source = match (entry.test, &entry.source) {
            (Some(_), Some(source)) => source.as_str(),
            // A sheet source, not an art one: tested by its own id.
            (Some(coverly_core::integrations::TestKind::Igdb), None) => "igdb",
            _ => {
                return Err(IpcError::BadRequest(format!(
                    "`{id}` has no connection test"
                )))
            }
        };
        let started = self.key_generation();
        let AccountCheck { verdict, quota, .. } = self.check_source(source)?;
        self.record_check(id, started, verdict, quota);
        log::info!("{}", checked_line(id, verdict));
        Ok(TestResult { verdict, quota })
    }

    /// Stores what a connection test begun at key generation `started`
    /// found, unless a credential was saved or cleared since: that answer
    /// is about keys that are no longer there (spec §9, stale answers).
    pub(crate) fn record_check(
        &self,
        id: &str,
        started: u64,
        verdict: KeyCheck,
        quota: Option<SsQuota>,
    ) {
        let now = now_unix();
        {
            let mut book = self.integration_book();
            if self.key_generation() != started {
                return;
            }
            book.health
                .insert(id.to_string(), Health { verdict, at: now });
            if let Some(q) = quota {
                book.note_quota(q, now);
                book.exhausted.remove(id);
            }
            let built = integrations::get(id).is_some_and(Integration::built);
            if let Some(seen) = Seen::of_check(verdict).filter(|_| built) {
                let observed = book.observed.entry(id.to_string()).or_default();
                observed.note(seen, now, Origin::Check);
            }
        }
        self.integrations_changed();
    }

    /// A credential of `key` was saved or cleared: the card it belongs to
    /// goes back to what presence says (its health and quota described
    /// the old value).
    pub(crate) fn forget_health_of(&self, key: CredentialKey) {
        if let Some(e) = integrations::working().find(|e| e.fields.iter().any(|f| f.key == key)) {
            self.integration_book().forget(&e.id);
        }
    }

    /// «Olvidar credenciales»: clears every field of `id` (all attempted,
    /// the first error returned after), drops its health, and gives the
    /// fresh view.
    pub fn forget_integration(&self, id: &str) -> Result<Vec<IntegrationView>, IpcError> {
        let entry = working(id)?;
        if entry.fields.is_empty() {
            return Err(IpcError::BadRequest(format!("`{id}` has no credentials")));
        }
        if !self.credentials().available() {
            return Err(IpcError::KeychainUnavailable);
        }
        let mut first_error = None;
        for f in &entry.fields {
            if let Err(e) = self.credentials().clear(f.key) {
                first_error.get_or_insert(e);
            }
        }
        self.forget_keys();
        self.integration_book().forget(id);
        for f in &entry.fields {
            self.forget_igdb_answers_of(f.key);
        }
        let data = if id == "retroachievements" {
            self.forget_ra_data()
        } else {
            Ok(())
        };
        if let Some(e) = first_error {
            return Err(e.into());
        }
        data?;
        log::info!("{}", forgotten_line(id));
        Ok(self.integrations_view())
    }

    /// What a run found about its sources (D29), one of them at a time.
    pub fn note_troubles(&self, troubles: &[SourceTrouble], answered: &BTreeSet<String>) {
        let mut seen: Vec<(&String, Seen)> = Vec::new();
        for source in answered {
            seen.push((source, Seen::Answered));
        }
        for t in troubles {
            if let Some(what) = Seen::of_trouble(t.kind) {
                seen.push((&t.source, what));
            }
        }
        self.observer().observe(&seen, Origin::Run);
    }

    /// The ScreenScraper quota a run reported.
    pub fn note_ss_quota(&self, quota: SsQuota) {
        self.integration_book().note_quota(quota, now_unix());
    }
}

/// Every working integration as its card shows it.
#[tauri::command]
pub async fn integrations_view(app: AppHandle) -> Result<Vec<IntegrationView>, IpcError> {
    blocking(move || {
        let state = app.state::<AppState>();
        // The person came here: a refused keychain may be asked again.
        state.retry_keychain();
        Ok(state.integrations_view())
    })
    .await
}

/// The same for the status bar: never reads the keychain.
#[tauri::command]
pub async fn integrations_status(app: AppHandle) -> Result<Vec<IntegrationView>, IpcError> {
    blocking(move || Ok(app.state::<AppState>().integrations_status())).await
}

/// «Comprobar» on service `id`.
#[tauri::command]
pub async fn check_service(app: AppHandle, id: String) -> Result<ServiceCheck, IpcError> {
    blocking(move || app.state::<AppState>().check_service(&id)).await
}

/// «Probar conexión» on integration `id`; never returns a value.
#[tauri::command]
pub async fn test_integration(app: AppHandle, id: String) -> Result<TestResult, IpcError> {
    blocking(move || app.state::<AppState>().test_integration(&id)).await
}

/// «Olvidar credenciales» on integration `id`.
#[tauri::command]
pub async fn forget_integration(
    app: AppHandle,
    id: String,
) -> Result<Vec<IntegrationView>, IpcError> {
    blocking(move || app.state::<AppState>().forget_integration(&id)).await
}

/// Opens the official account or API page of integration `id`.
#[tauri::command]
pub fn open_integration_help(app: AppHandle, id: String) -> Result<(), IpcError> {
    let url = help_url(&id)?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| IpcError::Io(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use coverly_core::sources::TroubleKind;
    use std::sync::Arc;

    use coverly_core::credentials::{CredentialStore, DevCredentials, MemoryStore};
    use coverly_core::net::testing::{MockResponse, MockServer};
    use coverly_core::sources::steamgriddb::search_path;
    use std::sync::atomic::{AtomicBool, Ordering};

    use crate::jobs::FillConfig;

    fn app(
        store: Arc<dyn CredentialStore>,
        server: Option<&MockServer>,
    ) -> (AppState, tempfile::TempDir) {
        let dir = tempfile::TempDir::new().unwrap();
        let mut base = FillConfig::new(dir.path().join("cache"), dir.path().join("data"));
        if let Some(server) = server {
            base.endpoints.steamgriddb = server.url("/sgdb");
        }
        base.net.retries = 0;
        let st = AppState::new(dir.path().join("config"), base).with_credentials(store);
        (st, dir)
    }

    fn card<'a>(view: &'a [IntegrationView], id: &str) -> &'a IntegrationView {
        view.iter().find(|v| v.id == id).unwrap()
    }

    fn enable(st: &AppState, source: &str) {
        st.update_settings(&serde_json::json!({
            "sources": { "order": st.settings().sources.order.iter().map(|e| {
                serde_json::json!({ "id": e.id, "enabled": e.enabled || e.id == source })
            }).collect::<Vec<_>>() }
        }))
        .unwrap();
    }

    fn full_store() -> Arc<MemoryStore> {
        let store = Arc::new(MemoryStore::default());
        store
            .set(CredentialKey::SteamgriddbApiKey, "sk-STORED")
            .unwrap();
        store
            .set(CredentialKey::ScreenscraperUser, "me-STORED")
            .unwrap();
        store
            .set(CredentialKey::ScreenscraperPassword, "pw-STORED")
            .unwrap();
        store
    }

    #[test]
    fn stored_credentials_under_todays_names_show_up_without_values() {
        let (st, _d) = app(full_store(), None);
        enable(&st, "steamgriddb");
        enable(&st, "screenscraper");
        let view = st.integrations_view();
        let sgdb = card(&view, "steamgriddb");
        assert_eq!(sgdb.state, State::Saved);
        assert!(sgdb.fields[0].set);
        let ss = card(&view, "screenscraper");
        assert!(ss.fields.iter().all(|f| f.set));
        if DevCredentials::from_build().is_none() {
            assert_eq!(ss.state, State::Unavailable);
            assert!(!ss.built);
        }
        let json = serde_json::to_string(&view).unwrap();
        assert!(!json.contains("STORED"), "{json}");
        let ids: Vec<&str> = view.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "libretro",
                "steamgriddb",
                "screenscraper",
                "switch-catalog",
                "updates",
                "igdb",
                "retroachievements",
                "gametdb",
                "wikidata",
                "x360db",
                "libretro-database"
            ]
        );
        assert_eq!(card(&view, "switch-catalog").state, State::Off);
        assert_eq!(card(&view, "updates").state, State::Saved);
    }

    #[test]
    fn the_view_reads_the_keychain_once_until_a_credential_changes() {
        let store = Arc::new(MemoryStore::default());
        let (st, _d) = app(store.clone(), None);
        let _ = st.integrations_view();
        let _ = st.integrations_view();
        assert!(store.reads() <= CredentialKey::ALL.len());
        let before = store.reads();
        st.set_credential("steamgriddb-api-key", "sk").unwrap();
        let view = st.integrations_view();
        assert!(store.reads() > before, "a save invalidates the cache");
        assert!(card(&view, "steamgriddb").fields[0].set);
    }

    #[test]
    fn a_failing_keychain_is_an_error_never_not_configured() {
        let (st, _d) = app(Arc::new(MemoryStore::unavailable()), None);
        enable(&st, "steamgriddb");
        let view = st.integrations_view();
        let sgdb = card(&view, "steamgriddb");
        assert_eq!(sgdb.state, State::Error);
        assert_eq!(
            sgdb.reason,
            Some(Reason::Keychain(KeychainKind::Unavailable))
        );
        assert_eq!(
            serde_json::to_value(sgdb.reason).unwrap(),
            serde_json::json!({ "kind": "keychain", "detail": "unavailable" })
        );
        // No fields, no keychain: the link card is fine.
        assert_eq!(card(&view, "updates").state, State::Saved);
    }

    /// Refuses the first clear of the ScreenScraper user.
    struct FailOnce {
        inner: MemoryStore,
        failed: AtomicBool,
    }

    impl CredentialStore for FailOnce {
        fn available(&self) -> bool {
            true
        }
        fn get(&self, key: CredentialKey) -> Result<Option<String>, CredentialError> {
            self.inner.get(key)
        }
        fn set(&self, key: CredentialKey, value: &str) -> Result<(), CredentialError> {
            self.inner.set(key, value)
        }
        fn clear(&self, key: CredentialKey) -> Result<(), CredentialError> {
            if key == CredentialKey::ScreenscraperUser && !self.failed.swap(true, Ordering::SeqCst)
            {
                return Err(CredentialError::Denied);
            }
            self.inner.clear(key)
        }
    }

    #[test]
    fn igdb_card_is_off_by_default_and_its_test_needs_both_keys() {
        let store: Arc<dyn CredentialStore> = Arc::new(MemoryStore::default());
        let (st, _d) = app(store.clone(), None);
        let view = st.integrations_view();
        let igdb = card(&view, "igdb");
        assert!(!igdb.enabled);
        assert_eq!(igdb.fields.len(), 2);
        assert!(igdb.fields.iter().all(|f| !f.set));
        // No keys: the verdict says so without a request.
        assert_eq!(
            st.test_integration("igdb").unwrap().verdict,
            KeyCheck::Missing
        );
        store.set(CredentialKey::IgdbClientId, "id").unwrap();
        let (st, _d) = app(store.clone(), None);
        assert_eq!(
            st.test_integration("igdb").unwrap().verdict,
            KeyCheck::Missing
        );
        let json = serde_json::to_string(&st.integrations_view()).unwrap();
        assert!(!json.contains("\"id\":\"id\""), "{json}");
    }

    #[test]
    fn forget_clears_every_field_even_when_one_fails() {
        let store = Arc::new(FailOnce {
            inner: MemoryStore::default(),
            failed: AtomicBool::new(false),
        });
        store.set(CredentialKey::ScreenscraperUser, "me").unwrap();
        store
            .set(CredentialKey::ScreenscraperPassword, "pw")
            .unwrap();
        let (st, _d) = app(store.clone(), None);
        assert_eq!(
            st.forget_integration("screenscraper").unwrap_err(),
            IpcError::KeychainDenied
        );
        assert_eq!(
            store.get(CredentialKey::ScreenscraperPassword).unwrap(),
            None,
            "the password was still cleared"
        );
        let view = st.forget_integration("screenscraper").unwrap();
        assert!(card(&view, "screenscraper").fields.iter().all(|f| !f.set));
        for id in ["rawg", "nope", "switch-catalog", "updates"] {
            assert!(
                matches!(st.forget_integration(id), Err(IpcError::BadRequest(_))),
                "{id}"
            );
        }
    }

    #[test]
    fn a_connection_test_becomes_the_cards_health() {
        let server = MockServer::start();
        let store = Arc::new(MemoryStore::default());
        store
            .set(CredentialKey::SteamgriddbApiKey, "sk-SECRET")
            .unwrap();
        let (st, _d) = app(store, Some(&server));
        enable(&st, "steamgriddb");
        server.serve_json(
            &format!("/sgdb{}", search_path("mario")),
            r#"{"success":true,"data":[]}"#,
        );
        let ok = st.test_integration("steamgriddb").unwrap();
        assert_eq!(
            ok,
            TestResult {
                verdict: KeyCheck::Ok,
                quota: None
            }
        );
        assert!(!serde_json::to_string(&ok).unwrap().contains("SECRET"));
        let view = st.integrations_view();
        assert_eq!(card(&view, "steamgriddb").state, State::Connected);
        assert!(card(&view, "steamgriddb").checked_at.is_some());

        server.mock(
            &format!("/sgdb{}", search_path("mario")),
            MockResponse::status(401),
        );
        assert_eq!(
            st.test_integration("steamgriddb").unwrap().verdict,
            KeyCheck::Invalid
        );
        let view = st.integrations_view();
        let sgdb = card(&view, "steamgriddb");
        assert_eq!(sgdb.state, State::Error);
        assert_eq!(sgdb.reason, Some(Reason::Check(KeyCheck::Invalid)));

        // RetroAchievements answers from its profile; without an account
        // nothing is asked (tanda D §7.1).
        assert_eq!(
            st.test_integration("retroachievements").unwrap().verdict,
            KeyCheck::Missing
        );
        for id in ["nope", "switch-catalog", "updates"] {
            assert!(
                matches!(st.test_integration(id), Err(IpcError::BadRequest(_))),
                "{id}"
            );
        }
    }

    #[test]
    fn a_connection_test_with_a_refusing_keychain_says_why_not_missing() {
        // «We could not look» is not «no key»: the test answers with the
        // keychain error (the mock's `?mockKeychain=` does the same), so
        // «Probar conexión» shows what to do instead of «falta la clave».
        let (st, _d) = app(Arc::new(MemoryStore::unavailable()), None);
        enable(&st, "steamgriddb");
        assert_eq!(
            st.test_integration("steamgriddb").unwrap_err(),
            IpcError::KeychainUnavailable
        );
        assert_eq!(
            st.test_source_key("steamgriddb").unwrap_err(),
            IpcError::KeychainUnavailable
        );
        // Nothing was learnt about the key: the card keeps the keychain reason.
        let view = st.integrations_view();
        let sgdb = card(&view, "steamgriddb");
        assert_eq!(
            sgdb.reason,
            Some(Reason::Keychain(KeychainKind::Unavailable))
        );
        assert_eq!(sgdb.checked_at, None);
        // A build without ScreenScraper says so without asking the keychain.
        if DevCredentials::from_build().is_none() {
            assert_eq!(
                st.test_integration("screenscraper").unwrap().verdict,
                KeyCheck::Unavailable
            );
        }
    }

    #[test]
    fn job_troubles_update_the_health() {
        let (st, _d) = app(full_store(), None);
        enable(&st, "steamgriddb");
        enable(&st, "screenscraper");
        let trouble = |source: &str, kind| SourceTrouble {
            source: source.into(),
            kind,
        };
        // MissingKey changes nothing.
        st.note_troubles(
            &[trouble("steamgriddb", TroubleKind::MissingKey)],
            &BTreeSet::new(),
        );
        assert_eq!(
            card(&st.integrations_view(), "steamgriddb").state,
            State::Saved
        );
        // Answered → connected.
        st.note_troubles(&[], &BTreeSet::from(["steamgriddb".to_string()]));
        assert_eq!(
            card(&st.integrations_view(), "steamgriddb").state,
            State::Connected
        );
        // Auth → error/invalid.
        st.note_troubles(
            &[trouble("steamgriddb", TroubleKind::Auth)],
            &BTreeSet::new(),
        );
        let view = st.integrations_view();
        assert_eq!(card(&view, "steamgriddb").state, State::Error);
        assert_eq!(
            card(&view, "steamgriddb").reason,
            Some(Reason::Check(KeyCheck::Invalid))
        );
        // Exhausted → quota (in a build that can use ScreenScraper), with
        // the time it was seen and no made-up numbers.
        st.note_troubles(
            &[trouble("screenscraper", TroubleKind::Exhausted)],
            &BTreeSet::new(),
        );
        let ss = card(&st.integrations_view(), "screenscraper").clone();
        assert!(ss.quota_at.is_some());
        assert_eq!(ss.quota, None);
        if DevCredentials::from_build().is_some() {
            assert_eq!(ss.state, State::Quota);
        }
        // Real numbers when a run reported them.
        let q = SsQuota {
            requests_today: 20000,
            max_requests_per_day: 20000,
            max_threads: 1,
            ..SsQuota::default()
        };
        st.note_ss_quota(q);
        let ss = card(&st.integrations_view(), "screenscraper").clone();
        assert_eq!(ss.quota, Some(q));
        // A source that is not an integration is ignored.
        st.note_troubles(&[trouble("libretro", TroubleKind::Auth)], &BTreeSet::new());
    }

    #[test]
    fn the_quota_state_is_computed_from_the_book() {
        let book = HealthBook {
            exhausted: BTreeMap::from([("screenscraper".to_string(), 100)]),
            ..HealthBook::default()
        };
        let entry = integrations::get("screenscraper").unwrap();
        let presence = Ok(vec![
            (CredentialKey::ScreenscraperUser, true),
            (CredentialKey::ScreenscraperPassword, true),
        ]);
        let mut s = Settings::default();
        for e in &mut s.sources.order {
            e.enabled = true;
        }
        let v = view_of(entry, &s, &presence, &book, 200);
        if entry.built() {
            assert_eq!(v.state, State::Quota);
        } else {
            assert_eq!(v.state, State::Unavailable);
        }
        assert_eq!(v.quota_at, Some(100));
    }

    #[test]
    fn older_numbers_keep_their_own_time_when_a_job_later_saw_the_quota_used_up() {
        // A test at 100 saw 500 of 20 000; a fill at 900 hit «exhausted»
        // with no numbers. The card shows those numbers «seen» at 100, not
        // as if they were read at 900.
        let book = HealthBook {
            quota: Some(SeenQuota {
                quota: SsQuota {
                    requests_today: 500,
                    max_requests_per_day: 20_000,
                    max_threads: 1,
                    ..SsQuota::default()
                },
                at: 100,
            }),
            exhausted: BTreeMap::from([("screenscraper".to_string(), 900)]),
            ..HealthBook::default()
        };
        let entry = integrations::get("screenscraper").unwrap();
        let presence = Ok(vec![
            (CredentialKey::ScreenscraperUser, true),
            (CredentialKey::ScreenscraperPassword, true),
        ]);
        let mut s = Settings::default();
        for e in &mut s.sources.order {
            e.enabled = true;
        }
        let v = view_of(entry, &s, &presence, &book, 1000);
        assert_eq!(v.quota_at, Some(100));
        if entry.built() {
            assert_eq!(v.state, State::Quota);
        }
    }

    #[test]
    fn a_used_up_quota_seen_in_the_same_second_as_the_numbers_wins() {
        // Organise notes the last numbers and then «exhausted» in the same
        // second; the earlier numbers must not hide the used-up quota.
        let numbers = SeenQuota {
            quota: SsQuota {
                requests_today: 19_999,
                max_requests_per_day: 20_000,
                max_threads: 1,
                ..SsQuota::default()
            },
            at: 100,
        };
        assert_eq!(
            merged_quota(Some(numbers), Some(100)),
            Some(used_up_at(100))
        );
        assert_eq!(merged_quota(Some(numbers), Some(99)), Some(numbers));
        assert_eq!(merged_quota(None, Some(7)), Some(used_up_at(7)));
        assert_eq!(merged_quota(Some(numbers), None), Some(numbers));
        assert_eq!(merged_quota(None, None), None);
    }

    #[test]
    fn saving_or_clearing_a_key_drops_the_health_of_its_card_only() {
        let (st, _d) = app(full_store(), None);
        enable(&st, "steamgriddb");
        let both = BTreeSet::from(["steamgriddb".to_string(), "screenscraper".to_string()]);
        st.note_troubles(&[], &both);
        assert_eq!(
            card(&st.integrations_view(), "steamgriddb").state,
            State::Connected
        );
        st.set_credential("steamgriddb-api-key", "sk-NEW").unwrap();
        let view = st.integrations_view();
        assert_eq!(card(&view, "steamgriddb").state, State::Saved);
        assert_eq!(card(&view, "steamgriddb").checked_at, None);
        assert!(
            card(&view, "screenscraper").checked_at.is_some(),
            "another card keeps its health"
        );

        st.note_troubles(
            &[SourceTrouble {
                source: "screenscraper".into(),
                kind: TroubleKind::Exhausted,
            }],
            &BTreeSet::new(),
        );
        st.clear_credential("screenscraper-password").unwrap();
        let ss = card(&st.integrations_view(), "screenscraper").clone();
        assert_eq!((ss.checked_at, ss.quota_at), (None, None));
    }

    #[test]
    fn a_test_answer_older_than_a_save_is_dropped() {
        let (st, _d) = app(full_store(), None);
        enable(&st, "steamgriddb");
        let started = st.key_generation();
        st.set_credential("steamgriddb-api-key", "sk-NEW").unwrap();
        st.record_check("steamgriddb", started, KeyCheck::Invalid, None);
        assert_eq!(
            card(&st.integrations_view(), "steamgriddb").state,
            State::Saved,
            "the old key's verdict does not describe the new one"
        );
        st.record_check("steamgriddb", st.key_generation(), KeyCheck::Ok, None);
        assert_eq!(
            card(&st.integrations_view(), "steamgriddb").state,
            State::Connected
        );
    }

    const DOWN: Seen = Seen::Down { closed: false };

    fn status(st: &AppState, id: &str) -> ServiceState {
        card(&st.integrations_status(), id).status.state
    }

    #[test]
    fn what_a_run_saw_reaches_the_status_of_each_service() {
        let (st, _d) = app(full_store(), None);
        enable(&st, "steamgriddb");
        let _ = st.source_keys();
        assert_eq!(status(&st, "libretro"), ServiceState::Unchecked);
        st.observer().observe(
            &[
                ("libretro", DOWN),
                ("steamgriddb", Seen::Answered),
                (CATALOGUES_ID, Seen::Partial { missing: 1 }),
                ("wikidata", Seen::Offline),
                // Not a service of the list.
                ("embedded", Seen::Answered),
            ],
            Origin::Run,
        );
        assert_eq!(status(&st, "libretro"), ServiceState::Down);
        assert_eq!(status(&st, "steamgriddb"), ServiceState::Ok);
        assert_eq!(status(&st, CATALOGUES_ID), ServiceState::Partial);
        // The connection works: the others answered.
        assert_eq!(status(&st, "wikidata"), ServiceState::Down);
        let view = st.integrations_view();
        assert_eq!(card(&view, "steamgriddb").state, State::Connected);
        assert_eq!(
            card(&view, "libretro").state,
            State::Saved,
            "an outage changes no card, as before"
        );
    }

    #[test]
    fn a_run_that_started_with_an_old_key_says_nothing_of_the_new_one() {
        let (st, _d) = app(full_store(), None);
        enable(&st, "steamgriddb");
        let cfg = st.fill_config();
        st.set_credential("steamgriddb-api-key", "sk-NEW").unwrap();
        let old = cfg.observer.clone().unwrap();
        old.observe(
            &[("steamgriddb", Seen::Refused), ("libretro", DOWN)],
            Origin::Run,
        );
        let _ = st.source_keys();
        assert_eq!(status(&st, "steamgriddb"), ServiceState::Unchecked);
        assert_eq!(
            card(&st.integrations_view(), "steamgriddb").state,
            State::Saved
        );
        assert_eq!(
            status(&st, "libretro"),
            ServiceState::Down,
            "it takes no key"
        );
        let new = st.fill_config().observer.clone().unwrap();
        new.observe(&[("steamgriddb", Seen::Refused)], Origin::Run);
        assert_eq!(status(&st, "steamgriddb"), ServiceState::Refused);
    }

    /// Refuses every read, and counts them.
    #[derive(Default)]
    struct Denies(std::sync::atomic::AtomicUsize);

    impl CredentialStore for Denies {
        fn available(&self) -> bool {
            true
        }
        fn get(&self, _: CredentialKey) -> Result<Option<String>, CredentialError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(CredentialError::Denied)
        }
        fn set(&self, _: CredentialKey, _: &str) -> Result<(), CredentialError> {
            Ok(())
        }
        fn clear(&self, _: CredentialKey) -> Result<(), CredentialError> {
            Ok(())
        }
    }

    #[test]
    fn a_keychain_that_was_refused_is_not_asked_again_by_itself() {
        let store = Arc::new(Denies::default());
        let reads = || store.0.load(Ordering::SeqCst);
        let (st, _d) = app(store.clone(), None);
        enable(&st, "steamgriddb");
        let _ = st.fill_config();
        let once = reads();
        assert!(once > 0);
        let _ = (st.fill_config(), st.sources_info(), st.integrations_view());
        let _ = st.ra_account();
        assert_eq!(reads(), once);
        assert_eq!(status(&st, "steamgriddb"), ServiceState::Keychain);
        // The person asks for it.
        st.retry_keychain();
        let _ = st.integrations_view();
        assert!(reads() > once);
        let again = reads();
        st.set_credential("steamgriddb-api-key", "sk").unwrap();
        let _ = st.fill_config();
        assert!(reads() > again, "a saved key is read");
    }

    #[test]
    fn the_status_bar_never_reads_the_keychain() {
        let store = Arc::new(MemoryStore::default());
        let (st, _d) = app(store.clone(), None);
        enable(&st, "steamgriddb");
        assert_eq!(status(&st, "steamgriddb"), ServiceState::Unchecked);
        let _ = st.catalog_status(None);
        assert_eq!(store.reads(), 0, "«no key» is not said without looking");
        let _ = st.source_keys();
        let read = store.reads();
        assert_eq!(status(&st, "steamgriddb"), ServiceState::NotSetUp);
        assert_eq!(store.reads(), read);
    }

    #[test]
    fn the_screens_are_told_when_something_changes() {
        let (st, _d) = app(full_store(), None);
        let told = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&told);
        st.on_integrations_changed(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }));
        let _ = st.source_keys();
        assert_eq!(told.load(Ordering::SeqCst), 1, "the keys were read");
        let _ = (st.source_keys(), st.integrations_status());
        assert_eq!(told.load(Ordering::SeqCst), 1);
        st.observer().observe(&[("libretro", DOWN)], Origin::Run);
        assert_eq!(told.load(Ordering::SeqCst), 2);
        st.observer().observe(&[("embedded", DOWN)], Origin::Run);
        assert_eq!(told.load(Ordering::SeqCst), 2, "nothing of a service");
    }

    fn libretro_at(server: &MockServer) -> (AppState, tempfile::TempDir) {
        let dir = tempfile::TempDir::new().unwrap();
        let mut base = FillConfig::new(dir.path().join("cache"), dir.path().join("data"));
        base.endpoints.libretro = server.base();
        base.net.retries = 0;
        let st = AppState::new(dir.path().join("config"), base).with_credentials(full_store());
        (st, dir)
    }

    #[test]
    fn checking_libretro_reads_its_root_and_rests_a_minute() {
        use coverly_core::net::testing::apache_listing;
        let server = MockServer::start();
        let (st, _d) = libretro_at(&server);
        server.mock("/", MockResponse::ok(apache_listing("Index of /", &[])));
        let done = st.check_service("libretro").unwrap();
        assert!(done.asked);
        assert_eq!(status(&st, "libretro"), ServiceState::Down);
        server.serve_libretro_root(&["Nintendo - Game Boy Advance"]);
        let before = server.requests().len();
        let done = st.check_service("libretro").unwrap();
        assert!(!done.asked);
        assert!(done.wait.is_some_and(|w| (1..=60).contains(&w)));
        assert_eq!(server.requests().len(), before, "it rests");
        assert_eq!(status(&st, "libretro"), ServiceState::Down);
        // «Probar conexión» in Settings asks at once.
        assert_eq!(
            st.test_integration("libretro").unwrap().verdict,
            KeyCheck::Ok
        );
        assert_eq!(status(&st, "libretro"), ServiceState::Ok);
        for id in ["wikidata", "switch-catalog", CATALOGUES_ID, "nope"] {
            let r = st.check_service(id);
            assert!(matches!(r, Err(IpcError::BadRequest(_))), "{id}");
        }
    }

    #[test]
    fn a_service_that_asked_to_wait_is_not_checked() {
        let server = MockServer::start();
        let (st, _d) = libretro_at(&server);
        let at = now_unix();
        for (seen, wait) in [
            (
                Seen::Limited {
                    until: Some(at + 500),
                },
                400..=500,
            ),
            (Seen::Limited { until: None }, 500..=600),
        ] {
            st.observer().observe(&[("libretro", seen)], Origin::Run);
            let done = st.check_service("libretro").unwrap();
            assert!(!done.asked);
            assert!(done.wait.is_some_and(|w| wait.contains(&w)), "{done:?}");
        }
        assert!(server.requests().is_empty());
        let over = Seen::Limited {
            until: Some(at - 1),
        };
        st.observer().observe(&[("libretro", over)], Origin::Run);
        assert!(st.check_service("libretro").unwrap().asked);
    }

    /// What everyday use sees without a fill: one title search.
    #[test]
    fn a_search_by_title_tells_how_its_service_stands() {
        let server = MockServer::start();
        let store = full_store();
        let (st, _d) = app(store, Some(&server));
        enable(&st, "steamgriddb");
        let cfg = st.fill_config();
        server.mock_prefix("/sgdb", MockResponse::status(401));
        let _ = crate::jobs::with_env(&cfg, |env| {
            let db = coverly_core::systems::SystemDb::builtin();
            let mut settings = cfg.settings.fill_settings();
            settings.sources = vec!["steamgriddb".into()];
            let media = coverly_core::profiles::Media::Cover;
            let _ = env.search_title(db.get("gba").unwrap(), media, "Moss Harbor", &settings);
            Ok(())
        });
        assert_eq!(status(&st, "steamgriddb"), ServiceState::Refused);
    }

    #[test]
    fn help_links_are_the_registry_ones_only() {
        assert_eq!(
            help_url("steamgriddb").unwrap(),
            "https://www.steamgriddb.com/profile/preferences/api"
        );
        assert!(help_url("screenscraper")
            .unwrap()
            .starts_with("https://www.screenscraper.fr/"));
        for id in ["updates", "nope", "https://evil.example"] {
            assert!(matches!(help_url(id), Err(IpcError::BadRequest(_))), "{id}");
        }
    }

    #[test]
    fn log_lines_name_the_integration_and_the_verdict_only() {
        assert_eq!(
            checked_line("steamgriddb", KeyCheck::Invalid),
            "integration checked: steamgriddb -> Invalid"
        );
        assert_eq!(
            forgotten_line("screenscraper"),
            "credentials forgotten: screenscraper"
        );
    }

    #[test]
    fn keychain_errors_map_to_their_kind_without_text() {
        assert_eq!(
            keychain_kind(&CredentialError::Locked),
            KeychainKind::Locked
        );
        assert_eq!(
            keychain_kind(&CredentialError::Denied),
            KeychainKind::Denied
        );
        assert_eq!(
            keychain_kind(&CredentialError::Failed("x".into())),
            KeychainKind::Failed
        );
    }

    fn bare(id: &str, enabled: bool, built: bool, state: State) -> IntegrationView {
        IntegrationView {
            id: id.into(),
            enabled,
            built,
            fields: Vec::new(),
            state,
            reason: None,
            checked_at: None,
            quota: None,
            quota_at: None,
            status: HealthBook::default().status(id, (state, None), None),
        }
    }

    fn notice(id: &str, problem: Problem) -> Notice {
        Notice {
            integration: id.into(),
            problem,
        }
    }

    #[test]
    fn organise_notices_name_only_what_changes_the_plan() {
        let ss = |enabled, built, state| {
            vec![
                bare("screenscraper", enabled, built, state),
                bare("switch-catalog", true, true, State::Saved),
            ]
        };
        // Enabled without an account: the lookup was skipped.
        assert_eq!(
            organize_notices(&ss(true, true, State::NotConfigured), false, false),
            vec![notice("screenscraper", Problem::Missing)]
        );
        // Enabled with a used-up quota.
        assert_eq!(
            organize_notices(&ss(true, true, State::Quota), false, false),
            vec![notice("screenscraper", Problem::Quota)]
        );
        // Disabled, or in a build that cannot use it: nothing to say.
        assert!(organize_notices(&ss(false, true, State::Off), false, false).is_empty());
        assert!(organize_notices(&ss(true, false, State::Unavailable), false, false).is_empty());
        // Working, or the keychain could not be read: no account notice.
        for state in [State::Saved, State::Connected, State::Error] {
            assert!(organize_notices(&ss(true, true, state), false, false).is_empty());
        }
        // An offline plan never asks ScreenScraper, account or not.
        assert!(organize_notices(&ss(true, true, State::NotConfigured), true, false).is_empty());
    }

    #[test]
    fn organise_names_the_switch_catalogue_only_for_a_pile_with_switch_items() {
        let views = |on: bool| {
            vec![
                bare("screenscraper", false, true, State::Off),
                bare(
                    "switch-catalog",
                    on,
                    true,
                    if on { State::Saved } else { State::Off },
                ),
            ]
        };
        assert_eq!(
            organize_notices(&views(false), false, true),
            vec![notice("switch-catalog", Problem::Off)]
        );
        // Offline too: turning it on would read the cached file.
        assert_eq!(
            organize_notices(&views(false), true, true),
            vec![notice("switch-catalog", Problem::Off)]
        );
        assert!(organize_notices(&views(false), false, false).is_empty());
        assert!(organize_notices(&views(true), false, true).is_empty());
    }

    #[test]
    fn organise_notices_follow_the_live_view() {
        let (st, _d) = app(Arc::new(MemoryStore::default()), None);
        enable(&st, "screenscraper");
        let notices = organize_notices(&st.integrations_view(), false, true);
        // The catalogue is off by default and the pile has Switch items.
        assert!(notices.contains(&notice("switch-catalog", Problem::Off)));
        let missing = notice("screenscraper", Problem::Missing);
        assert_eq!(
            notices.contains(&missing),
            DevCredentials::from_build().is_some()
        );
    }
}
