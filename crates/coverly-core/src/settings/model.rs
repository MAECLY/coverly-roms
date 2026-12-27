//! The settings types and their defaults (spec §9).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::identify::MatchMethod;
use crate::matching::StrategyKind;
use crate::organize::target::default_companion_exts;
use crate::organize::{NameMode, DEFAULT_LAYOUT};
use crate::profiles::Media;
use crate::scan::ScanOptions;

/// Format version written by this build (`library.json` was 1; version 3
/// added the `embedded` source, turned on once for older files; version 4
/// gave Knulli a profile of its own).
pub const SETTINGS_VERSION: u32 = 4;
/// Recent libraries kept.
pub const MAX_RECENT: usize = 10;
/// Libraries whose revision defaults are kept (addon views D7): past this,
/// the ones opened longest ago go first (roots no longer in the recent
/// list before any that is).
pub const MAX_REVISION_ROOTS: usize = 1_000;
/// Every art source the settings know, in default order. The last two
/// (block 3.1, tanda 2) are off until the person turns them on, also in
/// settings saved before they existed.
pub const KNOWN_SOURCES: [&str; 6] = [
    "libretro",
    "steamgriddb",
    "screenscraper",
    "embedded",
    "gametdb",
    "titledb",
];

/// Sources this build can use: all but ScreenScraper always (SteamGridDB is skipped at fill time without a key;
/// `embedded` needs neither a key nor the network; `titledb` also needs the
/// Switch catalogue), ScreenScraper only with developer credentials (D36).
pub fn available_sources() -> Vec<&'static str> {
    available_sources_with(crate::credentials::DevCredentials::from_build().is_some())
}

/// [`available_sources`] for a build with (`true`) or without ScreenScraper.
pub fn available_sources_with(screenscraper: bool) -> Vec<&'static str> {
    let mut v = vec!["libretro", "steamgriddb"];
    if screenscraper {
        v.push("screenscraper");
    }
    v.extend([crate::sources::embedded::ID, "gametdb", "titledb"]);
    v
}

macro_rules! choice {
    ($(#[$doc:meta])* $name:ident { $(#[$d:meta])* $default:ident $(, $other:ident)* }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $name {
            $(#[$d])*
            #[default]
            $default,
            $($other),*
        }
    };
}

choice!(
    /// UI language (`auto` follows the system).
    LanguageChoice { Auto, En, Es }
);
choice!(
    /// UI theme (`system` follows the OS).
    ThemeChoice {
        System,
        Light,
        Dark
    }
);
choice!(
    /// Update channel (the updater arrives in M7).
    UpdateChannel { Stable, Beta }
);
choice!(
    /// What a fill does with existing art (D25: `ask` = the wizard asks).
    OverwriteSetting { Never, Ask, Backup }
);
choice!(
    /// Output image format (`profile` = what the layout says).
    OutputFormat { Profile, Png, Jpg }
);
choice!(
    /// Proxy source (D26: `system` reads the standard environment variables).
    ProxyChoice {
        System,
        Env,
        Manual
    }
);
choice!(
    /// Organise transfer mode (`auto` = move on the same volume, copy otherwise).
    OrganizeModeSetting { Auto, Move, Copy }
);
choice!(
    /// Whether Organise may run an external archive tool (unrar, 7-Zip,
    /// bsdtar) found on the system (`auto`) or never (`off`).
    ExternalTools { Auto, Off }
);

/// App log level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
}

/// One library the user opened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentLibrary {
    /// Folder as the user picked it.
    pub path: PathBuf,
    /// Display name (the folder name).
    pub name: String,
    /// Profile it was opened with.
    pub profile_id: String,
    /// ROMs found the last time.
    pub roms: u32,
    /// When it was last opened, in Unix seconds.
    pub opened_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralSettings {
    pub language: LanguageChoice,
    pub theme: ThemeChoice,
    pub check_updates_on_launch: bool,
    pub update_channel: UpdateChannel,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        GeneralSettings {
            language: LanguageChoice::Auto,
            theme: ThemeChoice::System,
            check_updates_on_launch: true,
            update_channel: UpdateChannel::Stable,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryGroup {
    /// Profile used when opening a library; `None` = detect.
    pub default_profile: Option<String>,
    /// Folder names never scanned (case-insensitive, at any depth).
    pub ignored_dirs: Vec<String>,
    /// Extensions never taken as ROMs (lowercase, no dot).
    pub ignored_exts: Vec<String>,
    pub include_hidden: bool,
    /// Scan into symlinked folders (off by default). Art is still only
    /// written inside the canonical library root (`write::ensure_within`):
    /// a linked folder that points elsewhere gets per-item `OutsideRoot`.
    pub follow_symlinks: bool,
    /// Most recent first, at most [`MAX_RECENT`].
    pub recent: Vec<RecentLibrary>,
    /// The revision the user chose to represent a retro game (addon views
    /// D7): library root (as [`RecentLibrary::path`] stores it) → version
    /// group → the chosen file's `rel_path`, `/`-separated. One global
    /// file holds every library, so the map is keyed by root; at most
    /// [`MAX_REVISION_ROOTS`] roots. Not written while empty, so a file
    /// without it is unchanged and an older build ignores it.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub revision_defaults: BTreeMap<String, BTreeMap<String, String>>,
}

impl Default for LibraryGroup {
    fn default() -> Self {
        let scan = ScanOptions::default();
        LibraryGroup {
            default_profile: None,
            ignored_dirs: scan.ignored_dirs,
            ignored_exts: scan.ignored_exts,
            include_hidden: scan.include_hidden,
            follow_symlinks: scan.follow_symlinks,
            recent: Vec::new(),
            revision_defaults: BTreeMap::new(),
        }
    }
}

impl LibraryGroup {
    /// Trimmed, without empty names, `.`/`..` or names holding a path
    /// separator, without case-insensitive duplicates (first spelling wins).
    pub fn set_ignored_dirs(&mut self, dirs: Vec<String>) {
        let mut out: Vec<String> = Vec::new();
        for dir in dirs {
            let dir = dir.trim();
            if dir.is_empty() || dir == "." || dir == ".." || dir.contains(['/', '\\']) {
                continue;
            }
            if out.iter().any(|o| o.to_lowercase() == dir.to_lowercase()) {
                continue;
            }
            out.push(dir.to_string());
        }
        self.ignored_dirs = out;
    }

    /// Trimmed, lowercase, without a leading dot; only ASCII letters,
    /// digits, `-` and `_`; no duplicates.
    pub fn set_ignored_exts(&mut self, exts: Vec<String>) {
        let mut out: Vec<String> = Vec::new();
        for ext in exts {
            let ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
            let ok = !ext.is_empty()
                && ext.len() <= 16
                && ext
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
            if ok && !out.contains(&ext) {
                out.push(ext);
            }
        }
        self.ignored_exts = out;
    }
}

/// How backgrounds fit their slot (Ajustes › Arte › Fondos).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackgroundFit {
    /// «Enteros»: the whole image, contained in the box.
    #[default]
    #[serde(rename = "contain")]
    Contain,
    /// «Recortados a 16:9 (centro)»: the centre of the image at 16:9.
    #[serde(rename = "crop-16x9")]
    Crop16x9,
}

/// A box an image must fit in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaxSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtSettings {
    /// Media a fill handles by default (filtered by what the profile stores).
    pub media: Vec<Media>,
    /// Media written to the one slot of single-slot layouts (spec §5).
    pub single_slot_media: Media,
    pub output_format: OutputFormat,
    /// Per profile id: the largest image written (overrides the profile).
    pub max_size: BTreeMap<String, MaxSize>,
    /// Off: images are stretched to exactly the box.
    pub keep_aspect: bool,
    /// How backgrounds are shown and written (contain or a 16:9 crop).
    pub backgrounds: BackgroundFit,
    /// 1–100.
    pub jpeg_quality: u8,
    pub overwrite: OverwriteSetting,
}

impl Default for ArtSettings {
    fn default() -> Self {
        ArtSettings {
            // The legacy three: an update never starts filling new folders
            // on an existing card (art slots spec D4).
            media: Media::LEGACY.to_vec(),
            single_slot_media: Media::Cover,
            output_format: OutputFormat::Profile,
            max_size: BTreeMap::new(),
            keep_aspect: true,
            backgrounds: BackgroundFit::Contain,
            jpeg_quality: 90,
            overwrite: OverwriteSetting::Never,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MatchingSettings {
    pub strategy: StrategyKind,
    /// `rom`, `world`, `usa`, … (see `matching::parse_region_order`).
    pub regions: Vec<String>,
    /// Preferred languages, two-letter lowercase codes (D28).
    pub languages: Vec<String>,
    pub auto_threshold: f32,
    pub review_threshold: f32,
    pub fuzzy: bool,
    pub arcade_translation: bool,
    /// Spec §16.3; `name-only` is "hashing off".
    pub match_method: MatchMethod,
    /// Larger ROMs are identified by name.
    pub max_hash_mb: u32,
}

impl Default for MatchingSettings {
    fn default() -> Self {
        MatchingSettings {
            strategy: StrategyKind::RomRegion,
            regions: ["rom", "world", "usa", "europe", "japan"]
                .map(String::from)
                .to_vec(),
            languages: vec!["en".to_string()],
            auto_threshold: 0.90,
            review_threshold: 0.65,
            fuzzy: true,
            arcade_translation: true,
            match_method: MatchMethod::HashThenName,
            max_hash_mb: 64,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceEntry {
    pub id: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SourcesSettings {
    /// Every known source once, preferred first.
    pub order: Vec<SourceEntry>,
    /// What SteamGridDB is asked for (art slots spec D25).
    pub steamgriddb: SgdbSettings,
    /// Sources of the game sheets (tanda B §7.3); apart from `order`, which
    /// is the art order.
    pub metadata: MetadataSourcesSettings,
    /// RetroAchievements (tanda D T3): off until the person turns it on.
    pub achievements: AchievementsSettings,
}

/// RetroAchievements switches (tanda D T3, Q-T2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AchievementsSettings {
    /// «Activar logros»: nothing is hashed or asked without it.
    pub retroachievements: bool,
    /// «Mostrar los iconos de los logros» (RA's own badge images).
    pub show_badges: bool,
}

impl Default for AchievementsSettings {
    fn default() -> Self {
        AchievementsSettings {
            retroachievements: false,
            show_badges: true,
        }
    }
}

/// The sheet sources that need the user's say (tanda B B10).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MetadataSourcesSettings {
    /// IGDB with the user's own Twitch app: off until turned on.
    pub igdb: bool,
    /// ScreenScraper's texts on «Actualizar desde las fuentes» (it still
    /// needs ScreenScraper's own switch and account).
    pub screenscraper_text: bool,
    /// GameTDB's own lists (names, dates, people): one download per
    /// console every 30 days. Off until turned on (block 3.1, tanda 2, N5).
    pub gametdb: bool,
    /// Wikidata: the ids of the person's games are sent to it. On until
    /// turned off, like x360db (Miguel, 2026-12-26).
    pub wikidata: bool,
    /// x360db: facts of Xbox 360 games. Text only.
    pub x360db: bool,
}

impl Default for MetadataSourcesSettings {
    fn default() -> Self {
        MetadataSourcesSettings {
            igdb: false,
            screenscraper_text: true,
            gametdb: false,
            wikidata: true,
            x360db: true,
        }
    }
}

impl Default for SourcesSettings {
    fn default() -> Self {
        SourcesSettings {
            order: KNOWN_SOURCES
                .iter()
                .map(|id| SourceEntry {
                    id: (*id).to_string(),
                    enabled: *id == "libretro" || *id == crate::sources::embedded::ID,
                })
                .collect(),
            steamgriddb: SgdbSettings::default(),
            metadata: MetadataSourcesSettings::default(),
            achievements: AchievementsSettings::default(),
        }
    }
}

/// SteamGridDB grid styles, in the API's spelling (art slots spec D13).
pub const SGDB_STYLES_GRIDS: [&str; 5] =
    ["alternate", "blurred", "white_logo", "material", "no_logo"];
/// SteamGridDB hero styles.
pub const SGDB_STYLES_HEROES: [&str; 3] = ["alternate", "blurred", "material"];
/// SteamGridDB logo styles.
pub const SGDB_STYLES_LOGOS: [&str; 4] = ["official", "white", "black", "custom"];
/// SteamGridDB icon styles.
pub const SGDB_STYLES_ICONS: [&str; 2] = ["official", "custom"];

/// Preferred styles per SteamGridDB asset family, preferred first. A
/// preference, never a filter: other styles follow (D13). Empty = any.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SgdbStyles {
    pub grids: Vec<String>,
    pub heroes: Vec<String>,
    pub logos: Vec<String>,
    pub icons: Vec<String>,
}

impl Default for SgdbStyles {
    fn default() -> Self {
        SgdbStyles {
            grids: Vec::new(),
            heroes: Vec::new(),
            logos: vec!["official".to_string()],
            icons: Vec::new(),
        }
    }
}

impl SgdbStyles {
    /// Each family's list with the names it may hold.
    pub fn families(&self) -> [(&'static str, &Vec<String>, &'static [&'static str]); 4] {
        [
            ("grids", &self.grids, &SGDB_STYLES_GRIDS),
            ("heroes", &self.heroes, &SGDB_STYLES_HEROES),
            ("logos", &self.logos, &SGDB_STYLES_LOGOS),
            ("icons", &self.icons, &SGDB_STYLES_ICONS),
        ]
    }

    fn dedupe(&mut self) {
        for list in [
            &mut self.grids,
            &mut self.heroes,
            &mut self.logos,
            &mut self.icons,
        ] {
            let mut seen: Vec<String> = Vec::new();
            list.retain(|s| {
                if seen.contains(s) {
                    false
                } else {
                    seen.push(s.clone());
                    true
                }
            });
        }
    }
}

/// What SteamGridDB is asked for and shown (art slots spec D12–D14, D25).
/// The content filters are off (`false`: such images are filtered out).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SgdbSettings {
    pub styles: SgdbStyles,
    /// Also ask for animated images (gallery only; fills never pick them).
    pub animated: bool,
    /// Adult content.
    pub nsfw: bool,
    pub humor: bool,
    /// Images that may cause seizures.
    pub epilepsy: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkSettings {
    pub concurrency: u32,
    pub timeout_secs: u32,
    pub retries: u32,
    pub proxy: ProxyChoice,
    /// Used when `proxy` is `manual`.
    pub proxy_url: String,
    /// Downloaded-art store size limit.
    pub cache_max_mb: u32,
    /// How long a libretro listing stays fresh (§16.5: about 2 days).
    pub index_refresh_hours: u32,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        NetworkSettings {
            concurrency: 4,
            timeout_secs: 30,
            retries: 3,
            proxy: ProxyChoice::System,
            proxy_url: String::new(),
            cache_max_mb: 2048,
            index_refresh_hours: 48,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SafetySettings {
    /// Always on (D27): Undo needs the backups.
    pub backup_before_overwrite: bool,
    /// Job data folder (journals + backups); `None` = the app data dir.
    pub backup_dir: Option<PathBuf>,
    pub dry_run_default: bool,
    /// Delete AppleDouble `._*` junk on removable volumes after a job.
    pub clean_apple_double: bool,
    /// Jobs kept for undo.
    pub undo_depth: u32,
}

impl Default for SafetySettings {
    fn default() -> Self {
        SafetySettings {
            backup_before_overwrite: true,
            backup_dir: None,
            dry_run_default: true,
            clean_apple_double: true,
            undo_depth: 10,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdvancedSettings {
    pub log_level: LogLevel,
    /// Custom profiles folder; `None` = `<config dir>/profiles`.
    pub custom_dir: Option<PathBuf>,
}

/// Organising a pile of loose ROMs (organise spec §12).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OrganizeSettings {
    /// Profile id of the layout proposed by default.
    pub default_layout: String,
    /// System folders go under the layout's ROMs folder (`<picked>/ROMS/<SYS>`);
    /// off = straight in the picked folder.
    pub nest_in_roms_root: bool,
    pub mode: OrganizeModeSetting,
    pub names: NameMode,
    /// Download missing DATs while planning.
    pub download_dats: bool,
    /// 0–1; items at or above it are moved without asking.
    pub auto_threshold: f32,
    /// 0–1, at most `auto_threshold`; items at or above it go to review.
    pub review_threshold: f32,
    /// Lowercase extensions that follow their ROM (`state*` = prefix).
    pub companion_exts: Vec<String>,
    /// Profile id → system id → folder name.
    pub folder_names: BTreeMap<String, BTreeMap<String, String>>,
    /// Profile id → arcade system order (missing = the profile's own).
    pub arcade_order: BTreeMap<String, Vec<String>>,
    /// Profile id → «carpeta por juego con `DLC/` y `Updates/`» (missing =
    /// the profile's own value; game folders spec D1). Not written while
    /// empty, so older builds read the file unchanged.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub game_folders: BTreeMap<String, bool>,
    /// Files modified more recently than this are left in place.
    pub recent_seconds: u32,
    /// How long organise journals are kept for undo.
    pub keep_organize_journals_days: u32,
    /// Whether external archive tools may run while organising.
    pub external_tools: ExternalTools,
}

impl Default for OrganizeSettings {
    fn default() -> Self {
        OrganizeSettings {
            default_layout: DEFAULT_LAYOUT.to_string(),
            nest_in_roms_root: true,
            mode: OrganizeModeSetting::Auto,
            names: NameMode::Keep,
            download_dats: true,
            auto_threshold: 0.85,
            review_threshold: 0.50,
            companion_exts: default_companion_exts(),
            folder_names: BTreeMap::new(),
            arcade_order: BTreeMap::new(),
            game_folders: BTreeMap::new(),
            recent_seconds: 60,
            keep_organize_journals_days: 90,
            external_tools: ExternalTools::Auto,
        }
    }
}

choice!(
    /// A dedupe level (duplicates spec §5): exact copies, the same game in
    /// another format, other versions of a game (acts only with
    /// `one_game_one_rom`, reported otherwise).
    DedupeLevel {
        Exact,
        Format,
        Version
    }
);
choice!(
    /// Where extra copies go: the quarantine folder or the OS Trash.
    DedupeActionSetting { Quarantine, Trash }
);
choice!(
    /// What Organise does with ROMs already in the library (spec §10).
    OrganizeDedupeMode {
        SetAside,
        Report,
        Off
    }
);

/// A keeper rule that can be reordered or turned off (duplicates spec
/// §6.1). The user's pick (always first) and the tie-breaker (always last)
/// are not settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeepRule {
    HasSave,
    Played,
    InLibrary,
    Verified,
    /// Prefer the copy whose RetroAchievements hash RA supports (tanda D
    /// T12). Off by default and appended off.
    RaCompatible,
    Retail,
    Region,
    Revision,
    Container,
    Cover,
    CatalogueName,
}

impl KeepRule {
    /// Every rule, in the default order.
    pub const ALL: [KeepRule; 11] = [
        KeepRule::HasSave,
        KeepRule::Played,
        KeepRule::InLibrary,
        KeepRule::Verified,
        KeepRule::RaCompatible,
        KeepRule::Retail,
        KeepRule::Region,
        KeepRule::Revision,
        KeepRule::Container,
        KeepRule::Cover,
        KeepRule::CatalogueName,
    ];

    /// Whether a new or missing rule starts on: every rule but the optional
    /// RetroAchievements one (tanda D T12, Q-T10).
    pub fn on_by_default(self) -> bool {
        self != KeepRule::RaCompatible
    }
}

/// One keeper rule in the user's order, on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleToggle {
    pub rule: KeepRule,
    pub on: bool,
}

/// The kind of system a container order applies to, after the system id
/// itself (`container_order` keys `disc`, `cart`, `arcade`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerClass {
    Disc,
    Cart,
    Arcade,
}

impl ContainerClass {
    /// The `container_order` key of the class.
    pub fn key(self) -> &'static str {
        match self {
            ContainerClass::Disc => "disc",
            ContainerClass::Cart => "cart",
            ContainerClass::Arcade => "arcade",
        }
    }
}

/// `container_order` keys that are not system ids.
pub const CONTAINER_CLASS_KEYS: [&str; 4] = ["disc", "cart", "arcade", "*"];

/// Disc order of the handheld profiles (duplicates spec §6.3).
const HANDHELD_DISC_ORDER: [&str; 6] = ["chd", "pbp", "cue", "iso", "img", "bin"];
/// Disc order of the frontends, which read cue sheets well.
const FRONTEND_DISC_ORDER: [&str; 6] = ["chd", "cue", "pbp", "iso", "img", "bin"];

fn default_container_order() -> BTreeMap<String, BTreeMap<String, Vec<String>>> {
    let disc = |order: &[&str]| {
        BTreeMap::from([(
            "disc".to_string(),
            order.iter().map(|c| (*c).to_string()).collect(),
        )])
    };
    let mut out = BTreeMap::new();
    for p in ["anbernic-stock", "garlicos", "onion", "muos", "minui"] {
        out.insert(p.to_string(), disc(&HANDHELD_DISC_ORDER));
    }
    for p in ["esde", "batocera", "knulli", "retroarch"] {
        out.insert(p.to_string(), disc(&FRONTEND_DISC_ORDER));
    }
    // Never prefer an unzipped arcade set.
    out.insert(
        "*".to_string(),
        BTreeMap::from([("arcade".to_string(), vec!["zip".to_string()])]),
    );
    out
}

/// The container order for one system in a `container_order` map (as
/// [`DedupeSettings::container_for`]); `None` = no preference.
pub fn container_order_for<'a>(
    map: &'a BTreeMap<String, BTreeMap<String, Vec<String>>>,
    profile: &str,
    system: &str,
    class: ContainerClass,
) -> Option<&'a [String]> {
    [profile, "*"]
        .iter()
        .filter_map(|p| map.get(*p))
        .flat_map(|m| [system, class.key(), "*"].map(|k| m.get(k)))
        .flatten()
        .next()
        .map(Vec::as_slice)
        .filter(|order| !order.is_empty())
}

/// Finding and setting aside duplicate ROMs (duplicates spec §13).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DedupeSettings {
    /// Levels looked for; `version` acts only with `one_game_one_rom`.
    pub levels: Vec<DedupeLevel>,
    /// Also set aside other versions of a game (1G1R).
    pub one_game_one_rom: bool,
    pub action: DedupeActionSetting,
    /// Absolute, never inside a system folder; `None` =
    /// `<library>/<quarantine_name>`, inside the library (DD-11).
    pub quarantine_dir: Option<PathBuf>,
    /// Quarantine folder name; `None` = `_Duplicados` in every language
    /// (nothing fixes it from the app language yet, spec §18 Q4).
    pub quarantine_name: Option<String>,
    /// Every [`KeepRule`] once, in the order they are weighed.
    pub keep_rules: Vec<RuleToggle>,
    /// Profile id (or `*`) → system id, `disc`, `cart`, `arcade` (or `*`)
    /// → containers, preferred first (lowercase extensions, `zip`, `raw`).
    /// Missing or empty = no preference.
    pub container_order: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    /// Folder names or system ids never looked at (lowercase).
    pub exclude_systems: Vec<String>,
    /// DATs a library run may download.
    pub max_dat_downloads: u32,
    pub organize_step: OrganizeDedupeMode,
}

impl Default for DedupeSettings {
    fn default() -> Self {
        DedupeSettings {
            levels: vec![
                DedupeLevel::Exact,
                DedupeLevel::Format,
                DedupeLevel::Version,
            ],
            one_game_one_rom: false,
            action: DedupeActionSetting::Quarantine,
            quarantine_dir: None,
            quarantine_name: None,
            keep_rules: KeepRule::ALL
                .map(|rule| RuleToggle {
                    rule,
                    on: rule.on_by_default(),
                })
                .to_vec(),
            container_order: default_container_order(),
            exclude_systems: ["ports", "bios", "apps"].map(String::from).to_vec(),
            max_dat_downloads: 12,
            organize_step: OrganizeDedupeMode::SetAside,
        }
    }
}

impl DedupeSettings {
    /// The container order for one system: the profile's entries before
    /// `*`'s, and in each the system id before its class before `*`.
    /// `None` = no preference.
    pub fn container_for(
        &self,
        profile: &str,
        system: &str,
        class: ContainerClass,
    ) -> Option<&[String]> {
        container_order_for(&self.container_order, profile, system, class)
    }

    /// Spelling and duplicates of the lists; missing rules appended with
    /// their default (on, except the optional RetroAchievements rule).
    fn normalise(&mut self) {
        let mut excluded: Vec<String> = Vec::new();
        for e in &self.exclude_systems {
            let e = e.trim().to_lowercase();
            if !e.is_empty() && !excluded.contains(&e) {
                excluded.push(e);
            }
        }
        self.exclude_systems = excluded;
        if let Some(name) = &mut self.quarantine_name {
            *name = name.trim().to_string();
        }
        for rule in KeepRule::ALL {
            if !self.keep_rules.iter().any(|t| t.rule == rule) {
                self.keep_rules.push(RuleToggle {
                    rule,
                    on: rule.on_by_default(),
                });
            }
        }
    }
}

/// Default nlib API base (adjustments D9).
pub const DEFAULT_NLIB_URL: &str = crate::net::hosts::NLIB_BASE;

/// The optional Switch name catalogue (adjustments D2, D4, D8, D9):
/// `blawar/titledb`, downloaded on demand only while `enabled`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SwitchCatalogSettings {
    /// Download and use the catalogue (off by default).
    pub enabled: bool,
    /// Fetch eShop icons on demand (counts only while `enabled`).
    pub icons: bool,
    /// At most one refresh every this many days (7–90).
    pub refresh_days: u16,
    /// Ask `fallback_url` for ids the catalogue does not resolve (counts
    /// only while `enabled`; sends title ids to a third party).
    pub fallback: bool,
    /// HTTPS base URL of the fallback API, without query or credentials.
    pub fallback_url: String,
}

impl Default for SwitchCatalogSettings {
    fn default() -> Self {
        SwitchCatalogSettings {
            enabled: false,
            icons: false,
            refresh_days: 7,
            fallback: false,
            fallback_url: DEFAULT_NLIB_URL.to_string(),
        }
    }
}

impl SwitchCatalogSettings {
    /// Icons are fetched: the catalogue and its icons are on.
    pub fn icons_on(&self) -> bool {
        self.enabled && self.icons
    }

    /// The fallback API is asked: the catalogue and the fallback are on.
    pub fn fallback_on(&self) -> bool {
        self.enabled && self.fallback
    }

    /// `refresh_days` in seconds.
    pub fn refresh_secs(&self) -> i64 {
        i64::from(self.refresh_days) * 24 * 60 * 60
    }

    /// Icons and the fallback go off with the catalogue; the URL is
    /// trimmed of spaces and trailing slashes.
    fn normalise(&mut self) {
        if !self.enabled {
            self.icons = false;
            self.fallback = false;
        }
        self.fallback_url = self.fallback_url.trim().trim_end_matches('/').to_string();
    }
}

/// Optional, downloaded name catalogues (a new group: older files and
/// rollback builds simply do not have it).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CatalogSettings {
    pub switch: SwitchCatalogSettings,
}

/// Whether two library-relative paths name the same file: compared by
/// components, splitting on both `/` and `\`, so a choice made on Windows
/// holds on macOS for the same card (addon views D7).
pub fn same_rel(a: &str, b: &str) -> bool {
    fn parts(s: &str) -> impl Iterator<Item = &str> {
        s.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".")
    }
    parts(a).eq(parts(b))
}

/// Every setting of spec §9.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub general: GeneralSettings,
    pub library: LibraryGroup,
    pub art: ArtSettings,
    pub matching: MatchingSettings,
    pub sources: SourcesSettings,
    pub network: NetworkSettings,
    pub safety: SafetySettings,
    pub advanced: AdvancedSettings,
    pub organize: OrganizeSettings,
    pub dedupe: DedupeSettings,
    pub catalogs: CatalogSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: SETTINGS_VERSION,
            general: GeneralSettings::default(),
            library: LibraryGroup::default(),
            art: ArtSettings::default(),
            matching: MatchingSettings::default(),
            sources: SourcesSettings::default(),
            network: NetworkSettings::default(),
            safety: SafetySettings::default(),
            advanced: AdvancedSettings::default(),
            organize: OrganizeSettings::default(),
            dedupe: DedupeSettings::default(),
            catalogs: CatalogSettings::default(),
        }
    }
}

impl Settings {
    /// Puts `entry` first, dropping an older entry with the same path and
    /// anything beyond [`MAX_RECENT`].
    pub fn remember(&mut self, entry: RecentLibrary) {
        self.library.recent.retain(|r| r.path != entry.path);
        self.library.recent.insert(0, entry);
        self.library.recent.truncate(MAX_RECENT);
    }

    /// Drops the library at `path` from the recent list.
    pub fn forget(&mut self, path: &Path) {
        self.library.recent.retain(|r| r.path != path);
    }

    /// Points every reference to profile `from` at `to` (a custom profile
    /// kept under a new id, game folders spec D2): the default layout and
    /// profile, and the per-profile art sizes, folder names, arcade orders,
    /// game folder overrides and container orders. An entry already under `to` is kept.
    pub fn rename_profile(&mut self, from: &str, to: &str) {
        fn rekey<V>(map: &mut BTreeMap<String, V>, from: &str, to: &str) {
            if let Some(v) = map.remove(from) {
                map.entry(to.to_string()).or_insert(v);
            }
        }
        if self.organize.default_layout.trim() == from {
            self.organize.default_layout = to.to_string();
        }
        if self.library.default_profile.as_deref() == Some(from) {
            self.library.default_profile = Some(to.to_string());
        }
        rekey(&mut self.art.max_size, from, to);
        rekey(&mut self.organize.folder_names, from, to);
        rekey(&mut self.organize.arcade_order, from, to);
        rekey(&mut self.organize.game_folders, from, to);
        rekey(&mut self.dedupe.container_order, from, to);
    }

    /// What the user set for the profile `from`, also for `to`, which has
    /// nothing of its own yet. Not the default layout or profile.
    pub(super) fn copy_profile(&mut self, from: &str, to: &str) {
        fn copy<V: Clone>(map: &mut BTreeMap<String, V>, from: &str, to: &str) {
            match map.get(from).cloned() {
                Some(v) => map.insert(to.to_string(), v),
                None => map.remove(to),
            };
        }
        copy(&mut self.art.max_size, from, to);
        copy(&mut self.organize.folder_names, from, to);
        copy(&mut self.organize.arcade_order, from, to);
        copy(&mut self.organize.game_folders, from, to);
        copy(&mut self.dedupe.container_order, from, to);
    }

    /// Cleans what can be cleaned without asking: list spelling and
    /// duplicates, unknown sources dropped, missing ones appended (off),
    /// sources this build cannot use kept off, the version stamped.
    pub fn normalise(&mut self) {
        self.version = SETTINGS_VERSION;
        let dirs = std::mem::take(&mut self.library.ignored_dirs);
        self.library.set_ignored_dirs(dirs);
        let exts = std::mem::take(&mut self.library.ignored_exts);
        self.library.set_ignored_exts(exts);
        self.library.recent.truncate(MAX_RECENT);
        self.normalise_revision_defaults();
        self.art.media = Media::ALL
            .into_iter()
            .filter(|m| self.art.media.contains(m))
            .collect();
        self.sources.steamgriddb.styles.dedupe();
        let mut regions: Vec<String> = Vec::new();
        for r in &self.matching.regions {
            let r = r.trim().to_ascii_lowercase();
            if !r.is_empty() && !regions.contains(&r) {
                regions.push(r);
            }
        }
        // Duplicates in another spelling (`usa`/`USA`) collapse here; a
        // duplicate the user typed is reported by `validate` before this.
        self.matching.regions = regions;
        let mut langs: Vec<String> = Vec::new();
        for l in &self.matching.languages {
            let l = l.trim().to_ascii_lowercase();
            if !l.is_empty() && !langs.contains(&l) {
                langs.push(l);
            }
        }
        self.matching.languages = langs;
        let available = available_sources();
        let mut order: Vec<SourceEntry> = Vec::new();
        for e in &self.sources.order {
            if KNOWN_SOURCES.contains(&e.id.as_str()) && !order.iter().any(|o| o.id == e.id) {
                order.push(SourceEntry {
                    id: e.id.clone(),
                    enabled: e.enabled && available.contains(&e.id.as_str()),
                });
            }
        }
        for id in KNOWN_SOURCES {
            if !order.iter().any(|o| o.id == id) {
                order.push(SourceEntry {
                    id: id.to_string(),
                    enabled: false,
                });
            }
        }
        self.sources.order = order;
        self.network.proxy_url = self.network.proxy_url.trim().to_string();
        let mut companions: Vec<String> = Vec::new();
        for e in &self.organize.companion_exts {
            let e = e.trim().trim_start_matches('.').to_ascii_lowercase();
            if !e.is_empty() && !companions.contains(&e) {
                companions.push(e);
            }
        }
        self.organize.companion_exts = companions;
        self.organize.default_layout = self.organize.default_layout.trim().to_string();
        self.dedupe.normalise();
        self.catalogs.switch.normalise();
    }
}
