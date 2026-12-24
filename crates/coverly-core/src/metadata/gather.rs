//! Putting a game's sheet together (tanda B B4, B5, §6.3): offline from
//! what Coverly already has (cached DATs and `metadat/` files, the Switch
//! catalogue, the file name), online on request (missing DAT and
//! `metadat/` files, ScreenScraper with the user's account, IGDB with the
//! user's Twitch app). Opening a sheet only ever runs [`gather_offline`].

use std::collections::BTreeMap;

use super::fields::{validate, FieldId, FieldValue};
use super::gametdb::{lookup_gametdb, region_name, rows_from_dat_meta, sheet_dat};
use super::gametdb_store::{gametdb_db, rows_from_game, GametdbLists, GametdbStore};
use super::gametdb_xml::GametdbError;
use super::igdb::IgdbSource;
use super::libretro_meta::{cached_rows, cartridge_serial, MetadatStore};
use super::source::{FieldRow, GameIdKind, SourceId, SourceNote};
use super::titledb::rows_from_catalog;
use super::wikidata::{WikidataAsk, WikidataSource};
use super::x360db::X360dbSource;
use crate::cache::Cache;
use crate::catalog::TitleNames;
use crate::consoles::TitleKind;
use crate::identify::dat::{DatError, DatStore};
use crate::identify::hash::HashOutcome;
use crate::identify::names::{parse_name, Region};
use crate::identify::title_ids::TitleIds;
use crate::library::variants::{variants_of_name, Variant, VariantSource};
use crate::library::{LibraryDb, LibraryDbError};
use crate::net::Http;
use crate::sources::screenscraper::ScreenScraperSource;
use crate::sources::SourceError;
use crate::systems::{System, SystemDb};

/// What the gather knows about one game.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameKeys {
    pub system_id: String,
    /// The identification DAT's game name, when identified.
    pub canonical: Option<String>,
    /// CRC32 of the primary file (hex), when hashed.
    pub crc32: Option<String>,
    pub size: u64,
    /// The hashes ScreenScraper may be asked with (online only).
    pub hash: Option<HashOutcome>,
    pub file_name: String,
    pub serials: Vec<String>,
    /// Switch title id (hex), when read.
    pub title_id: Option<String>,
    /// PlayStation content id, when read.
    pub content_id: Option<String>,
    /// What the header says the file is (a game, an update, a DLC).
    pub title_kind: TitleKind,
    /// The title parsed from the file name.
    pub file_title: String,
    pub regions: Vec<Region>,
    /// The person's region order as codes ([`region_codes`]), for the one
    /// name a source gives per region.
    ///
    /// [`region_codes`]: crate::matching::region_codes
    pub region_order: Vec<String>,
    /// Ids already known, one per kind, the person's own first (see
    /// [`known_ids`]).
    pub known_ids: Vec<(GameIdKind, String)>,
    /// Kinds the person marked «no id»: the source of that kind is not
    /// asked to guess (no hash or title search).
    pub blocked_ids: Vec<GameIdKind>,
}

/// The ids a gather may use and the kinds the person blocked.
pub type KnownIds = (Vec<(GameIdKind, String)>, Vec<GameIdKind>);

/// The ids a gather may use from the stored rows: one per kind, the
/// person's own value winning over any source's; a «no id» of the
/// person's own blocks the kind (returned apart, its sources' ids dropped).
pub fn known_ids(rows: &[super::store::ExtIdRow]) -> KnownIds {
    let mut ids: Vec<(GameIdKind, String)> = Vec::new();
    let mut blocked = Vec::new();
    for r in rows.iter().filter(|r| r.source == SourceId::User) {
        match &r.value {
            Some(v) => ids.push((r.kind, v.clone())),
            None => blocked.push(r.kind),
        }
    }
    for r in rows.iter().filter(|r| r.source != SourceId::User) {
        let taken = ids.iter().any(|(k, _)| *k == r.kind) || blocked.contains(&r.kind);
        if let (false, Some(v)) = (taken, &r.value) {
            ids.push((r.kind, v.clone()));
        }
    }
    (ids, blocked)
}

/// What a gather found: rows per source that answered (a source that
/// failed or has nothing cached is absent, so its stored rows stay), the
/// ids each gave, IGDB's live values and a note per source.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gathered {
    pub by_source: Vec<(SourceId, Vec<FieldRow>)>,
    pub ext_ids: Vec<(SourceId, Vec<(GameIdKind, String)>)>,
    /// IGDB values: shown, never stored (B10).
    pub live: Vec<FieldRow>,
    pub notes: BTreeMap<SourceId, SourceNote>,
    /// Variant labels per gathered source (tanda C C5): `nointro` from the
    /// identification DAT name and its BIOS mark, `screenscraper` from the
    /// ROM flags. A source absent here leaves its stored row as it is.
    pub variants: Vec<(VariantSource, Vec<Variant>)>,
}

impl Gathered {
    fn put(&mut self, source: SourceId, rows: Vec<FieldRow>) {
        let note = if rows.is_empty() {
            SourceNote::NotFound
        } else {
            SourceNote::Ok
        };
        self.notes.insert(source, note);
        self.by_source.retain(|(s, _)| *s != source);
        self.by_source.push((source, rows));
    }

    /// Rows found offline only count when there are some: an empty cache
    /// is not «the source has nothing».
    fn put_found(&mut self, source: SourceId, rows: Vec<FieldRow>) {
        if rows.is_empty() {
            self.notes.entry(source).or_insert(SourceNote::NotFound);
        } else {
            self.put(source, rows);
        }
    }
}

/// Every source a refresh may ask, in one place.
pub struct GatherEnv<'a> {
    pub http: &'a dyn Http,
    pub cache: &'a Cache,
    pub systems: &'a SystemDb,
    pub catalog: Option<&'a dyn TitleNames>,
    /// The libretro-database base (`hosts::DATABASE_BASE` or a test mock).
    pub database_base: &'a str,
    /// ScreenScraper with the user's account, when on.
    pub screenscraper: Option<&'a ScreenScraperSource<'a>>,
    /// IGDB with the user's Twitch app, when on.
    pub igdb: Option<&'a IgdbSource<'a>>,
    /// GameTDB's own lists, when on.
    pub gametdb: Option<GametdbLists<'a>>,
    /// Wikidata, when on.
    pub wikidata: Option<&'a WikidataSource<'a>>,
    /// x360db, when on.
    pub x360db: Option<&'a X360dbSource<'a>>,
    /// No network at all (the app's offline switch, `--offline`).
    pub offline: bool,
}

/// The title of the identification DAT's name (`Golden Sun (USA)` →
/// `Golden Sun`), and the file's own title and regions.
fn local_rows(keys: &GameKeys, now: i64) -> (Vec<FieldRow>, Vec<FieldRow>) {
    let text = |t: &str| crate::sources::clean_text(t, 256).map(|text| FieldValue::Text { text });
    let row = |field: FieldId, source: SourceId, v: Option<FieldValue>| {
        v.and_then(|v| validate(field, "", v).ok())
            .map(|v| FieldRow::new(field, "", source, v, now))
    };
    let nointro: Vec<FieldRow> = keys
        .canonical
        .as_deref()
        .and_then(|c| {
            row(
                FieldId::Title,
                SourceId::Nointro,
                text(&parse_name(c, false).title),
            )
        })
        .into_iter()
        .collect();
    let mut scan: Vec<FieldRow> = row(FieldId::Title, SourceId::Scan, text(&keys.file_title))
        .into_iter()
        .collect();
    let regions: Vec<String> = keys
        .regions
        .iter()
        .filter_map(|r| region_name(*r))
        .collect();
    if !regions.is_empty() {
        scan.extend(row(
            FieldId::Region,
            SourceId::Scan,
            Some(FieldValue::List { items: regions }),
        ));
    }
    (nointro, scan)
}

fn titledb_rows(keys: &GameKeys, catalog: Option<&dyn TitleNames>, now: i64) -> Vec<FieldRow> {
    let (Some(catalog), Some(tid)) = (catalog, keys.title_id.as_deref()) else {
        return Vec::new();
    };
    let Ok(tid) = u64::from_str_radix(tid.trim(), 16) else {
        return Vec::new();
    };
    catalog
        .title(tid)
        .map(|t| rows_from_catalog(&t, now))
        .unwrap_or_default()
}

/// GameTDB's rows: from its own list when there is one, and what only the
/// DAT libretro-database hosts has (a description) beside them.
fn gametdb_rows(
    cache: &Cache,
    store: Option<&GametdbStore>,
    keys: &GameKeys,
    now: i64,
) -> Vec<FieldRow> {
    let ids = TitleIds {
        serials: keys.serials.clone(),
        ..TitleIds::default()
    };
    let mut rows = store
        .and_then(|s| s.lookup(&keys.system_id, &ids))
        .map(|g| rows_from_game(&g, now))
        .unwrap_or_default();
    for r in dat_rows(cache, keys, now) {
        if !rows.iter().any(|x| x.field == r.field) {
            rows.push(r);
        }
    }
    rows
}

fn dat_rows(cache: &Cache, keys: &GameKeys, now: i64) -> Vec<FieldRow> {
    lookup_gametdb(
        cache,
        &keys.system_id,
        keys.canonical.as_deref(),
        &keys.serials,
    )
    .ok()
    .flatten()
    .map(|(_, meta)| rows_from_dat_meta(&meta, now))
    .unwrap_or_default()
}

/// The sheet from local data only: never a request (opening a panel).
/// `gametdb`: GameTDB's own lists, when the person turned them on.
pub fn gather_offline(
    keys: &GameKeys,
    systems: &SystemDb,
    cache: &Cache,
    catalog: Option<&dyn TitleNames>,
    gametdb: Option<&GametdbStore>,
    now: i64,
) -> Gathered {
    let mut g = Gathered::default();
    let (nointro, scan) = local_rows(keys, now);
    if keys.canonical.is_some() {
        g.put(SourceId::Nointro, nointro);
    }
    if let Some(canonical) = keys.canonical.as_deref() {
        let mut set = variants_of_name(canonical);
        let bios = systems.get(&keys.system_id).is_some_and(|system| {
            crate::identify::dat::dat_sources(system)
                .iter()
                .any(|dat| cache.dat_game_is_bios(dat, canonical).unwrap_or(false))
        });
        if bios {
            set.insert(Variant::NotGame);
        }
        g.variants
            .push((VariantSource::Nointro, set.into_iter().collect()));
    }
    g.put(SourceId::Scan, scan);
    if sheet_dat(&keys.system_id).is_some() {
        g.put_found(SourceId::Gametdb, gametdb_rows(cache, gametdb, keys, now));
    }
    if let Some(system) = systems.get(&keys.system_id) {
        g.put_found(
            SourceId::Libretro,
            cached_rows(cache, system, keys.crc32.as_deref(), &keys.serials, now),
        );
    }
    if keys.system_id == "switch" {
        g.put_found(SourceId::Titledb, titledb_rows(keys, catalog, now));
    }
    g
}

fn note_of_dat(e: &DatError) -> SourceNote {
    use crate::net::NetError;
    match e {
        DatError::Net(NetError::Offline(_) | NetError::Timeout) => SourceNote::Offline,
        _ => SourceNote::Error,
    }
}

fn note_of_list(e: &GametdbError) -> SourceNote {
    use crate::net::NetError;
    match e {
        GametdbError::Net(NetError::Offline(_) | NetError::Timeout) => SourceNote::Offline,
        _ => SourceNote::Error,
    }
}

/// Completes `keys` with the serial of a cartridge, which its CRC32 names
/// and its header does not: from the lists already here, or with `store`
/// downloading the system's.
pub fn add_cartridge_serial(
    keys: &mut GameKeys,
    systems: &SystemDb,
    cache: &Cache,
    store: Option<&MetadatStore<'_>>,
) {
    if !keys.serials.is_empty() || keys.title_id.is_some() {
        return;
    }
    if let (Some(system), Some(hash)) = (systems.get(&keys.system_id), &keys.hash) {
        // The sheet does without it when the list cannot be read.
        let serial = cartridge_serial(cache, store, system, hash);
        keys.serials.extend(serial.ok().flatten());
    }
}

/// «Actualizar desde las fuentes»: the offline gather, plus the missing
/// DAT and `metadat/` files, ScreenScraper and IGDB when they are on. With
/// `env.offline` nothing is requested and the network sources say so.
pub fn gather_online(keys: &GameKeys, env: &GatherEnv, now: i64) -> Gathered {
    let metadat = MetadatStore::new(env.http, env.cache, env.database_base);
    let mut keys = keys.clone();
    let online = (!env.offline).then_some(&metadat);
    add_cartridge_serial(&mut keys, env.systems, env.cache, online);
    let keys = &keys;
    let store = env.gametdb.map(|l| l.store);
    let mut g = gather_offline(keys, env.systems, env.cache, env.catalog, store, now);
    for (on, source) in [
        (env.screenscraper.is_some(), SourceId::Screenscraper),
        (env.igdb.is_some(), SourceId::Igdb),
        (env.wikidata.is_some(), SourceId::Wikidata),
        (env.x360db.is_some(), SourceId::X360db),
    ] {
        let note = match (on, env.offline) {
            (false, _) => SourceNote::Off,
            (true, true) => SourceNote::Offline,
            (true, false) => continue,
        };
        g.notes.insert(source, note);
    }
    if env.offline {
        return g;
    }
    let system = env.systems.get(&keys.system_id);
    // GameTDB: its own list when on and its DAT, then the same lookup.
    if let Some(dat) = sheet_dat(&keys.system_id) {
        let list = match env.gametdb {
            Some(l) if gametdb_db(&keys.system_id).is_some() => l
                .store
                .ensure(l.http, &keys.system_id, now, false)
                .err()
                .map(|e| note_of_list(&e)),
            _ => None,
        };
        let dat = DatStore::new(env.http, env.cache, env.database_base)
            .ensure(dat)
            .err()
            .map(|e| note_of_dat(&e));
        let rows = gametdb_rows(env.cache, store, keys, now);
        match list.or(dat) {
            // Failed with nothing local: the stored rows stay.
            Some(note) if rows.is_empty() => {
                g.notes.insert(SourceId::Gametdb, note);
            }
            _ => g.put(SourceId::Gametdb, rows),
        }
    }
    if let Some(system) = system {
        match metadat.fetch_rows(system, keys.crc32.as_deref(), &keys.serials, now) {
            Ok(rows) => g.put(SourceId::Libretro, rows),
            Err(e) => {
                g.notes.insert(SourceId::Libretro, note_of_dat(&e));
            }
        }
    }
    if let (Some(ss), Some(system)) = (env.screenscraper, system) {
        screenscraper(&mut g, ss, system, keys, now);
    }
    if let Some(x) = env.x360db {
        let id = keys.title_id.as_deref();
        match id
            .filter(|_| keys.system_id == "xbox360")
            .map_or(Ok(None), |id| x.find(id))
        {
            Ok(Some(game)) => g.put(SourceId::X360db, game.rows(now)),
            Ok(None) => {
                g.notes.insert(SourceId::X360db, SourceNote::NotFound);
            }
            Err(e) => {
                g.notes.insert(SourceId::X360db, SourceNote::of_error(&e));
            }
        }
    }
    // Before IGDB, which is then asked by an exact id.
    let slug = env.wikidata.and_then(|w| wikidata(&mut g, w, keys, now));
    if env.igdb.is_some() && keys.blocked_ids.contains(&GameIdKind::Igdb) {
        // «No id» of the person's own: IGDB is not asked to guess.
        g.notes.insert(SourceId::Igdb, SourceNote::NotFound);
    } else if let (Some(igdb), Some(system)) = (env.igdb, system) {
        let title = g
            .by_source
            .iter()
            .find(|(s, _)| *s == SourceId::Nointro)
            .and_then(|(_, rows)| rows.first())
            .and_then(|r| match &r.value {
                Some(FieldValue::Text { text }) => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_else(|| keys.file_title.clone());
        let mut known = keys.known_ids.clone();
        for (_, ids) in &g.ext_ids {
            known.extend(
                ids.iter()
                    .filter(|(k, _)| !keys.blocked_ids.contains(k))
                    .cloned(),
            );
        }
        let by_slug = match &slug {
            Some(s) if !known.iter().any(|(k, _)| *k == GameIdKind::Igdb) => igdb.id_of_slug(s),
            _ => Ok(None),
        };
        let found = by_slug.and_then(|id| {
            known.extend(id.map(|id| (GameIdKind::Igdb, id.to_string())));
            igdb.find(system, &title, &known)
        });
        match found {
            Ok(Some(game)) => {
                g.notes.insert(SourceId::Igdb, SourceNote::Ok);
                g.live = game.fields;
                g.ext_ids.push((SourceId::Igdb, game.ext_ids));
            }
            Ok(None) => {
                g.notes.insert(SourceId::Igdb, SourceNote::NotFound);
            }
            Err(e) => {
                g.notes.insert(SourceId::Igdb, SourceNote::of_error(&e));
            }
        }
    }
    g
}

/// What Wikidata has about the game; returns its IGDB slug. The ids of
/// its answer never replace the person's own (see [`known_ids`]).
fn wikidata(g: &mut Gathered, w: &WikidataSource<'_>, keys: &GameKeys, now: i64) -> Option<String> {
    let ids = TitleIds {
        title_id: keys.title_id.clone(),
        content_id: keys.content_id.clone(),
        kind: keys.title_kind,
        ..TitleIds::default()
    };
    let blocked = keys.blocked_ids.contains(&GameIdKind::Wikidata);
    let Some(ask) = WikidataAsk::of(&keys.system_id, &ids).filter(|_| !blocked) else {
        g.notes.insert(SourceId::Wikidata, SourceNote::NotFound);
        return None;
    };
    match w.find(&ask) {
        Ok(Some(game)) => {
            g.put(SourceId::Wikidata, game.rows(w.lang(), now));
            g.ext_ids.push((SourceId::Wikidata, game.ids));
            game.igdb_slug
        }
        Ok(None) => {
            g.notes.insert(SourceId::Wikidata, SourceNote::NotFound);
            None
        }
        Err(e) => {
            g.notes.insert(SourceId::Wikidata, SourceNote::of_error(&e));
            None
        }
    }
}

fn screenscraper(
    g: &mut Gathered,
    ss: &ScreenScraperSource<'_>,
    system: &System,
    keys: &GameKeys,
    now: i64,
) {
    let Some(sid) = system.screenscraper else {
        g.notes
            .insert(SourceId::Screenscraper, SourceNote::NotFound);
        return;
    };
    if keys.blocked_ids.contains(&GameIdKind::Screenscraper) {
        // «No id» of the person's own: no hash or name search.
        g.notes
            .insert(SourceId::Screenscraper, SourceNote::NotFound);
        return;
    }
    let gameid = keys
        .known_ids
        .iter()
        .find(|(k, _)| *k == GameIdKind::Screenscraper)
        .map(|(_, v)| v.as_str());
    let serial = keys.serials.first().map(String::as_str);
    let mut answer: Result<_, SourceError> =
        ss.sheet(sid, &keys.file_name, keys.hash.as_ref(), gameid, serial);
    // Its DAT knows this dump and ScreenScraper does not: by the serial.
    let known_dump = gameid.is_none() && keys.hash.is_some() && keys.canonical.is_some();
    if matches!(answer, Ok(None)) && known_dump && serial.is_some() {
        answer = ss.sheet(sid, &keys.file_name, None, None, serial);
    }
    match answer {
        Ok(Some(sheet)) => {
            let flags: Vec<Variant> = sheet
                .variants
                .iter()
                .filter_map(|v| Variant::parse(v))
                .collect();
            g.variants.push((VariantSource::Screenscraper, flags));
            let (rows, ids) = sheet.rows(now, &keys.region_order);
            g.put(SourceId::Screenscraper, rows);
            g.ext_ids.push((SourceId::Screenscraper, ids));
        }
        Ok(None) => {
            g.notes
                .insert(SourceId::Screenscraper, SourceNote::NotFound);
        }
        Err(e) => {
            g.notes
                .insert(SourceId::Screenscraper, SourceNote::of_error(&e));
        }
    }
}

/// Stores a gather: one replace per storable source that answered (user
/// rows untouched; IGDB values never written), the ids of each source
/// (IGDB's included: ids, not content) and the sheet state. `refreshed`
/// marks a «Actualizar desde las fuentes» run.
pub fn store_gathered(
    db: &mut LibraryDb,
    game_id: &str,
    g: &Gathered,
    now: i64,
    refreshed: bool,
) -> Result<(), LibraryDbError> {
    for (source, rows) in &g.by_source {
        if source.storable() {
            db.replace_source_fields(game_id, *source, rows, now)?;
        }
    }
    for (source, ids) in &g.ext_ids {
        if *source != SourceId::User {
            db.replace_source_ext_ids(game_id, *source, ids, now)?;
        }
    }
    for (source, variants) in &g.variants {
        db.replace_source_variants(game_id, *source, variants, now)
            .map_err(|e| match e {
                crate::library::play::PlayError::Db(d) => d,
                other => LibraryDbError::Io(other.to_string()),
            })?;
    }
    let mut state = db.sheet_state(game_id)?;
    state.gathered_at = Some(now);
    if refreshed {
        state.refreshed_at = Some(now);
    }
    for (source, note) in &g.notes {
        state.notes.insert(*source, *note);
    }
    db.set_sheet_state(game_id, &state)
}
