//! RetroAchievements in the app (tanda D spec §7.1): connecting the
//! account (its ULID and key go to the keychain, never the typed name),
//! the sheet's «Logros» block, «Actualizar logros», «Probar conexión» and
//! the background post-scan hashing pass.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use coverly_core::cache::Cache;
use coverly_core::credentials::{store_secret, CredentialKey, Secret};
use coverly_core::library::achievements::{AchRow, RaState as RaGameState};
use coverly_core::library::check::{
    games_of_location, ra_pass, refresh_achievements, RefreshError,
};
use coverly_core::library::LibraryDb;
use coverly_core::metadata::{GameIdKind, SourceId};
use coverly_core::net::{Limiter, PoliteHttp, UreqHttp};
use coverly_core::sources::retroachievements::{
    badge_url, forget_cached, RaAccount, RaClient, RaError, RaGameDetail, RA_MIN_INTERVAL,
    RA_NAMESPACES,
};
use coverly_core::sources::KeyCheck;
use coverly_core::volumes::VolumeResolver;
use serde::Serialize;

use crate::error::IpcError;
use crate::state::{now_unix, AppState};

/// The app's RetroAchievements runtime.
pub struct RaRuntime {
    /// Another API base (tests' mock server).
    pub(crate) base: Option<String>,
    /// One request a second, shared by every call of this process.
    limiter: Arc<Limiter>,
    /// The account read for a key generation (`None` inside: no account).
    account: Mutex<Option<(u64, Option<RaAccount>)>>,
    /// The last background hashing pass.
    pass: Mutex<Option<JoinHandle<()>>>,
}

impl Default for RaRuntime {
    fn default() -> Self {
        RaRuntime {
            base: None,
            limiter: Limiter::new(1, RA_MIN_INTERVAL),
            account: Mutex::new(None),
            pass: Mutex::new(None),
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
) -> AchievementsView {
    let badge = |b: &str| show_badges.then(|| badge_url(b)).flatten();
    let mut v = AchievementsView {
        account,
        enabled,
        state: RaGameState::NotHashed.as_str().to_string(),
        ..AchievementsView::default()
    };
    let Some(row) = row else {
        return v;
    };
    let state = row.state.unwrap_or(RaGameState::NotHashed);
    v.state = state.as_str().to_string();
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
        http: &'a PoliteHttp<UreqHttp>,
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
    /// never stored nor logged. Nothing is stored when the test fails.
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
        let account = self.ra_account()?.ok_or(IpcError::NoRaAccount)?;
        let mut db = self.collections_db()?;
        let root = require_game(&db, game)?;
        let cache = self.cache()?;
        let http = self.ra_http();
        let client = self.ra_client(&http, &cache, Some(&account));
        let resolver = self.resolver();
        let detail = refresh_achievements(&mut db, &cache, &client, &*resolver, game, now_unix())
            .map_err(|e| match e {
            RefreshError::UnknownGame(id) => IpcError::UnknownGame(id),
            RefreshError::LocationOffline(volume) => IpcError::LocationOffline { volume },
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
        );
        view.offline = root_offline(&db, &root, &*resolver);
        Ok(view)
    }

    /// «Olvidar credenciales» of RetroAchievements: the person's progress
    /// and every cached RA answer go too (spec T7).
    pub(crate) fn forget_ra_data(&self) {
        if let Ok(Some(mut db)) = self.open_library_db() {
            if let Err(e) = db.clear_progress() {
                log::warn!("retroachievements: progress not cleared: {e}");
            }
        }
        if let Ok(cache) = self.cache() {
            let _ = forget_cached(&cache);
        }
        *self.ra.account.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// After a scan of location `root_id` (spec T2): hashes its games in
    /// the background when achievements are on and an account is
    /// connected. Memoised, never asks RetroAchievements.
    pub(crate) fn spawn_ra_pass(&self, root_id: &str) {
        if !self.settings().sources.achievements.retroachievements {
            return;
        }
        if !matches!(self.ra_account(), Ok(Some(_))) {
            return;
        }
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
        });
        let previous = self
            .ra
            .pass
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(handle);
        drop(previous);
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
