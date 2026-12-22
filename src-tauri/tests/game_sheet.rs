//! The game sheet commands (tanda B spec §7.2): read from the library
//! database and local data only, edited per field, kept across a rename
//! and a rescan, read-only for an offline location and a loose folder.

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use common::write;
use coverly_core::consoles::testing::gc_header;
use coverly_core::credentials::MemoryStore;
use coverly_core::fill::Endpoints;
use coverly_core::identify::dat::parse_clrmamepro;
use coverly_core::identify::sniff::fixtures;
use coverly_core::metadata::{FieldId, FieldValue, GameIdKind, SourceId};
use coverly_core::net::testing::{png_bytes, MockServer};
use coverly_core::net::NetConfig;
use coverly_core::profiles::Media;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::library::sheet::{GameSheetView, ReadonlyReason};
use coverly_roms_lib::library::view::{ArtMark, LibraryView};
use coverly_roms_lib::state::{AppState, SgdbGamePick};
use serde_json::json;
use tempfile::TempDir;

const GC_DAT: &str = "dat/Nintendo - GameCube.dat";

/// One GameCube game as the GameTDB DAT at libretro-database writes it
/// (synthetic values).
const DAT: &str = r#"clrmamepro ( name "Nintendo - GameCube" )
game (
	name "Test Game (USA)"
	serial "GTSE01"
	developer "Retro Test Studio"
	publisher "Test Publisher"
	releaseyear 2003
	users 2
	region "USA"
	rom ( name "Test Game (USA).iso" size 1459978240 crc 0A0B0C0D serial "GTSE01" )
)
"#;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    resolver: Arc<FakeResolver>,
    server: MockServer,
}

impl Fx {
    fn new() -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        fs::create_dir_all(base.join("ROMS")).unwrap();
        let resolver = Arc::new(FakeResolver::new([(base.as_path(), "uuid:DISK")]));
        Fx {
            _tmp: tmp,
            base,
            resolver,
            server: MockServer::start(),
        }
    }

    /// Every endpoint on the mock server, which answers nothing: a test
    /// reads its requests to prove none was made.
    fn state(&self) -> AppState {
        let mut cfg = FillConfig::new(self.base.join("cache"), self.base.join("data"));
        let base = self.server.base();
        cfg.endpoints = Endpoints {
            libretro: base.clone(),
            libretro_raw: base.clone(),
            database: base.clone(),
            gametdb: base.clone(),
            gametdb_art: base.clone(),
            wikidata: base.clone(),
            wikidata_sparql: base.clone(),
            x360db: base.clone(),
            steamgriddb: base.clone(),
            screenscraper: base,
        };
        cfg.net = NetConfig {
            retries: 0,
            ..NetConfig::default()
        };
        AppState::new(self.base.join("config"), cfg)
            .with_volume_resolver(self.resolver.clone())
            .with_credentials(Arc::new(MemoryStore::default()))
    }

    fn main(&self) -> PathBuf {
        self.base.join("ROMS")
    }
}

/// A disc image small enough for a test whose header names `id6`.
fn gc_iso(id6: &str) -> Vec<u8> {
    let mut bytes = gc_header(id6, false);
    bytes.resize(0x2000, 0);
    bytes
}

/// A library with one GameCube game on its main location, the GameTDB
/// DAT cached, opened.
fn gamecube_library(f: &Fx) -> (AppState, LibraryView) {
    write(&f.main(), "GC/Test Game (USA).iso", &gc_iso("GTSE01"));
    let st = f.state();
    let games = parse_clrmamepro(DAT).unwrap();
    st.cache()
        .unwrap()
        .replace_dat_games(GC_DAT, &games)
        .unwrap();
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[f.main().display().to_string()],
    )
    .unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    (st, view)
}

fn field(sheet: &GameSheetView, id: FieldId) -> &coverly_core::metadata::sheet::SheetFieldView {
    sheet
        .fields
        .iter()
        .find(|f| f.field == id && f.qualifier.is_empty())
        .unwrap_or_else(|| panic!("no {id:?} in the sheet"))
}

fn list(items: &[&str]) -> FieldValue {
    FieldValue::List {
        items: items.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn game_sheet_uses_no_network() {
    let f = Fx::new();
    let (st, view) = gamecube_library(&f);
    assert_eq!(view.entries.len(), 1);
    let sheet = st.game_sheet(view.generation, 0, 7).unwrap();
    assert_eq!(sheet.request, 7);
    assert!(sheet.editable);
    assert!(sheet.game_id.is_some());
    let developer = field(&sheet, FieldId::Developer);
    assert_eq!(developer.value, Some(list(&["Retro Test Studio"])));
    assert_eq!(developer.origin, Some(SourceId::Gametdb));
    assert!(!developer.edited);
    assert_eq!(sheet.ext_ids.len(), GameIdKind::ALL.len());
    assert!(sheet.gathered_at.is_some());
    assert!(
        f.server.requests().is_empty(),
        "opening a sheet made a request: {:?}",
        f.server.requests()
    );
}

#[test]
fn edit_survives_refresh_location_and_rename() {
    let f = Fx::new();
    let (st, view) = gamecube_library(&f);
    let sheet = st
        .set_game_field(
            view.generation,
            0,
            "publisher",
            "",
            Some(json!({"kind": "list", "items": ["Mine"]})),
        )
        .unwrap();
    let id = sheet.game_id.clone().unwrap();
    let publisher = field(&sheet, FieldId::Publisher);
    assert_eq!(publisher.value, Some(list(&["Mine"])));
    assert!(publisher.edited);
    assert_eq!(publisher.origin, Some(SourceId::User));
    let location = view.locations[0].id.clone().unwrap();
    let view = st
        .refresh_location(view.generation, &location, &mut |_| {})
        .unwrap();
    fs::rename(
        f.main().join("GC/Test Game (USA).iso"),
        f.main().join("GC/Renamed Game (USA).iso"),
    )
    .unwrap();
    let view = st
        .refresh_location(view.generation, &location, &mut |_| {})
        .unwrap();
    assert_eq!(view.entries[0].name, "Renamed Game (USA)");
    let sheet = st.game_sheet(view.generation, 0, 1).unwrap();
    assert_eq!(sheet.game_id.as_deref(), Some(id.as_str()), "same game");
    let publisher = field(&sheet, FieldId::Publisher);
    assert_eq!(publisher.value, Some(list(&["Mine"])));
    assert!(publisher.edited);
}

#[test]
fn revert_returns_to_source() {
    let f = Fx::new();
    let (st, view) = gamecube_library(&f);
    st.game_sheet(view.generation, 0, 1).unwrap();
    st.set_game_field(
        view.generation,
        0,
        "developer",
        "",
        Some(json!({"kind": "list", "items": ["Someone"]})),
    )
    .unwrap();
    // «Empty by choice» is an edit too.
    let sheet = st
        .set_game_field(view.generation, 0, "players", "", None)
        .unwrap();
    assert_eq!(field(&sheet, FieldId::Players).value, None);
    assert!(field(&sheet, FieldId::Players).edited);
    let sheet = st
        .revert_game_field(view.generation, 0, "developer", "")
        .unwrap();
    let developer = field(&sheet, FieldId::Developer);
    assert_eq!(developer.value, Some(list(&["Retro Test Studio"])));
    assert_eq!(developer.origin, Some(SourceId::Gametdb));
    assert!(!developer.edited);
    assert!(developer
        .alternatives
        .iter()
        .all(|a| a.source != SourceId::User));
}

#[test]
fn offline_location_is_read_only() {
    let f = Fx::new();
    let tiny = f.base.join("TinyExt");
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write(
        &tiny,
        "Arcade/GBA/Delta (USA).gba",
        &fixtures::gba_tagged(4),
    );
    f.resolver.mount(&tiny, "uuid:TINY");
    let st = f.state();
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[f.main().display().to_string()],
    )
    .unwrap();
    st.add_library_root(&tiny.join("Arcade").display().to_string())
        .unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let delta = view.entries.iter().find(|e| e.location == 1).unwrap().id;
    st.set_game_field(
        view.generation,
        delta,
        "genres",
        "",
        Some(json!({"kind": "list", "items": ["Puzzle"]})),
    )
    .unwrap();
    f.resolver.unmount(&tiny);
    fs::rename(&tiny, f.base.join("away")).unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let delta = view.entries.iter().find(|e| e.location == 1).unwrap().id;
    let sheet = st.game_sheet(view.generation, delta, 3).unwrap();
    assert!(!sheet.editable);
    assert_eq!(sheet.readonly_reason, Some(ReadonlyReason::Offline));
    assert_eq!(
        field(&sheet, FieldId::Genres).value,
        Some(list(&["Puzzle"])),
        "the stored sheet still shows"
    );
    assert_eq!(
        st.set_game_field(view.generation, delta, "genres", "", None)
            .unwrap_err(),
        IpcError::LocationOffline {
            volume: "TinyExt".into()
        }
    );
    assert!(matches!(
        st.refresh_game_sheet(view.generation, delta, 4),
        Err(IpcError::LocationOffline { .. })
    ));
    let json = serde_json::to_value(&sheet).unwrap();
    assert_eq!(json["readonly_reason"], "offline");
}

#[test]
fn folder_mode_sheet_is_read_only() {
    let f = Fx::new();
    write(&f.main(), "GC/Test Game (USA).iso", &gc_iso("GTSE01"));
    let st = f.state();
    let games = parse_clrmamepro(DAT).unwrap();
    st.cache()
        .unwrap()
        .replace_dat_games(GC_DAT, &games)
        .unwrap();
    let view = st
        .open(
            &f.main(),
            Some("coverly-library"),
            &SystemDb::builtin(),
            &mut |_| {},
        )
        .unwrap();
    let sheet = st.game_sheet(view.generation, 0, 2).unwrap();
    assert!(!sheet.editable);
    assert_eq!(sheet.readonly_reason, Some(ReadonlyReason::NotInLibrary));
    assert_eq!(sheet.game_id, None);
    assert_eq!(
        field(&sheet, FieldId::Developer).value,
        Some(list(&["Retro Test Studio"])),
        "local data still shows"
    );
    assert_eq!(
        st.set_game_field(view.generation, 0, "developer", "", None)
            .unwrap_err(),
        IpcError::NoGameId
    );
    let json = serde_json::to_value(&sheet).unwrap();
    assert_eq!(json["readonly_reason"], "not-in-library");
}

#[test]
fn bad_values_are_refused() {
    let f = Fx::new();
    let (st, view) = gamecube_library(&f);
    let g = view.generation;
    assert_eq!(
        st.set_game_field(
            g,
            0,
            "players",
            "",
            Some(json!({"kind": "players", "min": 0, "max": 2}))
        )
        .unwrap_err(),
        IpcError::BadField("players".into())
    );
    assert!(matches!(
        st.set_game_field(
            g,
            0,
            "publisher",
            "",
            Some(json!({"kind": "text", "text": "x"}))
        ),
        Err(IpcError::BadField(_))
    ));
    assert!(matches!(
        st.set_game_field(g, 0, "nope", "", None),
        Err(IpcError::BadField(_))
    ));
    assert!(matches!(
        st.set_game_field(g, 0, "developer", "es", None),
        Err(IpcError::BadField(_))
    ));
    assert_eq!(
        st.set_game_ext_id(g, 0, "wikidata", Some("42"))
            .unwrap_err(),
        IpcError::BadExtId("wikidata".into())
    );
    assert!(matches!(
        st.set_game_ext_id(g, 0, "myspace", Some("1")),
        Err(IpcError::BadExtId(_))
    ));
    let sheet = st.set_game_ext_id(g, 0, "wikidata", Some("q42")).unwrap();
    let wikidata = sheet
        .ext_ids
        .iter()
        .find(|e| e.kind == GameIdKind::Wikidata)
        .unwrap();
    assert_eq!(wikidata.value.as_deref(), Some("Q42"));
    assert!(wikidata.edited);
    assert!(wikidata.link);
    assert_eq!(
        serde_json::to_value(IpcError::BadExtId("wikidata".into())).unwrap(),
        json!({"code": "bad-ext-id", "detail": "wikidata"})
    );
    assert_eq!(
        serde_json::to_value(IpcError::NoGameId).unwrap(),
        json!({"code": "no-game-id"})
    );
    assert_eq!(
        serde_json::to_value(IpcError::ArtStoreFull).unwrap(),
        json!({"code": "art-store-full"})
    );
}

#[test]
fn ext_id_links_are_built_in_rust() {
    use coverly_roms_lib::prefs::ext_id_url;
    assert_eq!(
        ext_id_url("wikidata", "q42").unwrap(),
        "https://www.wikidata.org/wiki/Q42"
    );
    assert_eq!(
        ext_id_url("steam", "620").unwrap(),
        "https://store.steampowered.com/app/620/"
    );
    assert_eq!(
        ext_id_url("igdb", "1942").unwrap(),
        "https://www.igdb.com/g/1hy"
    );
    assert!(ext_id_url("store", "9NBLGGH4R315").is_err(), "no page");
    assert!(ext_id_url("steam", "620/../x").is_err());
    assert!(ext_id_url("steam", "https://example.com").is_err());
}

#[test]
fn set_sgdb_game_writes_ext_id() {
    let f = Fx::new();
    write(
        &f.main(),
        "GBA/Golden Sun (USA).gba",
        &fixtures::gba_tagged(1),
    );
    let st = f.state();
    st.set_credential("steamgriddb-api-key", "sk-test").unwrap();
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[f.main().display().to_string()],
    )
    .unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    f.server.serve_json(
        "/games/id/5248",
        r#"{"success":true,"data":{"id":5248,"name":"Golden Sun","verified":true}}"#,
    );
    st.set_sgdb_game(view.generation, 0, Some(SgdbGamePick::Id { id: 5248 }))
        .unwrap();
    let sheet = st.game_sheet(view.generation, 0, 1).unwrap();
    let sgdb = sheet
        .ext_ids
        .iter()
        .find(|e| e.kind == GameIdKind::Steamgriddb)
        .unwrap();
    assert_eq!(sgdb.value.as_deref(), Some("5248"));
    assert!(sgdb.edited);
    // Back to automatic drops the person's id.
    st.set_sgdb_game(view.generation, 0, None).unwrap();
    let sheet = st.game_sheet(view.generation, 0, 2).unwrap();
    let sgdb = sheet
        .ext_ids
        .iter()
        .find(|e| e.kind == GameIdKind::Steamgriddb)
        .unwrap();
    assert_eq!(sgdb.value, None);
}

#[test]
fn steamgriddb_ext_id_sets_choice() {
    let f = Fx::new();
    write(
        &f.main(),
        "GBA/Golden Sun (USA).gba",
        &fixtures::gba_tagged(1),
    );
    let st = f.state();
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[f.main().display().to_string()],
    )
    .unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    st.set_game_ext_id(view.generation, 0, "steamgriddb", Some("5248"))
        .unwrap();
    let choices = fs::read_to_string(f.base.join("data/art-choices.json")).unwrap();
    assert!(choices.contains("5248"), "{choices}");
    // No «do not guess» for SteamGridDB: refused, the pick stays.
    assert!(matches!(
        st.set_game_ext_id(view.generation, 0, "steamgriddb", None),
        Err(IpcError::BadExtId(_))
    ));
    let choices = fs::read_to_string(f.base.join("data/art-choices.json")).unwrap();
    assert!(choices.contains("5248"), "{choices}");
    st.revert_game_ext_id(view.generation, 0, "steamgriddb")
        .unwrap();
    let choices = fs::read_to_string(f.base.join("data/art-choices.json")).unwrap();
    assert!(!choices.contains("5248"), "{choices}");
    assert!(f.server.requests().is_empty());
}

// --- Per-game art kept by the library (Task 16) ---

/// A library on `ROMS` (Alpha) and `TinyExt/Arcade` (Delta), opened.
fn two_locations(f: &Fx, st: &AppState) -> (LibraryView, PathBuf) {
    let tiny = f.base.join("TinyExt");
    write(&f.main(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write(
        &tiny,
        "Arcade/GBA/Delta (USA).gba",
        &fixtures::gba_tagged(4),
    );
    f.resolver.mount(&tiny, "uuid:TINY");
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[f.main().display().to_string()],
    )
    .unwrap();
    st.add_library_root(&tiny.join("Arcade").display().to_string())
        .unwrap();
    (st.open_my_library(&mut |_| {}).unwrap(), tiny)
}

fn pick_file(f: &Fx) -> PathBuf {
    let file = f.base.join("pick.png");
    fs::write(&file, png_bytes(300, 400)).unwrap();
    file
}

#[test]
fn chosen_art_survives_rename_and_rescan() {
    let f = Fx::new();
    let (st, view) = gamecube_library(&f);
    st.set_entry_art_from_file(view.generation, 0, Media::Cover, &pick_file(&f))
        .unwrap();
    let sheet = st.game_sheet(view.generation, 0, 1).unwrap();
    assert_eq!(sheet.kept_art.len(), 1);
    assert_eq!(sheet.kept_art[0].slot, Media::Cover);
    assert_eq!(sheet.kept_art[0].source, "upload");
    assert_eq!(sheet.kept_art[0].size, Some((300, 400)));
    assert!(sheet.kept_art[0].stored);
    fs::rename(
        f.main().join("GC/Test Game (USA).iso"),
        f.main().join("GC/Renamed Game (USA).iso"),
    )
    .unwrap();
    let location = view.locations[0].id.clone().unwrap();
    let view = st
        .refresh_location(view.generation, &location, &mut |_| {})
        .unwrap();
    let sheet = st.game_sheet(view.generation, 0, 2).unwrap();
    assert_eq!(sheet.kept_art.len(), 1, "kept across the rename");
    assert!(sheet.kept_art[0].stored);
    // «Quitar» forgets it.
    let view = st.open_my_library(&mut |_| {}).unwrap();
    st.set_entry_art_from_file(view.generation, 0, Media::Cover, &pick_file(&f))
        .unwrap();
    st.remove_entry_art(view.generation, 0, Media::Cover)
        .unwrap();
    assert!(st
        .game_sheet(view.generation, 0, 3)
        .unwrap()
        .kept_art
        .is_empty());
}

#[test]
fn offline_game_shows_kept_marks() {
    let f = Fx::new();
    let st = f.state();
    let (view, tiny) = two_locations(&f, &st);
    let delta = view.entries.iter().find(|e| e.location == 1).unwrap().id;
    st.set_entry_art_from_file(view.generation, delta, Media::Cover, &pick_file(&f))
        .unwrap();
    f.resolver.unmount(&tiny);
    fs::rename(&tiny, f.base.join("away")).unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let delta = view.entries.iter().find(|e| e.location == 1).unwrap();
    assert_eq!(delta.art.cover, ArtMark::Kept);
    assert_eq!(delta.art.screenshot, ArtMark::Unsupported);
}

#[test]
fn read_kept_art_returns_bytes_for_offline_game() {
    let f = Fx::new();
    let st = f.state();
    let (view, tiny) = two_locations(&f, &st);
    let delta = view.entries.iter().find(|e| e.location == 1).unwrap().id;
    st.set_entry_art_from_file(view.generation, delta, Media::Cover, &pick_file(&f))
        .unwrap();
    f.resolver.unmount(&tiny);
    fs::rename(&tiny, f.base.join("away")).unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let delta = view.entries.iter().find(|e| e.location == 1).unwrap().id;
    let bytes = st
        .read_kept_art(view.generation, delta, Media::Cover)
        .unwrap();
    assert_eq!(
        coverly_core::image::probe_dimensions(&bytes),
        Some((300, 400))
    );
    assert!(matches!(
        st.read_kept_art(view.generation, delta, Media::Logo),
        Err(IpcError::NotFound(_))
    ));
}

#[test]
fn art_store_full_is_reported() {
    let f = Fx::new();
    let st = f.state().with_art_store_cap(0);
    let (view, _) = two_locations(&f, &st);
    assert_eq!(
        st.set_entry_art_from_file(view.generation, 0, Media::Cover, &pick_file(&f))
            .unwrap_err(),
        IpcError::ArtStoreFull
    );
    let entry = view.entries.iter().find(|e| e.id == 0).unwrap();
    assert!(!f
        .main()
        .join(&entry.rel_path)
        .with_extension("png")
        .exists());
    assert!(st
        .game_sheet(view.generation, 0, 1)
        .unwrap()
        .kept_art
        .is_empty());
}
