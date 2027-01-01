//! A whole fill behind one door (spec §7 steps 3–9), shared by
//! `coverly fill` and the desktop app: phase one + plan (the dry run),
//! phase two (apply, then prune old journals), the preview of one
//! candidate, "Search by title" and the manual writes of the detail
//! drawer (a local image, a picked candidate, removing art). Every write is
//! journaled, so `undo` reverts it.

pub mod search;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use crate::art::choices::{
    animated_limits, keep_animated, keep_bytes, sniff_animated, ArtChoice, ArtChoices,
    CHOICES_FILE, MAX_ANIMATED_BYTES,
};
use crate::art::{OldFiles, SystemArt};
use crate::cache::Cache;
use crate::credentials::SourceKeys;
use crate::gamelist::{merge_into, rel_slash, GameArt};
use crate::gather::{
    gather, select_targets, GapFacts, GatherOptions, Scope, TargetFilter, CATALOGUES_ID,
    LIMITED_WAIT,
};
use crate::identify::dat::{dat_sources, DatError, DatStatus, DatStore, DATABASE_BASE};
use crate::identify::overrides::{rom_key, Overrides, OVERRIDES_FILE};
use crate::identify::title_ids::read_title_ids;
use crate::identify::{IdMethod, Identifier, IdentifyOptions, MatchMethod};
use crate::image::{process_image, Fit, ImageError, ImageLimits, OutputSpec, ProcessedImage};
use crate::jobs::{apply_plan, ApplyOptions, ArtStore, JobReport};
use crate::library::ext_ids_of::{stored_ext_ids, StoredIds};
use crate::matching::{default_region_order, RegionPref, StrategyKind};
use crate::metadata::gametdb_store::{
    gametdb_db, limiter_for as gametdb_limiter, needs_list, GametdbStore, StoreStatus, LIST_TIMEOUT,
};
use crate::metadata::gametdb_xml::GametdbError;
use crate::metadata::libretro_meta::MetadatStore;
use crate::metadata::source::GameIdKind;
use crate::metadata::wikidata::{has_bridge, WikidataAsk, WikidataConfig, WikidataSource};
use crate::net::{hosts, Http};
use crate::plan::{build_plan, Plan, PlanAction, PlanItem, PlanOptions};
use crate::profiles::{Media, Profile};
use crate::progress::{NoProgress, ProgressEvent, ProgressSink};
use crate::sources::embedded::{self, EmbeddedSource};
use crate::sources::gametdb::{self, GametdbSource};
use crate::sources::libretro::{
    LibretroConfig, LibretroSource, INDEX_TTL_SECS, LIBRETRO_BASE, LIBRETRO_RAW_BASE,
};
use crate::sources::screenscraper::{
    self, ScreenScraperSource, SsConfig, GAME_TTL_SECS, SCREENSCRAPER_BASE,
};
use crate::sources::steamgriddb::{self, SgdbConfig, SteamGridDbSource, STEAMGRIDDB_BASE};
use crate::sources::titledb::{self, TitledbSource};
use crate::sources::{
    sort_candidates, ArtQuery, ArtSource, Candidate, SourceError, SourceTrouble, TroubleKind,
};
use crate::systems::{System, SystemDb};
use crate::write::{
    ensure_within, prune_jobs_at, safe_file_name, OverwritePolicy, RemoveOutcome, WriteError,
    WriteOutcome, Writer, KEEP_ORGANIZE_DAYS,
};

/// Journals (and their backups) kept for undo (spec §9 undo history depth).
pub const KEEP_JOBS: usize = 10;

/// Most candidates a title search returns.
pub const SEARCH_LIMIT: usize = 12;
/// Lowest fuzzy score a title search keeps (lower than a fill's: the user
/// reads the list).
const SEARCH_MIN_SCORE: u8 = 50;
/// Longest title a search accepts, in characters.
const MAX_QUERY_CHARS: usize = 120;

/// Where the sources and DATs live (tests point them at a mock server).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    pub libretro: String,
    pub libretro_raw: String,
    pub database: String,
    pub steamgriddb: String,
    pub screenscraper: String,
    /// GameTDB's lists and its images (block 3.1, tanda 2).
    pub gametdb: String,
    pub gametdb_art: String,
    /// Wikidata's API and its SPARQL endpoint (whole URLs).
    pub wikidata: String,
    pub wikidata_sparql: String,
    pub x360db: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints {
            libretro: LIBRETRO_BASE.to_string(),
            libretro_raw: LIBRETRO_RAW_BASE.to_string(),
            database: DATABASE_BASE.to_string(),
            steamgriddb: STEAMGRIDDB_BASE.to_string(),
            screenscraper: SCREENSCRAPER_BASE.to_string(),
            gametdb: hosts::GAMETDB_BASE.to_string(),
            gametdb_art: hosts::GAMETDB_ART_BASE.to_string(),
            wikidata: hosts::WIKIDATA_API.to_string(),
            wikidata_sparql: hosts::WIKIDATA_SPARQL.to_string(),
            x360db: hosts::X360DB_BASE.to_string(),
        }
    }
}

/// What one fill does (spec §9 defaults; `Settings::fill_settings` builds
/// it from the user's settings).
#[derive(Clone, Debug)]
pub struct FillSettings {
    /// System folders or ids (empty = all).
    pub systems: Vec<String>,
    pub media: Vec<Media>,
    pub scope: Scope,
    pub strategy: StrategyKind,
    pub regions: Vec<RegionPref>,
    pub match_method: MatchMethod,
    /// Ignore cached candidate lists and indexes.
    pub refresh: bool,
    /// Ignore them for these sources only (a repeat asks again the ones
    /// that had a problem).
    pub refresh_sources: Vec<String>,
    /// Only these images, by ROM (absolute path): what an earlier fill left
    /// pending. `None` = everything `scope` and `media` say.
    pub only: Option<BTreeMap<PathBuf, BTreeSet<Media>>>,
    /// Larger ROMs are identified by name.
    pub hash_max_bytes: u64,
    pub arcade_translation: bool,
    pub fuzzy: bool,
    pub auto_threshold: f32,
    pub review_threshold: f32,
    /// Preferred languages (D28).
    pub languages: Vec<String>,
    /// Enabled source ids, preferred first.
    pub sources: Vec<String>,
    /// How long a listing stays fresh.
    pub index_ttl_secs: i64,
    /// Where manual identities are read (D32); `None` = the job data dir.
    /// The app sets its own data dir and the CLI the platform data dir, so
    /// a different job data folder (D27 backup location, `--data-dir`)
    /// never hides manual matches.
    pub overrides_dir: Option<PathBuf>,
    /// What SteamGridDB is asked for (styles, animated, content filters).
    pub sgdb: crate::settings::SgdbSettings,
    /// Most images listed per source and game (5 for fills, 50 for the
    /// gallery, D22).
    pub max_assets: usize,
    /// The library whose uploads and picks without URL are pinned too
    /// (tanda 3.3 §12.2); `None` = only `art-choices.json`.
    pub library_dir: Option<PathBuf>,
    /// Ask Wikidata for the SteamGridDB and Steam ids of the games whose
    /// header holds an id it knows (block 3.1, tanda 2 §5.2).
    pub wikidata: bool,
    /// The Switch catalogue and its images are on: the `titledb` source
    /// may offer them.
    pub switch_images: bool,
    /// How long a GameTDB list may take to come before its games are
    /// planned without it.
    pub list_wait: Duration,
    /// See [`GatherOptions::limited_wait`].
    pub limited_wait: Duration,
}

impl Default for FillSettings {
    fn default() -> Self {
        let plan = PlanOptions::default();
        FillSettings {
            systems: Vec::new(),
            media: vec![Media::Cover],
            scope: Scope::Missing,
            strategy: StrategyKind::RomRegion,
            regions: default_region_order(),
            match_method: MatchMethod::HashThenName,
            refresh: false,
            refresh_sources: Vec::new(),
            only: None,
            hash_max_bytes: crate::identify::hash::DEFAULT_HASH_MAX_BYTES,
            arcade_translation: true,
            fuzzy: true,
            auto_threshold: plan.auto_threshold,
            review_threshold: plan.review_threshold,
            languages: Vec::new(),
            sources: plan.sources,
            index_ttl_secs: INDEX_TTL_SECS,
            overrides_dir: None,
            sgdb: crate::settings::SgdbSettings::default(),
            max_assets: crate::gather::DEFAULT_MAX_ASSETS,
            library_dir: None,
            wikidata: false,
            switch_images: false,
            list_wait: LIST_TIMEOUT,
            limited_wait: LIMITED_WAIT,
        }
    }
}

/// Why a candidate preview or a manual write failed.
#[derive(Debug, thiserror::Error)]
pub enum ArtError {
    #[error("this layout cannot store that media")]
    NoSlot,
    #[error("unknown image source `{0}`")]
    UnknownSource(String),
    #[error("{0}")]
    Source(String),
    #[error("{0}")]
    Paused(String),
    /// The source is down for now, and nothing else was found.
    #[error("{} is not responding right now; try again later", .0)]
    NotResponding(String),
    #[error(transparent)]
    Image(#[from] ImageError),
    #[error(transparent)]
    Write(#[from] WriteError),
    #[error("type a title of 1 to 120 characters")]
    BadQuery,
}

impl From<SourceError> for ArtError {
    fn from(e: SourceError) -> Self {
        match e {
            e if e.pause_kind().is_some() => ArtError::Paused(e.to_string()),
            SourceError::NotResponding { source } => ArtError::NotResponding(source),
            other => ArtError::Source(other.to_string()),
        }
    }
}

/// What a fill needs from its host.
pub struct FillEnv<'a> {
    pub cache: &'a Cache,
    pub http: &'a dyn Http,
    pub endpoints: &'a Endpoints,
    /// Holds the art store (`<cache dir>/art`).
    pub cache_dir: &'a Path,
    /// Holds journals and backups.
    pub data_dir: &'a Path,
    /// The credentials snapshot of this job (read once by the host: the
    /// keychain in the app, the environment in the CLI).
    pub keys: &'a SourceKeys,
}

/// Warning of a plan whose enabled SteamGridDB has no key.
pub const SGDB_NO_KEY_WARNING: &str = "steamgriddb: no API key stored; skipped";
/// Warning of a plan whose enabled ScreenScraper this build cannot use.
pub const SS_UNAVAILABLE_WARNING: &str = "screenscraper: not available in this build; skipped";

/// An enabled source a fill leaves out: what a person reads, and the same
/// as data when Coverly knows the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub warning: String,
    pub trouble: Option<SourceTrouble>,
}

impl Skipped {
    fn of(id: &str) -> Skipped {
        let known = |warning: &str, kind| Skipped {
            warning: warning.to_string(),
            trouble: Some(SourceTrouble {
                source: id.to_string(),
                kind,
            }),
        };
        match id {
            steamgriddb::SOURCE_ID => known(SGDB_NO_KEY_WARNING, TroubleKind::MissingKey),
            screenscraper::SOURCE_ID => known(SS_UNAVAILABLE_WARNING, TroubleKind::NotInBuild),
            other => Skipped {
                warning: format!(
                    "{}: unknown source; skipped",
                    crate::sources::clean_text(other, 40).unwrap_or_default()
                ),
                trouble: None,
            },
        }
    }
}

/// The sources one fill can use: libretro and SteamGridDB always (its
/// images come from the CDN without the key, so a plan made with a key can
/// still be applied or previewed after the key is removed), ScreenScraper
/// only with this build's developer credentials, and the icons inside
/// games (`embedded`, no key and no network) in every build. Only *asking*
/// SteamGridDB for candidates needs the key: [`Sources::enabled`] leaves
/// it out without one.
pub struct Sources<'e> {
    libretro: LibretroSource<'e>,
    embedded: EmbeddedSource,
    steamgriddb: SteamGridDbSource<'e>,
    sgdb_has_key: bool,
    screenscraper: Option<ScreenScraperSource<'e>>,
    gametdb: GametdbSource<'e>,
    titledb: TitledbSource<'e>,
    /// The library's kept art (never asked for candidates).
    library: Option<crate::sources::library::LibraryArtSource>,
}

impl Sources<'_> {
    /// Any source this build has (fetching, previews, apply).
    pub fn by_id(&self, id: &str) -> Option<&dyn ArtSource> {
        match id {
            "libretro" => Some(&self.libretro),
            steamgriddb::SOURCE_ID => Some(&self.steamgriddb),
            screenscraper::SOURCE_ID => self.screenscraper.as_ref().map(|s| s as &dyn ArtSource),
            embedded::ID => Some(&self.embedded),
            gametdb::ID => Some(&self.gametdb),
            titledb::ID => Some(&self.titledb),
            crate::sources::library::LIBRARY_SOURCE_ID => {
                self.library.as_ref().map(|s| s as &dyn ArtSource)
            }
            _ => None,
        }
    }

    /// The sources to *ask* for candidates, in `ids` order (each once), and
    /// the enabled ones that cannot run.
    pub fn enabled(&self, ids: &[String]) -> (Vec<&dyn ArtSource>, Vec<Skipped>) {
        let mut on: Vec<&dyn ArtSource> = Vec::new();
        let mut skipped = Vec::new();
        let mut seen: Vec<&str> = Vec::new();
        for id in ids {
            if seen.contains(&id.as_str()) {
                continue;
            }
            seen.push(id);
            let usable = (id != steamgriddb::SOURCE_ID || self.sgdb_has_key)
                && id != crate::sources::library::LIBRARY_SOURCE_ID;
            match self.by_id(id).filter(|_| usable) {
                Some(s) => on.push(s),
                None => skipped.push(Skipped::of(id)),
            }
        }
        (on, skipped)
    }

    /// Whether the online source `id` has `media` for `system`, also when
    /// it cannot run now (no key, not in this build); `None` for a source
    /// that answers from this computer.
    fn offers_online(&self, id: &str, system: &System, media: Media) -> Option<bool> {
        match id {
            screenscraper::SOURCE_ID => Some(screenscraper::offers(system, media)),
            _ => self
                .by_id(id)
                .filter(|s| !s.is_local())
                .map(|s| s.offers(system, media)),
        }
    }

    /// What `targets` want and who has it, before anybody is asked.
    fn search_facts(
        &self,
        ids: &[String],
        targets: &[crate::gather::GatherTarget],
        systems: &SystemDb,
    ) -> search::SearchFacts {
        let mut out = search::SearchFacts::default();
        for t in targets {
            for &media in &t.media {
                *out.wanted.entry((t.system_id.clone(), media)).or_default() += 1;
            }
        }
        let mut seen = BTreeSet::new();
        for id in ids.iter().filter(|id| seen.insert(id.as_str())) {
            let catalogue = [gametdb::ID, titledb::ID].contains(&id.as_str());
            let known = id == screenscraper::SOURCE_ID
                || self.by_id(id).is_some_and(|s| !s.is_local())
                    && id != crate::sources::library::LIBRARY_SOURCE_ID;
            if known {
                out.online.push(id.clone());
            }
            out.catalogue_on |= catalogue;
            for (system_id, media) in out.wanted.keys() {
                let Some(system) = systems.get(system_id) else {
                    continue;
                };
                if !known
                    && id != crate::sources::library::LIBRARY_SOURCE_ID
                    && self.by_id(id).is_some_and(|s| s.offers(system, *media))
                {
                    out.at_hand.insert((system_id.clone(), *media));
                }
                if known && self.offers_online(id, system, *media) == Some(true) {
                    out.units.insert((id.clone(), system_id.clone(), *media));
                } else if catalogue
                    && !out.catalogues.contains(id)
                    && self.by_id(id).is_some_and(|s| s.offers(system, *media))
                {
                    out.catalogues.push(id.clone());
                }
            }
        }
        out
    }

    /// Every source this build has, in default order.
    pub fn all(&self) -> Vec<&dyn ArtSource> {
        [
            "libretro",
            steamgriddb::SOURCE_ID,
            screenscraper::SOURCE_ID,
            embedded::ID,
            gametdb::ID,
            titledb::ID,
            crate::sources::library::LIBRARY_SOURCE_ID,
        ]
        .iter()
        .filter_map(|id| self.by_id(id))
        .collect()
    }
}

/// The user's source order for `system` (systems batch 3 D21, plan P-5):
/// `embedded` first when the system has `embedded_first` and the user
/// enabled it; otherwise `ids` unchanged. Disabling `embedded` still
/// disables it. Only the plan's ranking uses it: a manual search keeps
/// the user's order.
pub fn source_order(ids: &[String], system: &System) -> Vec<String> {
    if !system.embedded_first || !ids.iter().any(|i| i == embedded::ID) {
        return ids.to_vec();
    }
    std::iter::once(embedded::ID.to_string())
        .chain(ids.iter().filter(|i| *i != embedded::ID).cloned())
        .collect()
}

/// One ROM, for writes outside a plan.
#[derive(Clone, Copy, Debug)]
pub struct RomRef<'a> {
    pub system_id: &'a str,
    /// The system folder name as on disk.
    pub folder: &'a str,
    /// The system folder (where a gamelist lives); empty when unknown.
    pub system_dir: &'a Path,
    /// The ROM path relative to `system_dir`.
    pub rel_path: &'a Path,
    pub stem: &'a str,
}

impl RomRef<'_> {
    /// Its pictures of `media` where an earlier version wrote them
    /// ([`OldFiles::of`]).
    pub fn old_files(&self, root: &Path, profile: &Profile, media: Media) -> Vec<PathBuf> {
        if profile.old_slots.is_empty() || self.system_dir.as_os_str().is_empty() {
            return Vec::new();
        }
        let systems = SystemDb::builtin();
        let Some(system) = systems.get(self.system_id) else {
            return Vec::new();
        };
        let rel_dir = self.rel_path.parent().unwrap_or(Path::new(""));
        let mut places = OldFiles::new(root);
        places.of(profile, self.system_dir, system, rel_dir, self.stem, media)
    }
}

/// A typed title, trimmed; refused when empty, over 120 characters or
/// holding control characters.
pub fn clean_query(q: &str) -> Result<String, ArtError> {
    let t = q.trim();
    if t.is_empty() || t.chars().count() > MAX_QUERY_CHARS || t.chars().any(char::is_control) {
        return Err(ArtError::BadQuery);
    }
    Ok(t.to_string())
}

/// Output and history settings of the drawer's manual writes.
#[derive(Clone, Debug)]
pub struct ManualOptions {
    pub fit: Fit,
    /// The fit of background slots (contain or a 16:9 crop).
    pub background_fit: Fit,
    pub jpeg_quality: u8,
    pub keep_jobs: usize,
    /// Days organise journals are kept beyond `keep_jobs`.
    pub keep_organize_days: u32,
    /// The library location the write lands in (library A.2): undo finds
    /// the journal by it even after the drive's path changed.
    pub tag: crate::write::JournalTag,
    /// The folder of the library that is told where the image came from;
    /// `None` when there is none.
    pub library_dir: Option<PathBuf>,
}

impl Default for ManualOptions {
    fn default() -> Self {
        ManualOptions {
            fit: Fit::Contain,
            background_fit: Fit::Contain,
            jpeg_quality: 90,
            keep_jobs: KEEP_JOBS,
            keep_organize_days: KEEP_ORGANIZE_DAYS,
            tag: Default::default(),
            library_dir: None,
        }
    }
}

fn spec_for(
    profile: &Profile,
    media: Media,
    fit: Fit,
    quality: u8,
) -> Result<OutputSpec, ArtError> {
    let slot = profile.slot(media).ok_or(ArtError::NoSlot)?;
    Ok(OutputSpec::for_slot(slot, fit, quality))
}

/// The output of a new media the layout lacks (D26): PNG in its default
/// box, never stretched.
fn kept_spec(media: Media) -> Option<OutputSpec> {
    (!media.is_legacy()).then(|| OutputSpec {
        format: crate::profiles::ImageFormat::Png,
        max_size: media.default_box(),
        fit: Fit::Contain,
        jpeg_quality: 90,
    })
}

/// Asks each online source of a fill whether it can answer at all
/// ([`ArtSource::prepare`]). False when there is something to ask them and
/// none can, nor is there a list on this computer to look in.
fn any_can_answer(
    facts: &search::SearchFacts,
    sources: &[&dyn ArtSource],
    systems: &SystemDb,
    progress: &dyn ProgressSink,
    cancel: &AtomicBool,
) -> bool {
    let mut able = facts.units.is_empty() || !facts.catalogues.is_empty();
    for source in sources.iter().filter(|s| !s.is_local()) {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return able;
        }
        let units: Vec<(&System, Media)> = facts
            .units
            .iter()
            .filter(|(id, _, _)| id == source.id())
            .filter_map(|(_, system, media)| Some((systems.get(system)?, *media)))
            .collect();
        if units.is_empty() {
            continue;
        }
        let said = Cell::new(false);
        let asking = || {
            said.set(true);
            progress.event(ProgressEvent::Asking {
                source: Some(source.id().to_string()),
            });
        };
        able |= source.prepare(&units, &asking).is_ok();
        if said.get() {
            progress.event(ProgressEvent::Asking { source: None });
        }
    }
    able
}

/// How many lists [`FillEnv::can_answer`] tries before giving up.
const PROBED_LISTS: usize = 4;

/// Whether one of the first lists answered; if none did, why the last.
fn first_answer(
    lists: impl Iterator<Item = Result<(), Option<TroubleKind>>>,
) -> Result<(), Option<TroubleKind>> {
    let mut why = Err(None);
    for answer in lists.take(PROBED_LISTS) {
        why = answer;
        if why.is_ok() {
            break;
        }
    }
    why
}

/// The largest side of a gallery thumbnail, in pixels.
pub const THUMB_MAX: u32 = 512;

/// A library pin as the candidate a plan writes (`library:` URL).
fn library_candidate(
    art: &crate::library::art_store::KeptArt,
    media: Media,
    name: &str,
) -> Option<Candidate> {
    let url = crate::sources::library::library_url(art.sha1.as_deref()?, art.ext.as_deref()?);
    Some(Candidate {
        source: crate::sources::library::LIBRARY_SOURCE_ID.into(),
        media,
        name: name.to_string(),
        url,
        kind: crate::sources::MatchKind::Canonical,
        score: 100,
        style: art.style.clone(),
        size: art.size,
        animated: art.animated,
        author: art.author.clone(),
        asset_id: art.asset_id,
        origin: Some("pinned".into()),
        ..Candidate::default()
    })
}

/// A pinned choice as the candidate a plan writes.
fn pinned_candidate(c: &ArtChoice, media: Media, name: &str) -> Candidate {
    Candidate {
        source: c.source.clone(),
        media,
        name: name.to_string(),
        url: c.url.clone(),
        kind: crate::sources::MatchKind::Canonical,
        score: 100,
        style: c.style.clone(),
        size: c.size,
        animated: c.animated,
        author: c.author.clone(),
        language: c.language.clone(),
        asset_id: c.asset_id,
        origin: Some("pinned".into()),
        ..Candidate::default()
    }
}

impl FillEnv<'_> {
    /// The sources of this job; `refresh` ignores cached listings and
    /// `ttl_secs` is how long a libretro index stays fresh.
    pub fn sources(&self, refresh: bool, ttl_secs: i64) -> Sources<'_> {
        self.sources_with(refresh, ttl_secs, &crate::settings::SgdbSettings::default())
    }

    /// [`FillEnv::sources`] with the SteamGridDB settings (styles,
    /// animated, content filters) of the user (art slots spec D25).
    pub fn sources_with(
        &self,
        refresh: bool,
        ttl_secs: i64,
        sgdb: &crate::settings::SgdbSettings,
    ) -> Sources<'_> {
        self.sources_asking(&|_| refresh, ttl_secs, sgdb)
    }

    /// The sources of a fill: `settings` says which ignore what they kept.
    fn sources_of(&self, settings: &FillSettings) -> Sources<'_> {
        let again = |id: &str| settings.refresh || settings.refresh_sources.iter().any(|s| s == id);
        self.sources_asking(&again, settings.index_ttl_secs, &settings.sgdb)
    }

    fn sources_asking(
        &self,
        refresh: &dyn Fn(&str) -> bool,
        ttl_secs: i64,
        sgdb: &crate::settings::SgdbSettings,
    ) -> Sources<'_> {
        let mut sg = SgdbConfig {
            base: self.endpoints.steamgriddb.clone(),
            ..SgdbConfig::default()
        }
        .with_settings(sgdb);
        if refresh(steamgriddb::SOURCE_ID) {
            sg.search_ttl_secs = 0;
            sg.grids_ttl_secs = 0;
            sg.stable_ttl_secs = 0;
        }
        Sources {
            libretro: self.libretro(refresh("libretro"), ttl_secs),
            embedded: EmbeddedSource,
            steamgriddb: SteamGridDbSource::new(
                self.http,
                self.cache,
                self.keys.steamgriddb.clone(),
                sg,
            ),
            sgdb_has_key: self.keys.steamgriddb.is_some(),
            library: None,
            titledb: TitledbSource::new(self.http, self.data_dir),
            gametdb: GametdbSource::new(
                self.http,
                self.cache_dir,
                gametdb_limiter(&self.endpoints.gametdb_art),
                &self.endpoints.gametdb_art,
                &default_region_order(),
            ),
            screenscraper: self.keys.screenscraper_dev.clone().map(|dev| {
                let cfg = SsConfig {
                    base: self.endpoints.screenscraper.clone(),
                    ttl_secs: if refresh(screenscraper::SOURCE_ID) {
                        0
                    } else {
                        GAME_TTL_SECS
                    },
                    ..SsConfig::default()
                };
                ScreenScraperSource::new(
                    self.http,
                    self.cache,
                    dev,
                    self.keys.screenscraper_user.clone(),
                    cfg,
                )
            }),
        }
    }

    fn libretro(&self, refresh: bool, ttl_secs: i64) -> LibretroSource<'_> {
        let cfg = LibretroConfig {
            base: self.endpoints.libretro.clone(),
            raw_base: self.endpoints.libretro_raw.clone(),
            ttl_secs: if refresh { 0 } else { ttl_secs },
        };
        LibretroSource::new(self.http, self.cache, cfg)
    }

    /// Phase one and the plan of `art` (the dry run). Never writes to the
    /// library. A pause gives a partial plan (`plan.paused`). A cancel
    /// does not mark the plan: the items not gathered yet are just missing
    /// (a cancel before the start gives an empty plan), so the caller tells
    /// a cancel apart by its own `cancel` flag.
    #[allow(clippy::too_many_arguments)]
    pub fn plan(
        &self,
        root: &Path,
        profile: &Profile,
        systems: &SystemDb,
        art: &[SystemArt],
        settings: &FillSettings,
        progress: &dyn ProgressSink,
        cancel: &AtomicBool,
    ) -> Plan {
        let mut targets = select_targets(
            art,
            &TargetFilter {
                systems: settings.systems.clone(),
                media: settings.media.clone(),
                scope: settings.scope,
            },
        );
        if let Some(only) = &settings.only {
            for t in &mut targets {
                let wanted = only.get(&t.rom.path);
                t.media.retain(|m| wanted.is_some_and(|w| w.contains(m)));
            }
            targets.retain(|t| !t.media.is_empty());
        }
        let dats = DatStore::new(self.http, self.cache, self.endpoints.database.clone());
        let overrides_dir = settings.overrides_dir.as_deref().unwrap_or(self.data_dir);
        let overrides = Overrides::read(&overrides_dir.join(OVERRIDES_FILE));
        let identifier = Identifier::new(
            self.cache,
            &dats,
            IdentifyOptions {
                method: settings.match_method,
                hash_max_bytes: settings.hash_max_bytes,
                arcade_translation: settings.arcade_translation,
            },
        )
        .with_overrides(&overrides);
        let serials = MetadatStore::new(self.http, self.cache, self.endpoints.database.clone());
        let choices = ArtChoices::read(&overrides_dir.join(CHOICES_FILE));
        let mut all = self.sources_of(settings);
        all.steamgriddb.set_languages(&settings.languages);
        all.gametdb.set_regions(&settings.regions);
        all.titledb.set_on(settings.switch_images);
        let (sources, skipped) = all.enabled(&settings.sources);
        // Only ScreenScraper takes the serial of a cartridge.
        let identifier = if sources.iter().any(|s| s.id() == screenscraper::SOURCE_ID) {
            identifier.with_serials(&serials)
        } else {
            identifier
        };
        // First of all: who can answer. When nobody can, the search is over.
        let mut facts = all.search_facts(&settings.sources, &targets, systems);
        let identify = any_can_answer(&facts, &sources, systems, progress, cancel);
        let lists = self.gametdb_lists(&targets, systems, settings, cancel);
        // Exact ids skip the title search: the user's SteamGridDB game (D8)
        // first, then what the library keeps for the game.
        let stored = settings
            .library_dir
            .as_deref()
            .map(|dir| stored_ext_ids(dir, root, &crate::volumes::OsVolumeResolver))
            .unwrap_or_default();
        let (bridged, bridge_warning) = self.bridge(&targets, systems, settings, &stored, cancel);
        let ext_ids = targets
            .iter()
            .filter_map(|t| {
                let picked = choices.get(&t.rom.path).and_then(|c| c.sgdb_game.as_ref());
                let mut ids: Vec<crate::sources::ExtId> = picked
                    .map(|g| crate::sources::ExtId {
                        kind: crate::sources::ExtIdKind::SteamGridDb,
                        value: g.id.to_string(),
                    })
                    .into_iter()
                    .collect();
                let kept = stored.get(&rom_key(&t.rom.path));
                for more in [kept, bridged.get(&t.rom.path)].into_iter().flatten() {
                    for id in more.art_ids() {
                        if !ids.iter().any(|i| i.kind == id.kind) {
                            ids.push(id);
                        }
                    }
                }
                (!ids.is_empty()).then(|| (t.rom.path.clone(), ids))
            })
            .collect();
        let (said, known): (Vec<String>, Vec<Option<SourceTrouble>>) =
            skipped.into_iter().map(|s| (s.warning, s.trouble)).unzip();
        let known: Vec<SourceTrouble> = known.into_iter().flatten().collect();
        let mut off: BTreeSet<String> = facts.online.iter().cloned().collect();
        for s in &sources {
            off.remove(s.id());
        }
        let gopts = GatherOptions {
            least: settings.review_threshold,
            gaps: Some(GapFacts {
                facts: facts.clone(),
                off: off.clone(),
                troubles: known.clone(),
            }),
            consensus: settings.strategy == StrategyKind::Popularity,
            refresh: settings.refresh,
            refresh_sources: settings.refresh_sources.clone(),
            identify,
            fuzzy: settings.fuzzy,
            ttl_secs: settings.index_ttl_secs,
            ext_ids,
            limited_wait: settings.limited_wait,
            max_assets: settings.max_assets.max(1),
            bezel: profile
                .slot(Media::Bezel)
                .and_then(|s| s.bezel_ratio)
                .unwrap_or_default(),
            ..GatherOptions::default()
        };
        let gathered = gather(
            &targets,
            systems,
            &sources,
            &identifier,
            self.cache,
            &gopts,
            progress,
            cancel,
        );
        let mut plan = build_plan(
            root,
            profile,
            systems,
            &gathered,
            &PlanOptions {
                strategy: settings.strategy,
                regions: settings.regions.clone(),
                sources: settings.sources.clone(),
                auto_threshold: settings.auto_threshold,
                review_threshold: settings.review_threshold,
                languages: settings.languages.clone(),
                ..PlanOptions::default()
            },
        );
        facts.searched = gathered.searched;
        facts.asked_at = gathered.asked_at;
        facts.partial = gathered.partial;
        facts.waits = gathered.waits;
        plan.search = facts;
        plan.troubles.splice(0..0, known);
        plan.explain_gaps(&gathered.unanswered, &off);
        plan.warnings
            .splice(0..0, said.into_iter().chain(lists).chain(bridge_warning));
        // The library's uploads and picks without URL (§12.2): a slot the
        // JSON does not pin, or pins with an older choice.
        let library = settings.library_dir.as_deref().map(|dir| {
            crate::library::pins::LibraryPins::load(dir, root, &crate::volumes::OsVolumeResolver)
        });
        let library = library.filter(|l| !l.is_empty());
        if !choices.is_empty() || library.is_some() {
            plan.apply_pins(|rom, media| {
                let stem = rom.file_stem().map(|s| s.to_string_lossy().into_owned());
                let stem = stem.unwrap_or_default();
                let json = choices.slot(rom, media);
                let kept = library.as_ref().and_then(|l| l.pin(rom, media));
                match (json, kept) {
                    (Some(j), Some(k)) if k.chosen_at.unwrap_or_default() > j.chosen_at => {
                        library_candidate(k, media, &stem)
                    }
                    (Some(j), _) => Some(pinned_candidate(j, media, &stem)),
                    (None, Some(k)) => library_candidate(k, media, &stem),
                    (None, None) => None,
                }
            });
        }
        // Also where the job notes the origin of what it writes.
        plan.library_dir = settings.library_dir.clone();
        progress.event(ProgressEvent::Settled(plan.tally()));
        plan
    }

    /// Asks source `id` now, whatever is kept of it, whether it can answer
    /// about any of `units` (system id, kind of image). The name catalogues
    /// ([`CATALOGUES_ID`]) are asked for those of these systems, and keep
    /// what they give. If not, why, when that is known.
    pub fn can_answer(
        &self,
        settings: &FillSettings,
        id: &str,
        units: &BTreeSet<(String, Media)>,
        systems: &SystemDb,
    ) -> Result<(), Option<TroubleKind>> {
        if id == CATALOGUES_ID {
            let dats = DatStore::new(self.http, self.cache, self.endpoints.database.clone());
            let wanted: BTreeSet<String> = units
                .iter()
                .filter_map(|(system, _)| systems.get(system))
                .flat_map(dat_sources)
                .collect();
            return first_answer(wanted.iter().map(|d| match dats.ensure(d) {
                Ok(DatStatus::Ready | DatStatus::Missing) => Ok(()),
                Ok(DatStatus::Stale) => Err(None),
                Err(DatError::Net(e)) => Err(SourceError::Net(e).trouble()),
                Err(_) => Err(None),
            }));
        }
        let sources = self.sources_of(&FillSettings {
            refresh_sources: vec![id.to_string()],
            ..settings.clone()
        });
        let units: Vec<(&System, Media)> = units
            .iter()
            .filter_map(|(system, media)| Some((systems.get(system)?, *media)))
            .collect();
        let Some(source) = sources.by_id(id) else {
            return Err(Some(TroubleKind::NotInBuild));
        };
        // A server can be half back, its first page alone: the lists these
        // images need must answer too, one of them at least.
        let answers = |(system, media): &(&System, Media)| match source.has_name(system, *media, "")
        {
            Ok(_) | Err(SourceError::SystemUnavailable { .. }) => Ok(()),
            Err(e) => Err(e.trouble()),
        };
        source.prepare(&units, &|| {}).map_err(|e| e.trouble())?;
        first_answer(units.iter().map(answers))
    }

    /// Downloads the GameTDB lists these targets cannot do without: those
    /// that complete a four-character code into the one its images are
    /// filed under. A warning for each that is not here and did not come.
    fn gametdb_lists(
        &self,
        targets: &[crate::gather::GatherTarget],
        systems: &SystemDb,
        settings: &FillSettings,
        cancel: &AtomicBool,
    ) -> Vec<String> {
        let stop = || cancel.load(std::sync::atomic::Ordering::Relaxed);
        if !settings.sources.iter().any(|s| s == gametdb::ID) {
            return Vec::new();
        }
        let mut wanted: BTreeMap<&'static str, &System> = BTreeMap::new();
        for t in targets {
            if stop() {
                return Vec::new();
            }
            let Some(list) = gametdb_db(&t.system_id).filter(|l| !wanted.contains_key(l)) else {
                continue;
            };
            let has_images = t
                .media
                .iter()
                .any(|m| gametdb::has_images(&t.system_id, *m));
            let Some(system) = systems.get(&t.system_id).filter(|_| has_images) else {
                continue;
            };
            let ids = read_title_ids(&t.rom.path, system, self.cache);
            if needs_list(&t.system_id, &ids) {
                wanted.insert(list, system);
            }
        }
        if wanted.is_empty() {
            return Vec::new();
        }
        let missing = |system: &System, why: String| {
            format!(
                "gametdb: no list for {}, so some of its games were not searched: {why}. \
                 `coverly catalog gametdb update` downloads it",
                system.name
            )
        };
        let store = match GametdbStore::open(self.cache_dir, &self.endpoints.gametdb) {
            Ok(s) => s,
            Err(e) => return wanted.values().map(|s| missing(s, e.to_string())).collect(),
        };
        let mut warnings = Vec::new();
        for (list, system) in wanted {
            let now = crate::time::now_unix();
            let why = match store.ensure_unless(
                self.http,
                &system.id,
                now,
                false,
                settings.list_wait,
                &stop,
            ) {
                Err(GametdbError::Stopped) if stop() => break,
                Err(GametdbError::Stopped) => "GameTDB was busy with another request".into(),
                Err(e) => e.to_string(),
                Ok(StoreStatus::Waiting) => "the last download failed a moment ago".into(),
                Ok(_) => continue,
            };
            // An older list still serves.
            let here = store
                .status()
                .is_ok_and(|all| all.iter().any(|l| l.db == list));
            if !here {
                warnings.push(missing(system, why));
            }
        }
        warnings
    }

    /// The ids Wikidata gives for the targets that have none yet, and a
    /// warning when it could not be asked. Never stops a plan: without
    /// its answer a game is searched by title, as before.
    fn bridge(
        &self,
        targets: &[crate::gather::GatherTarget],
        systems: &SystemDb,
        settings: &FillSettings,
        stored: &BTreeMap<String, StoredIds>,
        cancel: &AtomicBool,
    ) -> (BTreeMap<PathBuf, StoredIds>, Option<String>) {
        let mut out = BTreeMap::new();
        // Only SteamGridDB takes these ids.
        let useful = settings.sources.iter().any(|s| s == steamgriddb::SOURCE_ID)
            && self.keys.steamgriddb.is_some();
        if !settings.wikidata || !useful {
            return (out, None);
        }
        let mut asks: Vec<(&Path, WikidataAsk)> = Vec::new();
        for t in targets.iter().filter(|t| has_bridge(&t.system_id)) {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return (out, None);
            }
            let known = stored.get(&rom_key(&t.rom.path));
            let settled = known.is_some_and(|s| {
                s.blocked.contains(&GameIdKind::Steamgriddb)
                    || s.blocked.contains(&GameIdKind::Wikidata)
                    || s.ids.iter().any(|(k, _)| *k == GameIdKind::Steamgriddb)
            });
            let Some(system) = systems.get(&t.system_id).filter(|_| !settled) else {
                continue;
            };
            let ids = read_title_ids(&t.rom.path, system, self.cache);
            if let Some(ask) = WikidataAsk::of(&t.system_id, &ids) {
                asks.push((&t.rom.path, ask));
            }
        }
        if asks.is_empty() {
            return (out, None);
        }
        let mut cfg = WikidataConfig {
            api: self.endpoints.wikidata.clone(),
            sparql: self.endpoints.wikidata_sparql.clone(),
            ..WikidataConfig::default()
        };
        if settings.refresh {
            cfg.ttl_secs = 0;
        }
        let questions: Vec<WikidataAsk> = asks.iter().map(|(_, a)| a.clone()).collect();
        let found = WikidataSource::new(self.http, self.cache, cfg).find_many(&questions);
        for (path, ask) in asks {
            if let Some(g) = found.games.get(&ask.id) {
                let ids = StoredIds {
                    ids: g.ids.clone(),
                    // «No id» of the person's own holds here too.
                    blocked: stored
                        .get(&rom_key(path))
                        .map(|s| s.blocked.clone())
                        .unwrap_or_default(),
                };
                out.insert(path.to_path_buf(), ids);
            }
        }
        let warning = found.failed.map(|e| {
            format!("wikidata: {e}; the games it had not answered yet are searched by title")
        });
        (out, warning)
    }

    /// Phase two: applies `plan`, then keeps the newest `opts.keep_jobs`
    /// journals and trims the art store to `opts.cache_max_bytes`.
    /// A cancel is `report.cancelled` (never `paused`; the items left are
    /// `not-attempted`).
    /// The source never refreshes here: images are fetched by the URL the
    /// plan picked, and the index TTL (what `refresh` changes) only matters
    /// when listing candidates in [`FillEnv::plan`].
    pub fn apply(
        &self,
        plan: &Plan,
        profile: &Profile,
        opts: &ApplyOptions,
        progress: &dyn ProgressSink,
        cancel: &AtomicBool,
    ) -> Result<JobReport, WriteError> {
        let mut all = self.sources(false, INDEX_TTL_SECS);
        all.library = plan
            .library_dir
            .clone()
            .map(crate::sources::library::LibraryArtSource::new);
        let sources = all.all();
        let store = ArtStore::new(self.cache_dir, self.cache);
        let report = apply_plan(
            plan,
            profile,
            &sources,
            &store,
            self.data_dir,
            opts,
            progress,
            cancel,
        )?;
        // Pruning and trimming only free space: failing is not an error.
        let _ = prune_jobs_at(
            self.data_dir,
            opts.keep_jobs.max(1),
            opts.keep_organize_days,
            SystemTime::now(),
        );
        if let Some(max) = opts.cache_max_bytes {
            let _ = crate::jobs::trim_art_store(self.cache_dir, max);
        }
        if let Some(dir) = &plan.library_dir {
            // A note about what was written: failing is not an error, but
            // it is said, or nobody would know why the note is missing.
            let written = report.written.len();
            match crate::library::art_origins::record(
                dir,
                &plan.root,
                &report.written,
                &crate::volumes::OsVolumeResolver,
            ) {
                Err(e) => log::warn!("origin of {written} images not recorded: {e}"),
                Ok(kept) if kept < written => {
                    log::info!("origin of {kept} of {written} images recorded");
                }
                Ok(_) => {}
            }
        }
        Ok(report)
    }

    /// "Search by title" (M4-05): candidates of every enabled source for a
    /// typed title, best first, at most [`SEARCH_LIMIT`]. The title is
    /// untrusted: see [`clean_query`].
    pub fn search_title(
        &self,
        system: &System,
        media: Media,
        query: &str,
        settings: &FillSettings,
    ) -> Result<Vec<Candidate>, ArtError> {
        let q = clean_query(query)?;
        let mut all = self.sources_of(settings);
        all.steamgriddb.set_languages(&settings.languages);
        all.gametdb.set_regions(&settings.regions);
        all.titledb.set_on(settings.switch_images);
        let (sources, _) = all.enabled(&settings.sources);
        if sources.is_empty() {
            return Ok(Vec::new());
        }
        let parsed = crate::identify::names::parse_name(&q, false);
        let query = ArtQuery {
            system,
            media,
            canonical: None,
            rom: &parsed,
            stem: &q,
            by_name: true,
            fuzzy: true,
            min_score: SEARCH_MIN_SCORE,
            max_candidates: SEARCH_LIMIT,
            hash: None,
            size: 0,
            file_name: &q,
            rom_path: None,
            ext_ids: &[],
            ids: None,
            max_assets: 5,
            bezel: Default::default(),
        };
        let mut found = Vec::new();
        let mut down = None;
        for source in &sources {
            match source.candidates(&query) {
                Ok(c) => found.extend(c),
                Err(e) if e.pause_kind().is_some() => return Err(ArtError::Paused(e.to_string())),
                Err(SourceError::NotResponding { source }) => down = Some(source),
                // A refused key, a bad answer or a missing listing only
                // loses that source's candidates.
                Err(_) => {}
            }
        }
        if let (true, Some(source)) = (found.is_empty(), down) {
            return Err(ArtError::NotResponding(source));
        }
        sort_candidates(&mut found);
        let mut seen = std::collections::BTreeSet::new();
        found.retain(|c| seen.insert((c.source.clone(), c.url.clone())));
        found.truncate(SEARCH_LIMIT);
        Ok(found)
    }

    /// Writes candidate `c` as the `media` art of `rom` at `target` (the
    /// ROM's own target: never renamed), replacing existing art with a
    /// backup, in a journaled job of its own (discarded when nothing
    /// changed).
    #[allow(clippy::too_many_arguments)]
    pub fn apply_candidate(
        &self,
        root: &Path,
        profile: &Profile,
        rom: &RomRef,
        media: Media,
        target: &Path,
        c: &Candidate,
        history: &ManualOptions,
    ) -> Result<JobReport, WriteError> {
        let old_files = rom.old_files(root, profile, media);
        let item = PlanItem {
            system_id: rom.system_id.to_string(),
            folder: rom.folder.to_string(),
            rel_path: rom.rel_path.to_path_buf(),
            stem: rom.stem.to_string(),
            media,
            target: target.to_path_buf(),
            identity_method: IdMethod::Manual,
            canonical: Some(c.name.clone()),
            replaces_existing: target.exists() || !old_files.is_empty(),
            note: None,
            reason: Some(crate::matching::PickReason::User),
            system_dir: rom.system_dir.to_path_buf(),
            old_files,
            action: PlanAction::Auto {
                chosen: c.clone(),
                confidence: 1.0,
                alternatives: Vec::new(),
            },
        };
        let plan = Plan {
            library_dir: history.library_dir.clone(),
            ..Plan::single(root, profile, item)
        };
        let opts = ApplyOptions {
            overwrite: OverwritePolicy::Backup,
            include_review: false,
            concurrency: 1,
            discard_empty: true,
            fit: history.fit,
            background_fit: history.background_fit,
            jpeg_quality: history.jpeg_quality,
            keep_jobs: history.keep_jobs,
            keep_organize_days: history.keep_organize_days,
            tag: history.tag.clone(),
            ..ApplyOptions::default()
        };
        self.apply(&plan, profile, &opts, &NoProgress, &AtomicBool::new(false))
    }

    /// The image of `c` as it would be written (decoded with limits and
    /// re-encoded for its media's slot), through the art store: a preview
    /// downloads once and the later apply reuses it.
    pub fn candidate_image(
        &self,
        profile: &Profile,
        c: &Candidate,
        opts: &ManualOptions,
    ) -> Result<ProcessedImage, ArtError> {
        // Previewed as it would be written: a cropped background shows the
        // crop (art follow-ups, item 4).
        let fit = crate::image::fit_for_media(opts.fit, opts.background_fit, c.media);
        let spec = match spec_for(profile, c.media, fit, opts.jpeg_quality) {
            Ok(spec) => spec,
            // A new media the layout lacks previews in its default box (D26).
            Err(ArtError::NoSlot) => kept_spec(c.media).ok_or(ArtError::NoSlot)?,
            Err(e) => return Err(e),
        };
        self.processed(c, &spec)
    }

    /// The bytes of `c` (through the art store) processed for `spec`.
    fn processed(&self, c: &Candidate, spec: &OutputSpec) -> Result<ProcessedImage, ArtError> {
        let (bytes, cached) = self.raw(c)?;
        let limits = if c.animated {
            animated_limits(&ImageLimits::default())
        } else {
            ImageLimits::default()
        };
        let img = process_image(&bytes, spec, &limits)?;
        if !cached {
            let _ = ArtStore::new(self.cache_dir, self.cache).put(&c.url, &bytes);
        }
        Ok(img)
    }

    /// The source's bytes of `c` (from the art cache when there), and
    /// whether they came from it.
    fn raw(&self, c: &Candidate) -> Result<(Vec<u8>, bool), ArtError> {
        let all = self.sources(false, INDEX_TTL_SECS);
        let src = all
            .by_id(&c.source)
            .ok_or_else(|| ArtError::UnknownSource(c.source.clone()))?;
        let store = ArtStore::new(self.cache_dir, self.cache);
        Ok(match store.get(&c.url) {
            Some(bytes) => (bytes, true),
            None => (src.fetch(c)?, false),
        })
    }

    /// The original bytes of an animated candidate, as the source serves
    /// them, for the gallery to play on hover; `None` when `c` is not
    /// animated or its bytes are not an animated WebP, APNG or GIF within
    /// [`MAX_ANIMATED_BYTES`] (the caller falls back to the still).
    pub fn animated_original(&self, c: &Candidate) -> Result<Option<Vec<u8>>, ArtError> {
        if !c.animated {
            return Ok(None);
        }
        let (bytes, cached) = self.raw(c)?;
        if bytes.len() > MAX_ANIMATED_BYTES || sniff_animated(&bytes).is_none() {
            return Ok(None);
        }
        if !cached {
            let _ = ArtStore::new(self.cache_dir, self.cache).put(&c.url, &bytes);
        }
        Ok(Some(bytes))
    }

    /// A gallery thumbnail of `c` (PNG within [`THUMB_MAX`] square): the
    /// source's thumbnail when it has one, else the full image.
    pub fn thumb_image(&self, c: &Candidate) -> Result<ProcessedImage, ArtError> {
        let spec = OutputSpec {
            format: crate::profiles::ImageFormat::Png,
            max_size: Some((THUMB_MAX, THUMB_MAX)),
            fit: Fit::Contain,
            jpeg_quality: 90,
        };
        if let Some(thumb) = c.thumb_url.as_deref() {
            let small = Candidate {
                url: thumb.to_string(),
                animated: false,
                ..c.clone()
            };
            if let Ok(img) = self.processed(&small, &spec) {
                return Ok(img);
            }
        }
        self.processed(c, &spec)
    }

    /// Keeps `c` in the choice store (`choices_dir`, D26): the processed
    /// PNG in the media's default box, returned as the choice to pin.
    pub fn keep_candidate(&self, choices_dir: &Path, c: &Candidate) -> Result<ArtChoice, ArtError> {
        let spec = kept_spec(c.media).unwrap_or(OutputSpec {
            format: crate::profiles::ImageFormat::Png,
            max_size: None,
            fit: Fit::Contain,
            jpeg_quality: 90,
        });
        // An animated pick keeps its original (and a first-frame still for
        // frontends and reduced motion); anything else is kept as a PNG.
        let animated = if c.animated {
            let (bytes, _) = self.raw(c)?;
            sniff_animated(&bytes).and_then(|_| keep_animated(choices_dir, &bytes).ok())
        } else {
            None
        };
        let (sha1, ext) = match animated {
            Some(kept) => kept,
            None => {
                let img = self.processed(c, &spec)?;
                let sha1 = keep_bytes(choices_dir, &img.bytes, "png")
                    .map_err(|e| ArtError::Source(e.to_string()))?;
                (sha1, "png".to_string())
            }
        };
        Ok(ArtChoice {
            source: c.source.clone(),
            asset_id: c.asset_id,
            url: c.url.clone(),
            style: c.style.clone(),
            size: c.size,
            animated: c.animated,
            author: c.author.clone(),
            language: c.language.clone(),
            sha1: Some(sha1),
            ext: Some(ext),
            chosen_at: crate::time::now_unix(),
            previous: None,
            job: None,
        })
    }

    /// The SteamGridDB source of this env with the user's settings, or
    /// `None` without a usable key (no request is ever made then).
    fn sgdb(&self, sgdb: &crate::settings::SgdbSettings) -> Option<SteamGridDbSource<'_>> {
        let key = self
            .keys
            .steamgriddb
            .clone()
            .filter(|k| !k.expose().is_empty())?;
        let cfg = SgdbConfig {
            base: self.endpoints.steamgriddb.clone(),
            ..SgdbConfig::default()
        }
        .with_settings(sgdb);
        Some(SteamGridDbSource::new(
            self.http,
            self.cache,
            Some(key),
            cfg,
        ))
    }

    /// One more page («Cargar más», D22) or one style of SteamGridDB images
    /// of `game` for `media`; empty without a key.
    pub fn sgdb_page(
        &self,
        sgdb: &crate::settings::SgdbSettings,
        game: u64,
        media: Media,
        page: u8,
        style: Option<&str>,
    ) -> Result<Vec<Candidate>, ArtError> {
        let Some(src) = self.sgdb(sgdb) else {
            return Ok(Vec::new());
        };
        Ok(src.page(game, media, page, style)?)
    }

    /// SteamGridDB games for a title («No es este juego»); empty without
    /// a key.
    pub fn sgdb_games(&self, term: &str) -> Result<Vec<steamgriddb::SgdbGame>, ArtError> {
        let Some(src) = self.sgdb(&crate::settings::SgdbSettings::default()) else {
            return Ok(Vec::new());
        };
        Ok(src.games(&clean_query(term)?)?)
    }

    /// The SteamGridDB game behind an exact id; `None` without a key or
    /// when SteamGridDB does not know it.
    pub fn sgdb_resolve(
        &self,
        id: &crate::sources::ExtId,
    ) -> Result<Option<steamgriddb::SgdbGame>, ArtError> {
        let Some(src) = self.sgdb(&crate::settings::SgdbSettings::default()) else {
            return Ok(None);
        };
        Ok(src.resolve(id)?)
    }

    /// Found candidate `c` re-encoded for a child's art slot (D11, «Buscar
    /// arte» on an update or DLC): a PNG within [`CHILD_ART_MAX`] square,
    /// aspect kept. Child slots are always PNG, whatever the layout.
    pub fn child_candidate_png(&self, c: &Candidate) -> Result<Vec<u8>, ArtError> {
        let spec = OutputSpec {
            format: crate::profiles::ImageFormat::Png,
            max_size: Some((CHILD_ART_MAX, CHILD_ART_MAX)),
            fit: Fit::Contain,
            jpeg_quality: 90,
        };
        let all = self.sources(false, INDEX_TTL_SECS);
        let src = all
            .by_id(&c.source)
            .ok_or_else(|| ArtError::UnknownSource(c.source.clone()))?;
        let store = ArtStore::new(self.cache_dir, self.cache);
        let (bytes, cached) = match store.get(&c.url) {
            Some(bytes) => (bytes, true),
            None => (src.fetch(c)?, false),
        };
        let img = process_image(&bytes, &spec, &ImageLimits::default())?;
        if !cached {
            let _ = store.put(&c.url, &bytes);
        }
        Ok(img.bytes)
    }
}

/// The largest side of a child art image picked from a search, in pixels.
pub const CHILD_ART_MAX: u32 = 512;

/// Writes `png` (picked by the user for one update or DLC) into its
/// `media` slot with `origin`, in a job of its own, the slot's old file
/// backed up (D11, «Buscar arte»). The job id is `None` when nothing was
/// written; the skip reason says why.
pub fn write_child_image(
    root: &Path,
    child: &Path,
    media: crate::art::children::ChildMedia,
    png: &[u8],
    origin: crate::art::children::ChildOrigin,
    data_dir: &Path,
    opts: &ManualOptions,
) -> Result<(Option<String>, Option<crate::art::children::SkipWhy>), WriteError> {
    let mut writer = Writer::begin_with(
        root,
        data_dir,
        crate::write::JobMeta {
            tag: opts.tag.clone(),
            ..Default::default()
        },
    )?;
    let outcome = crate::art::children::write_child_slot(child, media, png, origin, &mut writer);
    settle(close(writer, data_dir, opts), outcome)
}

/// Writes `bytes` (a local image the user picked: untrusted) as the
/// `media` art at `target`: decoded with limits, re-encoded for the slot,
/// the existing art backed up, in a journaled job of its own. The job id
/// is `None` when nothing was written (a folder or symlink in the way): a
/// write that is refused or does nothing leaves no job behind, so it is
/// never undone in place of a real job nor pushes one out of the history.
/// For a gamelist profile (Batocera/Knulli) the art path is also merged
/// into the system's `gamelist.xml` in the same job; a gamelist that
/// cannot be merged never fails the image write.
#[allow(clippy::too_many_arguments)]
pub fn write_local_image(
    root: &Path,
    profile: &Profile,
    rom: &RomRef,
    media: Media,
    target: &Path,
    bytes: &[u8],
    data_dir: &Path,
    opts: &ManualOptions,
) -> Result<(Option<String>, WriteOutcome), ArtError> {
    let fit = crate::image::fit_for_media(opts.fit, opts.background_fit, media);
    let spec = spec_for(profile, media, fit, opts.jpeg_quality)?;
    let img = process_image(bytes, &spec, &ImageLimits::default())?;
    precheck(root, target)?;
    let mut writer = Writer::begin_with(
        root,
        data_dir,
        crate::write::JobMeta {
            tag: opts.tag.clone(),
            ..Default::default()
        },
    )?;
    let outcome = writer.write(target, &img.bytes, OverwritePolicy::Backup);
    if matches!(
        outcome,
        Ok(WriteOutcome::Created { .. } | WriteOutcome::Replaced { .. })
    ) {
        for old in rom.old_files(root, profile, media) {
            // One that cannot be removed stays: the frontend reads the new.
            let _ = writer.remove(&old);
        }
    }
    if profile.gamelist
        && !rom.system_dir.as_os_str().is_empty()
        && outcome
            .as_ref()
            .is_ok_and(|o| !matches!(o, WriteOutcome::SkippedExists { .. }))
    {
        if let Ok(art_rel) = target.strip_prefix(rom.system_dir) {
            let game = GameArt {
                rom: rel_slash(rom.rel_path),
                name: rom.stem.to_string(),
                art: vec![(media, rel_slash(art_rel))],
            };
            let _ = merge_into(&mut writer, rom.system_dir, &[game], true);
        }
    }
    settle(
        close(writer, data_dir, opts),
        outcome.map_err(ArtError::from),
    )
}

/// Removes the art file `target` (backed up, journaled) in a job of its
/// own. The job id is `None` when there was nothing to remove; a refused
/// remove leaves no job behind (see [`write_local_image`]).
pub fn remove_art(
    root: &Path,
    target: &Path,
    data_dir: &Path,
    opts: &ManualOptions,
) -> Result<(Option<String>, RemoveOutcome), WriteError> {
    remove_art_and(root, target, &[], data_dir, opts)
}

/// [`remove_art`], and the same picture where earlier versions wrote it
/// ([`RomRef::old_files`]): it would show up again in its place.
pub fn remove_art_and(
    root: &Path,
    target: &Path,
    old_files: &[PathBuf],
    data_dir: &Path,
    opts: &ManualOptions,
) -> Result<(Option<String>, RemoveOutcome), WriteError> {
    ensure_within(root, target)?;
    let mut writer = Writer::begin_with(
        root,
        data_dir,
        crate::write::JobMeta {
            tag: opts.tag.clone(),
            ..Default::default()
        },
    )?;
    let outcome = writer.remove(target);
    if outcome.is_ok() {
        for old in old_files.iter().filter(|old| *old != target) {
            let _ = writer.remove(old);
        }
    }
    settle(close(writer, data_dir, opts), outcome)
}

/// Reads the art `children` carry in the clear into their empty slots in a
/// job of its own (part C D11 b, the panel's «Leer el arte incluido»):
/// journaled and undone like any manual write. The job id is `None` when
/// nothing was written (the job is dropped, as in [`remove_art`]).
pub fn read_children_art(
    root: &Path,
    children: &[&Path],
    data_dir: &Path,
    opts: &ManualOptions,
) -> Result<(Option<String>, crate::art::children::ChildArtReport), WriteError> {
    let mut writer = Writer::begin_with(
        root,
        data_dir,
        crate::write::JobMeta {
            tag: opts.tag.clone(),
            ..Default::default()
        },
    )?;
    let outcome = crate::art::children::read_child_art(children, &mut writer);
    settle(close(writer, data_dir, opts), outcome)
}

/// The checks `Writer::write` makes before touching anything, made before
/// a journal exists.
fn precheck(root: &Path, target: &Path) -> Result<(), WriteError> {
    let target = ensure_within(root, target)?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| WriteError::NameInvalid(target.display().to_string()))?;
    if safe_file_name(name)? != name {
        return Err(WriteError::NameInvalid(name.to_string()));
    }
    Ok(())
}

/// The result of a manual write: its own error first (the real cause, e.g.
/// `Denied` or `DiskFull`), then the error of closing its job.
fn settle<T, E: From<WriteError>>(
    closed: Result<Option<String>, WriteError>,
    outcome: Result<T, E>,
) -> Result<(Option<String>, T), E> {
    let value = outcome?;
    Ok((closed?, value))
}

/// Finishes (and prunes old journals after) a job that changed the
/// library (keeping the history `opts` asks for); discards one that did not.
fn close(
    writer: Writer,
    data_dir: &Path,
    opts: &ManualOptions,
) -> Result<Option<String>, WriteError> {
    if !writer.has_entries() {
        writer.discard()?;
        return Ok(None);
    }
    let job = writer.finish()?;
    // Pruning only frees space: failing to prune is not an error.
    let _ = prune_jobs_at(
        data_dir,
        opts.keep_jobs.max(1),
        opts.keep_organize_days,
        SystemTime::now(),
    );
    Ok(Some(job))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn source_order_puts_embedded_first_for_flagged_systems() {
        let db = SystemDb::builtin();
        let user = ids(&["libretro", "screenscraper", embedded::ID]);
        for id in ["ps4", "ps5", "xboxone", "xboxseries"] {
            assert_eq!(
                source_order(&user, db.get(id).unwrap()),
                ids(&[embedded::ID, "libretro", "screenscraper"]),
                "{id}"
            );
        }
        // Other systems keep the user's order.
        assert_eq!(source_order(&user, db.get("snes").unwrap()), user);
        assert_eq!(source_order(&user, db.get("3ds").unwrap()), user);
    }

    #[test]
    fn source_order_never_enables_embedded() {
        let db = SystemDb::builtin();
        let user = ids(&["libretro", "steamgriddb"]);
        assert_eq!(source_order(&user, db.get("ps4").unwrap()), user);
        assert!(source_order(&[], db.get("ps4").unwrap()).is_empty());
    }

    #[test]
    fn the_write_error_wins_over_a_failed_close() {
        let closed: Result<Option<String>, WriteError> = Err(WriteError::Journal("discard".into()));
        let outcome: Result<(), WriteError> = Err(WriteError::DiskFull);
        assert!(matches!(settle(closed, outcome), Err(WriteError::DiskFull)));
    }

    #[test]
    fn a_failed_close_after_a_good_write_is_an_error() {
        let closed: Result<Option<String>, WriteError> = Err(WriteError::DiskFull);
        assert!(matches!(
            settle(closed, Ok::<_, WriteError>(())),
            Err(WriteError::DiskFull)
        ));
        let closed: Result<Option<String>, WriteError> = Ok(Some("job".into()));
        assert_eq!(
            settle(closed, Ok::<_, WriteError>(7)).unwrap(),
            (Some("job".into()), 7)
        );
    }
}
