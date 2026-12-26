//! `plan_dedupe` (duplicates spec §12.1): a whole library as a dry run.
//!
//! The pipeline is units → level 1 → catalogues (downloads capped by
//! `dedupe.max_dat_downloads`) → serials (level 3) → level 2 → groups →
//! saves → keeper → companions → destinations → totals. Nothing in the
//! library is written: the cache keeps what was read, so a warm run reads
//! nothing, and a cancelled run keeps what it had read.
//!
//! A plan carries what the planner knew ([`PlanInternals`]), so changing
//! the options ([`regroup`]), picking a keeper ([`set_keeper`]) or skipping
//! a group ([`skip_group`]) never reads a ROM again.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::cache::{Cache, CacheError, StoredChoice};
use crate::game_folder::FixedFolder;
use crate::identify::dat::{dat_sources, DatStore};
use crate::identify::hash::hash_stream;
use crate::identify::names::{parse_tags, NameTags, Region};
use crate::profiles::{Media, Profile};
use crate::scan::LibraryScan;
use crate::settings::{ContainerClass, ExternalTools, Settings};
use crate::systems::SystemDb;
use crate::write::{name_key, on_removable_volume, same_entry, same_volume};

use super::bystanders::{bystanders, is_linked, links_in};
use super::companions::{
    art_slots, companions_with, leave_what_is_used, sides, CompanionCtx, DirListings,
    MemberCompanions, TravelKind,
};
use super::group::{build_groups, GroupOpts, RawGroup};
use super::keeper::{
    choose_at, container_name, only_dates_chose, played_from_gamelist, region_order,
    remembered_pick_holds, saves_fingerprint, Candidate, ContainerOrder, KeepReason, Played,
};
use super::keys::{
    catalogue_crcs, level_one, level_three, level_two, title_region, workers_for, ExactKey,
    FileBytes, FormatKey, KeyCtx, KeyedUnit, VersionKey,
};
use super::locations::PlanLocation;
use super::one_place::{keep_in_one_place, Ties};
use super::proof::{comparable, is_packed_set, loses_its_sheet};
use super::same_file::{same_by_metadata, share_a_file, unnamed_volume};
use super::saves::{conflict, off_card, OffCard, SaveIndex, SaveInfo};
use super::source::{CacheDats, DatHit, DatLookup, DiscProbe, EntryListing};
use super::units::{units_from_scan, Exclusion, Unit, UnitKind, UnitOptions};
use super::whole::{Kept, SetKey};
use super::{
    group_id, ArtSeen, DedupeOptions, DedupePhase, DedupePlan, DupGroup, GroupAction, Member,
    MemberFacts, PlayedSeen, QuarantineChoice, ReportWhy, SavePlace, SavesSeen, Totals,
    PLAN_VERSION,
};

/// The quarantine folder's name until the app fixes one from its language
/// (`settings.dedupe.quarantine_name`).
pub const DEFAULT_QUARANTINE_NAME: &str = "_Duplicados";

/// Cache namespace of the catalogue CRCs read for level 2.
const CRCS_NS: &str = "dedupe-crcs";

/// Where a plan is. Throttling is the caller's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DedupeProgress {
    pub phase: DedupePhase,
    pub done: usize,
    pub total: usize,
    pub current: Option<PathBuf>,
}

/// What a plan reads with.
pub struct DedupeEnv<'a> {
    pub cache: &'a Cache,
    pub db: &'a SystemDb,
    pub profile: &'a Profile,
    pub settings: &'a Settings,
    /// Lists and decodes archive entries.
    pub listing: &'a dyn EntryListing,
    /// Reads disc serials and volume fingerprints.
    pub discs: &'a dyn DiscProbe,
    /// Downloads missing catalogues; `None` uses the cached ones only.
    pub dats: Option<&'a DatStore<'a>>,
    /// Opens loose files (a seam so tests can count reads).
    pub bytes: &'a dyn FileBytes,
    pub progress: &'a dyn Fn(DedupeProgress),
    pub cancel: &'a AtomicBool,
}

/// Why a plan, or a change to one, failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum DedupeError {
    /// Planning was cancelled; what was read stays in the cache.
    #[error("duplicates planning was cancelled")]
    Cancelled,
    #[error("no duplicates group {0} in the plan")]
    NoGroup(u64),
    #[error("duplicates group {group} has no member {member}")]
    NoMember { group: u64, member: usize },
    /// A conflict has no keeper, and some copies may never stay (the one
    /// arcade set with a valid name, the one catalogued header).
    #[error("member {member} of duplicates group {group} cannot be the copy that stays")]
    NotAKeeper { group: u64, member: usize },
    /// The plan was read back from disk without what the planner knew.
    #[error("the duplicates plan must be made again")]
    NoState,
    #[error("cache: {0}")]
    Cache(String),
    /// A custom quarantine may be anywhere except inside a system folder
    /// (spec §7.1), nor around one: its copies would be found again as
    /// games.
    #[error("the duplicates folder {} is inside or around a system folder", .0.display())]
    QuarantineInSystemFolder(PathBuf),
    /// A plan over several locations is applied one location at a time.
    #[error("a plan over several locations is applied one location at a time")]
    SeveralLocations,
    /// Applying would set aside every copy of a group, or move the copy
    /// that stays (hard rule 4): nothing is written.
    #[error("duplicates group {0} would keep no copy")]
    EveryMemberMoves(u64),
    /// Applying would set aside a game whose folder holds updates, DLC or
    /// another fixed folder (game folders spec D9): nothing is written.
    #[error("duplicates group {0} would remove a game whose updates or DLC would stay")]
    RemovesGameFolder(u64),
}

impl From<CacheError> for DedupeError {
    fn from(e: CacheError) -> Self {
        DedupeError::Cache(e.to_string())
    }
}

/// Where the quarantine goes by default (spec §7.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuarantineSpot {
    /// The quarantine folder.
    pub dir: PathBuf,
    /// The writer's root: it holds both the ROMs folder and the quarantine.
    pub writer_root: PathBuf,
    /// The folder of system folders.
    pub roms_dir: PathBuf,
    /// Always false: the default quarantine is always inside the library
    /// (plan DD-11). Kept for older readers of the type.
    pub fallback: bool,
}

/// The default quarantine of the library at `root` (spec §7.1, plan
/// DD-11): always `<root>/<name>`, inside the library, so ROM moves, art
/// moves and `gamelist.xml` edits share one writer root and stay renames
/// on one volume. `/Volumes/SD/_Duplicados` for `roms_root = "ROMS"`;
/// `~/Documents/ROMS/_Duplicados` for a folder opened as system folders.
/// Walks, scans and later runs skip it (`Exclusion::Quarantine`).
pub fn default_quarantine(root: &Path, roms_root: &str, name: &str) -> QuarantineSpot {
    let roms_root = roms_root.trim_matches(|c| c == '/' || c == '\\');
    QuarantineSpot {
        dir: root.join(name),
        writer_root: root.to_path_buf(),
        roms_dir: if roms_root.is_empty() {
            root.to_path_buf()
        } else {
            root.join(roms_root)
        },
        fallback: false,
    }
}

/// What the planner knew when it made a plan. Opaque; two plans compare
/// equal whatever their internals.
#[derive(Clone, Default)]
pub struct PlanInternals(Option<Arc<PlanState>>);

impl fmt::Debug for PlanInternals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            Some(_) => "PlanInternals(..)",
            None => "PlanInternals(none)",
        })
    }
}

impl PartialEq for PlanInternals {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

/// One plan's groups over the shared [`Base`].
struct PlanState {
    base: Arc<Base>,
    /// Raw groups with their ids, in plan order.
    raw: Vec<(u64, RawGroup)>,
    opts: DedupeOptions,
    ties: OnceLock<Ties>,
}

/// Everything read once: units, keys, catalogue answers, saves.
struct Base {
    /// The folders the units come from: one, or each location (S30).
    places: Vec<Place>,
    /// Unit → its place.
    place_of: Vec<usize>,
    units: Vec<Unit>,
    l1: Vec<KeyedUnit>,
    l2: Vec<Option<VersionKey>>,
    l3: Vec<Option<FormatKey>>,
    /// The catalogue answers the grouping got.
    dats: Snapshot,
    db: SystemDb,
    companion_exts: Vec<String>,
    regions: Vec<Region>,
    /// What a pick of each unit is remembered by.
    choice_keys: Vec<Option<String>>,
    facts: Mutex<HashMap<usize, Arc<UnitFacts>>>,
    /// Units with a remembered pick → the saves fingerprint stored with it.
    remembered: HashMap<usize, String>,
    /// First dot-segment of each file stem (compared as FAT compares) →
    /// units: the only units that can share a companion or an image.
    stem_index: HashMap<String, Vec<usize>>,
    /// What stays beside the units and may use the same files, and its own
    /// index.
    bystanders: Vec<Unit>,
    bystander_index: HashMap<String, Vec<usize>>,
    /// What leaves all together or not at all.
    kept: Vec<Kept>,
    /// What the links in the locations lead to: it stays.
    linked: HashSet<PathBuf>,
    /// Folder listings for companions, read once per plan.
    dirs: Mutex<DirListings>,
    /// Units picked in this session, latest last.
    session: Mutex<Vec<usize>>,
    /// Groups you chose to skip.
    skipped: Mutex<HashSet<u64>>,
    /// Per unit, whether RetroAchievements supports its copy (tanda D T12),
    /// read from the memo and the cached console list only.
    ra_compatible: Vec<Option<bool>>,
}

/// A library folder, or one location of the library.
struct Place {
    /// Its location; `None` for a plan of one folder.
    location: Option<(String, String)>,
    root: PathBuf,
    roms_dir: PathBuf,
    spot: QuarantineSpot,
    /// The scanned system folders a quarantine may not overlap (empty when
    /// the units did not come from one library scan).
    system_dirs: Vec<PathBuf>,
    profile: Profile,
    saves: SaveIndex,
    /// The saves of its own games, once another location asks.
    owned: OnceLock<HashSet<PathBuf>>,
    volume: Option<String>,
    /// The system gives its volume no lasting identity (a network share).
    unnamed: bool,
}

impl Place {
    fn new(scan: &LibraryScan, profile: &Profile, name: &str) -> Place {
        let spot = default_quarantine(&scan.root, &profile.roms_root, name);
        let games = scan.systems.iter().filter(|s| !s.roms.is_empty());
        let with_games: Vec<PathBuf> = games.map(|s| s.dir.clone()).collect();
        Place {
            location: None,
            root: scan.root.clone(),
            roms_dir: spot.roms_dir.clone(),
            spot,
            saves: SaveIndex::with_systems(&profile.id, &scan.root, &with_games),
            owned: OnceLock::new(),
            system_dirs: scan.systems.iter().map(|s| s.dir.clone()).collect(),
            profile: profile.clone(),
            volume: crate::volumes::volume_uuid(&scan.root),
            unnamed: unnamed_volume(&scan.root),
        }
    }
}

/// Refuses the quarantine of `choice` when it overlaps a system folder of
/// any of `places`.
fn check_quarantines(places: &[Place], choice: &QuarantineChoice) -> Result<(), DedupeError> {
    let dirs: Vec<&Path> = places
        .iter()
        .flat_map(|p| p.system_dirs.iter().map(PathBuf::as_path))
        .collect();
    places
        .iter()
        .try_for_each(|p| check_quarantine(&quarantine_dir(&p.spot, choice), &dirs))
}

/// The keys picks are remembered by. Two disks can give one file id to two
/// copies of one content: then each key names its location too.
fn choice_keys(
    places: &[Place],
    place_of: &[usize],
    units: &[Unit],
    l1: &[KeyedUnit],
    l2: &[Option<VersionKey>],
    l3: &[Option<FormatKey>],
) -> Vec<Option<String>> {
    let mut keys: Vec<Option<String>> = units
        .iter()
        .enumerate()
        .map(|(i, u)| content_key(u, &l1[i], l2[i].as_ref(), l3[i].as_ref()))
        .collect();
    if places.len() < 2 {
        return keys;
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    for key in keys.iter().flatten() {
        *seen.entry(key.clone()).or_default() += 1;
    }
    for (key, place) in keys.iter_mut().zip(place_of) {
        if let (Some(k), Some((id, _))) = (key.as_mut(), &places[*place].location) {
            if seen[k.as_str()] > 1 {
                k.push('@');
                k.push_str(id);
            }
        }
    }
    keys
}

/// What the keeper rules know about one unit.
struct UnitFacts {
    saves: Vec<SaveInfo>,
    /// Blank ones too.
    saves_seen: Vec<SaveInfo>,
    played: Option<Played>,
    /// The art slots found, with each file's size.
    art: Vec<(Media, PathBuf, u64)>,
    tags: NameTags,
    dat_name: Option<String>,
    headered_functional: Option<bool>,
    /// Systems batch 2 D11: the higher version stays.
    console_version: Option<String>,
    /// Systems batch 3 D8: the content id's region, for a name without one.
    region: Option<Region>,
}

impl UnitFacts {
    /// The `cover` rule: art in at least one of the profile's media slots.
    fn has_cover(&self) -> bool {
        !self.art.is_empty()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Plans the duplicates of a scanned library. A dry run: nothing in the
/// library is written. Fails only on cancel (or a cache error when
/// resetting remembered choices).
pub fn plan_dedupe(
    scan: &LibraryScan,
    opts: &DedupeOptions,
    env: &DedupeEnv,
) -> Result<DedupePlan, DedupeError> {
    plan_places(&[(scan, env.profile, None)], opts, env)
}

/// A scan, its layout and, for a location of the library, its id and name.
pub(super) type PlaceInput<'a> = (&'a LibraryScan, &'a Profile, Option<(String, String)>);

/// [`plan_dedupe`] over one or more folders: each is listed on its own,
/// then everything is compared and grouped together.
pub(super) fn plan_places(
    inputs: &[PlaceInput],
    opts: &DedupeOptions,
    env: &DedupeEnv,
) -> Result<DedupePlan, DedupeError> {
    let report = |phase, done, total| {
        (env.progress)(DedupeProgress {
            phase,
            done,
            total,
            current: None,
        })
    };
    let check = || {
        if env.cancel.load(Ordering::Relaxed) {
            Err(DedupeError::Cancelled)
        } else {
            Ok(())
        }
    };
    let name = env
        .settings
        .dedupe
        .quarantine_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(DEFAULT_QUARANTINE_NAME);
    let places: Vec<Place> = inputs
        .iter()
        .map(|(scan, profile, location)| Place {
            location: location.clone(),
            ..Place::new(scan, profile, name)
        })
        .collect();
    let Some(first) = places.first() else {
        return Err(DedupeError::NoState);
    };
    let root = first.root.clone();
    check_quarantines(&places, &opts.quarantine)?;

    // Units.
    let folders = inputs.iter().map(|(scan, ..)| scan.systems.len()).sum();
    let mut listed = 0;
    let mut units: Vec<Unit> = Vec::new();
    let mut place_of: Vec<usize> = Vec::new();
    let mut excluded = Vec::new();
    let mut names: HashMap<(u64, u64), PathBuf> = HashMap::new();
    report(DedupePhase::Listing, 0, folders);
    let links: Vec<_> = inputs.iter().map(|(scan, ..)| links_in(scan)).collect();
    let linked: HashSet<PathBuf> = links
        .iter()
        .flatten()
        .map(|(_, target)| target.clone())
        .collect();
    for (at, ((scan, profile, _), place)) in inputs.iter().zip(&places).enumerate() {
        let scoped = scoped(scan, opts, &env.settings.dedupe.exclude_systems);
        let mut unit_opts = UnitOptions::for_profile(profile);
        unit_opts.quarantine = Some(quarantine_dir(&place.spot, &opts.quarantine));
        let set = units_from_scan(&scoped, env.db, &unit_opts, env.listing);
        for u in set.units {
            // A name of a file another location has too: setting it aside
            // frees nothing. The same name seen twice is reported below.
            if let Some(link) = set.links.get(&u.id) {
                let first = names.entry(*link).or_insert_with(|| u.primary.clone());
                if *first != u.primary && !same_entry(first, &u.primary) {
                    excluded.push((u.primary, Exclusion::HardLinkTwin));
                    continue;
                }
            }
            // A link anywhere in the locations leads to it: it stays.
            if is_linked(&u, &linked) {
                excluded.push((u.primary, Exclusion::Symlink));
                continue;
            }
            units.push(Unit {
                id: units.len(),
                ..u
            });
            place_of.push(at);
        }
        excluded.extend(set.excluded);
        listed += scan.systems.len();
        report(DedupePhase::Listing, listed, folders);
        check()?;
    }
    let systems: BTreeSet<String> = units.iter().map(|u| u.system.clone()).collect();
    if opts.reset_choices {
        env.cache
            .clear_dedupe_choices(&systems.iter().cloned().collect::<Vec<_>>())?;
    }

    // Level 1.
    let volume_of = |path: &Path| -> Option<&str> {
        let place = places.iter().find(|p| path.starts_with(&p.root))?;
        place.volume.as_deref()
    };
    let ctx = KeyCtx {
        db: env.db,
        listing: env.listing,
        bytes: env.bytes,
        cache: Some(env.cache),
        volume_uuid: None,
        volume_of: Some(&volume_of),
        max_hash_bytes: u64::from(env.settings.matching.max_hash_mb) * 1024 * 1024,
        // As many as the slowest disk takes.
        workers: places
            .iter()
            .map(|p| workers_for(&p.root))
            .min()
            .unwrap_or(1),
    };
    let mut l1 = level_one(&units, &ctx, &report, env.cancel);
    check()?;

    // Catalogues, then the CRCs level 2 looks them up by.
    let catalogued = catalogues(&units, opts, env, &report);
    check()?;
    catalogue_crcs_for(&units, &mut l1, &catalogued, &ctx, env);
    check()?;

    // Levels 3 and 2, and the groups, recording every catalogue answer.
    let snapshot = Snapshot::default();
    let (l2, l3, raw) = {
        let cached = CacheDats::new(env.cache, env.db);
        let rec = Recorder {
            inner: &cached,
            snap: &snapshot,
        };
        report(DedupePhase::Serials, 0, units.len());
        let l3 = level_three(&units, env.discs, &rec);
        report(DedupePhase::Serials, units.len(), units.len());
        check()?;
        let l2 = level_two(&units, &l1, &rec);
        let raw = raw_groups(&units, &l1, &l2, &l3, env.db, &rec, opts);
        (l2, l3, raw)
    };

    let choice_keys = choice_keys(&places, &place_of, &units, &l1, &l2, &l3);
    let remembered = if opts.reset_choices {
        HashMap::new()
    } else {
        units
            .iter()
            .enumerate()
            .filter_map(|(i, u)| {
                let key = choice_keys[i].as_ref()?;
                let choice = env.cache.dedupe_choice(&u.system, key).ok()??;
                Some((i, choice.saves_fp))
            })
            .collect()
    };

    let mut not_roms = Vec::new();
    let mut unreadable = Vec::new();
    for (path, why) in excluded {
        match why {
            Exclusion::NotARom => not_roms.push(path),
            Exclusion::Unreadable => unreadable.push(path),
            _ => {}
        }
    }
    let chd_unread = units
        .iter()
        .zip(&l3)
        .filter(|(u, k)| u.kind == UnitKind::Chd && k.is_none())
        .count();
    let no_catalogue = systems
        .iter()
        .filter(|s| !catalogued.contains(*s))
        .cloned()
        .collect();

    let index = stem_index(&units);
    let beside: Vec<Unit> = inputs
        .iter()
        .zip(&links)
        .flat_map(|((scan, ..), links)| bystanders(scan, links, &units, env.db))
        .collect();
    // The units of a place are together, in place order.
    let ra_compatible = units
        .chunk_by(|a, b| place_of[a.id] == place_of[b.id])
        .flat_map(|own| {
            let volume = places[place_of[own[0].id]].volume.as_deref();
            ra_compatible_of(own, env.cache, volume)
        })
        .collect();
    let roots = |n: usize| places[place_of[n]].root.clone();
    let [here, together] = Kept::families(&units, &l1, &roots);
    let content: Vec<Option<String>> = (units.iter().zip(&l1))
        .map(|(u, k)| k.group_key(&u.system))
        .collect();
    let alike = |a: usize, b: usize| content[a].is_some() && content[a] == content[b];
    let discs = Kept::discs(&units, &beside, env.db, &alike);
    let kept = vec![discs, here, together];
    let base = Arc::new(Base {
        places,
        place_of,
        units,
        l1,
        l2,
        l3,
        dats: snapshot,
        db: env.db.clone(),
        choice_keys,
        companion_exts: env.settings.organize.companion_exts.clone(),
        regions: region_order(&env.settings.matching.regions),
        facts: Mutex::new(HashMap::new()),
        stem_index: index,
        bystander_index: stem_index(&beside),
        kept,
        bystanders: beside,
        linked,
        dirs: Mutex::new(DirListings::default()),
        remembered,
        session: Mutex::new(Vec::new()),
        skipped: Mutex::new(HashSet::new()),
        ra_compatible,
    });
    let with_games = inputs
        .iter()
        .flat_map(|(scan, ..)| &scan.systems)
        .filter(|s| !s.roms.is_empty())
        .map(|s| s.dir.clone())
        .collect();
    let mut plan = DedupePlan {
        version: PLAN_VERSION,
        root,
        roms_dir: base.places[0].roms_dir.clone(),
        profile_id: base.places[0].profile.id.clone(),
        not_roms,
        unreadable,
        no_catalogue,
        chd_unread,
        save_systems: Some(with_games),
        tools_outside: (env.settings.organize.external_tools == ExternalTools::Auto).then(Vec::new),
        ..DedupePlan::default()
    };
    fill(
        &mut plan,
        Arc::new(PlanState {
            base,
            raw,
            opts: opts.clone(),
            ties: OnceLock::new(),
        }),
    );
    Ok(plan)
}

/// Whether RetroAchievements supports each unit's copy (tanda D T12): its
/// memoised RA hash is in the cached console list. Never hashes, never
/// asks: a unit without a memo or a list is `None` and the rule does not
/// decide for it.
pub fn ra_compatible_of(units: &[Unit], cache: &Cache, volume: Option<&str>) -> Vec<Option<bool>> {
    use crate::identify::rahash::{ra_console, RA_HASH_VERSION};
    use crate::sources::retroachievements::RaGame;
    let mut lists: HashMap<u16, Option<HashSet<String>>> = HashMap::new();
    units
        .iter()
        .map(|u| {
            let volume = volume?;
            if u.files.len() != 1 {
                return None;
            }
            let console = ra_console(&u.system)?;
            let row = cache
                .ra_hash(volume, &u.primary, u.size, u.mtime_ns, RA_HASH_VERSION)
                .ok()
                .flatten()?;
            let hashes = lists.entry(console.0).or_insert_with(|| {
                cache
                    .get_json::<Vec<RaGame>>("ra-gamelist", &console.0.to_string())
                    .ok()
                    .flatten()
                    .map(|s| {
                        s.value
                            .into_iter()
                            .filter(|g| g.achievements > 0)
                            .flat_map(|g| g.hashes)
                            .collect()
                    })
            });
            let hashes = hashes.as_ref()?;
            Some(row.hash.is_some_and(|h| hashes.contains(&h)))
        })
        .collect()
}

/// What [`group_units`] reads with: the library the units are compared
/// against (saves, game lists and art are looked up there) and the
/// readers.
pub struct GroupEnv<'a> {
    pub cache: &'a Cache,
    pub db: &'a SystemDb,
    pub profile: &'a Profile,
    /// The library root.
    pub root: &'a Path,
    /// The folder of system folders.
    pub roms_dir: &'a Path,
    /// Lists and decodes archive entries.
    pub listing: &'a dyn EntryListing,
    /// Reads disc serials and volume fingerprints.
    pub discs: &'a dyn DiscProbe,
    /// Catalogue answers (cached catalogues only: nothing is downloaded).
    pub dats: &'a dyn DatLookup,
    /// `content_keys` rows are read and written for this volume only:
    /// `None` keeps the cache out (units on several volumes).
    pub volume_uuid: Option<&'a str>,
    /// Lower-case extensions that follow a ROM.
    pub companion_exts: &'a [String],
    /// `settings.matching.regions`.
    pub regions: &'a [String],
    pub cancel: &'a AtomicBool,
}

/// Groups `units` that may come from two places, a library and an
/// organise pile (`Unit::in_library`), with the planner's keys and keeper
/// rules (spec §4, Organise step). When a group mixes library and pile
/// copies, only a library copy may stay: a pile copy is never organised
/// over a game the library already holds. Extras get no `dest` (the
/// caller decides where they go). Nothing is written but the cache; fails
/// only on cancel.
pub fn group_units(
    units: Vec<Unit>,
    opts: &DedupeOptions,
    env: &GroupEnv,
) -> Result<Vec<DupGroup>, DedupeError> {
    let check = || {
        if env.cancel.load(Ordering::Relaxed) {
            Err(DedupeError::Cancelled)
        } else {
            Ok(())
        }
    };
    let units: Vec<Unit> = units
        .into_iter()
        .enumerate()
        .map(|(i, u)| Unit { id: i, ..u })
        .collect();
    let ctx = KeyCtx {
        db: env.db,
        listing: env.listing,
        bytes: &super::keys::DiskBytes,
        cache: Some(env.cache),
        volume_uuid: env.volume_uuid,
        volume_of: None,
        max_hash_bytes: crate::identify::hash::DEFAULT_HASH_MAX_BYTES,
        workers: workers_for(env.root),
    };
    let l1 = level_one(&units, &ctx, &|_, _, _| {}, env.cancel);
    check()?;
    let snapshot = Snapshot::default();
    let (l2, l3, mut raw) = {
        let rec = Recorder {
            inner: env.dats,
            snap: &snapshot,
        };
        let l3 = level_three(&units, env.discs, &rec);
        check()?;
        let l2 = level_two(&units, &l1, &rec);
        let raw = raw_groups(&units, &l1, &l2, &l3, env.db, &rec, opts);
        (l2, l3, raw)
    };
    // What arrives is compared with the other copies, not with an archive of
    // the library that is there besides them.
    raw.retain(|(_, group)| {
        let others = group.keeper_only.as_ref().map_or(0, Vec::len);
        !is_apart(group) || others < 2
    });
    for (_, group) in &mut raw {
        library_keeps(&units, group);
    }
    let place_of = vec![0; units.len()];
    let choice_keys = choice_keys(&[], &place_of, &units, &l1, &l2, &l3);
    let remembered = units
        .iter()
        .enumerate()
        .filter_map(|(i, u)| {
            let key = choice_keys[i].as_ref()?;
            let choice = env.cache.dedupe_choice(&u.system, key).ok()??;
            Some((i, choice.saves_fp))
        })
        .collect();
    let spot = default_quarantine(env.root, &env.profile.roms_root, DEFAULT_QUARANTINE_NAME);
    let system_dirs: BTreeSet<PathBuf> = units
        .iter()
        .filter(|u| u.in_library)
        .map(system_dir)
        .collect();
    let system_dirs: Vec<PathBuf> = system_dirs.into_iter().collect();
    let base = Base {
        places: vec![Place {
            location: None,
            root: env.root.to_path_buf(),
            roms_dir: env.roms_dir.to_path_buf(),
            saves: SaveIndex::with_systems(&env.profile.id, env.root, &system_dirs),
            owned: OnceLock::new(),
            spot,
            system_dirs: Vec::new(),
            profile: env.profile.clone(),
            volume: None,
            unnamed: false,
        }],
        place_of,
        stem_index: stem_index(&units),
        bystander_index: HashMap::new(),
        kept: Vec::new(),
        bystanders: Vec::new(),
        linked: HashSet::new(),
        ra_compatible: ra_compatible_of(&units, env.cache, env.volume_uuid),
        units,
        l1,
        l2,
        l3,
        dats: snapshot,
        db: env.db.clone(),
        choice_keys,
        companion_exts: env.companion_exts.to_vec(),
        regions: region_order(env.regions),
        facts: Mutex::new(HashMap::new()),
        dirs: Mutex::new(DirListings::default()),
        remembered,
        session: Mutex::new(Vec::new()),
        skipped: Mutex::new(HashSet::new()),
    };
    let no_dest = DedupeOptions {
        quarantine: QuarantineChoice::Trash,
        ..opts.clone()
    };
    Ok(raw
        .iter()
        .map(|(id, group)| base.build_group(*id, group, &no_dest, None))
        .collect())
}

/// In a group of library and pile copies, only a library copy may stay
/// (the copies the group already limited the keeper to, when one of them
/// is in the library).
fn library_keeps(units: &[Unit], group: &mut RawGroup) {
    let library: Vec<usize> = group
        .members
        .iter()
        .map(|(u, _)| *u)
        .filter(|&u| units[u].in_library)
        .collect();
    if library.is_empty() || library.len() == group.members.len() {
        return;
    }
    let allowed: Vec<usize> = match &group.keeper_only {
        Some(only) => library
            .iter()
            .copied()
            .filter(|u| only.contains(u))
            .collect(),
        None => library.clone(),
    };
    group.keeper_only = Some(if allowed.is_empty() { library } else { allowed });
}

/// The plan for other options, from what the planner already read: no ROM
/// is read again. A plan with no internals (read back from disk) comes
/// back unchanged. A new quarantine gets the same check as in [`plan`].
pub fn regroup(plan: &DedupePlan, opts: &DedupeOptions) -> Result<DedupePlan, DedupeError> {
    let Some(state) = &plan.internals.0 else {
        return Ok(plan.clone());
    };
    let base = Arc::clone(&state.base);
    check_quarantines(&base.places, &opts.quarantine)?;
    let raw = raw_groups(
        &base.units,
        &base.l1,
        &base.l2,
        &base.l3,
        &base.db,
        &base.dats,
        opts,
    );
    let mut out = plan.clone();
    fill(
        &mut out,
        Arc::new(PlanState {
            base,
            raw,
            opts: opts.clone(),
            ties: OnceLock::new(),
        }),
    );
    Ok(out)
}

/// Makes `member` the copy that stays in `group`, and remembers the pick
/// by content for later runs (spec §9.3).
pub fn set_keeper(
    plan: &mut DedupePlan,
    group: u64,
    member: usize,
    cache: &Cache,
) -> Result<(), DedupeError> {
    let pos = plan
        .groups
        .iter()
        .position(|g| g.id == group)
        .ok_or(DedupeError::NoGroup(group))?;
    let g = &plan.groups[pos];
    if member >= g.members.len() {
        return Err(DedupeError::NoMember { group, member });
    }
    if matches!(g.action, GroupAction::Conflict { .. }) {
        return Err(DedupeError::NotAKeeper { group, member });
    }
    let state = plan.internals.0.clone().ok_or(DedupeError::NoState)?;
    let raw = state
        .raw
        .iter()
        .find(|(id, _)| *id == group)
        .map(|(_, r)| r)
        .ok_or(DedupeError::NoState)?;
    // The group of an archive shows only some of its members.
    let picked = &g.members[member].unit.primary;
    let unit = (raw.members.iter().map(|(u, _)| *u))
        .find(|u| state.base.units[*u].primary == *picked)
        .ok_or(DedupeError::NoState)?;
    if raw
        .keeper_only
        .as_ref()
        .is_some_and(|only| !only.contains(&unit))
    {
        return Err(DedupeError::NotAKeeper { group, member });
    }
    let base = &state.base;
    let keeper_key = base.content_key(unit).ok_or(DedupeError::NoState)?;
    let facts: Vec<Arc<UnitFacts>> = raw.members.iter().map(|(u, _)| base.facts_of(*u)).collect();
    let saves_fp = saves_fingerprint(&base.candidates(raw, &facts));
    // An older pick of another copy in this group would compete with this
    // one on the next run: only the latest pick is remembered.
    let others: Vec<String> = raw
        .members
        .iter()
        .filter(|(u, _)| *u != unit)
        .filter_map(|(u, _)| base.content_key(*u))
        .collect();
    cache.forget_dedupe_choices(&raw.system, &others)?;
    cache.put_dedupe_choice(&StoredChoice {
        system: raw.system.clone(),
        keeper_key,
        signature: raw.keys.join("\n"),
        saves_fp,
        chosen_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64),
    })?;
    lock(&base.session).push(unit);
    plan.groups[pos] = base.build_group(group, raw, &state.opts, None);
    keep_sets_whole(plan, &state);
    plan.totals = totals(&plan.groups);
    Ok(())
}

/// Skips `group` (report-only, nothing moves) or takes it back.
pub fn skip_group(plan: &mut DedupePlan, group: u64, skip: bool) {
    if let Some(state) = &plan.internals.0 {
        let mut skipped = lock(&state.base.skipped);
        if skip {
            skipped.insert(group);
        } else {
            skipped.remove(&group);
        }
    }
    let Some(pos) = plan.groups.iter().position(|g| g.id == group) else {
        return;
    };
    let skipped = GroupAction::ReportOnly {
        why: ReportWhy::UserSkipped,
    };
    let g = &mut plan.groups[pos];
    if skip {
        if g.action == GroupAction::Act {
            g.action = skipped;
            for m in &mut g.members {
                m.dest = None;
            }
        }
    } else if g.action == skipped {
        let rebuilt = plan.internals.0.as_ref().and_then(|state| {
            let (_, raw) = state.raw.iter().find(|(id, _)| *id == group)?;
            Some(state.base.build_group(group, raw, &state.opts, None))
        });
        match rebuilt {
            Some(new) => *g = new,
            None => {
                g.action = GroupAction::Act;
                let keeper = g.keeper;
                let quarantine = !plan.trash;
                // A folder game goes to the quarantine in a Trash plan too.
                for m in g
                    .members
                    .iter_mut()
                    .filter(|m| (quarantine || m.unit.kind == UnitKind::Folder) && m.id != keeper)
                {
                    let place = plan
                        .locations
                        .iter()
                        .find(|l| m.unit.primary.starts_with(&l.root));
                    m.dest = Some(dest_for(
                        place.map_or(&plan.roms_dir, |l| &l.roms_dir),
                        place.map_or(&plan.quarantine, |l| &l.quarantine),
                        &m.unit.primary,
                        &g.system,
                    ));
                }
            }
        }
    }
    if let Some(state) = plan.internals.0.clone() {
        keep_sets_whole(plan, &state);
    }
    plan.totals = totals(&plan.groups);
}

/// Discs of one game, and a game with its update, leave a folder all
/// together and for one other place, or the ones whose copy stays elsewhere
/// are only reported: a game with a disc on each disk plays from none. So
/// do the ones that may be discs of one game ([`keep_in_one_place`]).
fn keep_sets_whole(plan: &mut DedupePlan, state: &PlanState) {
    let base = &state.base;
    let raw: HashMap<u64, &RawGroup> = state.raw.iter().map(|(id, r)| (*id, r)).collect();
    // What held some back may have changed since.
    for g in &mut plan.groups {
        let held = matches!(
            &g.action,
            GroupAction::ReportOnly { why } if base.kept.iter().any(|k| k.why == *why)
        );
        let followed = g.reason == KeepReason::SameFolder;
        if let (true, Some(raw)) = (held || followed, raw.get(&g.id)) {
            *g = base.build_group(g.id, raw, &state.opts, None);
        }
    }
    let in_a_set: HashSet<usize> = (base.kept.iter())
        .flat_map(|kept| kept.sets.iter().flat_map(|(_, of_it)| of_it))
        .flatten()
        .copied()
        .collect();
    let ties = state.ties.get_or_init(|| Ties::of(&plan.groups));
    let mut apart = keep_in_one_place(
        &mut plan.groups,
        ties,
        &|g| {
            let of_it = raw.get(&g.id).map(|raw| &raw.members);
            of_it.is_none_or(|of_it| of_it.iter().any(|(u, _)| in_a_set.contains(u)))
        },
        &|n, member| {
            let (id, raw) = &state.raw[n];
            let g = base.build_group(*id, raw, &state.opts, Some(member));
            (g.keeper == member && g.action == GroupAction::Act).then_some(g)
        },
    );
    // Where each disc that leaves has its copy, and by which group.
    let mut goes: HashMap<usize, (usize, usize)> = HashMap::new();
    loop {
        goes.clear();
        for (n, g) in plan.groups.iter().enumerate() {
            let (GroupAction::Act, Some(raw)) = (&g.action, raw.get(&g.id)) else {
                continue;
            };
            let keeper = raw.members[g.keeper].0;
            let leave = raw.members.iter().map(|(u, _)| *u);
            goes.extend(leave.filter(|u| *u != keeper).map(|u| (u, (keeper, n))));
        }
        let mut split: BTreeMap<usize, ReportWhy> = std::mem::take(&mut apart)
            .into_iter()
            .map(|n| (n, ReportWhy::SplitsSet))
            .collect();
        for kept in &base.kept {
            for (key, of_it) in &kept.sets {
                let away: Vec<(Option<&SetKey>, usize)> = of_it
                    .iter()
                    .filter_map(|u| goes.get(u.as_ref()?))
                    .map(|(keeper, n)| (kept.of.get(keeper), *n))
                    .filter(|(to, _)| *to != Some(key))
                    .collect();
                let one_place = || away.iter().all(|(to, _)| to.is_some() && *to == away[0].0);
                let together = away.len() == of_it.len() && (!kept.to_one_set || one_place());
                if !together {
                    split.extend(away.into_iter().map(|(_, n)| (n, kept.why.clone())));
                }
            }
        }
        if split.is_empty() {
            break;
        }
        for (n, why) in split {
            let g = &mut plan.groups[n];
            g.action = GroupAction::ReportOnly { why };
            for m in &mut g.members {
                m.dest = None;
            }
        }
    }
    // The sets with a disc in common are one.
    let mut together: Vec<BTreeSet<usize>> = Vec::new();
    for kept in &base.kept {
        for (key, of_it) in &kept.sets {
            let leaves = |u: &usize| {
                goes.get(u)
                    .is_some_and(|(to, _)| kept.of.get(to) != Some(key))
            };
            let mut set: BTreeSet<usize> = of_it.iter().flatten().copied().filter(leaves).collect();
            together.retain(|other| {
                let one = !set.is_disjoint(other);
                if one {
                    set.extend(other);
                }
                !one
            });
            if set.len() > 1 {
                together.push(set);
            }
        }
    }
    let id = |u: usize| {
        let g = &plan.groups[goes.get(&u)?.1];
        let member = raw.get(&g.id)?.members.iter().position(|(m, _)| *m == u)?;
        Some((g.id, g.members[member].id))
    };
    let ids = |set: BTreeSet<usize>| set.into_iter().filter_map(id).collect();
    plan.together = together.into_iter().map(ids).collect();
    let leave: HashSet<usize> = goes.into_keys().collect();
    show_apart(plan, state, &leave);
}

/// The group of an archive shows it with the copies that stay: the ones that
/// `leave` are of another group.
fn show_apart(plan: &mut DedupePlan, state: &PlanState, leave: &HashSet<usize>) {
    let raw: HashMap<u64, &RawGroup> = state.raw.iter().map(|(id, r)| (*id, r)).collect();
    for g in &mut plan.groups {
        let Some(all) = raw.get(&g.id).filter(|r| is_apart(r)) else {
            continue;
        };
        let mut raw = RawGroup::clone(all);
        raw.members.retain(|(u, _)| !leave.contains(u));
        if let Some(only) = &mut raw.keeper_only {
            only.retain(|u| !leave.contains(u));
        }
        *g = state.base.build_group(g.id, &raw, &state.opts, None);
    }
}

/// Whether it shows an archive with loose copies ([`grouped_apart`]).
fn is_apart(group: &RawGroup) -> bool {
    group.keeper_only.is_some() && group.keys.iter().any(|k| k == APART)
}

/// The game folder that has the update or DLC `unit` in one of its fixed
/// folders.
fn game_folder_of(unit: &Unit) -> Option<&Path> {
    unit.role?;
    let system = system_dir(unit);
    unit.primary
        .ancestors()
        .skip(1)
        .take_while(|dir| **dir != *system)
        .filter(|dir| {
            dir.file_name().is_some_and(|n| {
                FixedFolder::from_dir_name(&n.to_string_lossy())
                    .is_some_and(|f| f.child_role().is_some())
            })
        })
        .filter_map(Path::parent)
        .find(|game| *game != system)
}

/// Builds the groups of `state` into `plan`, with the quarantine of its
/// options and the totals.
fn fill(plan: &mut DedupePlan, state: Arc<PlanState>) {
    let base = &state.base;
    let choice = &state.opts.quarantine;
    let at = |p: &Place| {
        let quarantine = quarantine_dir(&p.spot, choice);
        let same = *choice != QuarantineChoice::Trash && same_volume(&p.root, &quarantine);
        (quarantine, same, on_removable_volume(&p.root))
    };
    (plan.quarantine, plan.same_volume, plan.removable) = at(&base.places[0]);
    plan.trash = *choice == QuarantineChoice::Trash;
    if let Some(outside) = &mut plan.tools_outside {
        *outside = base
            .places
            .iter()
            .flat_map(|p| [p.root.clone(), at(p).0])
            .collect();
    }
    plan.locations = base
        .places
        .iter()
        .filter_map(|p| {
            let (root_id, label) = p.location.clone()?;
            let (quarantine, same_volume, removable) = at(p);
            Some(PlanLocation {
                root_id,
                label,
                root: p.root.clone(),
                roms_dir: p.roms_dir.clone(),
                quarantine,
                same_volume,
                removable,
            })
        })
        .collect();
    let several = plan.locations.len() > 1;
    plan.save_places = (plan.locations.iter())
        .filter(|_| several)
        .map(|l| SavePlace {
            root: l.root.clone(),
            quarantine: l.quarantine.clone(),
        })
        .collect();
    plan.groups = state
        .raw
        .iter()
        .map(|(id, raw)| base.build_group(*id, raw, &state.opts, None))
        .collect();
    keep_sets_whole(plan, &state);
    plan.off_card_saves = if off_card(&base.places[0].profile.id) == OffCard::Internal {
        let systems: BTreeSet<String> = plan.groups.iter().map(|g| g.system.clone()).collect();
        systems.into_iter().collect()
    } else {
        Vec::new()
    };
    plan.totals = totals(&plan.groups);
    plan.internals = PlanInternals(Some(state));
}

impl Base {
    fn facts_of(&self, i: usize) -> Arc<UnitFacts> {
        if let Some(f) = lock(&self.facts).get(&i) {
            return Arc::clone(f);
        }
        let f = Arc::new(self.compute_facts(i));
        Arc::clone(lock(&self.facts).entry(i).or_insert(f))
    }

    fn compute_facts(&self, i: usize) -> UnitFacts {
        let u = &self.units[i];
        let serials = self.l3[i]
            .as_ref()
            .map(|k| k.serials.clone())
            .unwrap_or_default();
        let place = self.place(i);
        let played = if place.profile.gamelist {
            let dir = system_dir(u);
            u.primary
                .strip_prefix(&dir)
                .ok()
                .and_then(|rel| played_from_gamelist(&dir, rel))
        } else {
            None
        };
        let (saves, saves_seen) = self.saves_of(i, &serials);
        UnitFacts {
            saves,
            saves_seen,
            played,
            art: art_slots(u, &self.companion_ctx(place)),
            tags: self.l2[i]
                .as_ref()
                .map(|k| k.tags.clone())
                .unwrap_or_else(|| parse_tags(&u.stem)),
            dat_name: self.l2[i]
                .as_ref()
                .filter(|k| !k.by_title_id)
                .map(|k| k.game.clone()),
            console_version: self.l2[i].as_ref().and_then(|k| k.console_version.clone()),
            region: title_region(&u.system, self.l1[i].exact.as_ref()),
            headered_functional: headered(u, &self.l1[i]),
        }
    }

    /// The saves of unit `i`, and all there are of it, blank ones too: the
    /// ones of its location, and the ones by its name in the save folders
    /// of the others, where the emulator may be. One that is there for a
    /// game of that location is of that one.
    fn saves_of(&self, i: usize, serials: &[String]) -> (Vec<SaveInfo>, Vec<SaveInfo>) {
        let u = &self.units[i];
        let (mut real, mut all) = self.place(i).saves.saves_of(u, serials);
        for (n, place) in self.places.iter().enumerate() {
            if n == self.place_of[i] {
                continue;
            }
            let (saves, seen) = place.saves.saves_of(u, serials);
            if seen.is_empty() {
                continue;
            }
            let owned = place.owned.get_or_init(|| self.saves_in_use(n));
            real.extend(saves.into_iter().filter(|s| !owned.contains(&s.path)));
            all.extend(seen);
        }
        for saves in [&mut real, &mut all] {
            saves.sort_by(|a, b| a.path.cmp(&b.path));
            saves.dedup_by(|a, b| a.path == b.path);
        }
        (real, all)
    }

    /// The saves that the games of place `n` have in it.
    fn saves_in_use(&self, n: usize) -> HashSet<PathBuf> {
        let place = &self.places[n];
        let units = self.units.iter().enumerate();
        let own = units.filter(|(i, _)| self.place_of[*i] == n).map(|(i, u)| {
            let serials = self.l3[i].as_ref().map(|k| k.serials.as_slice());
            (u, serials.unwrap_or_default())
        });
        let beside = self.bystanders.iter();
        let beside = beside.filter(|u| u.primary.starts_with(&place.root));
        own.chain(beside.map(|u| (u, &[][..])))
            .flat_map(|(u, serials)| place.saves.found(&u.files, u.kind, serials))
            .map(|(path, _)| path)
            .collect()
    }

    /// Units `a` and `b` are one file on the disk, or have one in common:
    /// seen through two locations, or through a link inside one.
    fn is_one_file(&self, a: usize, b: usize) -> bool {
        let unnamed = self.place_of[a] != self.place_of[b]
            && (self.place(a).unnamed || self.place(b).unnamed);
        let (x, y) = (&self.units[a], &self.units[b]);
        a != b
            && (same_by_metadata(&x.primary, &y.primary, unnamed)
                || share_a_file(&x.files, &y.files))
    }

    fn place(&self, unit: usize) -> &Place {
        &self.places[self.place_of[unit]]
    }

    fn companion_ctx<'s>(&'s self, place: &'s Place) -> CompanionCtx<'s> {
        CompanionCtx {
            root: &place.root,
            profile: &place.profile,
            db: &self.db,
            companion_exts: &self.companion_exts,
        }
    }

    /// [`super::companions::companions_for`] over the group and the units that could share a
    /// file with it, not the whole library: the result is the same, and a
    /// library of thousands of ROMs is not walked once per group.
    fn companions(&self, raw: &RawGroup, keeper: usize) -> Vec<MemberCompanions> {
        let mut scope: BTreeSet<usize> = raw.members.iter().map(|(u, _)| *u).collect();
        let members: Vec<usize> = scope.iter().copied().collect();
        for &u in &members {
            for key in stem_keys(&self.units[u]) {
                if let Some(list) = self.stem_index.get(&key) {
                    scope.extend(list.iter().copied());
                }
            }
        }
        let scope: Vec<usize> = scope.into_iter().collect();
        let at = |u: usize| scope.binary_search(&u).expect("in scope");
        let mut units: Vec<Unit> = scope.iter().map(|&u| self.units[u].clone()).collect();
        let beside: BTreeSet<usize> = members
            .iter()
            .flat_map(|&u| stem_keys(&self.units[u]))
            .filter_map(|key| self.bystander_index.get(&key))
            .flatten()
            .copied()
            .collect();
        units.extend(beside.iter().map(|&b| self.bystanders[b].clone()));
        let local = RawGroup {
            members: raw.members.iter().map(|(u, r)| (at(*u), *r)).collect(),
            keeper_only: None,
            links: Vec::new(),
            ..raw.clone()
        };
        // The layout of each member's own location finds its companions; a
        // copy shares a file with another disk only through a link, so what
        // the one that stays uses is looked for in its own layout.
        let mut out: Vec<MemberCompanions> = vec![Default::default(); raw.members.len()];
        let used: BTreeSet<usize> = members.iter().map(|&u| self.place_of[u]).collect();
        for place in used {
            let found = companions_with(
                &local,
                at(keeper),
                &units,
                &self.companion_ctx(&self.places[place]),
                &mut lock(&self.dirs),
            );
            for (m, (u, _)) in raw.members.iter().enumerate() {
                if self.place_of[*u] == place {
                    out[m] = found[m].clone();
                }
            }
        }
        if out.iter().any(|(travels, ..)| !travels.is_empty()) {
            let with = raw.members.iter().position(|(u, _)| *u == keeper);
            leave_what_is_used(
                &mut out,
                with.unwrap_or(0),
                &self.units[keeper],
                &self.companion_ctx(self.place(keeper)),
                &mut lock(&self.dirs),
            );
        }
        if !self.linked.is_empty() {
            for (travels, _, _, leaves) in &mut out {
                travels.retain(|t| {
                    let used = fs::canonicalize(&t.from).is_ok_and(|p| self.linked.contains(&p));
                    if let (true, TravelKind::Art(media)) = (used, t.kind) {
                        leaves.media.retain(|m| *m != media);
                    }
                    !used
                });
            }
        }
        out
    }

    fn content_key(&self, i: usize) -> Option<String> {
        self.choice_keys[i].clone()
    }

    fn candidates<'s>(&'s self, raw: &RawGroup, facts: &'s [Arc<UnitFacts>]) -> Vec<Candidate<'s>> {
        raw.members
            .iter()
            .zip(facts)
            .enumerate()
            .map(|(m, ((u, relation), f))| Candidate {
                member: m,
                unit: &self.units[*u],
                saves: &f.saves,
                played: f.played.clone(),
                tags: Some(&f.tags),
                dat_name: f.dat_name.as_deref(),
                has_cover: f.has_cover(),
                relation: *relation,
                headered_functional: f.headered_functional,
                console_version: f.console_version.as_deref(),
                region: f.region,
                ra_compatible: self.ra_compatible.get(*u).copied().flatten(),
            })
            .collect()
    }

    /// The group as the plan shows it: keeper, reason, relations to the
    /// keeper, companions and destinations. The member `along` stays instead
    /// of one that only the dates chose, when it may.
    fn build_group(
        &self,
        id: u64,
        raw: &RawGroup,
        opts: &DedupeOptions,
        along: Option<usize>,
    ) -> DupGroup {
        let facts: Vec<Arc<UnitFacts>> =
            raw.members.iter().map(|(u, _)| self.facts_of(*u)).collect();
        let cands = self.candidates(raw, &facts);
        let allowed: Vec<Candidate> = match &raw.keeper_only {
            Some(only) => cands
                .iter()
                .filter(|c| only.contains(&raw.members[c.member].0))
                .cloned()
                .collect(),
            None => cands.clone(),
        };

        // A pick of this session first; a remembered one only while it
        // holds (spec §6.1).
        let session = lock(&self.session)
            .iter()
            .rev()
            .find_map(|u| raw.members.iter().position(|(m, _)| m == u));
        let mut choice_dropped = false;
        let user = session.or_else(|| {
            let (m, fp) = raw
                .members
                .iter()
                .enumerate()
                .find_map(|(m, (u, _))| Some((m, self.remembered.get(u)?)))?;
            if remembered_pick_holds(&cands, m, fp) {
                Some(m)
            } else {
                choice_dropped = true;
                None
            }
        });
        let forced = raw.members.iter().position(|(u, _)| {
            let unit = &self.units[*u];
            opts.forced_keepers
                .iter()
                .any(|p| unit.primary == *p || unit.files.contains(p))
        });
        let class = match self.db.get(&raw.system) {
            Some(s) if s.arcade => ContainerClass::Arcade,
            Some(s) if s.multi_file => ContainerClass::Disc,
            _ => ContainerClass::Cart,
        };
        let order = ContainerOrder::resolve(
            &opts.container_order,
            &self.places[0].profile.id,
            &raw.system,
            class,
        );
        let (keeper, reason, runner_up, tie) = choose_at(
            &allowed,
            &opts.rules,
            &self.regions,
            &order,
            user,
            forced,
            &|m| self.place_of[raw.members[m].0],
        );
        let along = along.filter(|m| {
            let files = |m: usize| &self.units[raw.members[m].0].files;
            reason == KeepReason::Tie
                && *m != keeper
                && only_dates_chose(&allowed, &opts.rules, &self.regions, &order, keeper, *m)
                && !loses_its_sheet(files(*m), files(keeper))
        });
        let (keeper, reason, runner_up, tie) = match along {
            Some(m) => {
                let other = Some((keeper, KeepReason::SameFolder));
                (m, KeepReason::SameFolder, other, false)
            }
            None => (keeper, reason, runner_up, tie),
        };

        let keeper_unit = raw.members[keeper].0;
        let relations = raw.relations_to(keeper_unit);
        let companions = self.companions(raw, keeper_unit);
        let saves: Vec<(usize, Vec<SaveInfo>)> = raw
            .members
            .iter()
            .zip(&facts)
            .map(|((u, _), f)| (*u, f.saves.clone()))
            .collect();
        let not_comparable = GroupAction::ReportOnly {
            why: ReportWhy::NotComparable,
        };
        let mut action = match conflict(&saves) {
            Some(saves) if raw.action != not_comparable => GroupAction::Conflict { saves },
            _ => raw.action.clone(),
        };
        // A game whose folder holds its updates, DLC or saves stays (game
        // folders spec D9, Q13): it may be the keeper, but when the rules
        // pick another copy the group is only reported.
        if action == GroupAction::Act
            && raw
                .members
                .iter()
                .enumerate()
                .any(|(m, (u, _))| m != keeper && self.units[*u].holds_children)
        {
            action = GroupAction::ReportOnly {
                why: ReportWhy::HasChildren,
            };
        }
        let stays_in = &self.units[keeper_unit].primary;
        if action == GroupAction::Act
            && raw.members.iter().enumerate().any(|(m, (u, _))| {
                m != keeper
                    && game_folder_of(&self.units[*u]).is_some_and(|g| !stays_in.starts_with(g))
            })
        {
            action = GroupAction::ReportOnly {
                why: ReportWhy::OtherGame,
            };
        }
        if action == GroupAction::Act
            && raw
                .members
                .iter()
                .any(|(u, _)| self.is_one_file(*u, keeper_unit))
        {
            action = GroupAction::ReportOnly {
                why: ReportWhy::SameFile,
            };
        }
        if action == GroupAction::Act {
            let stays = self.units[keeper_unit].to_ref();
            let all = raw.members.iter().enumerate().all(|(m, (u, _))| {
                let leaves = &self.units[*u];
                m == keeper
                    || (comparable(&stays, &leaves.to_ref(), relations[m].1)
                        && sides(&stays.files, &leaves.files, &companions[m].0).is_some())
            });
            if !all {
                action = GroupAction::ReportOnly {
                    why: ReportWhy::NotComparable,
                };
            }
        }
        if action == GroupAction::Act && lock(&self.skipped).contains(&id) {
            action = GroupAction::ReportOnly {
                why: ReportWhy::UserSkipped,
            };
        }

        let members: Vec<Member> = raw
            .members
            .iter()
            .zip(companions)
            .enumerate()
            .map(|(m, ((u, _), (travels, stays, gamelist, art_leaves)))| {
                let unit = &self.units[*u];
                // A folder game goes to the quarantine even when the
                // copies go to the Trash (the Trash takes files only).
                let place = self.place(*u);
                let quarantine = match &opts.quarantine {
                    QuarantineChoice::Trash if unit.kind == UnitKind::Folder => {
                        Some(&QuarantineChoice::NextToRoms)
                    }
                    QuarantineChoice::Trash => None,
                    choice => Some(choice),
                }
                .map(|choice| quarantine_dir(&place.spot, choice));
                let dest = match &quarantine {
                    Some(q) if m != keeper && action == GroupAction::Act => {
                        Some(dest_for(&place.roms_dir, q, &unit.primary, &unit.system))
                    }
                    _ => None,
                };
                Member {
                    id: m,
                    unit: unit.to_ref(),
                    relation: relations[m].1,
                    size: unit.size,
                    sums: if relations.iter().any(|r| r.1 == super::Relation::Version) {
                        self.l1[*u].dat_crcs.clone()
                    } else {
                        Vec::new()
                    },
                    travels,
                    stays,
                    saves_seen: facts[m].saves_seen.clone(),
                    dest,
                    catalogue_name: facts[m].dat_name.clone(),
                    serials: self.l3[*u]
                        .as_ref()
                        .map(|k| k.serials.clone())
                        .unwrap_or_default(),
                    confidence: if m == keeper {
                        1.0
                    } else {
                        link_confidence(raw, *u)
                    },
                    gamelist,
                    art_leaves,
                    facts: member_facts(&facts[m], &unit.stem),
                }
            })
            .collect();
        let title = facts[keeper]
            .dat_name
            .clone()
            .or_else(|| facts.iter().find_map(|f| f.dat_name.clone()))
            .unwrap_or_else(|| self.units[keeper_unit].stem.clone());
        DupGroup {
            id,
            system: raw.system.clone(),
            title,
            keeper,
            reason,
            runner_up,
            members,
            action,
            tie,
            choice_dropped,
            basis: raw.basis,
        }
    }
}

/// What the screen shows about one copy (dedupe UI spec D2, D7, D10):
/// its tags, its real saves, its game list plays and its art slots.
/// Display only; the keeper rules read [`UnitFacts`] directly.
fn member_facts(f: &UnitFacts, stem: &str) -> MemberFacts {
    let mut mf = super::facts::tag_facts(f.dat_name.as_deref(), stem);
    mf.saves = f
        .saves
        .iter()
        .map(|s| s.mtime_ns)
        .max()
        .map(|last_ns| SavesSeen {
            count: u32::try_from(f.saves.len()).unwrap_or(u32::MAX),
            last_ns,
        });
    mf.played = f
        .played
        .as_ref()
        .filter(|p| p.playcount > 0 || p.lastplayed.is_some())
        .map(|p| PlayedSeen {
            count: p.playcount,
            last: p.lastplayed.clone(),
        });
    mf.art = f
        .art
        .iter()
        .map(|(media, path, size)| ArtSeen {
            media: *media,
            path: path.clone(),
            size: *size,
        })
        .collect();
    mf
}

/// The key a pick is remembered by (spec §9.3): the content (the level 1
/// key, else the disc or catalogue identity with the container and size,
/// so two formats of one disc stay apart) plus the file id, which follows
/// a rename, so that one of two exact copies can be told from the other.
/// Without a file id, the path inside the library stands in.
fn content_key(
    u: &Unit,
    k1: &KeyedUnit,
    k2: Option<&VersionKey>,
    k3: Option<&FormatKey>,
) -> Option<String> {
    let content = match k1.group_key(&u.system) {
        Some(key) => key,
        None => {
            let identity = k3
                .map(FormatKey::key_string)
                .or_else(|| k2.map(VersionKey::key_string))?;
            format!("{identity}|{}|{}", container_name(u), u.size)
        }
    };
    Some(match u.file_id {
        Some(id) => format!("{content}#id:{id}"),
        None => format!("{content}#path:{}", u.primary.display()),
    })
}

/// The first dot-segment of each file stem of `u`, as FAT compares names.
/// Two stems where one is the other plus a dot and more share it.
fn stem_keys(u: &Unit) -> BTreeSet<String> {
    u.files
        .iter()
        .filter_map(|f| {
            let name = f.file_name()?.to_string_lossy().into_owned();
            let stem = match name.rfind('.') {
                Some(i) if i > 0 => &name[..i],
                _ => name.as_str(),
            };
            let key = name_key(stem);
            Some(key.split('.').next().unwrap_or_default().to_string())
        })
        .collect()
}

fn stem_index(units: &[Unit]) -> HashMap<String, Vec<usize>> {
    let mut index: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, u) in units.iter().enumerate() {
        for key in stem_keys(u) {
            index.entry(key).or_default().push(i);
        }
    }
    index
}

/// `Some(true)`: a header emulators read; `Some(false)`: a copier header;
/// `None`: no header.
fn headered(u: &Unit, k: &KeyedUnit) -> Option<bool> {
    if k.header.is_some() {
        return Some(true);
    }
    match &k.exact {
        Some(ExactKey::Payload { size, .. }) if *size < u.payload_size.unwrap_or(u.size) => {
            Some(false)
        }
        _ => None,
    }
}

/// The best confidence of the links that reach `unit`.
fn link_confidence(raw: &RawGroup, unit: usize) -> f32 {
    raw.links
        .iter()
        .filter(|l| l.a == unit || l.b == unit)
        .map(|l| l.confidence)
        .reduce(f32::max)
        .unwrap_or(1.0)
}

/// Where `primary` goes in the quarantine: the same place relative to the
/// folder of system folders (`<quarantine>/GB/sub/Tetris.gb`).
fn dest_for(roms_dir: &Path, quarantine: &Path, primary: &Path, system: &str) -> PathBuf {
    match primary.strip_prefix(roms_dir) {
        Ok(rel) => quarantine.join(rel),
        Err(_) => quarantine
            .join(system)
            .join(primary.file_name().unwrap_or_default()),
    }
}

/// The system folder of `unit`: the primary's folder less `rel_dir`.
fn system_dir(unit: &Unit) -> PathBuf {
    let mut dir = unit
        .primary
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    for _ in unit.rel_dir.components() {
        dir.pop();
    }
    dir
}

/// Refuses a quarantine that is a system folder, lies inside one or holds
/// one (the library root, the ROMs folder): its copies would be found
/// again as games, or land where they already are. Compared lexically
/// and, where both exist, as the file system resolves them (case,
/// symlinks).
pub(crate) fn check_quarantine(
    quarantine: &Path,
    system_dirs: &[&Path],
) -> Result<(), DedupeError> {
    let resolved = resolve_existing(quarantine);
    let overlaps = |a: &Path, b: &Path| a.starts_with(b) || b.starts_with(a);
    let bad = system_dirs.iter().any(|dir| {
        overlaps(quarantine, dir)
            || match (&resolved, dir.canonicalize()) {
                (Some(q), Ok(d)) => overlaps(q, &d),
                _ => false,
            }
    });
    if bad {
        Err(DedupeError::QuarantineInSystemFolder(
            quarantine.to_path_buf(),
        ))
    } else {
        Ok(())
    }
}

/// `path` resolved through its deepest existing ancestor (the rest
/// appended as written); `None` when no ancestor resolves.
fn resolve_existing(path: &Path) -> Option<PathBuf> {
    let mut rest = Vec::new();
    let mut probe = path;
    loop {
        if let Ok(canon) = probe.canonicalize() {
            return Some(rest.iter().rev().fold(canon, |acc: PathBuf, c| acc.join(c)));
        }
        rest.push(probe.file_name()?.to_os_string());
        probe = probe.parent()?;
    }
}

fn quarantine_dir(spot: &QuarantineSpot, choice: &QuarantineChoice) -> PathBuf {
    match choice {
        QuarantineChoice::Folder { path } => path.clone(),
        _ => spot.dir.clone(),
    }
}

/// The scan without the excluded systems and those not asked for.
fn scoped(scan: &LibraryScan, opts: &DedupeOptions, exclude: &[String]) -> LibraryScan {
    let systems = scan
        .systems
        .iter()
        .filter(|s| {
            let id = s.system_id.as_deref().unwrap_or("");
            let folder = s.folder_name.to_lowercase();
            !exclude.iter().any(|e| *e == folder || e == id)
                && opts
                    .systems
                    .as_ref()
                    .is_none_or(|list| list.iter().any(|x| x == id))
        })
        .cloned()
        .collect();
    LibraryScan {
        root: scan.root.clone(),
        profile_id: scan.profile_id.clone(),
        systems,
        warnings: scan.warnings.clone(),
    }
}

/// What the key of a group of [`grouped_apart`] has besides.
const APART: &str = "packed";

/// The groups of the units, where an archive of a disc in the library never
/// decides for the other copies: they are grouped as if it was not there, and
/// it is shown with them in a group of its own, that only reports. One with a
/// single file inside is a copy like any other while its whole group is of
/// the same bytes.
fn grouped_apart(
    units: &[Unit],
    l1: &[KeyedUnit],
    l2: &[Option<VersionKey>],
    l3: &[Option<FormatKey>],
    db: &SystemDb,
    opts: &GroupOpts,
) -> Vec<RawGroup> {
    let without = |out: &HashSet<usize>| {
        let (l1, l2): (Vec<_>, Vec<_>) = (l1.iter().enumerate())
            .filter(|(_, k)| !out.contains(&k.unit))
            .map(|(n, k)| (k.clone(), l2.get(n).cloned().flatten()))
            .unzip();
        let l3: Vec<_> = (l3.iter().enumerate())
            .map(|(n, k)| k.clone().filter(|_| !out.contains(&n)))
            .collect();
        build_groups(units, &l1, &l2, &l3, opts)
    };
    let all = build_groups(units, l1, l2, l3, opts);
    let mut apart: HashSet<usize> = (units.iter().enumerate())
        .filter(|(_, u)| u.in_library && is_packed_set(u))
        .map(|(n, _)| n)
        .collect();
    let one_file = |u: &Unit| {
        let looked_into = db.get(&u.system).is_some_and(|s| s.packed);
        u.in_library && u.kind == UnitKind::Zip && looked_into
    };
    if apart.is_empty() && !units.iter().any(one_file) {
        return all;
    }
    let mut groups = without(&apart);
    let unsure: Vec<usize> = (groups.iter())
        .flat_map(|g| {
            let same = g.action == GroupAction::Act
                && g.links.iter().all(|l| l.relation == super::Relation::Exact);
            let zips = g.members.iter().map(|(u, _)| *u);
            zips.filter(move |u| one_file(&units[*u]) && (!same || units[*u].holds_children))
        })
        .collect();
    if !unsure.is_empty() {
        apart.extend(unsure);
        groups = without(&apart);
    }
    for mut g in all {
        let (packed, others): (Vec<usize>, Vec<usize>) =
            (g.members.iter().map(|(u, _)| *u)).partition(|u| apart.contains(u));
        if packed.is_empty() {
            continue;
        }
        if !others.is_empty() {
            if g.action == GroupAction::Act {
                g.action = GroupAction::ReportOnly {
                    why: ReportWhy::NotComparable,
                };
            }
            g.keeper_only = Some(others);
        }
        g.keys.push(APART.into());
        groups.push(g);
    }
    groups.sort_by(|a, b| (&a.system, a.members[0].0).cmp(&(&b.system, b.members[0].0)));
    groups
}

/// Raw groups for `opts`, with their stable ids.
fn raw_groups(
    units: &[Unit],
    l1: &[KeyedUnit],
    l2: &[Option<VersionKey>],
    l3: &[Option<FormatKey>],
    db: &SystemDb,
    dats: &dyn DatLookup,
    opts: &DedupeOptions,
) -> Vec<(u64, RawGroup)> {
    let group = GroupOpts::for_options(db, dats, opts);
    let wanted = |g: &RawGroup| {
        let systems = opts.systems.as_ref();
        systems.is_none_or(|list| list.contains(&g.system))
    };
    grouped_apart(units, l1, l2, l3, db, &group)
        .into_iter()
        .filter(wanted)
        .map(|g| (group_id(&g.system, &g.keys), g))
        .collect()
}

/// Downloads missing catalogues of systems with two or more units, up to
/// `dedupe.max_dat_downloads` (none when offline or without a store), and
/// returns the systems with a catalogue at hand.
fn catalogues(
    units: &[Unit],
    opts: &DedupeOptions,
    env: &DedupeEnv,
    report: &dyn Fn(DedupePhase, usize, usize),
) -> BTreeSet<String> {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for u in units {
        *count.entry(u.system.as_str()).or_default() += 1;
    }
    let sources = |system: &str| env.db.get(system).map(dat_sources).unwrap_or_default();
    let cached_now = || -> HashSet<String> {
        env.cache
            .cached_dats()
            .unwrap_or_default()
            .into_iter()
            .collect()
    };
    let mut cached = cached_now();
    if let (false, Some(store)) = (opts.offline, env.dats) {
        let mut wanted: Vec<String> = Vec::new();
        for (system, n) in &count {
            if *n < 2 {
                continue;
            }
            for dat in sources(system) {
                if !cached.contains(&dat) && !wanted.contains(&dat) {
                    wanted.push(dat);
                }
            }
        }
        wanted.truncate(env.settings.dedupe.max_dat_downloads as usize);
        report(DedupePhase::Catalogues, 0, wanted.len());
        for (k, dat) in wanted.iter().enumerate() {
            if env.cancel.load(Ordering::Relaxed) {
                break;
            }
            // A catalogue that cannot be had leaves its system without one.
            let _ = store.ensure(dat);
            report(DedupePhase::Catalogues, k + 1, wanted.len());
        }
        if !wanted.is_empty() {
            cached = cached_now();
        }
    }
    count
        .keys()
        .filter(|system| sources(system).iter().any(|d| cached.contains(d)))
        .map(|s| s.to_string())
        .collect()
}

/// The CRCs catalogues list, for units level 1 did not need to read, in
/// systems with a catalogue: a zip's from its directory, a loose ROM's by
/// a read within `max_hash_mb`. Cached, so a warm run reads nothing.
fn catalogue_crcs_for(
    units: &[Unit],
    l1: &mut [KeyedUnit],
    catalogued: &BTreeSet<String>,
    ctx: &KeyCtx,
    env: &DedupeEnv,
) {
    for (u, k) in units.iter().zip(l1.iter_mut()) {
        // A console dump keyed by its title id is never read whole for
        // a catalogue CRC (systems batch 2: headers only).
        if !k.dat_crcs.is_empty()
            || !catalogued.contains(&u.system)
            || matches!(k.exact, Some(ExactKey::Title { .. }))
        {
            continue;
        }
        if env.cancel.load(Ordering::Relaxed) {
            return;
        }
        let key = format!("{}|{}|{}", u.primary.display(), u.size, u.mtime_ns);
        if let Ok(Some(stored)) = env.cache.get_json::<Vec<(u32, u64)>>(CRCS_NS, &key) {
            k.dat_crcs = stored.value;
            continue;
        }
        let crcs = match u.kind {
            UnitKind::Zip => zip_crcs(u, ctx.listing),
            UnitKind::Single if u.size <= ctx.max_hash_bytes => raw_crcs(u, ctx),
            _ => None,
        };
        let Some(crcs) = crcs else {
            continue;
        };
        // The cache is an optimisation: a failed write only costs a read.
        let _ = env.cache.put_json(CRCS_NS, &key, &crcs, None);
        k.dat_crcs = crcs;
    }
}

fn zip_crcs(u: &Unit, listing: &dyn EntryListing) -> Option<Vec<(u32, u64)>> {
    let entries = listing.list(&u.primary).ok()??;
    let entry = entries
        .iter()
        .find(|e| Some(e.size) == u.payload_size)
        .or_else(|| (entries.len() == 1).then(|| &entries[0]))?;
    Some(vec![(entry.crc32?, entry.size)])
}

fn raw_crcs(u: &Unit, ctx: &KeyCtx) -> Option<Vec<(u32, u64)>> {
    let rule = ctx.db.get(&u.system).map(|s| s.header).unwrap_or_default();
    let reader = ctx.bytes.open(&u.primary).ok()?;
    let h = hash_stream(reader, u.size, rule).ok()?;
    Some(catalogue_crcs(&h))
}

/// Catalogue answers, recorded while planning and replayed after: the
/// grouping asks the same questions whatever the options.
#[derive(Default)]
struct Snapshot {
    crc: Mutex<HashMap<(String, u32, u64), Vec<DatHit>>>,
    serial: Mutex<HashMap<(String, String), Vec<DatHit>>>,
    sets: Mutex<HashMap<(String, String), Option<bool>>>,
}

impl DatLookup for Snapshot {
    fn by_crc(&self, system: &str, crc32: u32, size: u64) -> Vec<DatHit> {
        lock(&self.crc)
            .get(&(system.to_string(), crc32, size))
            .cloned()
            .unwrap_or_default()
    }

    fn by_serial(&self, system: &str, serial: &str) -> Vec<DatHit> {
        lock(&self.serial)
            .get(&(system.to_string(), serial.to_string()))
            .cloned()
            .unwrap_or_default()
    }

    fn set_name(&self, system: &str, name: &str) -> Option<bool> {
        lock(&self.sets)
            .get(&(system.to_string(), name.to_string()))
            .copied()
            .flatten()
    }
}

/// Passes questions on and records the answers in a [`Snapshot`].
struct Recorder<'a> {
    inner: &'a dyn DatLookup,
    snap: &'a Snapshot,
}

impl DatLookup for Recorder<'_> {
    fn by_crc(&self, system: &str, crc32: u32, size: u64) -> Vec<DatHit> {
        let hits = self.inner.by_crc(system, crc32, size);
        lock(&self.snap.crc).insert((system.to_string(), crc32, size), hits.clone());
        hits
    }

    fn by_serial(&self, system: &str, serial: &str) -> Vec<DatHit> {
        let hits = self.inner.by_serial(system, serial);
        lock(&self.snap.serial).insert((system.to_string(), serial.to_string()), hits.clone());
        hits
    }

    fn set_name(&self, system: &str, name: &str) -> Option<bool> {
        let answer = self.inner.set_name(system, name);
        lock(&self.snap.sets).insert((system.to_string(), name.to_string()), answer);
        answer
    }
}

/// Counts for the summary: every group, and for the groups that act, the
/// copies set aside and their bytes (spec §7.1: bytes leaving the ROMs
/// folder). Conflicts and report-only groups move nothing.
fn totals(groups: &[DupGroup]) -> Totals {
    let mut t = Totals::default();
    for g in groups {
        t.groups += 1;
        match g.action {
            GroupAction::Conflict { .. } => t.conflicts += 1,
            GroupAction::Act => {
                let extras: Vec<&Member> = g.members.iter().filter(|m| m.id != g.keeper).collect();
                let bytes: u64 = extras.iter().map(|m| m.size).sum();
                t.extras += extras.len();
                t.bytes += bytes;
                let entry = t.by_system.entry(g.system.clone()).or_default();
                entry.0 += 1;
                entry.1 += extras.len();
                entry.2 += bytes;
            }
            _ => {}
        }
    }
    t
}
