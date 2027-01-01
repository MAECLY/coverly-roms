//! Phase one of a fill (spec §7 steps 3–5, §16.1): pick the ROMs and media
//! to fill, identify each ROM and gather art candidates from every enabled
//! source, in the user's order, merged per ROM and media (D34), into the
//! SQLite cache. A source whose key, account or quota is refused is skipped
//! for the rest of the run with one warning, and so is one that stops
//! answering or asks to slow down. Nothing is downloaded but indexes and
//! DATs; nothing is written to the library. The phase pauses (spec §10)
//! only when no online source is left and trying later can help.

mod run;

pub use run::CATALOGUES_ID;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::art::{ArtState, SystemArt};
use crate::cache::{now_unix, Cache};
use crate::fill::search::Unit;
use crate::identify::dat::DatError;
use crate::identify::names::{self, Region};
use crate::identify::title_ids::TitleIds;
use crate::identify::{IdMethod, Identifier, Identity};
use crate::profiles::{BezelRatio, Media};
use crate::progress::{PauseKind, Phase, ProgressEvent, ProgressSink};
use crate::scan::RomEntry;
use crate::sources::libretro::INDEX_TTL_SECS;
use crate::sources::{sort_candidates, ArtQuery, ArtSource, Candidate, SourceError, SourceTrouble};
use crate::systems::{System, SystemDb};

/// Cache namespace of gathered candidate lists; bumped with the libretro
/// listing namespaces so lists built from older parsed names are not reused,
/// and bumped for M6: votes became `Votes`, `origin` added, consensus counts
/// other sources.
/// Gathered candidate lists (4: candidates carry thumbnails, styles and
/// sizes; art slots spec D24. 5: asked with the ids of the game's headers).
pub const CANDIDATES_NS: &str = "candidates-5";
/// Images listed per source and game in a fill (D22).
pub const DEFAULT_MAX_ASSETS: usize = 5;
/// The usual [`GatherOptions::limited_wait`].
pub const LIMITED_WAIT: Duration = Duration::from_secs(30);
const NS: &str = CANDIDATES_NS;

/// Which ROMs get art: only those missing it, or every one (overwrite).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Scope {
    #[default]
    Missing,
    All,
}

/// What to fill: system folders or ids (empty = all), media and scope.
#[derive(Clone, Debug, Default)]
pub struct TargetFilter {
    pub systems: Vec<String>,
    pub media: Vec<Media>,
    pub scope: Scope,
}

/// One ROM to gather art for, with the media it needs.
#[derive(Clone, Debug)]
pub struct GatherTarget {
    pub system_id: String,
    /// The system folder name as on disk.
    pub folder: String,
    pub system_dir: PathBuf,
    pub rom: RomEntry,
    pub media: Vec<Media>,
    /// The folder numbers its ROMs (`001 Name`): strip before matching.
    pub strip_numbering: bool,
}

/// The ROMs and media of `art` that `filter` selects. Unknown folders and
/// media the profile cannot store are never targets.
pub fn select_targets(art: &[SystemArt], filter: &TargetFilter) -> Vec<GatherTarget> {
    let wanted = |s: &SystemArt| {
        filter.systems.is_empty()
            || filter.systems.iter().any(|f| {
                f.eq_ignore_ascii_case(&s.scan.folder_name)
                    || s.scan
                        .system_id
                        .as_deref()
                        .is_some_and(|id| f.eq_ignore_ascii_case(id))
            })
    };
    let mut out = Vec::new();
    for system in art.iter().filter(|s| wanted(s)) {
        let Some(system_id) = system.scan.system_id.clone() else {
            continue;
        };
        let strip = names::detect_numbering(system.roms.iter().map(|r| r.rom.title_stem()));
        for rom_art in &system.roms {
            let media: Vec<Media> = filter
                .media
                .iter()
                .copied()
                .filter(|m| match rom_art.art.get(m) {
                    Some(ArtState::Missing) => true,
                    Some(ArtState::Present { .. }) => filter.scope == Scope::All,
                    _ => false,
                })
                .collect();
            if media.is_empty() {
                continue;
            }
            out.push(GatherTarget {
                system_id: system_id.clone(),
                folder: system.scan.folder_name.clone(),
                system_dir: system.scan.dir.clone(),
                rom: rom_art.rom.clone(),
                media,
                strip_numbering: strip,
            });
        }
    }
    out
}

/// Candidate gathering settings (spec §9 defaults).
#[derive(Clone, Debug)]
pub struct GatherOptions {
    /// Lowest fuzzy score kept.
    pub min_score: u8,
    /// Whether fuzzy matching may run.
    pub fuzzy: bool,
    /// Most fuzzy candidates per source and media.
    pub max_candidates: usize,
    /// Count in how many listings each variant appears (Popularity, D9 b).
    pub consensus: bool,
    /// Ignore cached candidate lists.
    pub refresh: bool,
    /// Ignore the cached lists of these sources only.
    pub refresh_sources: Vec<String>,
    /// Identify the games. Off when no source can use the answer: reading
    /// and hashing every game would only delay saying so.
    pub identify: bool,
    /// How long a cached candidate list stays fresh.
    pub ttl_secs: i64,
    /// The longest wait, once all is searched, to ask a source that wanted
    /// to go slower once more.
    pub limited_wait: Duration,
    /// Most images per game from sources with many (SteamGridDB, D22).
    pub max_assets: usize,
    /// Shape of the bezels the layout wants.
    pub bezel: BezelRatio,
    /// Exact ids per ROM (absolute path): the user's SteamGridDB game.
    pub ext_ids: std::collections::BTreeMap<std::path::PathBuf, Vec<crate::sources::ExtId>>,
    /// The surest candidate below this is not proposed: a game with nothing
    /// better is not told as found.
    pub least: f32,
    /// To tell, game by game, «there is none» from «not searched».
    pub gaps: Option<GapFacts>,
}

/// What [`GatherOptions::gaps`] needs to say why an image is missing.
#[derive(Clone, Debug, Default)]
pub struct GapFacts {
    pub facts: crate::fill::search::SearchFacts,
    /// The sources that are on and cannot run, and why when it is known.
    pub off: BTreeSet<String>,
    pub troubles: Vec<SourceTrouble>,
}

impl Default for GatherOptions {
    fn default() -> Self {
        GatherOptions {
            min_score: 65,
            fuzzy: true,
            max_candidates: 5,
            consensus: false,
            refresh: false,
            refresh_sources: Vec::new(),
            identify: true,
            ttl_secs: INDEX_TTL_SECS,
            limited_wait: LIMITED_WAIT,
            max_assets: DEFAULT_MAX_ASSETS,
            bezel: BezelRatio::default(),
            ext_ids: std::collections::BTreeMap::new(),
            least: 0.0,
            gaps: None,
        }
    }
}

/// The target of a [`GatherItem`], without the ROM's file metadata.
#[derive(Clone, Debug, Serialize)]
pub struct GatherTargetSummary {
    pub system_id: String,
    pub folder: String,
    pub system_dir: PathBuf,
    pub rel_dir: PathBuf,
    pub path: PathBuf,
    pub stem: String,
    pub media: Vec<Media>,
}

/// One ROM: its identity and the candidates of each media.
#[derive(Clone, Debug, Serialize)]
pub struct GatherItem {
    pub target: GatherTargetSummary,
    pub identity: Identity,
    /// Candidates of every source, sorted strongest first.
    pub candidates: BTreeMap<Media, Vec<Candidate>>,
    /// Why a source could not answer for a media. A media with no
    /// `candidates` entry was not searched to the end (`paused: …`).
    pub errors: BTreeMap<Media, String>,
}

/// Result of [`gather`].
#[derive(Clone, Debug, Default, Serialize)]
pub struct Gathered {
    pub items: Vec<GatherItem>,
    pub warnings: Vec<String>,
    /// Why the phase paused (rate limit, offline); resume by running again.
    pub paused: Option<String>,
    /// The kind of `paused`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pause_kind: Option<PauseKind>,
    pub cancelled: bool,
    /// The sources that refused the run (key, account, quota) or stopped
    /// answering, once each, in the order of `warnings`: the same news as
    /// data. The server of the name catalogues is one ([`CATALOGUES_ID`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub troubles: Vec<SourceTrouble>,
    /// The sources asked this run that answered at least once (an empty
    /// list counts; a list served from the gather cache does not).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub answered: BTreeSet<String>,
    /// What each online source gave a usable answer for, empty or not,
    /// asked now or read from a kept list.
    #[serde(skip)]
    pub searched: BTreeSet<Unit>,
    /// When each online source was asked in this run (Unix seconds); for
    /// one in trouble, when that was seen.
    #[serde(skip)]
    pub asked_at: BTreeMap<String, i64>,
    /// The online sources that gave no answer about one image of one ROM
    /// (absolute path); images everybody answered about are not here.
    #[serde(skip)]
    pub unanswered: BTreeMap<(PathBuf, Media), BTreeSet<String>>,
    /// The sources that are up but gave nothing about this many systems.
    #[serde(skip)]
    pub partial: BTreeMap<String, u32>,
    /// Until when each limited source asked to wait (Unix seconds), if it
    /// said so.
    #[serde(skip)]
    pub waits: BTreeMap<String, i64>,
}

/// Identifies each target and gathers its candidates from `sources`,
/// caching each candidate list. A source that fails is set aside and the
/// others go on. Stops at a cancel, or when no online source is left and
/// trying later can help; the items before it are kept.
#[allow(clippy::too_many_arguments)]
pub fn gather(
    targets: &[GatherTarget],
    systems: &SystemDb,
    sources: &[&dyn ArtSource],
    identifier: &Identifier,
    cache: &Cache,
    opts: &GatherOptions,
    progress: &dyn ProgressSink,
    cancel: &AtomicBool,
) -> Gathered {
    let run = run::Run::new(
        targets, systems, sources, identifier, cache, opts, progress, cancel,
    );
    run.go()
}

/// Merges the candidates every source offered for one ROM and media:
/// drops repeats of one image (same source and URL; the strongest kept),
/// adds cross-source agreement to `consensus` when `consensus` is on
/// (D34: another source with the same title in an overlapping region,
/// each source counted once), and sorts strongest first. `source` and
/// `origin` stay on each candidate.
pub fn merge_candidates(all: &mut Vec<Candidate>, consensus: bool) {
    sort_candidates(all);
    let mut seen = BTreeSet::new();
    all.retain(|c| seen.insert((c.source.clone(), c.url.clone())));
    if consensus {
        let info: Vec<(String, String, Vec<Region>)> = all
            .iter()
            .map(|c| {
                (
                    c.source.clone(),
                    names::parse_name(&c.name, false).key,
                    c.regions.clone(),
                )
            })
            .collect();
        for (i, c) in all.iter_mut().enumerate() {
            let (src, key, regions) = &info[i];
            if key.is_empty() || regions.is_empty() {
                continue;
            }
            let agreeing: BTreeSet<&str> = info
                .iter()
                .filter(|(s, k, r)| s != src && k == key && r.iter().any(|x| regions.contains(x)))
                .map(|(s, _, _)| s.as_str())
                .collect();
            let n = u8::try_from(agreeing.len()).unwrap_or(u8::MAX);
            c.consensus = c.consensus.saturating_add(n);
        }
    }
    sort_candidates(all);
}

/// The candidates of one source for one ROM and media kept from an earlier
/// run, while fresh. A local answer costs a few reads and changes with the
/// file or the list it comes from: never cached.
fn kept_candidates(
    src: &dyn ArtSource,
    system: &System,
    media: Media,
    identity: &Identity,
    t: &GatherTarget,
    cache: &Cache,
    opts: &GatherOptions,
) -> Option<Vec<Candidate>> {
    if src.is_local() || opts.refresh || opts.refresh_sources.iter().any(|s| s == src.id()) {
        return None;
    }
    let key = cache_key(src.id(), system, media, identity, t, opts);
    // An unreadable cached value is a miss.
    let s = cache.get_json::<Vec<Candidate>>(NS, &key).ok()??;
    (now_unix() - s.fetched_at < opts.ttl_secs).then_some(s.value)
}

/// The candidates of one source for one ROM and media, asked now and
/// stored. The flag says whether a server was asked (a source that answers
/// from this computer has none).
fn ask_candidates(
    src: &dyn ArtSource,
    system: &System,
    media: Media,
    identity: &Identity,
    t: &GatherTarget,
    cache: &Cache,
    opts: &GatherOptions,
) -> Result<(Vec<Candidate>, bool), SourceError> {
    let cacheable = !src.is_local();
    let q = ArtQuery {
        system,
        media,
        canonical: identity.canonical.as_deref(),
        rom: &identity.parsed,
        stem: t.rom.title_stem(),
        by_name: identity.method != IdMethod::Unknown || identity.canonical.is_some(),
        fuzzy: opts.fuzzy,
        min_score: opts.min_score,
        max_candidates: opts.max_candidates,
        hash: identity.hash.as_ref(),
        size: t.rom.size,
        file_name: t
            .rom
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&t.rom.stem),
        rom_path: Some(&t.rom.path),
        ext_ids: ext_ids_of(opts, &t.rom.path),
        ids: Some(&identity.ids).filter(|i| !i.is_empty()),
        max_assets: opts.max_assets,
        bezel: opts.bezel,
    };
    let mut found = src.candidates(&q)?;
    let counted = !opts.consensus || add_consensus(src, system, media, &mut found);
    // The cache only saves work: failing to store is not an error. A count
    // made with listings missing would stay low until it expired.
    if cacheable && counted {
        let key = cache_key(src.id(), system, media, identity, t, opts);
        let _ = cache.put_json(NS, &key, &found, None);
    }
    Ok((found, cacheable))
}

/// Every option that changes the candidate list or its fields is part of
/// the key, so a cached run without consensus is never reused by
/// `--strategy popularity`.
fn cache_key(
    src: &str,
    system: &System,
    media: Media,
    identity: &Identity,
    t: &GatherTarget,
    opts: &GatherOptions,
) -> String {
    let (stem, path) = (&t.rom.stem, &t.rom.path);
    // The stem is always part of it: a source also matches the file name
    // itself, so two ROMs with one DAT identity can get different lists.
    let who = match &identity.canonical {
        Some(c) => format!("{c}|{stem}"),
        None => format!("{}|{stem}", identity.parsed.key),
    };
    let pinned: Vec<String> = ext_ids_of(opts, path)
        .iter()
        .map(|e| format!("{:?}={}", e.kind, e.value))
        .collect();
    // Only a bezel's list depends on the layout.
    let shape = match media {
        Media::Bezel => format!("{:?}", opts.bezel),
        _ => String::new(),
    };
    format!(
        "{src}\u{1f}{}\u{1f}{media:?}{shape}\u{1f}{who}\u{1f}{:?}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
        system.id,
        identity.method,
        opts.fuzzy,
        opts.min_score,
        opts.max_candidates,
        opts.consensus,
        opts.max_assets,
        pinned.join(","),
        ids_key(&identity.ids)
    )
}

/// The header ids as part of a cache key; empty without any.
fn ids_key(ids: &TitleIds) -> String {
    let one = |v: &Option<String>| v.clone().unwrap_or_default();
    if ids.is_empty() {
        return String::new();
    }
    format!(
        "{}/{}/{}/{}",
        ids.serials.join("+"),
        one(&ids.title_id),
        one(&ids.content_id),
        one(&ids.stfs_prefix)
    )
}

/// The exact ids `opts` holds for the ROM at `path` (none: empty).
fn ext_ids_of<'a>(opts: &'a GatherOptions, path: &std::path::Path) -> &'a [crate::sources::ExtId] {
    opts.ext_ids.get(path).map_or(&[], Vec::as_slice)
}

/// `consensus` = 1 + the number of the source's other media listings that
/// carry the same variant (D9 part b, measured inside one source in M2).
/// A listing that cannot be read counts as not carrying it. Whether every
/// listing could be read.
fn add_consensus(
    src: &dyn ArtSource,
    system: &System,
    media: Media,
    found: &mut [Candidate],
) -> bool {
    let mut counted = true;
    for c in found.iter_mut() {
        let mut n: u8 = 1;
        for other in Media::LEGACY.into_iter().filter(|&m| m != media) {
            match src.has_name(system, other, &c.name) {
                Ok(true) => n = n.saturating_add(1),
                Ok(false) => {}
                Err(_) => counted = false,
            }
        }
        c.consensus = n;
    }
    counted
}

/// The summary of `t` stored in a [`GatherItem`].
fn summary(t: &GatherTarget) -> GatherTargetSummary {
    GatherTargetSummary {
        system_id: t.system_id.clone(),
        folder: t.folder.clone(),
        system_dir: t.system_dir.clone(),
        rel_dir: t.rom.rel_dir.clone(),
        path: t.rom.path.clone(),
        stem: t.rom.stem.clone(),
        media: t.media.clone(),
    }
}
