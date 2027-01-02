//! «Copia de la biblioteca» (tanda D spec T19–T24): export to one
//! `.coverly-library` file and import into a new or empty library.

use std::collections::BTreeSet;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use coverly_core::cache::mtime_ns;
use coverly_core::credentials::{CredentialKey, CredentialStore, MemoryStore};
use coverly_core::library::art_origins::ArtOrigin;
use coverly_core::library::art_store::{self, KeptArt};
use coverly_core::library::collections::NewCollection;
use coverly_core::library::export::{
    ExportError, ExportParts, Manifest, EXPORT_FORMAT, EXPORT_VERSION,
};
use coverly_core::library::snapshot::{
    self, FileRole, GameKind, ScannedFile, ScannedGame, ScannedRoot,
};
use coverly_core::library::{ForbiddenDirs, LibraryDb, SCHEMA_VERSION};
use coverly_core::profiles::Media;
use coverly_core::volumes::testing::FakeResolver;
use sha1::{Digest, Sha1};
use tempfile::TempDir;

const ART: ExportParts = ExportParts {
    art: true,
    devices: false,
};

pub struct Fx {
    pub tmp: TempDir,
    pub base: PathBuf,
    pub lib: PathBuf,
    pub db: LibraryDb,
    pub fake: FakeResolver,
    pub card: PathBuf,
    pub root: PathBuf,
    pub root_id: String,
    pub games: Vec<String>,
    pub art_sha1: String,
}

fn png(shade: u8) -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(3, 3, image::Rgba([shade, 1, 2, 255]));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn put(root: &Path, rel: &str, bytes: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

fn scanned_file(root: &Path, rel: &str) -> ScannedFile {
    let m = std::fs::metadata(root.join(rel)).unwrap();
    ScannedFile {
        rel_path: rel.to_string(),
        role: FileRole::Rom,
        size: m.len(),
        mtime_ns: mtime_ns(m.modified().unwrap()),
        crc32: None,
        version: None,
    }
}

/// A library with one location on a card, two games, a tag, a manual
/// collection and one chosen stored image.
pub fn fx() -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let lib = base.join("Library");
    let mut db = LibraryDb::open(&lib).unwrap();
    let fake = FakeResolver::new([(base.as_path(), "uuid:DISK")]);
    let card = base.join("CARD");
    fake.mount(&card, "uuid:CARD");
    let root = card.join("ROMS");
    std::fs::create_dir_all(&root).unwrap();
    db.create_library(
        "Mi biblioteca",
        "coverly-library",
        std::slice::from_ref(&root),
        &["coverly-library".to_string()],
        &ForbiddenDirs::default(),
        &fake,
    )
    .unwrap();
    let root_id = db.roots(&fake).unwrap()[0].id.clone();
    put(&root, "SFC/Alpha.sfc", &[1u8; 2048]);
    put(&root, "SFC/Beta.sfc", &[2u8; 4096]);
    // Key files beside the games: never read, never exported.
    put(
        &root,
        "switch/prod.keys",
        b"KEY-FILE-CONTENT-NEVER-EXPORTED",
    );
    put(
        &root,
        "switch/title.keys",
        b"TITLE-KEYS-CONTENT-NEVER-EXPORTED",
    );
    let games = ["SFC/Alpha.sfc", "SFC/Beta.sfc"]
        .iter()
        .map(|rel| ScannedGame {
            system_id: "snes".into(),
            title: Path::new(rel).file_stem().unwrap().to_string_lossy().into(),
            rel_path: rel.to_string(),
            kind: GameKind::Base,
            region: None,
            version: None,
            title_id: None,
            content_key: None,
            version_group: None,
            files: vec![scanned_file(&root, rel)],
        })
        .collect();
    snapshot::sync(
        &mut db,
        &root_id,
        &ScannedRoot {
            games,
            readable: true,
            unread: Vec::new(),
            sizes: Default::default(),
        },
        100,
    )
    .unwrap();
    let mut games: Vec<String> = db
        .conn()
        .prepare("SELECT id FROM games ORDER BY rel_path")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    games.sort();
    db.tag_games(&games[..1], &["Difícil".to_string()], &[], &fake, 101)
        .unwrap();
    db.create_collection(
        NewCollection {
            name: "Favoritos de verano".into(),
            games: games.clone(),
            ..NewCollection::default()
        },
        102,
    )
    .unwrap();
    let art_sha1 = art_store::keep(&lib, &png(9), "png").unwrap();
    db.choose_art(
        &games[0],
        &KeptArt::stored(Media::Cover, &art_sha1, "png", "steamgriddb"),
        103,
    )
    .unwrap();
    db.set_art_origins(&[(
        games[0].clone(),
        ArtOrigin {
            slot: Media::Cover,
            sha1: "ab".repeat(20),
            source: "gametdb".into(),
            url: Some("https://art.gametdb.com/wii/cover/EN/GTSE01.png".into()),
            author: None,
            language: Some("en".into()),
            format: "png".into(),
            size: (160, 224),
            bytes: 9000,
            written_at: 104,
        },
    )])
    .unwrap();
    Fx {
        tmp,
        base,
        lib,
        db,
        fake,
        card,
        root,
        root_id,
        games,
        art_sha1,
    }
}

fn out_dir(f: &Fx) -> PathBuf {
    let d = f.base.join("Exports");
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn export(f: &Fx, with_art: bool) -> PathBuf {
    let dest = out_dir(f).join("Mi biblioteca.coverly-library");
    f.db.export_to(
        &dest,
        ExportParts {
            art: with_art,
            devices: false,
        },
        &ForbiddenDirs::default(),
        std::slice::from_ref(&f.root),
        false,
    )
    .unwrap()
    .path
}

fn entry_names(file: &Path) -> Vec<String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| zip.by_index(i).unwrap().name().unwrap().to_string())
        .collect()
}

fn read_entry(file: &Path, name: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file).unwrap()).unwrap();
    let mut out = Vec::new();
    zip.by_name(name).unwrap().read_to_end(&mut out).unwrap();
    out
}

fn manifest_of(file: &Path) -> Manifest {
    serde_json::from_slice(&read_entry(file, "manifest.json")).unwrap()
}

fn sha1_hex(bytes: &[u8]) -> String {
    Sha1::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// ------------------------------------------------------------------ export

#[test]
fn export_has_exactly_manifest_db_and_art() {
    let f = fx();
    let file = export(&f, true);
    assert_eq!(
        file.extension().unwrap(),
        "coverly-library",
        "{}",
        file.display()
    );
    let names: BTreeSet<String> = entry_names(&file).into_iter().collect();
    let art = format!("art/{}/{}.png", &f.art_sha1[..2], f.art_sha1);
    assert_eq!(
        names,
        BTreeSet::from(["manifest.json".to_string(), "library.sqlite3".into(), art])
    );
    // Nothing left behind: no temp files beside the copy or in the library.
    let beside: Vec<_> = std::fs::read_dir(file.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(beside, ["Mi biblioteca.coverly-library"]);
    assert!(std::fs::read_dir(&f.lib).unwrap().all(|e| !e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .contains("export")));
}

#[test]
fn manifest_counts_and_sha1() {
    let f = fx();
    let file = export(&f, true);
    let m = manifest_of(&file);
    assert_eq!(m.format, EXPORT_FORMAT);
    assert_eq!(m.version, EXPORT_VERSION);
    assert_eq!(m.schema, SCHEMA_VERSION);
    assert_eq!(m.library.name, "Mi biblioteca");
    assert_eq!(
        (
            m.counts.games,
            m.counts.locations,
            m.counts.collections,
            m.counts.tags,
            m.counts.art
        ),
        (2, 1, 1, 1, 1)
    );
    assert_eq!(m.db_sha1, sha1_hex(&read_entry(&file, "library.sqlite3")));
    assert_eq!(m.art.len(), 1);
    assert_eq!(m.art[0].sha1, f.art_sha1);
    assert_eq!(
        sha1_hex(&read_entry(&file, &m.art[0].path)),
        f.art_sha1,
        "art bytes as stored"
    );
    assert_eq!(m.locations.len(), 1);
    let loc = &m.locations[0];
    assert_eq!(loc.id, f.root_id);
    assert_eq!(loc.volume_id, "uuid:CARD");
    assert_eq!(loc.games, 2);
    assert_eq!(Path::new(&loc.last_path), f.root);
}

#[test]
fn no_secrets_in_archive() {
    let f = fx();
    let store = MemoryStore::default();
    for (i, k) in CredentialKey::ALL.iter().enumerate() {
        store.set(*k, &format!("SECRET-VALUE-{i}-zq9")).unwrap();
    }
    let file = export(&f, true);
    let bytes = std::fs::read(&file).unwrap();
    let mut all = bytes.clone();
    // The database inflated too: a secret could hide under compression.
    all.extend(read_entry(&file, "library.sqlite3"));
    all.extend(read_entry(&file, "manifest.json"));
    let text = String::from_utf8_lossy(&all);
    for (i, _) in CredentialKey::ALL.iter().enumerate() {
        assert!(!text.contains(&format!("SECRET-VALUE-{i}-zq9")));
    }
    for content in [
        "KEY-FILE-CONTENT-NEVER-EXPORTED",
        "TITLE-KEYS-CONTENT-NEVER-EXPORTED",
    ] {
        assert!(!text.contains(content), "{content}");
    }
    // Key files are never even listed: the scan never saw them as games.
    assert!(!text.contains("prod.keys"));
    assert!(!text.contains("title.keys"));
    assert_eq!(
        entry_names(&file)
            .iter()
            .filter(|n| !n.starts_with("art/"))
            .count(),
        2
    );
}

#[test]
fn without_art_option() {
    let f = fx();
    let file = export(&f, false);
    let names = entry_names(&file);
    assert_eq!(names, ["manifest.json", "library.sqlite3"]);
    let m = manifest_of(&file);
    assert!(m.art.is_empty());
    assert_eq!(m.counts.art, 0);
    let with = f.db.export_size(ART).unwrap();
    let without = f.db.export_size(ExportParts::default()).unwrap();
    assert_eq!(with - without, png(9).len() as u64);
}

#[test]
fn refuses_inside_location_and_never_replaces() {
    let f = fx();
    let inside = f.root.join("copy.coverly-library");
    let err =
        f.db.export_to(
            &inside,
            ART,
            &ForbiddenDirs::default(),
            std::slice::from_ref(&f.root),
            false,
        )
        .unwrap_err();
    assert_eq!(err.code(), "forbidden-dir");
    assert!(!inside.exists());
    let app = f.base.join("AppData");
    std::fs::create_dir_all(&app).unwrap();
    let forbidden = ForbiddenDirs {
        home: None,
        app: vec![app.clone()],
    };
    let err =
        f.db.export_to(&app.join("x.coverly-library"), ART, &forbidden, &[], false)
            .unwrap_err();
    assert!(matches!(err, ExportError::ForbiddenDir));

    let first = export(&f, true);
    std::fs::write(&first, b"precious").unwrap();
    let second = export(&f, true);
    assert_eq!(
        second.file_name().unwrap(),
        "Mi biblioteca (2).coverly-library"
    );
    assert_eq!(std::fs::read(&first).unwrap(), b"precious");
    let forced =
        f.db.export_to(&first, ART, &ForbiddenDirs::default(), &[], true)
            .unwrap();
    assert_eq!(forced.path, first);
    assert_ne!(std::fs::read(&first).unwrap(), b"precious");
}

#[test]
fn offline_locations_export_fine() {
    let f = fx();
    f.fake.unmount(&f.card);
    std::fs::remove_dir_all(&f.card).unwrap();
    let file = export(&f, true);
    let m = manifest_of(&file);
    assert_eq!(m.counts.games, 2);
    assert_eq!(m.locations[0].games, 2);
    assert!(f.games.len() == 2);
}

// ------------------------------------------------------------------ import

use coverly_core::library::export::{
    apply_import, inspect, library_is_empty, remove_expired_staging, undo_import, ImportPreview,
    MatchState,
};

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// Every row of every table, as text, table by table.
fn dump_all(conn: &rusqlite::Connection) -> Vec<(String, Vec<String>)> {
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    tables
        .into_iter()
        .map(|t| {
            let mut st = conn.prepare(&format!("SELECT * FROM \"{t}\"")).unwrap();
            let n = st.column_count();
            let mut rows: Vec<String> = st
                .query_map([], |r| {
                    Ok((0..n)
                        .map(|i| format!("{:?}", r.get::<_, rusqlite::types::Value>(i).unwrap()))
                        .collect::<Vec<_>>()
                        .join("|"))
                })
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            rows.sort();
            (t, rows)
        })
        .collect()
}

/// The library folder's entries, without import staging folders.
fn listing(dir: &Path) -> BTreeSet<String> {
    match std::fs::read_dir(dir) {
        Ok(rd) => rd
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => BTreeSet::new(),
    }
}

fn staging_dirs(dir: &Path) -> Vec<String> {
    listing(dir)
        .into_iter()
        .filter(|n| n.starts_with("import-"))
        .collect()
}

/// Rewrites a copy: `edit` gets every entry (name, bytes) to change; the
/// manifest's `db_sha1` follows the database unless `keep_sha`.
fn rezip(src: &Path, out: &Path, keep_sha: bool, edit: impl FnOnce(&mut Vec<(String, Vec<u8>)>)) {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(src).unwrap()).unwrap();
    let mut entries: Vec<(String, Vec<u8>)> = (0..zip.len())
        .map(|i| {
            let mut e = zip.by_index(i).unwrap();
            let mut b = Vec::new();
            e.read_to_end(&mut b).unwrap();
            (e.name().unwrap().to_string(), b)
        })
        .collect();
    edit(&mut entries);
    if !keep_sha {
        let db = entries
            .iter()
            .find(|(n, _)| n == "library.sqlite3")
            .map(|(_, b)| sha1_hex(b));
        if let (Some(db), Some(m)) = (db, entries.iter_mut().find(|(n, _)| n == "manifest.json")) {
            let mut v: serde_json::Value = serde_json::from_slice(&m.1).unwrap();
            v["db_sha1"] = serde_json::Value::String(db);
            m.1 = serde_json::to_vec(&v).unwrap();
        }
    }
    let mut w = zip::ZipWriter::new(std::fs::File::create(out).unwrap());
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (n, b) in entries {
        w.start_file(n, opts).unwrap();
        std::io::Write::write_all(&mut w, &b).unwrap();
    }
    w.finish().unwrap();
}

/// Runs `sql` on the copy's database (rewritten in place in `entries`).
fn edit_db(entries: &mut [(String, Vec<u8>)], sql: &str) {
    let tmp = TempDir::new().unwrap();
    let p = tmp.path().join("db.sqlite3");
    let e = entries
        .iter_mut()
        .find(|(n, _)| n == "library.sqlite3")
        .unwrap();
    std::fs::write(&p, &e.1).unwrap();
    {
        let c = rusqlite::Connection::open(&p).unwrap();
        c.pragma_update(None, "journal_mode", "DELETE").unwrap();
        c.execute_batch(sql).unwrap();
    }
    e.1 = std::fs::read(&p).unwrap();
}

fn edit_manifest(entries: &mut [(String, Vec<u8>)], f: impl FnOnce(&mut serde_json::Value)) {
    let m = entries
        .iter_mut()
        .find(|(n, _)| n == "manifest.json")
        .unwrap();
    let mut v: serde_json::Value = serde_json::from_slice(&m.1).unwrap();
    f(&mut v);
    m.1 = serde_json::to_vec(&v).unwrap();
}

fn import_into(f: &Fx, file: &Path, dir: &Path) -> ImportPreview {
    inspect(file, dir, &f.fake, now()).unwrap()
}

#[test]
fn round_trip_into_empty_dir() {
    let f = fx();
    let file = export(&f, true);
    let target = f.base.join("New");
    assert!(library_is_empty(&target).unwrap());
    let before = listing(&target);
    let preview = import_into(&f, &file, &target);
    assert_eq!(preview.manifest.counts.games, 2);
    assert_eq!((preview.art_ok, preview.art_bad), (1, 0));
    assert_eq!(preview.locations.len(), 1);
    assert_eq!(preview.locations[0].state, MatchState::Connected);
    assert_eq!(preview.locations[0].games, 2);
    // The preview wrote nothing but its staging folder.
    let mut after = listing(&target);
    after.retain(|n| !n.starts_with("import-"));
    assert_eq!(after, before);

    let report =
        apply_import(&target, &preview, &f.fake, &ForbiddenDirs::default(), now()).unwrap();
    assert_eq!(report.aside, None);
    assert_eq!((report.art_copied, report.art_skipped), (1, 0));
    assert_eq!((report.rebound, report.offline), (0, 0));
    assert!(staging_dirs(&target).is_empty());
    let new = LibraryDb::open(&target).unwrap();
    let v: i32 = new
        .conn()
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(v, SCHEMA_VERSION);
    assert_eq!(dump_all(new.conn()), dump_all(f.db.conn()));
    let origins = new.art_origins(&f.games[0]).unwrap();
    assert_eq!(origins, f.db.art_origins(&f.games[0]).unwrap());
    assert_eq!(origins.len(), 1);
    let art = art_store::path_of(&target, &f.art_sha1, "png").unwrap();
    assert_eq!(std::fs::read(art).unwrap(), png(9));
    assert!(!library_is_empty(&target).unwrap());
}

#[test]
fn older_v4_export_migrates_on_import() {
    let f = fx();
    let file = export(&f, false);
    let old = f.base.join("old.coverly-library");
    rezip(&file, &old, false, |entries| {
        edit_db(
            entries,
            "DROP TABLE device_templates; DROP TABLE device_left; DROP TABLE device_held;
             DROP TABLE device_picks; DROP TABLE device_rules; DROP TABLE device_item_rules;
             DROP TABLE device_collections; DROP TABLE device_files; DROP TABLE device_games; DROP TABLE device_systems;
             DROP TABLE device_places; DROP TABLE device_storages; DROP TABLE devices;
             DROP TABLE file_evidence;
             DROP TABLE art_origins; ALTER TABLE art_assets DROP COLUMN language;
             ALTER TABLE art_assets DROP COLUMN bytes;
             DROP TABLE game_parts; DROP TABLE location_rules; DROP TABLE import_games;
             ALTER TABLE roots DROP COLUMN disk_total; ALTER TABLE roots DROP COLUMN disk_free;
             ALTER TABLE roots DROP COLUMN disk_seen_at; ALTER TABLE files DROP COLUMN link_key;
             ALTER TABLE games DROP COLUMN demo_of; ALTER TABLE imports DROP COLUMN from_root;
             ALTER TABLE imports DROP COLUMN settled;
             DROP TABLE game_integrity; DROP TABLE game_achievements;
             ALTER TABLE files DROP COLUMN changed_at; PRAGMA user_version = 4;",
        );
        edit_manifest(entries, |m| m["schema"] = 4.into());
    });
    let target = f.base.join("New");
    let preview = import_into(&f, &old, &target);
    assert_eq!(preview.manifest.schema, 4);
    apply_import(&target, &preview, &f.fake, &ForbiddenDirs::default(), now()).unwrap();
    let new = LibraryDb::open(&target).unwrap();
    let v: i32 = new
        .conn()
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(v, SCHEMA_VERSION);
    let games: i64 = new
        .conn()
        .query_row("SELECT count(*) FROM games", [], |r| r.get(0))
        .unwrap();
    assert_eq!(games, 2);
    // Migrated after its own backup.
    assert_eq!(LibraryDb::backups(&target).len(), 1);
}

/// A copy of a library that was moving games: the move's games and the
/// disk figures belong to the other computer and do not come along.
#[test]
fn v6_library_exports_and_imports() {
    let f = fx();
    f.db.conn()
        .execute_batch(&format!(
            "INSERT INTO imports (id, library_id, root_id, from_root, settled, source_path, mode, status, started_at)
               SELECT '3f0c9f0e-1111-4222-8333-444455556666', library_id, id, id, 0, '/x', 'move', 'paused', 1 FROM roots;
             INSERT INTO import_games VALUES ('3f0c9f0e-1111-4222-8333-444455556666', '{g}', 0, 'a', 'b', 'a', 'b', 1);
             INSERT INTO game_parts (game_id, part, bytes, files) VALUES ('{g}', 'base', 5, 1);
             INSERT INTO location_rules SELECT 'snes', id FROM roots;
             UPDATE roots SET disk_total = 10, disk_free = 5, disk_seen_at = 1;",
            g = f.games[0]
        ))
        .unwrap();
    let file = export(&f, false);
    let target = f.base.join("New");
    let preview = import_into(&f, &file, &target);
    apply_import(&target, &preview, &f.fake, &ForbiddenDirs::default(), now()).unwrap();
    let new = LibraryDb::open(&target).unwrap();
    let n = |sql: &str| -> i64 { new.conn().query_row(sql, [], |r| r.get(0)).unwrap() };
    assert_eq!(n("SELECT count(*) FROM import_games"), 0);
    assert_eq!(n("SELECT count(*) FROM imports WHERE settled = 0"), 0);
    assert_eq!(n("SELECT count(*) FROM roots WHERE disk_total IS NOT NULL OR disk_free IS NOT NULL OR disk_seen_at IS NOT NULL"), 0);
    assert_eq!(n("SELECT count(*) FROM game_parts"), 1);
    assert_eq!(n("SELECT count(*) FROM location_rules"), 1);
}

fn count_in(db: &LibraryDb, table: &str) -> i64 {
    db.conn()
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

/// One device whose texts are in no other row of the library.
fn device_sql(rel_path: &str) -> String {
    format!(
        "INSERT INTO devices (id, library_id, position, nickname, icon, profile_id, added_at)
           SELECT 'd77', id, 0, 'Consola-de-Prueba-77', 'handheld', 'anbernic-stock', 1 FROM libraries;
         INSERT INTO device_storages (id, device_id, position, kind, volume_id, volume_weak, rel_path, last_path, card_id)
           VALUES ('s77', 'd77', 0, 'path', 'uuid:X', 0, '{rel_path}', '/Volumes/PERSONAL-77',
             '77777777777777777777777777777777');
         INSERT INTO file_evidence (root_id, rel_path, size, mtime_ns, evidence_json)
           SELECT id, 'GBA/Evidencia-77.gba', 1, 1, '[]' FROM roots;
         INSERT INTO device_picks (device_id, game_id, take) SELECT 'd77', id, 1 FROM games;
         INSERT INTO device_left SELECT 's77', 'roms/Dejado-77-' || id, id, 'base', 1, 1, '', '', 1, 'j' FROM games;
         INSERT INTO device_held SELECT 's77', id, 1 FROM games;
         INSERT INTO device_rules (device_id, game_id, part, take) SELECT 'd77', id, 'extras:user:Categoria-77', 0 FROM games;
         INSERT INTO device_item_rules SELECT 'd77', id, 'DLC/Elegido-77.nsp', 1 FROM games;
         INSERT INTO device_templates SELECT 't77', id, 'Plantilla-77', '[]' FROM libraries;"
    )
}

/// The file may be shared: neither the rows nor what they leave in free
/// pages (devices spec V43).
#[test]
fn devices_never_leave_in_an_export() {
    let f = fx();
    f.db.conn().execute_batch(&device_sql("")).unwrap();
    let file = export(&f, false);
    let db = read_entry(&file, "library.sqlite3");
    for text in [
        "Consola-de-Prueba-77",
        "PERSONAL-77",
        "Evidencia-77",
        "Categoria-77",
        "Elegido-77",
        "Dejado-77",
        "Plantilla-77",
        "77777777777777777777777777777777",
    ] {
        assert!(
            !db.windows(text.len()).any(|w| w == text.as_bytes()),
            "{text}"
        );
    }
    assert_eq!(count_in(&f.db, "devices"), 1);
    assert_eq!(count_in(&f.db, "file_evidence"), 1);
}

#[test]
fn an_imported_file_brings_no_devices() {
    let f = fx();
    let file = export(&f, false);
    let edited = f.base.join("edited.coverly-library");
    rezip(&file, &edited, false, |e| {
        edit_db(e, &device_sql("../../etc"))
    });
    let target = f.base.join("New");
    let preview = import_into(&f, &edited, &target);
    apply_import(&target, &preview, &f.fake, &ForbiddenDirs::default(), now()).unwrap();
    let new = LibraryDb::open(&target).unwrap();
    for table in [
        "devices",
        "device_storages",
        "file_evidence",
        "device_picks",
        "device_rules",
        "device_item_rules",
        "device_left",
        "device_held",
        "device_templates",
    ] {
        assert_eq!(count_in(&new, table), 0, "{table}");
    }
    assert_eq!(count_in(&new, "games"), 2);
}

#[test]
fn import_games_path_leaving_location_is_refused() {
    for column in ["from_rel", "to_rel", "unit_from", "unit_to"] {
        let f = fx();
        f.db.conn()
            .execute_batch(&format!(
                "INSERT INTO imports (id, library_id, root_id, source_path, mode, status, started_at)
                   SELECT '3f0c9f0e-1111-4222-8333-444455556666', library_id, id, '/x', 'move', 'paused', 1 FROM roots;
                 INSERT INTO import_games VALUES ('3f0c9f0e-1111-4222-8333-444455556666', '{}', 0, 'a', 'b', 'a', 'b', 1);
                 UPDATE import_games SET {column} = '../x';",
                f.games[0]
            ))
            .unwrap();
        let file = export(&f, false);
        let err = inspect(&file, &f.base.join("New"), &f.fake, now()).unwrap_err();
        assert_eq!(err.code(), "import-format", "{column}");
    }
}

#[test]
fn non_empty_library_refused() {
    let f = fx();
    let file = export(&f, true);
    // The source library itself is not empty.
    let err = inspect(&file, &f.lib, &f.fake, now()).unwrap_err();
    assert_eq!(err.code(), "library-not-empty");
    assert!(staging_dirs(&f.lib).is_empty());

    // A game added between the preview and the apply.
    let target = f.base.join("New");
    let preview = import_into(&f, &file, &target);
    std::fs::create_dir_all(&target).unwrap();
    let mut late = LibraryDb::open(&target).unwrap();
    late.conn_mut()
        .execute_batch(
            "INSERT INTO libraries VALUES ('l','x','coverly-library',1,1);
             INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path,
               last_path, added_at) VALUES ('r','l',0,'uuid:X',0,'','/x',1);
             INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at,
               last_seen_at) VALUES ('g','r','snes','T','a.sfc','file',1,1);",
        )
        .unwrap();
    drop(late);
    let err =
        apply_import(&target, &preview, &f.fake, &ForbiddenDirs::default(), now()).unwrap_err();
    assert!(matches!(err, ExportError::NotEmpty));
    assert!(staging_dirs(&target).is_empty());
    let kept = LibraryDb::open(&target).unwrap();
    let games: i64 = kept
        .conn()
        .query_row("SELECT count(*) FROM games", [], |r| r.get(0))
        .unwrap();
    assert_eq!(games, 1, "the library was left as it was");
}

#[test]
fn newer_refused() {
    let f = fx();
    let file = export(&f, false);
    let newer = f.base.join("newer.coverly-library");
    rezip(&file, &newer, false, |e| {
        edit_manifest(e, |m| m["schema"] = (SCHEMA_VERSION + 1).into())
    });
    let target = f.base.join("New");
    let err = inspect(&newer, &target, &f.fake, now()).unwrap_err();
    assert_eq!(err.code(), "library-newer");
    let newer_db = f.base.join("newer-db.coverly-library");
    rezip(&file, &newer_db, false, |e| {
        edit_db(e, &format!("PRAGMA user_version = {};", SCHEMA_VERSION + 1))
    });
    let err = inspect(&newer_db, &target, &f.fake, now()).unwrap_err();
    assert_eq!(err.code(), "library-newer");
    let newer_format = f.base.join("newer-format.coverly-library");
    rezip(&file, &newer_format, false, |e| {
        edit_manifest(e, |m| m["version"] = 2.into())
    });
    let err = inspect(&newer_format, &target, &f.fake, now()).unwrap_err();
    assert_eq!(err.code(), "library-newer");
    assert!(staging_dirs(&target).is_empty());
}

#[test]
fn hostile_archives_refused_and_nothing_changes() {
    let f = fx();
    let file = export(&f, true);
    let target = f.base.join("New");
    let _ = LibraryDb::open(&target).unwrap();
    let before = listing(&target);
    let art_name = format!("art/{}/{}.png", &f.art_sha1[..2], f.art_sha1);
    type Edit = Box<dyn FnOnce(&mut Vec<(String, Vec<u8>)>)>;
    let cases: Vec<(&str, bool, Edit)> = vec![
        (
            "traversal",
            false,
            Box::new(|e| e.push(("../evil.txt".into(), b"x".to_vec()))),
        ),
        (
            "absolute",
            false,
            Box::new(|e| e.push(("/tmp/evil.txt".into(), b"x".to_vec()))),
        ),
        (
            "bad art name",
            false,
            Box::new(|e| e.push(("art/zz/notasha.png".into(), b"x".to_vec()))),
        ),
        (
            "art not in manifest",
            false,
            Box::new(|e| e.push((format!("art/ab/ab{}.png", "0".repeat(38)), png(3)))),
        ),
        (
            "trigger",
            false,
            Box::new(|e| {
                edit_db(
                    e,
                    "CREATE TRIGGER evil AFTER INSERT ON tags BEGIN DELETE FROM games; END;",
                )
            }),
        ),
        (
            "view",
            false,
            Box::new(|e| edit_db(e, "CREATE VIEW evil AS SELECT * FROM games;")),
        ),
        (
            "unknown table",
            false,
            Box::new(|e| edit_db(e, "CREATE TABLE evil (x);")),
        ),
        (
            "two libraries",
            false,
            Box::new(|e| {
                edit_db(
                    e,
                    "INSERT INTO libraries VALUES ('other','x','coverly-library',1,1);",
                )
            }),
        ),
        (
            "db_sha1 lie",
            true,
            Box::new(|e| edit_db(e, "UPDATE libraries SET name = 'changed';")),
        ),
        (
            "bomb",
            false,
            Box::new(move |e| {
                let entry = e.iter_mut().find(|(n, _)| *n == art_name).unwrap();
                entry.1 = vec![0u8; 8 * 1024 * 1024];
            }),
        ),
        ("not a zip", false, Box::new(|e| e.clear())),
    ];
    for (name, keep_sha, edit) in cases {
        let bad = f.base.join(format!("{name}.coverly-library"));
        rezip(&file, &bad, keep_sha, edit);
        let err = inspect(&bad, &target, &f.fake, now()).unwrap_err();
        assert_eq!(err.code(), "import-format", "{name}: {err:?}");
        assert_eq!(listing(&target), before, "{name}");
        assert!(staging_dirs(&target).is_empty(), "{name}");
    }

    // A symlink entry.
    let link = f.base.join("symlink.coverly-library");
    {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&file).unwrap()).unwrap();
        let mut w = zip::ZipWriter::new(std::fs::File::create(&link).unwrap());
        for i in 0..zip.len() {
            let e = zip.by_index_raw(i).unwrap();
            w.raw_copy_file(e).unwrap();
        }
        w.add_symlink(
            "art/ab/abababababababababababababababababababab.png",
            "/etc/passwd",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        w.finish().unwrap();
    }
    let err = inspect(&link, &target, &f.fake, now()).unwrap_err();
    assert_eq!(err.code(), "import-format", "{err:?}");
    assert_eq!(listing(&target), before);
    assert!(staging_dirs(&target).is_empty());
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let dest = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_tree(&e.path(), &dest);
        } else {
            std::fs::copy(e.path(), dest).unwrap();
        }
    }
}

#[test]
fn locations_rebound_connected_found_offline() {
    let f = fx();
    let file = export(&f, false);

    // Found: the card is now another volume with the same label elsewhere.
    let moved = f.base.join("Mnt").join("CARD");
    std::fs::create_dir_all(&moved).unwrap();
    copy_tree(&f.root, &moved.join("ROMS"));
    let elsewhere = FakeResolver::new([(f.base.as_path(), "uuid:DISK")]);
    elsewhere.mount(&moved, "uuid:CARD-CLONE");
    let target = f.base.join("Found");
    let preview = inspect(&file, &target, &elsewhere, now()).unwrap();
    let want = moved.join("ROMS");
    assert_eq!(
        preview.locations[0].state,
        MatchState::Found { path: want.clone() }
    );
    let report = apply_import(
        &target,
        &preview,
        &elsewhere,
        &ForbiddenDirs::default(),
        now(),
    )
    .unwrap();
    assert_eq!((report.rebound, report.offline), (1, 0));
    let db = LibraryDb::open(&target).unwrap();
    let root = &db.roots(&elsewhere).unwrap()[0];
    assert_eq!(root.path.as_deref(), Some(want.as_path()));
    assert_eq!(root.volume_id, "uuid:CARD-CLONE");

    // Offline: nothing with that volume or label is connected.
    let nothing = FakeResolver::new([(f.base.join("Elsewhere").as_path(), "uuid:DISK2")]);
    let target = f.base.join("Offline");
    let preview = inspect(&file, &target, &nothing, now()).unwrap();
    assert_eq!(preview.locations[0].state, MatchState::Offline);
    let report = apply_import(
        &target,
        &preview,
        &nothing,
        &ForbiddenDirs::default(),
        now(),
    )
    .unwrap();
    assert_eq!((report.rebound, report.offline), (0, 1));
    let db = LibraryDb::open(&target).unwrap();
    let games: i64 = db
        .conn()
        .query_row("SELECT count(*) FROM games", [], |r| r.get(0))
        .unwrap();
    assert_eq!(games, 2, "games of an offline location stay");

    // Connected: the same volume id.
    let target = f.base.join("Connected");
    let preview = inspect(&file, &target, &f.fake, now()).unwrap();
    assert_eq!(preview.locations[0].state, MatchState::Connected);
}

#[test]
fn art_sha_mismatch_skipped_and_counted() {
    let f = fx();
    let file = export(&f, true);
    let tampered = f.base.join("tampered.coverly-library");
    let art_name = format!("art/{}/{}.png", &f.art_sha1[..2], f.art_sha1);
    rezip(&file, &tampered, false, |e| {
        let entry = e.iter_mut().find(|(n, _)| *n == art_name).unwrap();
        entry.1 = png(200);
    });
    let target = f.base.join("New");
    let preview = import_into(&f, &tampered, &target);
    assert_eq!((preview.art_ok, preview.art_bad), (0, 1));
    let report =
        apply_import(&target, &preview, &f.fake, &ForbiddenDirs::default(), now()).unwrap();
    assert_eq!((report.art_copied, report.art_skipped), (0, 1));
    assert!(!art_store::path_of(&target, &f.art_sha1, "png")
        .unwrap()
        .exists());
}

#[test]
fn token_expires_after_10_minutes() {
    let f = fx();
    let file = export(&f, false);
    let target = f.base.join("New");
    let t0 = now();
    let preview = inspect(&file, &target, &f.fake, t0).unwrap();
    let err = apply_import(
        &target,
        &preview,
        &f.fake,
        &ForbiddenDirs::default(),
        t0 + 601,
    )
    .unwrap_err();
    assert_eq!(err.code(), "import-expired");
    assert!(staging_dirs(&target).is_empty());
    assert!(!LibraryDb::exists(&target));
    let preview = inspect(&file, &target, &f.fake, t0).unwrap();
    apply_import(
        &target,
        &preview,
        &f.fake,
        &ForbiddenDirs::default(),
        t0 + 600,
    )
    .unwrap();
}

#[test]
fn undo_puts_previous_file_back() {
    let f = fx();
    let file = export(&f, false);
    let target = f.base.join("New");
    {
        let mut empty = LibraryDb::open(&target).unwrap();
        empty.set_meta("marker", "the empty one").unwrap();
    }
    let preview = import_into(&f, &file, &target);
    let report =
        apply_import(&target, &preview, &f.fake, &ForbiddenDirs::default(), now()).unwrap();
    let aside = report.aside.expect("the empty library was set aside");
    assert!(aside.is_file());
    undo_import(&target, &aside, now()).unwrap();
    let back = LibraryDb::open(&target).unwrap();
    assert_eq!(
        back.meta("marker").unwrap().as_deref(),
        Some("the empty one")
    );
    let games: i64 = back
        .conn()
        .query_row("SELECT count(*) FROM games", [], |r| r.get(0))
        .unwrap();
    assert_eq!(games, 0);
    // The imported file was set aside too, never deleted.
    assert!(listing(&target)
        .iter()
        .any(|n| n.starts_with("library.sqlite3.replaced-")));
    assert!(undo_import(&target, &f.base.join("nope"), now()).is_err());
}

/// Security: the ten minutes count from the time Coverly recorded in the
/// staging folder, not from the one the caller hands back.
#[test]
fn forged_preview_time_does_not_revive_an_expired_import() {
    let f = fx();
    let file = export(&f, false);
    let target = f.base.join("New");
    let t0 = now();
    let mut preview = inspect(&file, &target, &f.fake, t0).unwrap();
    preview.created_at = t0 + 5_000;
    let err = apply_import(
        &target,
        &preview,
        &f.fake,
        &ForbiddenDirs::default(),
        t0 + 5_001,
    )
    .unwrap_err();
    assert_eq!(err.code(), "import-expired");
    assert!(staging_dirs(&target).is_empty());
    assert!(!LibraryDb::exists(&target));
}

/// A staging folder that lost its record (or never had one) is not applied.
#[test]
fn preview_without_a_recorded_time_is_expired() {
    let f = fx();
    let file = export(&f, false);
    let target = f.base.join("New");
    for damage in [None, Some("{\"created_at\":"), Some("{}")] {
        let t0 = now();
        let preview = inspect(&file, &target, &f.fake, t0).unwrap();
        let record = preview.staged.with_file_name("preview.json");
        match damage {
            None => std::fs::remove_file(&record).unwrap(),
            Some(text) => std::fs::write(&record, text).unwrap(),
        }
        let err =
            apply_import(&target, &preview, &f.fake, &ForbiddenDirs::default(), t0).unwrap_err();
        assert_eq!(err.code(), "import-expired");
        assert!(!LibraryDb::exists(&target));
    }
}

#[test]
fn expired_staging_folders_are_removed() {
    let f = fx();
    let file = export(&f, false);
    let target = f.base.join("New");
    let t0 = now();
    let old = inspect(&file, &target, &f.fake, t0 - 700).unwrap();
    // One left by a crash before its record was written: its mtime counts.
    let crashed = target.join(format!("import-{}", "a".repeat(32)));
    std::fs::create_dir(&crashed).unwrap();
    filetime::set_file_mtime(&crashed, filetime::FileTime::from_unix_time(t0 - 700, 0)).unwrap();
    // Not Coverly's: a person's folder with a similar name stays.
    let personal = target.join("import-notes");
    std::fs::create_dir(&personal).unwrap();
    filetime::set_file_mtime(&personal, filetime::FileTime::from_unix_time(t0 - 700, 0)).unwrap();
    let fresh = inspect(&file, &target, &f.fake, t0).unwrap();
    assert!(!old.staged.exists());
    assert!(!old.staged.parent().unwrap().exists());
    assert!(!crashed.exists());
    assert!(personal.is_dir());
    assert!(fresh.staged.is_file());
    // The sweep alone, once the library is no longer empty.
    assert_eq!(remove_expired_staging(&target, t0 + 600), 0);
    assert_eq!(remove_expired_staging(&target, t0 + 601), 1);
    assert_eq!(staging_dirs(&target), ["import-notes"]);
}

// ---- found in review ----

/// Every image an export writes can be imported again: many of them.
#[test]
fn seven_thousand_images_round_trip() {
    const N: usize = 7_001;
    let f = fx();
    let base = png(9);
    let tx = f.db.conn().unchecked_transaction().unwrap();
    for i in 0..N {
        // A PNG with a different tail each: still an image, its own SHA-1.
        let mut bytes = base.clone();
        bytes.extend_from_slice(&(i as u32).to_le_bytes());
        let sha1 = sha1_hex(&bytes);
        let p = art_store::path_of(&f.lib, &sha1, "png").unwrap();
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, &bytes).unwrap();
        tx.execute(
            "INSERT INTO art_assets (game_id, slot, store_sha1, ext, source, chosen, added_at)
             VALUES (?1, 'cover', ?2, 'png', 'upload', 0, 1)",
            rusqlite::params![f.games[1], sha1],
        )
        .unwrap();
    }
    tx.commit().unwrap();
    let file = export(&f, true);
    let target = f.base.join("New");
    let preview = import_into(&f, &file, &target);
    assert_eq!((preview.art_ok, preview.art_bad), (N + 1, 0));
    let report =
        apply_import(&target, &preview, &f.fake, &ForbiddenDirs::default(), now()).unwrap();
    assert_eq!((report.art_copied, report.art_skipped), (N + 1, 0));
}

/// A database that packs better than an import accepts goes in unpacked.
#[test]
fn a_database_that_compresses_too_well_still_imports() {
    let f = fx();
    f.db.conn()
        .execute(
            "INSERT INTO meta (key, value) VALUES ('filler', ?1)",
            ["a".repeat(20 * 1024 * 1024)],
        )
        .unwrap();
    let file = export(&f, true);
    let preview = import_into(&f, &file, &f.base.join("New"));
    assert_eq!(preview.counts.games, 2);
}

#[test]
fn paths_that_leave_the_location_are_refused() {
    let f = fx();
    let file = export(&f, true);
    let target = f.base.join("New");
    for (i, sql) in [
        "UPDATE games SET rel_path = '../secret.txt' WHERE rel_path = 'SFC/Alpha.sfc'",
        "UPDATE files SET rel_path = 'SFC/../../secret.txt' WHERE rel_path = 'SFC/Alpha.sfc'",
        "UPDATE files SET rel_path = '/dev/zero' WHERE rel_path = 'SFC/Alpha.sfc'",
        "UPDATE games SET rel_path = '' WHERE rel_path = 'SFC/Alpha.sfc'",
        "UPDATE roots SET rel_path = '../..'",
    ]
    .iter()
    .enumerate()
    {
        let out = f.base.join(format!("crafted{i}.coverly-library"));
        rezip(&file, &out, false, |e| edit_db(e, sql));
        let err = inspect(&out, &target, &f.fake, now()).unwrap_err();
        assert_eq!(err.code(), "import-format", "{sql}");
        assert!(staging_dirs(&target).is_empty());
    }
}

/// Every column whose paths are joined to a location.
const JOINED: [(&str, &str); 7] = [
    ("games", "rel_path"),
    ("files", "rel_path"),
    ("roots", "rel_path"),
    ("import_games", "from_rel"),
    ("import_games", "to_rel"),
    ("import_games", "unit_from"),
    ("import_games", "unit_to"),
];

/// A copy with `rel` in `column` of one row of `table`.
fn with_path(f: &Fx, file: &Path, (table, column): (&str, &str), rel: &str) -> PathBuf {
    let out = f.base.join(format!("{table}-{column}.coverly-library"));
    let _ = std::fs::remove_file(&out);
    let sql = format!(
        "INSERT INTO imports (id, library_id, root_id, source_path, mode, status, started_at)
           SELECT '{IMPORT_ID}', library_id, id, '/x', 'move', 'done', 1 FROM roots;
         INSERT INTO import_games VALUES ('{IMPORT_ID}', '{game}', 0, 'a', 'b', 'a', 'b', 1);
         UPDATE {table} SET {column} = '{rel}' WHERE rowid = (SELECT min(rowid) FROM {table});",
        game = f.games[0]
    );
    rezip(file, &out, false, |e| edit_db(e, &sql));
    out
}

/// The paths are joined piece by piece: each has to be one plain name.
#[test]
fn a_piece_of_a_path_that_is_not_a_name_is_refused() {
    let f = fx();
    let file = export(&f, true);
    let target = f.base.join("New");
    for at in JOINED {
        for rel in ["a/./b", "a/..", "../a", "/a", "//a", "."] {
            let out = with_path(&f, &file, at, rel);
            let err = inspect(&out, &target, &f.fake, now()).unwrap_err();
            assert_eq!(err.code(), "import-format", "{at:?} {rel}");
            assert!(staging_dirs(&target).is_empty());
        }
    }
}

/// Fine as a whole, but not once joined: a piece with a drive or a root of
/// its own leaves the location. A legal name of a Mac with those characters
/// cannot be on this disk either: the message names it.
#[cfg(windows)]
#[test]
fn a_name_windows_does_not_allow_is_refused_and_named() {
    let f = fx();
    let file = export(&f, true);
    let target = f.base.join("New");
    for at in JOINED {
        for rel in [
            "a/C:/x",
            "a/C:x",
            r"a/\Windows",
            r"a/\\server\share",
            r"a/..\..\x",
            "SNES/Zelda: A Link.sfc",
            r"SNES/AC\DC.sfc",
        ] {
            let out = with_path(&f, &file, at, rel);
            let err = inspect(&out, &target, &f.fake, now()).unwrap_err();
            assert_eq!(err.code(), "import-format", "{at:?} {rel}");
            assert!(err.to_string().contains(rel), "{at:?} {rel}: {err}");
            assert!(err.to_string().contains("Windows does not allow"));
            assert!(staging_dirs(&target).is_empty());
            assert!(!LibraryDb::path_in(&target).exists());
        }
    }
}

/// Those characters are part of legal names here.
#[cfg(not(windows))]
#[test]
fn names_with_a_colon_or_a_backslash_import() {
    let f = fx();
    let file = export(&f, true);
    for (n, at) in JOINED.into_iter().enumerate() {
        for (m, rel) in ["SNES/Zelda: A Link.sfc", r"SNES/AC\DC.sfc", "a/C:/x"]
            .into_iter()
            .enumerate()
        {
            let out = with_path(&f, &file, at, rel);
            let target = f.base.join(format!("New{n}{m}"));
            let preview = import_into(&f, &out, &target);
            apply_import(&target, &preview, &f.fake, &ForbiddenDirs::default(), now()).unwrap();
            if at.0 == "games" {
                let games = LibraryDb::open(&target).unwrap();
                let sql = "SELECT count(*) FROM games WHERE rel_path = ?1";
                let found: i64 = games.conn().query_row(sql, [rel], |r| r.get(0)).unwrap();
                assert_eq!(found, 1, "{rel}");
            }
        }
    }
}

/// The job of an import names its journal.
#[test]
fn a_job_that_is_not_a_name_is_refused() {
    let f = fx();
    let file = export(&f, true);
    let target = f.base.join("New");
    for (n, job) in ["../../x", "/tmp/x", "C:x", ""].into_iter().enumerate() {
        let out = f.base.join(format!("job{n}.coverly-library"));
        let sql = import_sql(&format!("'{IMPORT_ID}'"), "done");
        rezip(&file, &out, false, |e| {
            edit_db(e, &format!("{sql}; UPDATE imports SET job_id = '{job}'"))
        });
        let err = inspect(&out, &target, &f.fake, now()).unwrap_err();
        assert_eq!(err.code(), "import-format", "{job}");
        assert!(staging_dirs(&target).is_empty());
    }
}

const IMPORT_ID: &str = "3f2b8c1e-7a4d-4c55-9b1e-0a6f5d2c7e90";

/// SQL that adds an import `id` with `status` to a copy.
fn import_sql(id: &str, status: &str) -> String {
    format!(
        "INSERT INTO imports (id, library_id, source_path, mode, status, started_at)
         SELECT {id}, id, '/src', 'copy', '{status}', 1 FROM libraries"
    )
}

/// An import's id names its lock file: only ids Coverly makes are taken.
#[test]
fn import_ids_that_are_not_ours_are_refused() {
    let f = fx();
    let file = export(&f, true);
    let target = f.base.join("New");
    for (i, id) in [
        "'../../x'".to_string(),
        "'/tmp/x'".to_string(),
        "''".to_string(),
        "NULL".to_string(),
        "x'00'".to_string(),
        format!("'{}'", IMPORT_ID.to_uppercase()),
        format!("'{}'", IMPORT_ID.replace('-', "")),
        format!("'{{{IMPORT_ID}}}'"),
    ]
    .iter()
    .enumerate()
    {
        let out = f.base.join(format!("crafted{i}.coverly-library"));
        rezip(&file, &out, false, |e| {
            edit_db(e, &import_sql(id, "applying"))
        });
        let err = inspect(&out, &target, &f.fake, now()).unwrap_err();
        assert_eq!(err.code(), "import-format", "{id}");
        assert!(staging_dirs(&target).is_empty());
    }
}

/// An import under way on the other computer has no job here: it comes in,
/// ends as failed when the library opens and never blocks a new one.
#[test]
fn an_import_under_way_elsewhere_ends_as_failed_here() {
    use coverly_core::library::import::{resumable_job, ImportMode, ImportStatus};
    let f = fx();
    let file = export(&f, true);
    let out = f.base.join("busy.coverly-library");
    rezip(&file, &out, false, |e| {
        edit_db(e, &import_sql(&format!("'{IMPORT_ID}'"), "applying"));
        edit_db(e, "UPDATE imports SET job_id = '20260101-000000-000'");
    });
    let target = f.base.join("New");
    let preview = import_into(&f, &out, &target);
    apply_import(&target, &preview, &f.fake, &ForbiddenDirs::default(), now()).unwrap();
    let mut db = LibraryDb::open(&target).unwrap();
    let data = f.base.join("data");
    let settle = |db: &mut LibraryDb| {
        db.settle_interrupted(&|id, job| resumable_job(&data, id, job))
            .unwrap()
    };
    assert_eq!(settle(&mut db), 1);
    assert_eq!(db.import(IMPORT_ID).unwrap().status, ImportStatus::Failed);
    assert_eq!(settle(&mut db), 0);
    db.claim_import(&f.root_id, Path::new("/src"), None, ImportMode::Copy, 2)
        .unwrap();
}

/// The preview counts what the database holds, whatever the manifest says.
#[test]
fn preview_counts_come_from_the_database() {
    let f = fx();
    let file = export(&f, true);
    let out = f.base.join("lies.coverly-library");
    rezip(&file, &out, false, |e| {
        edit_manifest(e, |m| {
            m["counts"]["games"] = 0.into();
            m["counts"]["art"] = 99.into();
        })
    });
    let p = import_into(&f, &out, &f.base.join("New"));
    assert_eq!(
        (p.counts.games, p.counts.tags, p.counts.collections),
        (2, 1, 1)
    );
    assert_eq!(p.counts.art, 1);
}

/// Bytes that are no image never enter the store, whatever their name.
#[test]
fn art_that_is_not_an_image_is_not_copied() {
    let f = fx();
    let file = export(&f, true);
    let out = f.base.join("noise.coverly-library");
    let noise: Vec<u8> = (0..4096u32).map(|i| (i * 31 % 251) as u8).collect();
    let sha1 = sha1_hex(&noise);
    let name = format!("art/{}/{sha1}.png", &sha1[..2]);
    rezip(&file, &out, false, |e| {
        e.push((name.clone(), noise.clone()));
        edit_manifest(e, |m| {
            m["art"].as_array_mut().unwrap().push(serde_json::json!({
                "path": name, "sha1": sha1, "bytes": noise.len()
            }));
        })
    });
    let target = f.base.join("New");
    let p = import_into(&f, &out, &target);
    assert_eq!((p.art_ok, p.art_bad), (1, 1));
    let r = apply_import(&target, &p, &f.fake, &ForbiddenDirs::default(), now()).unwrap();
    assert_eq!((r.art_copied, r.art_skipped), (1, 1));
    assert!(!art_store::path_of(&target, &sha1, "png").unwrap().exists());
}

/// The library is in place before its images: a store that cannot be
/// written is counted, and the import (with its undo) is still reported.
#[cfg(unix)]
#[test]
fn a_store_that_cannot_be_written_does_not_hide_the_import() {
    use std::os::unix::fs::PermissionsExt;
    let f = fx();
    let file = export(&f, true);
    let target = f.base.join("New");
    drop(LibraryDb::open(&target).unwrap());
    let store = target.join(art_store::ART_DIR);
    std::fs::create_dir_all(&store).unwrap();
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o555)).unwrap();
    let p = import_into(&f, &file, &target);
    let r = apply_import(&target, &p, &f.fake, &ForbiddenDirs::default(), now());
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o755)).unwrap();
    let r = r.unwrap();
    assert_eq!((r.art_copied, r.art_skipped), (0, 1));
    assert!(r.aside.is_some());
    assert!(!library_is_empty(&target).unwrap());
}
