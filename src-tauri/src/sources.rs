//! Source availability and "Test key" (M6). Values never leave Rust: the
//! answers are presence flags and a `KeyCheck`.

use coverly_core::credentials::{CredentialKey, DevCredentials};
use coverly_core::integrations;

use coverly_core::net::{key_check_net, PoliteHttp, UreqHttp};
use coverly_core::settings::KNOWN_SOURCES;
use coverly_core::sources::screenscraper::{check_account, AccountCheck, SsConfig};
use coverly_core::sources::{libretro, steamgriddb, KeyCheck};
use serde::Serialize;

use crate::error::IpcError;
use crate::state::AppState;

/// One source as the Sources settings show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SourceInfoView {
    pub id: String,
    /// This build can use it (ScreenScraper needs developer credentials).
    pub built: bool,
    /// Credentials it needs before it can run.
    pub needs: Vec<CredentialKey>,
    /// Built and every needed credential stored.
    pub ready: bool,
}

impl AppState {
    /// Every known source, whether this build has it and whether the
    /// credentials it needs are stored and usable: the same keys a fill
    /// and "Test key" send (presence only, never values).
    pub fn sources_info(&self) -> Vec<SourceInfoView> {
        let keys = self.source_keys();
        let usable = |k: &CredentialKey| match k {
            CredentialKey::SteamgriddbApiKey => keys.steamgriddb.is_some(),
            CredentialKey::ScreenscraperUser | CredentialKey::ScreenscraperPassword => {
                keys.screenscraper_user.is_some()
            }
            CredentialKey::IgdbClientId | CredentialKey::IgdbClientSecret => keys.igdb.is_some(),
            // Not an art source: RetroAchievements has its own account.
            CredentialKey::RetroachievementsUser | CredentialKey::RetroachievementsApiKey => false,
        };
        KNOWN_SOURCES
            .iter()
            .map(|&id| {
                let built = id != "screenscraper" || DevCredentials::from_build().is_some();
                // What it needs comes from the integrations registry (D3).
                let needs: Vec<CredentialKey> = integrations::for_source(id)
                    .map(|e| e.fields.iter().map(|f| f.key).collect())
                    .unwrap_or_default();
                let ready = built && needs.iter().all(usable);
                SourceInfoView {
                    id: id.to_string(),
                    built,
                    needs,
                    ready,
                }
            })
            .collect()
    }

    /// One cheap authenticated request with the stored key ("Test key").
    /// Only the verdict comes back; the key is never returned or logged.
    pub fn test_source_key(&self, source: &str) -> Result<KeyCheck, IpcError> {
        let check = self.check_source(source)?.verdict;
        log::info!("source key checked: {source} -> {check:?}");
        Ok(check)
    }

    /// The connection test of `source` with the stored keys.
    pub(crate) fn check_source(&self, source: &str) -> Result<AccountCheck, IpcError> {
        let cfg = self.fill_config();
        // A keychain that could not be read is not «no key»: say why
        // (spec D6/D16), unless this build cannot use the source anyway.
        let built = source != "screenscraper" || cfg.keys.screenscraper_dev.is_some();
        let keyed = source == "igdb"
            || integrations::for_source(source).is_some_and(|e| !e.fields.is_empty());
        if built && keyed {
            self.key_presence()?;
        }
        let net = key_check_net(&cfg.net);
        let http = PoliteHttp::new(UreqHttp::new(&net), &net);
        let only = |verdict| AccountCheck {
            verdict,
            quota: None,
            spent: false,
        };
        let check = match source {
            "libretro" => only(libretro::check_server(&http, &cfg.endpoints.libretro)),
            "steamgriddb" => only(steamgriddb::check_key(
                &http,
                &cfg.endpoints.steamgriddb,
                cfg.keys.steamgriddb.as_ref(),
            )),
            "screenscraper" => match &cfg.keys.screenscraper_dev {
                None => only(KeyCheck::Unavailable),
                Some(dev) => {
                    let ss = SsConfig {
                        base: cfg.endpoints.screenscraper.clone(),
                        ..SsConfig::default()
                    };
                    check_account(&http, &ss, dev, cfg.keys.screenscraper_user.as_ref())
                }
            },
            // A token request only (tanda B B10), never a game query.
            "igdb" => only(
                match (&cfg.keys.igdb, coverly_core::cache::Cache::in_memory()) {
                    (Some((id, secret)), Ok(cache)) => {
                        coverly_core::metadata::igdb::IgdbSource::with_config(
                            &http,
                            &cache,
                            id.clone(),
                            secret.clone(),
                            self.igdb_config.clone(),
                        )
                        .check()
                    }
                    (None, _) => KeyCheck::Missing,
                    (Some(_), Err(_)) => KeyCheck::Unavailable,
                },
            ),
            _ => {
                return Err(IpcError::BadRequest(
                    "this source has no key to test".into(),
                ))
            }
        };
        Ok(check)
    }
}
