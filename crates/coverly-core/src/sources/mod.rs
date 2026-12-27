//! Art sources (spec §6 `sources/`, ADR-0005): a small trait each source
//! implements, the query it answers and the candidates it returns. M2 ships
//! libretro-thumbnails; ScreenScraper, SteamGridDB and others arrive in M6
//! behind the same trait.

pub mod embedded;
pub mod gametdb;
pub mod library;
pub mod libretro;
pub mod retroachievements;
pub mod screenscraper;
pub mod steamgriddb;
pub mod titledb;

use serde::{Deserialize, Serialize};

use crate::cache::CacheError;
use crate::identify::hash::HashOutcome;
use crate::identify::names::{ParsedName, Region};
use crate::identify::title_ids::TitleIds;
use crate::net::NetError;
use crate::profiles::{BezelRatio, ImageFormat, Media};
use crate::progress::PauseKind;
use crate::systems::System;

/// How a candidate matched the ROM, weakest first (the derived order is
/// the ranking order).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum MatchKind {
    /// Similar title by fuzzy score.
    #[default]
    Fuzzy,
    /// Same normalised title, any region or revision.
    TitleExact,
    /// The ROM file name itself, after the source's sanitising.
    NameExact,
    /// The canonical name from a DAT or the arcade map.
    Canonical,
}

/// Community votes on one image (SteamGridDB).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Votes {
    pub up: u32,
    pub down: u32,
}

impl Votes {
    /// Net votes: up − down.
    pub fn score(self) -> i64 {
        i64::from(self.up) - i64::from(self.down)
    }
}

/// One image a source offers for a ROM and media.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    /// Source id, e.g. `libretro`.
    pub source: String,
    pub media: Media,
    /// File name as the source lists it, without `.png`.
    pub name: String,
    pub url: String,
    /// Mirror tried when `url` fails.
    pub fallback_url: Option<String>,
    /// Regions parsed from `name`.
    pub regions: Vec<Region>,
    pub kind: MatchKind,
    /// Match score, 0–100.
    pub score: u8,
    /// Community votes, when the source has them (SteamGridDB).
    pub votes: Option<Votes>,
    /// How many listings/sources/regions carry the same variant (D9 b, D34).
    pub consensus: u8,
    /// Where it came from inside the source (e.g. `game 5248 · grid 80211`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// A small preview of the image (SteamGridDB `thumb`), same host rules
    /// as `url`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb_url: Option<String>,
    /// The source's style name (SteamGridDB `official`, `blurred`…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// Width and height as the source reports them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<(u32, u32)>,
    /// An animated image (WebP, APNG or GIF): fills never pick one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub animated: bool,
    /// The uploader's display name only (never an account id or avatar).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// Two-letter language of the image (logos).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// The source's id of the image (SteamGridDB asset id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_id: Option<u64>,
}

/// What kind of exact id a game has (art slots spec D10): a SteamGridDB
/// game id, or one of the platform ids its API looks games up by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExtIdKind {
    SteamGridDb,
    Steam,
    Origin,
    Egs,
    Bnet,
    Uplay,
    Flashpoint,
    Eshop,
    /// A ScreenScraper `gameid` (no SteamGridDB platform).
    Screenscraper,
}

impl ExtIdKind {
    /// The SteamGridDB platform name (`/games/{platform}/{id}`); `None`
    /// for a SteamGridDB game id itself and for another site's id.
    pub fn platform(self) -> Option<&'static str> {
        match self {
            ExtIdKind::SteamGridDb | ExtIdKind::Screenscraper => None,
            ExtIdKind::Steam => Some("steam"),
            ExtIdKind::Origin => Some("origin"),
            ExtIdKind::Egs => Some("egs"),
            ExtIdKind::Bnet => Some("bnet"),
            ExtIdKind::Uplay => Some("uplay"),
            ExtIdKind::Flashpoint => Some("flashpoint"),
            ExtIdKind::Eshop => Some("eshop"),
        }
    }
}

/// An exact id of a game in another catalogue.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ExtId {
    pub kind: ExtIdKind,
    pub value: String,
}

/// What a source is asked for: one ROM, one media.
#[derive(Clone, Debug)]
pub struct ArtQuery<'a> {
    pub system: &'a System,
    pub media: Media,
    /// DAT / arcade name, when the ROM was identified.
    pub canonical: Option<&'a str>,
    /// Parsed ROM stem (numbering already stripped).
    pub rom: &'a ParsedName,
    /// Raw stem, for the exact-file-name try.
    pub stem: &'a str,
    /// `false` for `MatchMethod::HashOnly`: never match by name.
    pub by_name: bool,
    /// Whether fuzzy matching may run when nothing exact was found.
    pub fuzzy: bool,
    /// Lowest fuzzy score kept.
    pub min_score: u8,
    /// Most fuzzy candidates kept.
    pub max_candidates: usize,
    /// The ROM's hashes, when it was hashed (ScreenScraper matches by them).
    pub hash: Option<&'a HashOutcome>,
    /// ROM size in bytes (0 = unknown).
    pub size: u64,
    /// ROM file name with extension, no folders.
    pub file_name: &'a str,
    /// The ROM (file or game folder) on disk; `None` when unknown. Only the
    /// embedded source reads it, through the budgeted console readers.
    pub rom_path: Option<&'a std::path::Path>,
    /// Exact ids of the game (D10): a source that knows one of them skips
    /// its name search.
    pub ext_ids: &'a [ExtId],
    /// Serial, title id and content id from the game's own headers (block
    /// 3.1, tanda 2); `None` when nothing was read.
    pub ids: Option<&'a TitleIds>,
    /// Most images per game a source with many per game (SteamGridDB)
    /// keeps: 5 for fills, 50 for the gallery (D22).
    pub max_assets: usize,
    /// Shape of the bezel to look for (`Media::Bezel` only).
    pub bezel: BezelRatio,
}

/// Why a source could not answer.
///
/// `Display` and `Error` are written by hand: thiserror would take the
/// `source` field (the source id) for the underlying error.
#[derive(Debug)]
pub enum SourceError {
    SystemUnavailable {
        source: String,
        system: String,
    },
    /// The source answers, but as if it held nothing: it is down for now.
    /// Says nothing about the system or the game, and is never kept.
    NotResponding {
        source: String,
    },
    Net(NetError),
    Cache(CacheError),
    NotFound(String),
    /// The source refused the key or account (HTTP 401/403), or the key
    /// cannot be sent at all (`status` 0: characters a key cannot have).
    Auth {
        source: String,
        status: u16,
    },
    /// The source needs a key and none is stored.
    MissingKey {
        source: String,
    },
    /// The answer could not be read (not JSON, `success: false`, …).
    BadResponse {
        source: String,
        detail: String,
    },
    /// The source's daily quota is used up (ScreenScraper 430/431).
    Exhausted {
        source: String,
        status: u16,
    },
    /// Closed for now, too busy to serve this account (ScreenScraper 401
    /// and 423): nobody's fault, and it opens again by itself.
    Closed {
        source: String,
        status: u16,
    },
    /// It refuses this version of Coverly, whatever the account
    /// (ScreenScraper 403 and 426): only a newer version can help.
    AppRejected {
        source: String,
        status: u16,
    },
    /// The question was not asked, to keep what is left of a daily limit
    /// for the ones sure to be answered. Says nothing about the game:
    /// never kept as «no art».
    NotAsked {
        source: String,
    },
    /// The job was cancelled or paused while the source waited its turn.
    Stopped,
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SourceError::SystemUnavailable { source, system } => {
                write!(f, "{system} is not available on {source}")
            }
            SourceError::NotResponding { source } => {
                write!(f, "{source} is not responding right now; try again later")
            }
            SourceError::Net(e) => e.fmt(f),
            SourceError::Cache(e) => e.fmt(f),
            SourceError::NotFound(url) => write!(f, "no image at {url}"),
            SourceError::Auth { source, status: 0 } => {
                write!(
                    f,
                    "{source} key is not valid (unexpected characters): check the key"
                )
            }
            SourceError::Auth { source, status } => {
                write!(
                    f,
                    "{source} refused access (HTTP {status}): check the key or account"
                )
            }
            SourceError::MissingKey { source } => write!(f, "{source} needs an API key; skipped"),
            SourceError::BadResponse { source, detail } => {
                write!(f, "{source} sent an unreadable answer: {detail}")
            }
            SourceError::Exhausted { source, status } => {
                write!(
                    f,
                    "{source} daily quota used up (HTTP {status}); skipped for this run"
                )
            }
            SourceError::Closed { source, status } => {
                write!(f, "{source} is closed for now, too busy (HTTP {status})")
            }
            SourceError::AppRejected { source, status } => write!(
                f,
                "{source} does not accept this version of Coverly (HTTP {status}); \
                 the account is not to blame"
            ),
            SourceError::NotAsked { source } => write!(
                f,
                "{source}: not searched, near today's limit of unanswered questions"
            ),
            SourceError::Stopped => f.write_str("stopped"),
        }
    }
}

impl std::error::Error for SourceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        // Transparent like thiserror's `#[error(transparent)]`.
        match self {
            SourceError::Net(e) => e.source(),
            SourceError::Cache(e) => e.source(),
            _ => None,
        }
    }
}

impl SourceError {
    /// Whether the error is about the source itself (its key, account or
    /// daily quota, or this version of Coverly), not this ROM: gathering stops asking that source for
    /// the rest of the run, and the run goes on with the other sources
    /// (never a pause).
    pub fn is_source_wide(&self) -> bool {
        matches!(
            self,
            SourceError::Auth { .. }
                | SourceError::MissingKey { .. }
                | SourceError::Exhausted { .. }
                | SourceError::AppRejected { .. }
        )
    }

    /// The pause this error causes once no other source is left: its source
    /// is out of reach or asked to wait, so that trying later can help.
    pub fn pause_kind(&self) -> Option<PauseKind> {
        match self {
            SourceError::Net(e) => e.pause_kind(),
            SourceError::Closed { .. } => Some(PauseKind::RateLimit),
            _ => None,
        }
    }
}

/// Why a source stopped answering for a run, as data (the warning string
/// says the same to a person; this is what Settings and notices read).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TroubleKind {
    /// No key or account is stored.
    MissingKey,
    /// The key or account was refused.
    Auth,
    /// The daily quota is used up, or so little is left of it that a
    /// question was not asked.
    Exhausted,
    /// The source is down for now; a later run asks it again.
    NotResponding,
    /// This build of Coverly cannot use it.
    NotInBuild,
    /// It asked to slow down (HTTP 429).
    Limited,
    /// It could not be reached, and nobody else answered after it: the
    /// connection, more likely than the source.
    Offline,
    /// It is closed for now, too busy.
    Closed,
    /// It does not accept this version of Coverly.
    AppRejected,
}

/// A source that refused a run or was down, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceTrouble {
    pub source: String,
    pub kind: TroubleKind,
}

impl SourceError {
    /// The trouble an error about the source itself means; `None` for every
    /// other error. All those [`SourceError::is_source_wide`] and
    /// [`SourceError::pause_kind`] accept have one, and so have two that do
    /// not stop the source: an outage, and a question held back (the ones
    /// sure to find their game are still asked). A server error alone has
    /// none: one broken page is not an outage, two in a row are (the gather
    /// counts them).
    pub fn trouble(&self) -> Option<TroubleKind> {
        match self {
            SourceError::MissingKey { .. } => Some(TroubleKind::MissingKey),
            SourceError::Auth { .. } => Some(TroubleKind::Auth),
            SourceError::Exhausted { .. } | SourceError::NotAsked { .. } => {
                Some(TroubleKind::Exhausted)
            }
            SourceError::NotResponding { .. } | SourceError::Net(NetError::Timeout) => {
                Some(TroubleKind::NotResponding)
            }
            SourceError::Closed { .. } => Some(TroubleKind::Closed),
            SourceError::AppRejected { .. } => Some(TroubleKind::AppRejected),
            SourceError::Net(NetError::RateLimited { .. }) => Some(TroubleKind::Limited),
            SourceError::Net(NetError::Offline(_)) => Some(TroubleKind::Offline),
            _ => None,
        }
    }
}

/// What one cheap authenticated request said about a key ("Test key").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeyCheck {
    Ok,
    Invalid,
    Missing,
    Offline,
    RateLimited,
    Unavailable,
}

impl KeyCheck {
    /// The "Test key" answer for the error a check request ended with.
    pub fn of_error(e: &SourceError) -> KeyCheck {
        match e {
            SourceError::Auth { .. } => KeyCheck::Invalid,
            SourceError::MissingKey { .. } => KeyCheck::Missing,
            SourceError::Exhausted { .. }
            | SourceError::Closed { .. }
            | SourceError::Net(NetError::RateLimited { .. }) => KeyCheck::RateLimited,
            SourceError::Net(NetError::Offline(_) | NetError::Timeout) => KeyCheck::Offline,
            _ => KeyCheck::Unavailable,
        }
    }
}

/// Text from the network made safe to show: control and bidi-override
/// characters dropped, trimmed, at most `max_chars`; `None` when empty.
pub fn clean_text(s: &str, max_chars: usize) -> Option<String> {
    let bidi =
        |c: char| ('\u{202A}'..='\u{202E}').contains(&c) || ('\u{2066}'..='\u{2069}').contains(&c);
    let t: String = s.chars().filter(|&c| !c.is_control() && !bidi(c)).collect();
    let t: String = t.trim().chars().take(max_chars).collect();
    let t = t.trim().to_string();
    (!t.is_empty()).then_some(t)
}

impl From<NetError> for SourceError {
    fn from(e: NetError) -> Self {
        SourceError::Net(e)
    }
}

impl From<CacheError> for SourceError {
    fn from(e: CacheError) -> Self {
        SourceError::Cache(e)
    }
}

/// The box and format an image is about to be written in: a source that
/// can serve it that small saves the person's bandwidth and its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FetchHint {
    pub max_size: (u32, u32),
    pub format: ImageFormat,
}

/// An art source. Implementations are shared between worker threads.
pub trait ArtSource: Send + Sync {
    /// Stable id, stored in candidates and the journal.
    fn id(&self) -> &str;
    /// Candidates for `q`, sorted by [`sort_candidates`].
    fn candidates(&self, q: &ArtQuery) -> Result<Vec<Candidate>, SourceError>;
    /// `c` as this source can serve it for `hint`: the same image, smaller,
    /// under a `url` of its own (so a store never mixes two sizes). `None`
    /// when it only serves the original.
    fn at_size(&self, _c: &Candidate, _hint: &FetchHint) -> Option<Candidate> {
        None
    }
    /// Whether the `media` listing of `system` has `name` (case-insensitive).
    fn has_name(&self, system: &System, media: Media, name: &str) -> Result<bool, SourceError>;
    /// The image bytes of `c` (raw; the caller decodes and re-encodes them).
    fn fetch(&self, c: &Candidate) -> Result<Vec<u8>, SourceError>;
    /// [`fetch`](Self::fetch) for a job: a source that waits long between
    /// two requests gives up ([`SourceError::Stopped`]) when `stop` says so.
    fn fetch_unless(
        &self,
        c: &Candidate,
        _stop: &dyn Fn() -> bool,
    ) -> Result<Vec<u8>, SourceError> {
        self.fetch(c)
    }
    /// Its candidates come from this computer (the game's own file, a list
    /// already downloaded) and cost no request: never cached, since they
    /// change with that file or list.
    fn is_local(&self) -> bool {
        false
    }
    /// Whether it has `media` for `system` at all, whatever the game.
    fn offers(&self, _system: &System, _media: Media) -> bool {
        true
    }
    /// Before a run that wants `units`: an error when it cannot answer any
    /// of them now, so the run need not go game by game to find out. Asks
    /// nothing when what it kept is enough; calls `asking` before its first
    /// request.
    fn prepare(&self, _units: &[(&System, Media)], _asking: &dyn Fn()) -> Result<(), SourceError> {
        Ok(())
    }
    /// From here on its server is not asked: the run set it aside. True when
    /// it can still answer from what it keeps; then it goes on being asked.
    fn rest(&self) -> bool {
        false
    }
    /// The end of a [`rest`](Self::rest): its server may be asked again.
    fn wake(&self) {}
    /// Whether it knows its whole server to be down, not only a page of it.
    fn is_down(&self) -> bool {
        false
    }
}

/// Orders candidates: strongest kind, then score, then name (deterministic).
pub fn sort_candidates(c: &mut [Candidate]) {
    c.sort_by(|a, b| {
        b.kind
            .cmp(&a.kind)
            .then(b.score.cmp(&a.score))
            .then_with(|| a.name.cmp(&b.name))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_read_like_the_interface_messages() {
        let e = SourceError::SystemUnavailable {
            source: "libretro".into(),
            system: "Super Nintendo".into(),
        };
        assert_eq!(e.to_string(), "Super Nintendo is not available on libretro");
        assert_eq!(
            SourceError::from(NetError::Timeout).to_string(),
            "timed out"
        );
        assert_eq!(
            SourceError::NotFound("u".into()).to_string(),
            "no image at u"
        );
    }

    #[test]
    fn new_errors_read_well_and_only_key_errors_are_source_wide() {
        let auth = SourceError::Auth {
            source: "steamgriddb".into(),
            status: 401,
        };
        assert_eq!(
            auth.to_string(),
            "steamgriddb refused access (HTTP 401): check the key or account"
        );
        let malformed = SourceError::Auth {
            source: "steamgriddb".into(),
            status: 0,
        };
        assert_eq!(
            malformed.to_string(),
            "steamgriddb key is not valid (unexpected characters): check the key"
        );
        assert!(malformed.is_source_wide());
        let missing = SourceError::MissingKey {
            source: "steamgriddb".into(),
        };
        assert_eq!(missing.to_string(), "steamgriddb needs an API key; skipped");
        let bad = SourceError::BadResponse {
            source: "screenscraper".into(),
            detail: "not JSON".into(),
        };
        assert_eq!(
            bad.to_string(),
            "screenscraper sent an unreadable answer: not JSON"
        );
        let quota = SourceError::Exhausted {
            source: "screenscraper".into(),
            status: 430,
        };
        assert_eq!(
            quota.to_string(),
            "screenscraper daily quota used up (HTTP 430); skipped for this run"
        );
        assert!(auth.is_source_wide() && missing.is_source_wide() && quota.is_source_wide());
        assert!(!bad.is_source_wide());
        assert!(!SourceError::from(NetError::Timeout).is_source_wide());
    }

    #[test]
    fn every_source_wide_error_has_a_trouble_and_no_other_does() {
        let src = || "screenscraper".to_string();
        let cases = [
            (
                SourceError::MissingKey { source: src() },
                Some(TroubleKind::MissingKey),
            ),
            (
                SourceError::Auth {
                    source: src(),
                    status: 403,
                },
                Some(TroubleKind::Auth),
            ),
            (
                SourceError::Exhausted {
                    source: src(),
                    status: 430,
                },
                Some(TroubleKind::Exhausted),
            ),
            (
                SourceError::BadResponse {
                    source: src(),
                    detail: "x".into(),
                },
                None,
            ),
            (
                SourceError::AppRejected {
                    source: src(),
                    status: 426,
                },
                Some(TroubleKind::AppRejected),
            ),
            (SourceError::NotFound("u".into()), None),
        ];
        for (e, want) in cases {
            assert_eq!(e.trouble(), want, "{e}");
            assert_eq!(e.trouble().is_some(), e.is_source_wide(), "{e}");
        }
        // These pass by themselves: a pause, once nobody else is left.
        let limited = NetError::RateLimited {
            host: "h".into(),
            status: 429,
            retry_after: None,
        };
        let closed = SourceError::Closed {
            source: src(),
            status: 423,
        };
        for (e, want) in [
            (limited.into(), TroubleKind::Limited),
            (NetError::Offline("x".into()).into(), TroubleKind::Offline),
            (NetError::Timeout.into(), TroubleKind::NotResponding),
            (closed, TroubleKind::Closed),
        ] {
            assert_eq!(e.trouble(), Some(want), "{e}");
            assert!(e.pause_kind().is_some() && !e.is_source_wide(), "{e}");
        }
        let fault = SourceError::from(NetError::Status {
            status: 500,
            url: "u".into(),
        });
        assert_eq!((fault.trouble(), fault.pause_kind()), (None, None));
        let json = serde_json::to_string(&SourceTrouble {
            source: src(),
            kind: TroubleKind::MissingKey,
        })
        .unwrap();
        assert_eq!(json, r#"{"source":"screenscraper","kind":"missing-key"}"#);
    }

    #[test]
    fn votes_score_is_up_minus_down() {
        assert_eq!(Votes { up: 3, down: 5 }.score(), -2);
        assert_eq!(
            Votes {
                up: u32::MAX,
                down: 0
            }
            .score(),
            i64::from(u32::MAX)
        );
    }

    #[test]
    fn a_candidate_cached_before_m6_still_reads_and_origin_is_omitted_when_empty() {
        let old = r#"{"source":"libretro","media":"cover","name":"Zelda (USA)","url":"https://x/z.png",
            "fallback_url":null,"regions":["usa"],"kind":"canonical","score":100,"votes":null,"consensus":0}"#;
        let c: Candidate = serde_json::from_str(old).unwrap();
        assert_eq!(c.votes, None);
        assert_eq!(c.origin, None);
        assert_eq!(c.thumb_url, None);
        assert_eq!(c.style, None);
        assert_eq!(c.size, None);
        assert!(!c.animated);
        assert_eq!(c.author, None);
        assert_eq!(c.language, None);
        assert_eq!(c.asset_id, None);
        let json = serde_json::to_string(&c).unwrap();
        for absent in [
            "origin",
            "thumb_url",
            "style",
            "size",
            "animated",
            "author",
            "language",
            "asset_id",
        ] {
            assert!(!json.contains(absent), "{absent} in {json}");
        }
        let full = Candidate {
            thumb_url: Some("https://t".into()),
            style: Some("official".into()),
            size: Some((800, 310)),
            animated: true,
            author: Some("someone".into()),
            language: Some("en".into()),
            asset_id: Some(7),
            ..c
        };
        let back: Candidate = serde_json::from_str(&serde_json::to_string(&full).unwrap()).unwrap();
        assert_eq!(back, full);
    }

    #[test]
    fn ext_id_platforms_are_the_api_enum() {
        use ExtIdKind::*;
        assert_eq!(SteamGridDb.platform(), None);
        assert_eq!(Screenscraper.platform(), None);
        let all = [Steam, Origin, Egs, Bnet, Uplay, Flashpoint, Eshop];
        let names: Vec<&str> = all.iter().filter_map(|k| k.platform()).collect();
        assert_eq!(
            names,
            [
                "steam",
                "origin",
                "egs",
                "bnet",
                "uplay",
                "flashpoint",
                "eshop"
            ]
        );
    }

    #[test]
    fn key_check_of_errors() {
        use KeyCheck::*;
        assert_eq!(
            KeyCheck::of_error(&SourceError::Auth {
                source: "s".into(),
                status: 401
            }),
            Invalid
        );
        assert_eq!(
            KeyCheck::of_error(&SourceError::MissingKey { source: "s".into() }),
            Missing
        );
        assert_eq!(KeyCheck::of_error(&NetError::Timeout.into()), Offline);
        assert_eq!(
            KeyCheck::of_error(
                &NetError::RateLimited {
                    host: "h".into(),
                    status: 429,
                    retry_after: None,
                }
                .into()
            ),
            RateLimited
        );
        assert_eq!(
            KeyCheck::of_error(&SourceError::Exhausted {
                source: "s".into(),
                status: 430
            }),
            RateLimited
        );
        assert_eq!(
            KeyCheck::of_error(&SourceError::NotFound("u".into())),
            Unavailable
        );
        assert_eq!(
            serde_json::to_string(&RateLimited).unwrap(),
            "\"rate-limited\""
        );
    }

    #[test]
    fn clean_text_drops_controls_and_bidi_and_caps() {
        assert_eq!(
            clean_text("  Doom\u{202E}\u{0007} ", 200).as_deref(),
            Some("Doom")
        );
        assert_eq!(clean_text("\u{0000}", 200), None);
        assert_eq!(
            clean_text(&"x".repeat(300), 200).unwrap().chars().count(),
            200
        );
    }
}
