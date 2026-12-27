//! A game's sheet in the app (tanda B spec §7.2): read from the library
//! database, gathered from local data when the panel opens (never a
//! request), refreshed from the sources on «Actualizar desde las fuentes»,
//! and edited field by field. Only a game of an online location of «Mi
//! biblioteca» can be edited; an offline location's sheet is read-only and
//! a folder opened with «Abrir carpeta» shows what local data says, with
//! nothing stored.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use coverly_core::art::choices::SgdbGameRef;
use coverly_core::art::choices::{kept_path, CHOICES_DIR};
use coverly_core::cache::Cache;
use coverly_core::catalog::{TitleNames, CATALOG_FILE};
use coverly_core::dedupe::art::OfflineHttp;
use coverly_core::identify::dat::DatStore;
use coverly_core::identify::hash::HashOutcome;
use coverly_core::identify::names::{parse_name, Region};
use coverly_core::identify::overrides::{Overrides, OVERRIDES_FILE};
use coverly_core::identify::{Identifier, IdentifyOptions};
use coverly_core::library::art_origins::{origin_of_file, ArtOrigin, FileOrigin};
use coverly_core::library::art_store::{self, ArtStoreError, KeptArt};
use coverly_core::library::LibraryDb;
use coverly_core::matching::region_codes;
use coverly_core::metadata::gametdb_store::{GametdbLists, GametdbStore, GAMETDB_FILE};
use coverly_core::metadata::gather::{
    add_cartridge_serial, gather_offline, gather_online, store_gathered, GameKeys, GatherEnv,
    Gathered,
};
use coverly_core::metadata::igdb::IgdbSource;
use coverly_core::metadata::sheet::{
    ext_id_views, fields_of, sheet_data, ExtIdView, KeptArtView, SheetData, SheetFieldView,
};
use coverly_core::metadata::wikidata::{WikidataConfig, WikidataSource};
use coverly_core::metadata::x360db::X360dbSource;
use coverly_core::metadata::{
    validate, FieldId, FieldRow, FieldValue, GameIdKind, GameRow, ResolvePrefs, SourceId,
};
use coverly_core::net::{PoliteHttp, UreqHttp};
use coverly_core::profiles::Media;
use coverly_core::sources::screenscraper::{ScreenScraperSource, SsConfig};
use coverly_core::systems::SystemDb;
use serde::Serialize;

use super::open::OpenLibrary;
use super::Session;
use crate::error::IpcError;
use crate::integrations::board::Asking;
use crate::state::{now_unix, AppState};

pub use coverly_core::metadata::FieldValue as FieldValueView;

/// How long an offline gather stays good before the panel gathers again
/// (the cached DATs it reads refresh daily).
const GATHER_TTL_SECS: i64 = 24 * 60 * 60;

/// Why a sheet cannot be edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReadonlyReason {
    /// The game's location is not connected.
    Offline,
    /// A folder opened with «Abrir carpeta», or a game the library has
    /// not recorded yet.
    NotInLibrary,
    /// A file no system claims.
    UnknownSystem,
}

/// The sheet the webview shows (spec §7.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GameSheetView {
    pub request: u32,
    pub game_id: Option<String>,
    pub editable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub readonly_reason: Option<ReadonlyReason>,
    pub fields: Vec<SheetFieldView>,
    pub ext_ids: Vec<ExtIdView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gathered_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refreshed_at: Option<i64>,
    pub notes: std::collections::BTreeMap<SourceId, coverly_core::metadata::SourceNote>,
    pub kept_art: Vec<KeptArtView>,
    /// Where the images in the game's folder came from (sources tanda 2
    /// §7), for those Coverly wrote.
    pub art_origins: Vec<ArtOriginView>,
}

/// Where the image of one slot came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ArtOriginView {
    pub slot: Media,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// `png` or `jpg`.
    pub format: String,
    pub size: (u32, u32),
    pub bytes: u64,
    pub written_at: i64,
    /// The file is another one now: the rest is what Coverly last wrote.
    pub changed: bool,
    /// The image's page can be opened (`open_art_origin`).
    pub link: bool,
}

/// The origins of the files in `art` among a game's stored `rows`.
fn origin_views(
    rows: &[ArtOrigin],
    art: &std::collections::BTreeMap<Media, PathBuf>,
) -> Vec<ArtOriginView> {
    art.iter()
        .filter_map(|(slot, path)| {
            let (o, changed) = match origin_of_file(rows, *slot, path)? {
                FileOrigin::Known(o) => (o, false),
                FileOrigin::Changed => (rows.iter().find(|o| o.slot == *slot)?.clone(), true),
            };
            Some(ArtOriginView {
                slot: *slot,
                link: !changed && o.url.as_deref().is_some_and(crate::prefs::is_art_page),
                source: o.source,
                author: o.author,
                language: o.language,
                format: o.format,
                size: o.size,
                bytes: o.bytes,
                written_at: o.written_at,
                changed,
            })
        })
        .collect()
}

impl GameSheetView {
    fn of(request: u32, game_id: Option<String>, data: SheetData) -> GameSheetView {
        GameSheetView {
            request,
            game_id,
            editable: false,
            readonly_reason: None,
            fields: data.fields,
            ext_ids: data.ext_ids,
            serial: None,
            title_id: None,
            gathered_at: data.gathered_at,
            refreshed_at: data.refreshed_at,
            notes: data.notes,
            kept_art: data.kept_art,
            art_origins: Vec::new(),
        }
    }
}

/// Where entry `id` of an open library is, for its sheet.
pub struct GameRef {
    /// The live session and the entry's index in it, when the location is
    /// connected now.
    pub live: Option<(Arc<Session>, u32)>,
    /// The location id (`None` in folder mode).
    pub location_id: Option<String>,
    pub location_label: String,
    /// The primary file relative to the location, `/`-separated.
    pub rel_path: String,
    pub system_id: String,
}

/// `path` relative to `root`, `/`-separated (as the snapshot stores it).
pub(super) fn rel_of(path: &Path, root: &Path) -> String {
    let rest = path.strip_prefix(root).unwrap_or(path);
    rest.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Routes global entry `id` of `open` to its location.
pub fn game_ref(open: &OpenLibrary, id: u32) -> Result<GameRef, IpcError> {
    let (k, local) = open.slot_of(id).ok_or(IpcError::UnknownEntry(id))?;
    let part = &open.slots[k].part;
    let entry = part
        .view
        .entries
        .get(local as usize)
        .ok_or(IpcError::UnknownEntry(id))?;
    let system_id = part
        .view
        .systems
        .get(entry.system as usize)
        .and_then(|s| s.system_id.clone())
        .unwrap_or_default();
    let live = part
        .session()
        .filter(|s| s.entries.get(local as usize).is_some())
        .map(|s| (Arc::clone(s), local));
    let rel_path = match &live {
        Some((s, i)) => rel_of(&s.entries[*i as usize].rom.path, &s.root),
        None => entry.rel_path.clone(),
    };
    Ok(GameRef {
        live,
        location_id: part.location.id.clone(),
        location_label: part.location.label.clone(),
        rel_path,
        system_id,
    })
}

/// The CRC32 of a hash outcome, when it has one.
fn crc_of(hash: &HashOutcome) -> Option<String> {
    match hash {
        HashOutcome::Content(h) => Some(
            h.headerless
                .as_ref()
                .map_or(&h.full.crc32, |d| &d.crc32)
                .clone(),
        ),
        HashOutcome::ZipEntry { crc32, .. } => Some(crc32.clone()),
        _ => None,
    }
}

/// The keys of entry `local` of `session`: everything identification
/// knows offline (cached DATs, the hash memo, a manual identity), the
/// header's serial and title id, and the ids already stored.
pub fn game_keys(
    session: &Session,
    local: u32,
    systems: &SystemDb,
    cache: &Cache,
    overrides: &Overrides,
    database_base: &str,
    known_ids: Vec<(GameIdKind, String)>,
) -> GameKeys {
    let entry = &session.entries[local as usize];
    let file_name = entry
        .rom
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let parsed = parse_name(&entry.rom.stem, false);
    let mut keys = GameKeys {
        system_id: entry.system_id.clone(),
        size: entry.rom.size,
        file_name,
        file_title: parsed.title.clone(),
        regions: parsed.regions.clone(),
        known_ids,
        ..GameKeys::default()
    };
    if let Some(system) = systems.get(&entry.system_id) {
        // Offline: a stale or missing DAT is never downloaded here.
        let http = OfflineHttp;
        let dats = DatStore::new(&http, cache, database_base);
        let identifier =
            Identifier::new(cache, &dats, IdentifyOptions::default()).with_overrides(overrides);
        if let Ok(identity) = identifier.identify(&entry.rom, system, false) {
            keys.canonical = identity.canonical;
            keys.crc32 = identity.hash.as_ref().and_then(crc_of);
            keys.hash = identity.hash;
            if !identity.parsed.regions.is_empty() {
                keys.regions = identity.parsed.regions;
            }
        }
    }
    if let Some(console) = super::details::read_console(session, &entry.rom.path, Some(cache)) {
        keys.serials.extend(console.serial);
        keys.title_id = console.title_id;
        keys.content_id = console.content_id;
        keys.title_kind = console.kind;
    }
    add_cartridge_serial(&mut keys, systems, cache, None);
    keys
}

/// The IPC wire name of a field, refused when unknown.
fn field_of(raw: &str) -> Result<FieldId, IpcError> {
    FieldId::parse(raw).ok_or_else(|| IpcError::BadField(raw.chars().take(40).collect()))
}

fn kind_of(raw: &str) -> Result<GameIdKind, IpcError> {
    GameIdKind::parse(raw).ok_or_else(|| IpcError::BadExtId(raw.chars().take(40).collect()))
}

/// A value from the webview, checked against its field.
pub fn field_value(
    field: FieldId,
    qualifier: &str,
    value: Option<serde_json::Value>,
) -> Result<Option<FieldValue>, IpcError> {
    let bad = || IpcError::BadField(field.as_str().to_string());
    match value {
        None | Some(serde_json::Value::Null) => {
            // «Empty by choice» still needs a fitting qualifier.
            validate(field, qualifier, FieldValue::Text { text: "x".into() })
                .map(|_| ())
                .or_else(|e| match e {
                    coverly_core::metadata::FieldError::BadQualifier => Err(bad()),
                    _ => Ok(()),
                })?;
            Ok(None)
        }
        Some(v) => {
            let parsed: FieldValue = serde_json::from_value(v).map_err(|_| bad())?;
            validate(field, qualifier, parsed)
                .map(Some)
                .map_err(|_| bad())
        }
    }
}

/// An id from the webview, normalised (`None` = «no id»).
pub fn ext_id_value(kind: GameIdKind, value: Option<&str>) -> Result<Option<String>, IpcError> {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(raw) => kind
            .validate(raw)
            .map(Some)
            .ok_or_else(|| IpcError::BadExtId(kind.as_str().to_string())),
    }
}

/// The sheet side of [`AppState`].
impl AppState {
    fn sheet_overrides(&self) -> Overrides {
        Overrides::read(&self.fill_config().overrides_dir.join(OVERRIDES_FILE))
    }

    /// What the person prefers for a game whose file names `rom` regions:
    /// their region order (Ajustes › Coincidencias).
    fn sheet_prefs(&self, rom: &[Region]) -> ResolvePrefs {
        let settings = self.fill_config().settings.fill_settings();
        ResolvePrefs {
            regions: region_codes(&settings.regions, rom),
            ..ResolvePrefs::default()
        }
    }

    /// [`Self::sheet_prefs`] of the game at `rel_path`.
    fn sheet_prefs_at(&self, rel_path: &str) -> ResolvePrefs {
        let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
        let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
        self.sheet_prefs(&parse_name(stem, false).regions)
    }

    /// The keys of a live entry (offline identification).
    fn keys_of(
        &self,
        session: &Session,
        local: u32,
        cache: &Cache,
        known: Vec<(GameIdKind, String)>,
    ) -> GameKeys {
        let cfg = self.fill_config();
        let mut keys = game_keys(
            session,
            local,
            &SystemDb::builtin(),
            cache,
            &self.sheet_overrides(),
            &cfg.endpoints.database,
            known,
        );
        keys.region_order = self.sheet_prefs(&keys.regions).regions;
        keys
    }

    /// The local Switch catalogue when it is on and already downloaded.
    fn local_catalog(&self) -> Option<Arc<coverly_core::catalog::SwitchCatalog>> {
        let cfg = self.fill_config();
        if !cfg.settings.catalogs.switch.enabled || !cfg.data_dir.join(CATALOG_FILE).exists() {
            return None;
        }
        self.switch_catalog(&cfg.data_dir).ok()
    }

    /// GameTDB's own lists when the person turned them on. `create`: also
    /// when none has been downloaded yet.
    pub(crate) fn gametdb_store(&self, create: bool) -> Option<Arc<GametdbStore>> {
        let cfg = self.fill_config();
        if !cfg.settings.sources.metadata.gametdb {
            return None;
        }
        let mut open = self.gametdb.lock().unwrap_or_else(|e| e.into_inner());
        if open.is_none() && (create || cfg.cache_dir.join(GAMETDB_FILE).exists()) {
            match GametdbStore::open(&cfg.cache_dir, &cfg.endpoints.gametdb) {
                Ok(s) => *open = Some(Arc::new(s)),
                Err(e) => log::warn!("GameTDB lists: {e}"),
            }
        }
        open.clone()
    }

    /// The game row of `r`, when the library has recorded it.
    pub(super) fn game_row(&self, r: &GameRef) -> Result<Option<(LibraryDb, GameRow)>, IpcError> {
        let Some(location) = r.location_id.as_deref() else {
            return Ok(None);
        };
        let Some(db) = self.open_library_db()? else {
            return Ok(None);
        };
        match db.game_by_location_path(location, &r.rel_path)? {
            Some(row) => Ok(Some((db, row))),
            None => Ok(None),
        }
    }

    /// The sheet of entry `id` (spec §7.2). Never a request: the local
    /// gather runs when the stored one is missing or a day old.
    pub fn game_sheet(
        &self,
        generation: u64,
        id: u32,
        request: u32,
    ) -> Result<GameSheetView, IpcError> {
        let open = self.open_library(generation)?;
        let r = game_ref(&open, id)?;
        let prefs = self.sheet_prefs_at(&r.rel_path);
        let systems = SystemDb::builtin();
        let found = self.game_row(&r)?;
        let Some((mut db, game)) = found else {
            // Not in the library: what local data says, nothing stored.
            let mut data = SheetData {
                ext_ids: ext_id_views(&[]),
                ..SheetData::default()
            };
            let mut console = None;
            if let Some((session, local)) = &r.live {
                let cache = self.cache()?;
                let keys = self.keys_of(session, *local, &cache, Vec::new());
                let catalog = self.local_catalog();
                let g = gather_offline(
                    &keys,
                    &systems,
                    &cache,
                    catalog.as_deref().map(|c| c as &dyn TitleNames),
                    self.gametdb_store(false).as_deref(),
                    now_unix(),
                );
                data.fields = fields_of(&flat(&g), &[], &prefs);
                console = Some((keys.serials.first().cloned(), keys.title_id));
            } else {
                data.fields = fields_of(&[], &[], &prefs);
            }
            let mut view = GameSheetView::of(request, None, data);
            view.readonly_reason = Some(if r.system_id.is_empty() {
                ReadonlyReason::UnknownSystem
            } else {
                ReadonlyReason::NotInLibrary
            });
            if let Some((serial, title_id)) = console {
                view.serial = serial;
                view.title_id = title_id;
            }
            return Ok(view);
        };
        let mut serial = None;
        let mut title_id = game.title_id.clone();
        if let Some((session, local)) = &r.live {
            let state = db.sheet_state(&game.id)?;
            let now = now_unix();
            let stale = state
                .gathered_at
                .is_none_or(|at| now.saturating_sub(at) > GATHER_TTL_SECS);
            let cache = self.cache()?;
            let (known, blocked) = known_ids(&db, &game.id)?;
            let mut keys = self.keys_of(session, *local, &cache, known);
            keys.blocked_ids = blocked;
            serial = keys.serials.first().cloned();
            if keys.title_id.is_some() {
                title_id = keys.title_id.clone();
            }
            if stale {
                let catalog = self.local_catalog();
                let g = gather_offline(
                    &keys,
                    &systems,
                    &cache,
                    catalog.as_deref().map(|c| c as &dyn TitleNames),
                    self.gametdb_store(false).as_deref(),
                    now,
                );
                store_gathered(&mut db, &game.id, &g, now, false)?;
            }
        }
        let data = sheet_data(&db, &game.id, &[], &prefs)?;
        let mut view = GameSheetView::of(request, Some(game.id.clone()), data);
        view.serial = serial;
        view.title_id = title_id;
        if let Some((session, local)) = &r.live {
            if let Some(entry) = session.entries.get(*local as usize) {
                view.art_origins = origin_views(&db.art_origins(&game.id)?, &entry.art);
            }
            // An image the user put there is theirs, not a changed one.
            view.art_origins.retain(|o| {
                !(o.changed
                    && view
                        .kept_art
                        .iter()
                        .any(|k| k.slot == o.slot && k.source == "upload"))
            });
        }
        if r.live.is_none() {
            view.readonly_reason = Some(ReadonlyReason::Offline);
        } else if game.system_id.is_empty() {
            view.readonly_reason = Some(ReadonlyReason::UnknownSystem);
        } else {
            view.editable = true;
        }
        Ok(view)
    }

    /// The address of the image in slot `media` of entry `id`, when it is
    /// still the one Coverly wrote and its host is a known art server.
    pub fn art_origin_url(
        &self,
        generation: u64,
        id: u32,
        media: Media,
    ) -> Result<String, IpcError> {
        let missing = || IpcError::NotFound("art origin".into());
        let open = self.open_library(generation)?;
        let r = game_ref(&open, id)?;
        let (session, local) = r.live.as_ref().ok_or_else(missing)?;
        let entry = session
            .entries
            .get(*local as usize)
            .ok_or(IpcError::UnknownEntry(id))?;
        let path = entry.art.get(&media).ok_or_else(missing)?;
        let (db, game) = self.game_row(&r)?.ok_or_else(missing)?;
        match origin_of_file(&db.art_origins(&game.id)?, media, path) {
            Some(FileOrigin::Known(o)) => o
                .url
                .filter(|u| crate::prefs::is_art_page(u))
                .ok_or_else(missing),
            _ => Err(missing()),
        }
    }

    /// The editable game of entry `id`: `location-offline` when its drive
    /// is away, `no-game-id` outside the library.
    fn editable_game(&self, generation: u64, id: u32) -> Result<(LibraryDb, GameRow), IpcError> {
        let open = self.open_library(generation)?;
        let r = game_ref(&open, id)?;
        if r.location_id.is_some() && r.live.is_none() {
            return Err(IpcError::LocationOffline {
                volume: r.location_label,
            });
        }
        self.game_row(&r)?.ok_or(IpcError::NoGameId)
    }

    /// «Actualizar desde las fuentes»: the network gather, stored; source
    /// failures are notes on the sheet, never an error.
    pub fn refresh_game_sheet(
        &self,
        generation: u64,
        id: u32,
        request: u32,
    ) -> Result<GameSheetView, IpcError> {
        let open = self.open_library(generation)?;
        let r = game_ref(&open, id)?;
        let Some((session, local)) = r.live.clone() else {
            return Err(IpcError::LocationOffline {
                volume: r.location_label,
            });
        };
        let (mut db, game) = self.game_row(&r)?.ok_or(IpcError::NoGameId)?;
        let cfg = self.fill_config();
        let cache = self.cache()?;
        let systems = SystemDb::builtin();
        let (known, blocked) = known_ids(&db, &game.id)?;
        let mut keys = self.keys_of(&session, local, &cache, known);
        keys.blocked_ids = blocked;
        let http = PoliteHttp::new(UreqHttp::new(&cfg.net), &cfg.net);
        let http = Asking::new(&http, &cfg)
            .with(&self.igdb_config.base, "igdb")
            .with(&self.igdb_config.token_url, "igdb");
        let ss_on = cfg.settings.sources.metadata.screenscraper_text
            && cfg
                .settings
                .sources
                .order
                .iter()
                .any(|e| e.id == "screenscraper" && e.enabled);
        let screenscraper = match (ss_on, cfg.keys.screenscraper_dev.clone()) {
            (true, Some(dev)) if cfg.keys.screenscraper_user.is_some() => {
                Some(ScreenScraperSource::new(
                    &http,
                    &cache,
                    dev,
                    cfg.keys.screenscraper_user.clone(),
                    SsConfig {
                        base: cfg.endpoints.screenscraper.clone(),
                        ..SsConfig::default()
                    },
                ))
            }
            _ => None,
        };
        let igdb = match (&cfg.keys.igdb, cfg.settings.sources.metadata.igdb) {
            (Some((client, secret)), true) => Some(IgdbSource::with_config(
                &http,
                &cache,
                client.clone(),
                secret.clone(),
                self.igdb_config.clone(),
            )),
            _ => None,
        };
        if igdb.is_none() {
            // Off or without keys: nothing of IGDB stays stored (B10).
            coverly_core::metadata::igdb::forget_cached(&cache);
        }
        let catalog = self.local_catalog();
        let gametdb = self.gametdb_store(true);
        let wikidata = cfg.settings.sources.metadata.wikidata.then(|| {
            WikidataSource::new(
                &http,
                &cache,
                WikidataConfig {
                    api: cfg.endpoints.wikidata.clone(),
                    sparql: cfg.endpoints.wikidata_sparql.clone(),
                    ui_lang: self.catalog_locale(&cfg.settings).to_string(),
                    ..WikidataConfig::default()
                },
            )
        });
        let x360db = cfg
            .settings
            .sources
            .metadata
            .x360db
            .then(|| X360dbSource::new(&http, &cache, &cfg.endpoints.x360db));
        let env = GatherEnv {
            http: &http,
            cache: &cache,
            systems: &systems,
            catalog: catalog.as_deref().map(|c| c as &dyn TitleNames),
            database_base: &cfg.endpoints.database,
            screenscraper: screenscraper.as_ref(),
            igdb: igdb.as_ref(),
            gametdb: gametdb
                .as_deref()
                .map(|store| GametdbLists { store, http: &http }),
            wikidata: wikidata.as_ref(),
            x360db: x360db.as_ref(),
            offline: false,
        };
        let now = now_unix();
        let g = gather_online(&keys, &env, now);
        // The refresh may have brought the list of its cartridge's serial.
        add_cartridge_serial(&mut keys, &systems, &cache, None);
        store_gathered(&mut db, &game.id, &g, now, true)?;
        let data = sheet_data(&db, &game.id, &g.live, &self.sheet_prefs(&keys.regions))?;
        let mut view = GameSheetView::of(request, Some(game.id), data);
        view.serial = keys.serials.first().cloned();
        view.title_id = keys.title_id.or(game.title_id);
        view.editable = true;
        Ok(view)
    }

    /// The person's own value for a field (`None` = «empty by choice»).
    pub fn set_game_field(
        &self,
        generation: u64,
        id: u32,
        field: &str,
        qualifier: &str,
        value: Option<serde_json::Value>,
    ) -> Result<GameSheetView, IpcError> {
        let field = field_of(field)?;
        let value = field_value(field, qualifier, value)?;
        let (mut db, game) = self.editable_game(generation, id)?;
        db.set_user_field(&game.id, field, qualifier, value, now_unix())?;
        drop(db);
        self.game_sheet(generation, id, 0)
    }

    /// Back to the sources' value.
    pub fn revert_game_field(
        &self,
        generation: u64,
        id: u32,
        field: &str,
        qualifier: &str,
    ) -> Result<GameSheetView, IpcError> {
        let field = field_of(field)?;
        let (mut db, game) = self.editable_game(generation, id)?;
        db.revert_user_field(&game.id, field, qualifier)?;
        drop(db);
        self.game_sheet(generation, id, 0)
    }

    /// The person's own id of `kind` (`None` = «no id»).
    pub fn set_game_ext_id(
        &self,
        generation: u64,
        id: u32,
        kind: &str,
        value: Option<&str>,
    ) -> Result<GameSheetView, IpcError> {
        let kind = kind_of(kind)?;
        let value = ext_id_value(kind, value)?;
        // The gallery has no «do not guess» for SteamGridDB: a «no id»
        // would only send it back to automatic matching. Reverting does
        // that honestly.
        if value.is_none() && kind == GameIdKind::Steamgriddb {
            return Err(IpcError::BadExtId(kind.as_str().to_string()));
        }
        let (mut db, game) = self.editable_game(generation, id)?;
        db.set_user_ext_id(&game.id, kind, value.clone(), now_unix())?;
        drop(db);
        if kind == GameIdKind::Steamgriddb {
            self.sync_sgdb_choice(generation, id, &game, value.as_deref())?;
        }
        self.game_sheet(generation, id, 0)
    }

    /// Back to the sources' id of `kind`.
    pub fn revert_game_ext_id(
        &self,
        generation: u64,
        id: u32,
        kind: &str,
    ) -> Result<GameSheetView, IpcError> {
        let kind = kind_of(kind)?;
        let (mut db, game) = self.editable_game(generation, id)?;
        db.revert_user_ext_id(&game.id, kind)?;
        drop(db);
        if kind == GameIdKind::Steamgriddb {
            self.sync_sgdb_choice(generation, id, &game, None)?;
        }
        self.game_sheet(generation, id, 0)
    }

    /// Makes the gallery search the SteamGridDB game the sheet names (the
    /// same choice «Cambiar juego» makes); `None` goes back to automatic.
    fn sync_sgdb_choice(
        &self,
        generation: u64,
        id: u32,
        game: &GameRow,
        value: Option<&str>,
    ) -> Result<(), IpcError> {
        let (session, local) = self.entry_session(generation, id)?;
        let rom = session.entries[local as usize].rom.path.clone();
        let stored = value
            .and_then(|v| v.parse::<u64>().ok())
            .map(|sgdb| SgdbGameRef {
                id: sgdb,
                name: game.title.clone(),
                verified: false,
            });
        let cfg = self.fill_config();
        self.update_choices(&cfg, |c| c.set_sgdb_game(&rom, stored))
    }

    /// Records the SteamGridDB game the person picked for entry `id` as
    /// their own `steamgriddb` id, when the entry is a library game on a
    /// connected location (anything else is skipped quietly).
    /// `None` (back to automatic) drops the person's id.
    pub(crate) fn note_sgdb_game(&self, generation: u64, id: u32, sgdb_id: Option<u64>) {
        let Ok((mut db, game)) = self.editable_game(generation, id) else {
            return;
        };
        let result = match sgdb_id {
            Some(sgdb) => db.set_user_ext_id(
                &game.id,
                GameIdKind::Steamgriddb,
                Some(sgdb.to_string()),
                now_unix(),
            ),
            None => db
                .revert_user_ext_id(&game.id, GameIdKind::Steamgriddb)
                .map(|_| ()),
        };
        if let Err(e) = result {
            log::warn!("game {}: SteamGridDB id not saved: {e}", game.id);
        }
    }
}

/// Per-game art in the library (tanda B B13, B17): every pick on a game
/// of «Mi biblioteca» is also kept in the library's own store, so the
/// sheet and an offline game still show it.
impl AppState {
    /// `art-store-full` before a pick when the entry is a library game and
    /// the store is at its cap (nothing is written then).
    pub(crate) fn art_store_room(&self, generation: u64, id: u32) -> Result<(), IpcError> {
        let Ok((_, _)) = self.editable_game(generation, id) else {
            return Ok(());
        };
        if art_store::store_used(self.library_dir()) >= self.art_store_cap {
            return Err(IpcError::ArtStoreFull);
        }
        Ok(())
    }

    /// Keeps the image now chosen for `media` of entry `id` in the library
    /// store and records it as the game's choice. `source` names where it
    /// came from when no pin says it (`upload` for a file from disk, the
    /// source of a searched image). Failures are logged: the pick stands.
    pub(crate) fn keep_pick(&self, generation: u64, id: u32, media: Media, source: Option<&str>) {
        let Ok((mut db, game)) = self.editable_game(generation, id) else {
            return;
        };
        let Ok((session, local)) = self.entry_session(generation, id) else {
            return;
        };
        let rom = session.entries[local as usize].rom.path.clone();
        let cfg = self.fill_config();
        let choices = self.read_choices();
        let choice = source
            .is_none()
            .then(|| choices.get(&rom).and_then(|g| g.slots.get(&media)).cloned())
            .flatten();
        // The kept original (a slot the layout lacks, an animated image),
        // else the file the layout holds now.
        let kept = choice.as_ref().and_then(|c| {
            let (sha1, ext) = (c.sha1.as_deref()?, c.ext.as_deref()?);
            let path = kept_path(&cfg.overrides_dir.join(CHOICES_DIR), sha1, ext)?;
            Some((path, ext.to_string()))
        });
        let file = kept.or_else(|| {
            let path = crate::state::art_target(&session, local, media).ok()?;
            let ext = path.extension()?.to_string_lossy().to_lowercase();
            Some((path, ext))
        });
        let Some((path, ext)) = file else {
            return;
        };
        let Ok(bytes) = std::fs::read(&path) else {
            log::warn!(
                "game {}: the chosen {} could not be read",
                game.id,
                media.key()
            );
            return;
        };
        let ext = if ext == "jpeg" {
            "jpg".to_string()
        } else {
            ext
        };
        let sha1 =
            match art_store::keep_capped(self.library_dir(), &bytes, &ext, self.art_store_cap) {
                Ok(sha1) => Some(sha1),
                Err(ArtStoreError::Full) => {
                    log::warn!("game {}: the library's art store is full", game.id);
                    None
                }
                Err(e) => {
                    log::warn!("game {}: chosen {} not kept: {e}", game.id, media.key());
                    return;
                }
            };
        let now = now_unix();
        let source = match (&choice, source) {
            (Some(c), None) => c.source.clone(),
            (_, Some(s)) => s.to_string(),
            (None, None) => "upload".to_string(),
        };
        let art = KeptArt {
            slot: media,
            ext: sha1.as_ref().map(|_| ext.clone()),
            sha1,
            source,
            url: choice
                .as_ref()
                .map(|c| c.url.clone())
                .filter(|u| !u.is_empty()),
            asset_id: choice.as_ref().and_then(|c| c.asset_id),
            author: choice.as_ref().and_then(|c| c.author.clone()),
            language: choice.as_ref().and_then(|c| c.language.clone()),
            bytes: u64::try_from(bytes.len()).ok(),
            style: choice.as_ref().and_then(|c| c.style.clone()),
            size: coverly_core::image::probe_dimensions(&bytes)
                .or_else(|| choice.as_ref().and_then(|c| c.size)),
            animated: choice.as_ref().is_some_and(|c| c.animated),
            // The pin's own time, so the reconcile sees the same image and
            // leaves the pin (and its job) as it is.
            chosen_at: Some(choice.as_ref().map_or(now, |c| c.chosen_at)),
        };
        if let Err(e) = db.choose_art(&game.id, &art, now) {
            log::warn!("game {}: chosen {} not recorded: {e}", game.id, media.key());
        }
    }

    /// «Quitar»: the game has no chosen image for `media` any more.
    pub(crate) fn unkeep_pick(&self, generation: u64, id: u32, media: Media) {
        let Ok((mut db, game)) = self.editable_game(generation, id) else {
            return;
        };
        if let Err(e) = db.unchoose_art(&game.id, media) {
            log::warn!(
                "game {}: chosen {} not forgotten: {e}",
                game.id,
                media.key()
            );
        }
    }

    /// After «Deshacer» on a slot: the pin before it becomes the game's
    /// choice again, or none.
    pub(crate) fn rekeep_pick(&self, generation: u64, id: u32, media: Media) {
        let Ok((session, local)) = self.entry_session(generation, id) else {
            return;
        };
        let rom = session.entries[local as usize].rom.path.clone();
        let pinned = self
            .read_choices()
            .get(&rom)
            .is_some_and(|g| g.slots.contains_key(&media));
        if pinned {
            self.keep_pick(generation, id, media, None);
        } else {
            self.unkeep_pick(generation, id, media);
        }
    }

    /// The image the library keeps for `media` of entry `id`, connected or
    /// not (an offline game's kept art, B17).
    pub fn read_kept_art(
        &self,
        generation: u64,
        id: u32,
        media: Media,
    ) -> Result<Vec<u8>, IpcError> {
        let open = self.open_library(generation)?;
        let r = game_ref(&open, id)?;
        let missing = || IpcError::NotFound(format!("no kept {}", media.key()));
        let (db, game) = self.game_row(&r)?.ok_or_else(missing)?;
        let art = db
            .chosen_art(&game.id)?
            .into_iter()
            .find(|a| a.slot == media)
            .ok_or_else(missing)?;
        let (Some(sha1), Some(ext)) = (art.sha1.as_deref(), art.ext.as_deref()) else {
            return Err(missing());
        };
        let path = art_store::path_of(self.library_dir(), sha1, ext).ok_or_else(missing)?;
        std::fs::read(path).map_err(|_| missing())
    }
}

/// Every stored row of a gather, flattened (a sheet that is not stored).
fn flat(g: &Gathered) -> Vec<FieldRow> {
    g.by_source
        .iter()
        .flat_map(|(_, rows)| rows.iter().cloned())
        .collect()
}

/// The ids a gather uses (the person's own first) and the kinds they
/// marked «no id».
fn known_ids(
    db: &LibraryDb,
    game_id: &str,
) -> Result<coverly_core::metadata::gather::KnownIds, IpcError> {
    Ok(coverly_core::metadata::gather::known_ids(
        &db.ext_ids(game_id)?,
    ))
}
