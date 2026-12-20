//! «Copia de la biblioteca» (tanda D spec T19–T24): export to one
//! `.coverly-library` file and import into a new or empty library.

use std::collections::BTreeSet;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use coverly_core::cache::mtime_ns;
use coverly_core::credentials::{CredentialKey, CredentialStore, MemoryStore};
use coverly_core::library::art_store::{self, KeptArt};
use coverly_core::library::collections::NewCollection;
use coverly_core::library::export::{ExportError, Manifest, EXPORT_FORMAT, EXPORT_VERSION};
use coverly_core::library::snapshot::{
    self, FileRole, GameKind, ScannedFile, ScannedGame, ScannedRoot,
};
use coverly_core::library::{ForbiddenDirs, LibraryDb};
use coverly_core::profiles::Media;
use coverly_core::volumes::testing::FakeResolver;
use sha1::{Digest, Sha1};
use tempfile::TempDir;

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
        with_art,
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
    assert_eq!(m.schema, 5);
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
    let with = f.db.export_size(true).unwrap();
    let without = f.db.export_size(false).unwrap();
    assert_eq!(with - without, png(9).len() as u64);
}

#[test]
fn refuses_inside_location_and_never_replaces() {
    let f = fx();
    let inside = f.root.join("copy.coverly-library");
    let err =
        f.db.export_to(
            &inside,
            true,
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
        f.db.export_to(&app.join("x.coverly-library"), true, &forbidden, &[], false)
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
        f.db.export_to(&first, true, &ForbiddenDirs::default(), &[], true)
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
