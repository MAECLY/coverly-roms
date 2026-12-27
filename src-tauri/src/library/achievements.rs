//! RetroAchievements in the app (tanda D spec §7.1): connecting the
//! account (its ULID and key go to the keychain, never the typed name),
//! the sheet's «Logros» block, «Actualizar logros», «Probar conexión» and
//! the background post-scan hashing pass.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use coverly_core::cache::Cache;
use coverly_core::credentials::{store_secret, CredentialError, CredentialKey, Secret};
use coverly_core::identify::rahash::ra_console;
use coverly_core::jobs::ArtStore;
use coverly_core::library::achievements::{AchRow, RaState as RaGameState};
use coverly_core::library::check::{
    games_of_location, ra_pass, ra_sync, refresh_achievements, CheckScope, RaSyncReport,
    RefreshError,
};
use coverly_core::library::LibraryDb;
use coverly_core::metadata::{GameIdKind, SourceId};
use coverly_core::net::hosts::RETROACHIEVEMENTS_API;
use coverly_core::net::{Http, HttpRequest, Limiter, NetConfig, NetError, PoliteHttp, UreqHttp};
use coverly_core::sources::retroachievements::{
    badge_of_url, badge_url, forget_cached, RaAccount, RaClient, RaError, RaGameDetail, RaGate,
    RaPass, RA_MIN_INTERVAL, RA_NAMESPACES,
};
use coverly_core::sources::KeyCheck;
use coverly_core::volumes::VolumeResolver;
use serde::Serialize;

use crate::error::IpcError;
use crate::integrations::board::Asking;
use crate::jobs::FillConfig;
use crate::state::{now_unix, AppState};

/// The app's RetroAchievements runtime.
pub struct RaRuntime {
    /// Another API base (tests' mock server).
    pub(crate) base: Option<String>,
    /// One request a second, shared by every call of this process.
    limiter: Arc<Limiter>,
    /// The account read for a key generation (`None` inside: no account).
    account: Mutex<Option<(u64, Option<RaAccount>)>>,
    /// The last background pass after a scan.
    pass: Mutex<Option<JoinHandle<()>>>,
    /// Ends when the account changes or goes: a refresh, a pass or a check
    /// started for the one before stores nothing more.
    gate: Arc<RaGate>,
    /// Badge images: another host, a little faster than the API.
    media_limiter: Arc<Limiter>,
    /// Tells the webview that a background pass changed the achievements.
    notify: OnceLock<Arc<dyn Fn() + Send + Sync>>,
}

/// Badge images: at most this many bytes.
const BADGE_MAX_BYTES: u64 = 512 * 1024;
/// Between two badge downloads (two at a time).
const BADGE_MIN_INTERVAL: Duration = Duration::from_millis(100);

/// What a thread needs to ask RetroAchievements as one account.
pub(crate) struct RaNet {
    net: NetConfig,
    base: Option<String>,
    limiter: Arc<Limiter>,
    account: RaAccount,
    pass: RaPass,
    cfg: Arc<FillConfig>,
}

impl RaNet {
    /// [`ra_sync`] over `scope`; stops when `cancel` is set or the
    /// account is no longer this one.
    pub(crate) fn sync(
        &self,
        db: &mut LibraryDb,
        cache: &Cache,
        scope: &CheckScope,
        refresh: bool,
        cancel: &AtomicBool,
    ) -> Option<RaError> {
        let http = PoliteHttp::with_limiter(
            UreqHttp::new(&self.net),
            Arc::clone(&self.limiter),
            &self.net,
        );
        let base = self.base.as_deref().unwrap_or(RETROACHIEVEMENTS_API);
        let http = Asking::new(&http, &self.cfg).with(base, "retroachievements");
        let mut client =
            RaClient::new(&http, cache, Some(&self.account)).with_pass(self.pass.clone());
        if let Some(base) = &self.base {
            client = client.with_base(base.clone());
        }
        let stop = || cancel.load(Ordering::Relaxed);
        match ra_sync(db, &client, scope, refresh, now_unix(), &stop) {
            Ok(RaSyncReport {
                resolved,
                progress,
                error,
            }) => {
                log::info!(
                    "retroachievements: {resolved} games resolved, {progress} with progress"
                );
                if let Some(e) = &error {
                    log::warn!("retroachievements: some answers are missing: {e}");
                }
                error
            }
            Err(e) => {
                log::warn!("retroachievements: answers not stored: {e}");
                None
            }
        }
    }
}

impl Default for RaRuntime {
    fn default() -> Self {
        RaRuntime {
            base: None,
            limiter: Limiter::new(1, RA_MIN_INTERVAL),
            account: Mutex::new(None),
            pass: Mutex::new(None),
            gate: Arc::default(),
            media_limiter: Limiter::new(2, BADGE_MIN_INTERVAL),
            notify: OnceLock::new(),
        }
    }
}

/// What «Guardar y probar» found: the current user name, shown once and
/// never stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RaConnected {
    pub name: String,
}

/// One achievement of the sheet's list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AchievementView {
    pub id: u32,
    pub title: String,
    pub description: String,
    pub points: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub badge_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earned_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earned_hardcore_at: Option<i64>,
}

/// The last achievement the person earned in a game.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LastUnlockView {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub badge_url: Option<String>,
    pub at: i64,
}

/// The sheet's «Logros» block (spec §7.2).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AchievementsView {
    pub account: bool,
    pub enabled: bool,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ra_game_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ra_title: Option<String>,
    /// `hash` or `user` (an id the person set).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points_total: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earned: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earned_hardcore: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points_earned: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points_earned_hardcore: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_unlock: Option<LastUnlockView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compatible: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub achievements: Option<Vec<AchievementView>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress_at: Option<i64>,
    /// The hash is stored: a refresh does not need the file.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hashed: bool,
    /// The game's location is not connected (a refresh needing the file
    /// would be refused).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub offline: bool,
}

/// Whether the person set the RA id of `game` themselves.
fn user_set(db: &LibraryDb, game: &str) -> bool {
    db.ext_ids(game).is_ok_and(|ids| {
        ids.iter().any(|r| {
            r.kind == GameIdKind::Retroachievements
                && r.source == SourceId::User
                && r.value.is_some()
        })
    })
}

/// The view of a stored row and, when known, the game's achievement list.
fn view_of(
    row: Option<&AchRow>,
    detail: Option<&RaGameDetail>,
    account: bool,
    enabled: bool,
    show_badges: bool,
    user: bool,
    known_system: bool,
) -> AchievementsView {
    let badge = |b: &str| show_badges.then(|| badge_url(b)).flatten();
    let mut v = AchievementsView {
        account,
        enabled,
        state: RaGameState::NotHashed.as_str().to_string(),
        ..AchievementsView::default()
    };
    let Some(row) = row else {
        if !known_system {
            v.state = RaGameState::UnknownSystem.as_str().to_string();
        }
        return v;
    };
    let state = row.state.unwrap_or(RaGameState::NotHashed);
    v.state = state.as_str().to_string();
    v.hashed = row.ra_hash.is_some();
    v.ra_game_id = row.ra_game_id;
    v.ra_title = row.ra_title.clone();
    v.source = row.ra_game_id.map(|_| if user { "user" } else { "hash" });
    v.total = row.total;
    v.points_total = row.points_total;
    v.earned = row.earned;
    v.earned_hardcore = row.earned_hardcore;
    v.points_earned = row.points_earned;
    v.points_earned_hardcore = row.points_earned_hardcore;
    v.last_unlock = match (&row.last_unlock_title, row.last_unlock_at) {
        (Some(title), Some(at)) => Some(LastUnlockView {
            title: title.clone(),
            badge_url: row.last_unlock_badge.as_deref().and_then(badge),
            at,
        }),
        _ => None,
    };
    v.compatible = (!row.compatible.is_empty()).then(|| row.compatible.clone());
    v.resolved_at = Some(row.resolved_at);
    v.progress_at = row.progress_at;
    if state == RaGameState::HasAchievements {
        v.achievements = detail.filter(|d| Some(d.id) == row.ra_game_id).map(|d| {
            d.achievements
                .iter()
                .map(|a| AchievementView {
                    id: a.id,
                    title: a.title.clone(),
                    description: a.description.clone(),
                    points: a.points,
                    badge_url: badge(&a.badge),
                    earned_at: a.earned_at,
                    earned_hardcore_at: a.earned_hardcore_at,
                })
                .collect()
        });
    }
    v
}

/// The verdict of «Probar conexión» from what the profile request said.
fn verdict_of(r: Result<(), RaError>) -> KeyCheck {
    match r {
        Ok(()) => KeyCheck::Ok,
        Err(RaError::BadKey) => KeyCheck::Invalid,
        Err(RaError::NoAccount) => KeyCheck::Missing,
        Err(RaError::Offline) => KeyCheck::Offline,
        Err(RaError::RateLimited) => KeyCheck::RateLimited,
        Err(_) => KeyCheck::Unavailable,
    }
}

impl AppState {
    /// Asks RetroAchievements at `base` instead of the real host (tests).
    pub fn with_ra_base(mut self, base: impl Into<String>) -> AppState {
        self.ra.base = Some(base.into());
        self
    }

    /// The connected account (its ULID and key), read from the keychain
    /// once per key generation; `None` without a usable pair.
    pub(crate) fn ra_account(&self) -> Result<Option<RaAccount>, IpcError> {
        let generation = self.key_generation();
        {
            let cached = self.ra.account.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((g, account)) = cached.as_ref() {
                if *g == generation {
                    return Ok(account.clone());
                }
            }
        }
        if let Some(Err(e @ CredentialError::Denied)) = self.known_presence() {
            return Err(e.into());
        }
        let store = self.credentials();
        let ulid = store.get(CredentialKey::RetroachievementsUser)?;
        let key = store.get(CredentialKey::RetroachievementsApiKey)?;
        let account = match (ulid, key) {
            (Some(u), Some(k)) if !u.trim().is_empty() && !k.trim().is_empty() => Some(RaAccount {
                ulid: Secret::new(u.trim()),
                key: Secret::new(k.trim()),
            }),
            _ => None,
        };
        *self.ra.account.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((generation, account.clone()));
        Ok(account)
    }

    fn ra_http(&self) -> PoliteHttp<UreqHttp> {
        let cfg = self.fill_config();
        PoliteHttp::with_limiter(
            UreqHttp::new(&cfg.net),
            Arc::clone(&self.ra.limiter),
            &cfg.net,
        )
    }

    fn ra_client<'a>(
        &self,
        http: &'a dyn Http,
        cache: &'a Cache,
        account: Option<&'a RaAccount>,
    ) -> RaClient<'a> {
        let client = RaClient::new(http, cache, account);
        match &self.ra.base {
            Some(base) => client.with_base(base.clone()),
            None => client,
        }
    }

    /// Whether the RA keys are both stored (presence only, cached).
    fn ra_account_present(&self) -> bool {
        self.key_presence().is_ok_and(|p| {
            [
                CredentialKey::RetroachievementsUser,
                CredentialKey::RetroachievementsApiKey,
            ]
            .iter()
            .all(|k| p.iter().any(|(key, set)| key == k && *set))
        })
    }

    /// «Guardar y probar» (spec T5): asks the profile of `user` with
    /// `key`, then stores the account's ULID and the key; the typed name is
    /// never stored nor logged. Nothing is stored nor lost when the test
    /// fails. Another person's account goes first, then its data, and only
    /// then the new one is stored: at no point can the old one be used
    /// once its data is gone, nor the new one while that data stays.
    pub fn ra_connect(&self, user: &str, key: &str) -> Result<RaConnected, IpcError> {
        if !self.credentials().available() {
            return Err(IpcError::KeychainUnavailable);
        }
        let probe = RaAccount {
            ulid: Secret::new(""),
            key: Secret::new(key.trim()),
        };
        let cache = self.cache()?;
        let http = self.ra_http();
        let profile = self.ra_client(&http, &cache, Some(&probe)).profile(user)?;
        let before = self
            .credentials()
            .get(CredentialKey::RetroachievementsUser)?;
        if before.as_deref().map(str::trim) != Some(profile.ulid.as_str()) {
            // Another person: what is stored is not theirs. Without its
            // ULID the old account is no account.
            self.credentials()
                .clear(CredentialKey::RetroachievementsUser)?;
            self.forget_keys();
            self.forget_health_of(CredentialKey::RetroachievementsUser);
            // Not cleared: no account stays, so the next try clears again.
            self.forget_ra_data()?;
        }
        let stored = store_secret(
            self.credentials(),
            CredentialKey::RetroachievementsApiKey,
            key,
        )
        .and_then(|()| {
            store_secret(
                self.credentials(),
                CredentialKey::RetroachievementsUser,
                &profile.ulid,
            )
        });
        if stored.is_err() {
            // Half an account is no account: both go.
            let _ = self
                .credentials()
                .clear(CredentialKey::RetroachievementsApiKey);
            let _ = self
                .credentials()
                .clear(CredentialKey::RetroachievementsUser);
        }
        self.forget_keys();
        self.forget_health_of(CredentialKey::RetroachievementsUser);
        stored?;
        self.record_check(
            "retroachievements",
            self.key_generation(),
            KeyCheck::Ok,
            None,
        );
        log::info!("retroachievements: account connected");
        Ok(RaConnected { name: profile.user })
    }

    /// «Probar conexión»: the profile of the stored ULID.
    pub(crate) fn check_ra(&self) -> Result<KeyCheck, IpcError> {
        let Some(account) = self.ra_account()? else {
            return Ok(KeyCheck::Missing);
        };
        let cache = self.cache()?;
        let http = self.ra_http();
        let client = self.ra_client(&http, &cache, Some(&account));
        Ok(verdict_of(
            client.profile(account.ulid.expose()).map(|_| ()),
        ))
    }

    /// The sheet's «Logros» block from what the library and the cache
    /// hold: no request.
    pub fn game_achievements(&self, game: &str) -> Result<AchievementsView, IpcError> {
        let db = self.collections_db()?;
        let root = require_game(&db, game)?;
        let settings = self.settings();
        let row = db.achievements(game)?;
        let account = self.ra_account_present();
        let detail = match (&row, account) {
            (Some(r), true) => match (r.ra_game_id, self.ra_account().ok().flatten()) {
                (Some(id), Some(a)) => self.cache().ok().and_then(|c| {
                    c.get_json::<RaGameDetail>(
                        RA_NAMESPACES[3],
                        &format!("{}:{id}", a.ulid.expose()),
                    )
                    .ok()
                    .flatten()
                    .map(|s| s.value)
                }),
                _ => None,
            },
            _ => None,
        };
        let mut view = view_of(
            row.as_ref(),
            detail.as_ref(),
            account,
            settings.sources.achievements.retroachievements,
            settings.sources.achievements.show_badges,
            user_set(&db, game),
            known_system(&db, game),
        );
        view.offline = root_offline(&db, &root, &*self.resolver());
        Ok(view)
    }

    /// «Actualizar logros» (spec §7.1): asks RetroAchievements about one
    /// game. Off or without an account, nothing is asked.
    pub fn refresh_achievements(&self, game: &str) -> Result<AchievementsView, IpcError> {
        let settings = self.settings();
        if !settings.sources.achievements.retroachievements {
            return Err(IpcError::BadRequest("achievements are off".into()));
        }
        // Before the account: one forgotten in between stores nothing.
        let pass = self.ra.gate.pass();
        let account = self.ra_account()?.ok_or(IpcError::NoRaAccount)?;
        let mut db = self.collections_db()?;
        let root = require_game(&db, game)?;
        let cache = self.cache()?;
        let cfg = self.fill_config();
        let http = self.ra_http();
        let base = self.ra.base.as_deref().unwrap_or(RETROACHIEVEMENTS_API);
        let http = Asking::new(&http, &cfg).with(base, "retroachievements");
        let client = self
            .ra_client(&http, &cache, Some(&account))
            .with_pass(pass);
        let resolver = self.resolver();
        let detail = refresh_achievements(&mut db, &cache, &client, &*resolver, game, now_unix())
            .map_err(|e| match e {
            RefreshError::UnknownGame(id) => IpcError::UnknownGame(id),
            RefreshError::LocationOffline(volume) => IpcError::LocationOffline { volume },
            RefreshError::Unreadable(path) => IpcError::FileUnreadable(path),
            RefreshError::Ra(e) => e.into(),
            RefreshError::Db(e) => e.into(),
        })?;
        let row = db.achievements(game)?;
        let mut view = view_of(
            row.as_ref(),
            detail.as_ref(),
            true,
            true,
            settings.sources.achievements.show_badges,
            user_set(&db, game),
            known_system(&db, game),
        );
        view.offline = root_offline(&db, &root, &*resolver);
        Ok(view)
    }

    /// «Olvidar credenciales» of RetroAchievements: the person's progress
    /// and every cached RA answer go too (spec T7). Called once the
    /// credentials are gone: what is under way for them stores nothing more.
    /// Both are tried; the first error comes back, as some data stays.
    pub(crate) fn forget_ra_data(&self) -> Result<(), IpcError> {
        let (progress, answers) = self.ra.gate.forget(|| {
            let progress = self.open_library_db().and_then(|db| match db {
                Some(mut db) => Ok(db.clear_progress().map(|_| ())?),
                None => Ok(()),
            });
            let answers = self.cache().and_then(|cache| {
                forget_cached(&cache)
                    .map(|_| ())
                    .map_err(|e| IpcError::Io(e.to_string()))
            });
            (progress, answers)
        });
        *self.ra.account.lock().unwrap_or_else(|e| e.into_inner()) = None;
        for (what, out) in [("progress", &progress), ("answers", &answers)] {
            if let Err(e) = out {
                log::warn!("retroachievements: {what} not cleared: {e}");
            }
        }
        progress.and(answers)
    }

    /// After a scan of location `root_id` (spec T2): hashes its games in
    /// the background when achievements are on and an account is
    /// connected, then asks for the console lists not cached yet and the
    /// progress of the games found (spec T4).
    pub(crate) fn spawn_ra_pass(&self, root_id: &str) {
        if !self.settings().sources.achievements.retroachievements {
            return;
        }
        let Some(net) = self.ra_net() else {
            return;
        };
        let notify = self.ra.notify.get().cloned();
        let dir = self.library_dir().to_path_buf();
        let cache_file = self.base_dirs().0.join(coverly_core::cache::CACHE_FILE);
        let resolver = self.resolver();
        let root = root_id.to_string();
        let handle = std::thread::spawn(move || {
            let (Ok(Some(mut db)), Ok(cache)) =
                (LibraryDb::open_existing(&dir), Cache::open(&cache_file))
            else {
                return;
            };
            let games = games_of_location(&db, &root).unwrap_or_default();
            match ra_pass(&mut db, &cache, &*resolver, &games, &AtomicBool::new(false)) {
                Ok(n) => log::info!("retroachievements: {n} games hashed after a scan"),
                Err(e) => log::warn!("retroachievements: post-scan pass failed: {e}"),
            }
            net.sync(
                &mut db,
                &cache,
                &CheckScope::Location(root),
                false,
                &AtomicBool::new(false),
            );
            if let Some(notify) = notify {
                notify();
            }
        });
        let previous = self
            .ra
            .pass
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(handle);
        drop(previous);
    }

    /// The connected account ready for a thread; `None` without one.
    pub(crate) fn ra_net(&self) -> Option<RaNet> {
        // Read before the account, so a change in between stops the thread.
        let pass = self.ra.gate.pass();
        let account = self.ra_account().ok().flatten()?;
        let cfg = self.fill_config();
        Some(RaNet {
            net: cfg.net.clone(),
            cfg,
            base: self.ra.base.clone(),
            limiter: Arc::clone(&self.ra.limiter),
            account,
            pass,
        })
    }

    /// What to call when a background pass changed the achievements (the
    /// app sends an event; once, at start).
    pub fn on_achievements_changed(&self, notify: Arc<dyn Fn() + Send + Sync>) {
        let _ = self.ra.notify.set(notify);
    }

    /// The bytes of a badge the sheet shows, from the art cache or
    /// RetroAchievements' image host. The webview never asks that host
    /// itself; only an exact badge URL is taken, and nothing is asked while
    /// achievements or their badges are off or without an account.
    pub fn achievement_badge(&self, url: &str) -> Result<Vec<u8>, IpcError> {
        let a = &self.settings().sources.achievements;
        if !a.retroachievements || !a.show_badges {
            return Err(IpcError::BadRequest("badges are off".into()));
        }
        let badge = badge_of_url(url).ok_or(IpcError::BadRequest("not a badge".into()))?;
        if !self.ra_account_present() {
            return Err(IpcError::NoRaAccount);
        }
        let cfg = self.fill_config();
        let cache = self.cache()?;
        let store = ArtStore::new(&cfg.cache_dir, &cache);
        if let Some(bytes) = store.get(url) {
            return Ok(bytes);
        }
        let from = match &self.ra.base {
            // The tests' mock server.
            Some(base) => format!("{}Badge/{badge}.png", base.trim_end_matches("API/")),
            None => url.to_string(),
        };
        let http = PoliteHttp::with_limiter(
            UreqHttp::new(&cfg.net),
            Arc::clone(&self.ra.media_limiter),
            &cfg.net,
        );
        let resp = http
            .get(&HttpRequest::get(from).max_bytes(BADGE_MAX_BYTES))
            .map_err(|e| match e {
                NetError::Offline(_) | NetError::Timeout => IpcError::Offline,
                NetError::RateLimited { .. } => IpcError::RateLimited,
                other => IpcError::Network(other.to_string()),
            })?;
        if resp.status != 200 || coverly_core::image::probe_dimensions(&resp.body).is_none() {
            return Err(IpcError::Network("not an image".into()));
        }
        // Not kept (a full disk): asked again next time.
        let _ = store.put(url, &resp.body);
        Ok(resp.body)
    }

    /// Waits for the background hashing pass (tests).
    #[doc(hidden)]
    pub fn wait_ra_pass(&self) {
        let handle = self
            .ra
            .pass
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(h) = handle {
            let _ = h.join();
        }
    }
}

/// Whether RetroAchievements has the system of `game` at all.
fn known_system(db: &LibraryDb, game: &str) -> bool {
    db.conn()
        .query_row("SELECT system_id FROM games WHERE id = ?1", [game], |r| {
            r.get::<_, String>(0)
        })
        .is_ok_and(|s| ra_console(&s).is_some())
}

/// The location id of `game`; `unknown-game` unless the library has it.
pub(crate) fn require_game(db: &LibraryDb, game: &str) -> Result<String, IpcError> {
    let root: Vec<String> = db
        .conn()
        .prepare("SELECT root_id FROM games WHERE id = ?1")
        .and_then(|mut st| st.query_map([game], |r| r.get(0))?.collect())
        .map_err(|e| IpcError::Io(e.to_string()))?;
    root.into_iter()
        .next()
        .ok_or_else(|| IpcError::UnknownGame(game.to_string()))
}

/// Whether the location `root` is not connected now.
fn root_offline(db: &LibraryDb, root: &str, resolver: &dyn VolumeResolver) -> bool {
    db.resolve_root(root, resolver)
        .map(|r| r.path.is_none())
        .unwrap_or(true)
}
