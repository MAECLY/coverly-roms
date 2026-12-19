use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use coverly_core::organize::plan::LeftReason;
use coverly_core::organize::walk::{walk, MetaProbe, WalkOptions, Walked};
use coverly_core::systems::SystemDb;

struct NoCloud;
impl MetaProbe for NoCloud {
    fn cloud_only(&self, _: &Path, _: &fs::Metadata) -> bool {
        false
    }
}
struct CloudNamed(&'static str);
impl MetaProbe for CloudNamed {
    fn cloud_only(&self, p: &Path, _: &fs::Metadata) -> bool {
        p.file_name().unwrap() == self.0
    }
}

fn old(path: &Path) {
    let t = filetime::FileTime::from_system_time(SystemTime::now() - Duration::from_secs(3600));
    filetime::set_file_mtime(path, t).unwrap();
}

fn put(root: &Path, rel: &str, bytes: &[u8]) -> PathBuf {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, bytes).unwrap();
    old(&p);
    p
}

fn run(root: &Path, probe: &dyn MetaProbe) -> Walked {
    let ignored = ["bios".to_string(), "saves".to_string()];
    let opts = WalkOptions {
        descend_sorted: false,
        only: None,
        skip_dirs: vec![],
        roms_root: None,
        art_dirs: &[],
        ignored_dirs: &ignored,
        now: SystemTime::now(),
        recent: Duration::from_secs(60),
        probe,
        max_depth: 4,
        profile: None,
        cache: None,
    };
    walk(root, &SystemDb::builtin(), &opts).unwrap()
}

fn reason_of(w: &Walked, name: &str) -> Option<LeftReason> {
    w.left
        .iter()
        .find(|(p, _)| p.file_name().unwrap() == name)
        .map(|(_, r)| r.clone())
}

#[test]
fn partial_downloads_are_left_with_the_reason() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "Tetris.zip.crdownload", b"x");
    put(tmp.path(), "Empty.gba", b"");
    let w = run(tmp.path(), &NoCloud);
    assert_eq!(
        reason_of(&w, "Tetris.zip.crdownload"),
        Some(LeftReason::PartialDownload)
    );
    assert_eq!(
        reason_of(&w, "Empty.gba"),
        Some(LeftReason::PartialDownload),
        "zero bytes"
    );
    assert!(w.candidates.is_empty());
}

#[test]
fn a_file_with_a_part_sibling_is_still_downloading() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "x.zip", b"PK\x03\x04");
    put(tmp.path(), "x.zip.part", b"");
    let w = run(tmp.path(), &NoCloud);
    assert_eq!(reason_of(&w, "x.zip"), Some(LeftReason::PartialDownload));
}

#[test]
fn recently_modified_files_wait() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("fresh.gba");
    fs::write(&p, b"x").unwrap(); // mtime = now
    let w = run(tmp.path(), &NoCloud);
    assert_eq!(
        reason_of(&w, "fresh.gba"),
        Some(LeftReason::RecentlyModified)
    );
}

#[test]
fn cloud_only_files_are_identified_by_name_only() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "far.gba", b"x");
    let w = run(tmp.path(), &CloudNamed("far.gba"));
    assert_eq!(w.candidates.len(), 1);
    assert!(w.candidates[0].cloud_only);
}

#[test]
fn junk_bios_and_symlinks() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), ".DS_Store", b"x");
    put(tmp.path(), "._Game.gba", b"x");
    put(tmp.path(), "Game.gba:Zone.Identifier", b"x");
    put(tmp.path(), "gba_bios.bin", b"x");
    #[cfg(unix)]
    std::os::unix::fs::symlink(tmp.path().join("gba_bios.bin"), tmp.path().join("link.gba"))
        .unwrap();
    let w = run(tmp.path(), &NoCloud);
    // On NTFS `Game.gba:Zone.Identifier` is a stream of `Game.gba`, not a
    // file of its own, so the walk never sees it.
    assert_eq!(w.junk, if cfg!(windows) { 2 } else { 3 });
    assert_eq!(reason_of(&w, "gba_bios.bin"), Some(LeftReason::Bios));
    #[cfg(unix)]
    assert_eq!(reason_of(&w, "link.gba"), Some(LeftReason::Symlink));
}

#[test]
fn system_folders_are_not_walked_and_deep_folders_are_reported() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "gba/Already.gba", b"x");
    put(tmp.path(), "GBA/Too.gba", b"x"); // same folder on case-insensitive volumes
    put(tmp.path(), "a/b/c/d/e/Deep.gba", b"x");
    put(tmp.path(), "a/Loose.gba", b"x");
    let w = run(tmp.path(), &NoCloud);
    assert!(w.sorted_folders.iter().all(|(_, id)| id == "gba"));
    assert!(!w.sorted_folders.is_empty());
    assert_eq!(
        w.candidates
            .iter()
            .map(|c| c.path.file_name().unwrap().to_owned())
            .collect::<Vec<_>>(),
        ["Loose.gba"]
    );
    assert_eq!(w.deep_folders, [tmp.path().join("a/b/c/d")]);
}

#[test]
fn documents_are_companions_and_personal_files_are_other() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "Game.gba", b"x");
    put(tmp.path(), "Game.sav", b"x");
    put(tmp.path(), "notes.txt", b"x");
    put(tmp.path(), "setup.dmg", b"x");
    let w = run(tmp.path(), &NoCloud);
    assert_eq!(w.candidates.len(), 1);
    assert_eq!(w.companions.len(), 2);
    assert_eq!(w.other_files.len(), 1);
}

#[test]
fn skip_dirs_and_roms_root() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "Out/Moved.gba", b"x");
    put(tmp.path(), "ROMS/GBA/Sorted.gba", b"x");
    put(tmp.path(), "ROMS/Loose.gb", b"x");
    let ignored: [String; 0] = [];
    let opts = WalkOptions {
        descend_sorted: false,
        only: None,
        skip_dirs: vec![tmp.path().join("Out")],
        roms_root: Some(tmp.path().join("ROMS")),
        art_dirs: &[],
        ignored_dirs: &ignored,
        now: SystemTime::now(),
        recent: Duration::from_secs(60),
        probe: &NoCloud,
        max_depth: 4,
        profile: None,
        cache: None,
    };
    let w = walk(tmp.path(), &SystemDb::builtin(), &opts).unwrap();
    let names: Vec<_> = w
        .candidates
        .iter()
        .map(|c| c.path.file_name().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["Loose.gb"]);
    assert_eq!(w.candidates[0].ext, "gb");
    assert_eq!(w.candidates[0].size, 1);
    assert_eq!(
        w.sorted_folders,
        [(tmp.path().join("ROMS/GBA"), "gba".to_string())]
    );
}

#[test]
fn an_unreadable_source_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    let ignored: [String; 0] = [];
    let opts = WalkOptions {
        descend_sorted: false,
        only: None,
        skip_dirs: vec![],
        roms_root: None,
        art_dirs: &[],
        ignored_dirs: &ignored,
        now: SystemTime::now(),
        recent: Duration::from_secs(60),
        probe: &NoCloud,
        max_depth: 4,
        profile: None,
        cache: None,
    };
    assert!(walk(&tmp.path().join("missing"), &SystemDb::builtin(), &opts).is_err());
}

#[test]
fn broad_roots() {
    use coverly_core::organize::walk::is_broad_root;
    let home = directories::BaseDirs::new()
        .unwrap()
        .home_dir()
        .to_path_buf();
    assert!(is_broad_root(&home));
    assert!(is_broad_root(&home.join("Downloads")));
    assert!(is_broad_root(Path::new("/")));
    assert!(!is_broad_root(&home.join("Downloads/roms")));
}

#[cfg(unix)]
fn opts_with<'a>(
    skip_dirs: Vec<PathBuf>,
    roms_root: Option<PathBuf>,
    ignored: &'a [String],
    probe: &'a dyn MetaProbe,
) -> WalkOptions<'a> {
    WalkOptions {
        descend_sorted: false,
        only: None,
        skip_dirs,
        roms_root,
        art_dirs: &[],
        ignored_dirs: ignored,
        now: SystemTime::now(),
        recent: Duration::from_secs(60),
        probe,
        max_depth: 4,
        profile: None,
        cache: None,
    }
}

#[test]
fn a_safari_download_bundle_is_left_and_not_entered() {
    let tmp = tempfile::tempdir().unwrap();
    // Safari writes the partial file inside `<name>.download/`.
    put(tmp.path(), "Tetris.zip.download/Tetris.zip", b"PK\x03\x04");
    put(tmp.path(), "Tetris.zip.download/Info.plist", b"x");
    let w = run(tmp.path(), &NoCloud);
    assert!(w.candidates.is_empty(), "{:?}", w.candidates);
    assert_eq!(
        reason_of(&w, "Tetris.zip.download"),
        Some(LeftReason::PartialDownload)
    );
    assert!(w.other_files.is_empty());
}

#[cfg(unix)]
#[test]
fn skip_dirs_match_through_a_symlinked_source() {
    let tmp = tempfile::tempdir().unwrap();
    let real = tmp.path().join("real");
    put(&real, "Out/GB/Moved.gb", b"x");
    put(&real, "Out/Stray.gba", b"x");
    put(&real, "Pile.gba", b"x");
    let via = tmp.path().join("via");
    std::os::unix::fs::symlink(&real, &via).unwrap();
    let ignored: [String; 0] = [];
    // The planner may hand the target canonicalised while the source is not.
    let canonical_out = fs::canonicalize(real.join("Out")).unwrap();
    let opts = opts_with(vec![canonical_out], None, &ignored, &NoCloud);
    let w = walk(&via, &SystemDb::builtin(), &opts).unwrap();
    let names: Vec<_> = w
        .candidates
        .iter()
        .map(|c| c.path.file_name().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["Pile.gba"]);
}

#[test]
fn a_deep_folder_holding_only_junk_is_not_reported() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "a/b/c/d/.DS_Store", b"x");
    put(tmp.path(), "a/b/c/d/._x", b"x");
    let w = run(tmp.path(), &NoCloud);
    assert!(w.deep_folders.is_empty(), "{:?}", w.deep_folders);
}

#[cfg(unix)]
#[test]
fn a_symlinked_folder_is_left_and_not_followed() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "elsewhere/Far.gba", b"x");
    let src = tmp.path().join("src");
    fs::create_dir(&src).unwrap();
    std::os::unix::fs::symlink(tmp.path().join("elsewhere"), src.join("linked")).unwrap();
    let w = run(&src, &NoCloud);
    assert!(w.candidates.is_empty());
    assert_eq!(reason_of(&w, "linked"), Some(LeftReason::Symlink));
}

#[test]
fn only_real_state_slots_are_companions() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "Game.state.auto", b"x");
    put(tmp.path(), "bank.statements.dmg", b"x");
    let w = run(tmp.path(), &NoCloud);
    assert_eq!(w.companions.len(), 1, "{:?}", w.companions);
    assert_eq!(w.other_files.len(), 1, "{:?}", w.other_files);
}

#[test]
fn a_folder_the_target_layout_names_counts_as_sorted() {
    use coverly_core::profiles::{builtin_profiles, ProfileFolder};
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "SuperFam/Zelda (USA).sfc", b"x");
    let mut p = builtin_profiles()
        .into_iter()
        .find(|p| p.id == "esde")
        .unwrap();
    p.folders
        .insert("snes".into(), ProfileFolder::Named("SuperFam".into()));
    let ignored: [String; 0] = [];
    let opts = WalkOptions {
        descend_sorted: false,
        only: None,
        skip_dirs: vec![],
        roms_root: None,
        art_dirs: &[],
        ignored_dirs: &ignored,
        now: SystemTime::now(),
        recent: Duration::from_secs(60),
        probe: &NoCloud,
        max_depth: 4,
        profile: Some(&p),
        cache: None,
    };
    let w = walk(tmp.path(), &SystemDb::builtin(), &opts).unwrap();
    assert!(w.candidates.is_empty());
    assert_eq!(w.sorted_folders.len(), 1);
    assert_eq!(
        w.sorted_folders[0].0.file_name().unwrap(),
        std::ffi::OsStr::new("SuperFam")
    );
    assert_eq!(w.sorted_folders[0].1, "snes");
    // Without the layout it is a pile folder to organise.
    let w = run(tmp.path(), &NoCloud);
    assert!(w.sorted_folders.is_empty());
    assert_eq!(w.candidates.len(), 1);
}

#[test]
fn dragon_folder_in_downloads_is_still_walked() {
    // D22: with no profile a `Dragon/` folder is a pile folder (its game is
    // a candidate); with the target profile set to Batocera, `dragon64/`
    // (its Dragon folder) is «already sorted».
    use coverly_core::profiles::builtin_profiles;
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "Dragon/game.cas", b"x");
    let w = run(tmp.path(), &NoCloud);
    assert!(w.sorted_folders.is_empty(), "{:?}", w.sorted_folders);
    assert_eq!(
        w.candidates
            .iter()
            .map(|c| c.path.file_name().unwrap().to_owned())
            .collect::<Vec<_>>(),
        ["game.cas"]
    );

    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "dragon64/game.cas", b"x");
    let p = builtin_profiles()
        .into_iter()
        .find(|p| p.id == "batocera")
        .unwrap();
    let ignored: [String; 0] = [];
    let opts = WalkOptions {
        descend_sorted: false,
        only: None,
        skip_dirs: vec![],
        roms_root: None,
        art_dirs: &[],
        ignored_dirs: &ignored,
        now: SystemTime::now(),
        recent: Duration::from_secs(60),
        probe: &NoCloud,
        max_depth: 4,
        profile: Some(&p),
        cache: None,
    };
    let w = walk(tmp.path(), &SystemDb::builtin(), &opts).unwrap();
    assert!(w.candidates.is_empty());
    assert_eq!(w.sorted_folders.len(), 1);
    assert_eq!(
        w.sorted_folders[0].0.file_name().unwrap(),
        std::ffi::OsStr::new("dragon64")
    );
    assert_eq!(w.sorted_folders[0].1, "dragon");
    // Without the profile `dragon64` is a pile folder too.
    let w = run(tmp.path(), &NoCloud);
    assert!(w.sorted_folders.is_empty());
}

/// A Doom WAD head: `magic`, one lump, then zeros (binary, like a real one).
fn wad(magic: &[u8; 4]) -> Vec<u8> {
    let mut b = vec![0u8; 1024];
    b[..4].copy_from_slice(magic);
    b[4] = 1;
    b
}

fn folder_games(w: &Walked) -> Vec<(String, String, String)> {
    w.left
        .iter()
        .filter_map(|(p, r)| match r {
            LeftReason::FolderGame { system, folder } => Some((
                p.file_name().unwrap().to_string_lossy().into_owned(),
                system.clone(),
                folder.clone(),
            )),
            _ => None,
        })
        .collect()
}

fn file_names(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn freedoom_folder_is_one_item() {
    // D15: a pile folder directly holding an `IWAD` is one item left in
    // place; its other files are not organised one by one.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Freedoom Phase 1");
    put(tmp.path(), "Freedoom Phase 1/freedoom1.wad", &wad(b"IWAD"));
    put(tmp.path(), "Freedoom Phase 1/README.txt", b"Freedoom\n");
    put(
        tmp.path(),
        "Freedoom Phase 1/extra/patch.wad",
        &wad(b"PWAD"),
    );
    let w = run(tmp.path(), &NoCloud);
    assert_eq!(
        folder_games(&w),
        [(
            "Freedoom Phase 1".to_string(),
            "doom".to_string(),
            "PRBOOM".to_string()
        )]
    );
    assert_eq!(w.left.len(), 1, "{:?}", w.left);
    assert_eq!(w.left[0].0, dir);
    assert!(w.candidates.is_empty(), "{:?}", w.candidates);
    assert!(w.companions.is_empty(), "{:?}", w.companions);
    assert!(w.other_files.is_empty(), "{:?}", w.other_files);
}

#[test]
fn folder_game_target_follows_the_layout() {
    use coverly_core::profiles::builtin_profiles;
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "Freedoom/freedoom2.wad", &wad(b"IWAD"));
    let p = builtin_profiles()
        .into_iter()
        .find(|p| p.id == "batocera")
        .unwrap();
    let ignored: [String; 0] = [];
    let opts = WalkOptions {
        descend_sorted: false,
        only: None,
        skip_dirs: vec![],
        roms_root: None,
        art_dirs: &[],
        ignored_dirs: &ignored,
        now: SystemTime::now(),
        recent: Duration::from_secs(60),
        probe: &NoCloud,
        max_depth: 4,
        profile: Some(&p),
        cache: None,
    };
    let w = walk(tmp.path(), &SystemDb::builtin(), &opts).unwrap();
    assert_eq!(
        folder_games(&w),
        [(
            "Freedoom".to_string(),
            "doom".to_string(),
            "prboom".to_string()
        )]
    );
}

#[test]
fn a_wad_without_magic_or_in_the_cloud_proves_no_folder_game() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "Bare/game.wad", &wad(b"\0\0\0\x20"));
    put(tmp.path(), "Cloud/doom.wad", &wad(b"IWAD"));
    let w = run(tmp.path(), &CloudNamed("doom.wad"));
    assert!(folder_games(&w).is_empty(), "{:?}", w.left);
    let mut names = w
        .candidates
        .iter()
        .map(|c| c.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(names, ["doom.wad", "game.wad"]);
}

#[test]
fn a_loose_wad_at_the_root_is_a_candidate() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "DOOM.WAD", &wad(b"IWAD"));
    let w = run(tmp.path(), &NoCloud);
    assert!(w.left.is_empty(), "{:?}", w.left);
    assert_eq!(w.candidates.len(), 1);
}

#[test]
fn cave_story_folder_files_are_unknown() {
    // D15: Cave Story ships as data with no launcher Coverly could trust:
    // no rule is invented, its folder is walked like any other.
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "Cave Story/Doukutsu.exe", b"MZ\x90\0");
    put(tmp.path(), "Cave Story/data/Stage/Cave.pxm", b"PXM\x10");
    let w = run(tmp.path(), &NoCloud);
    assert!(folder_games(&w).is_empty(), "{:?}", w.left);
    assert!(w.sorted_folders.is_empty(), "{:?}", w.sorted_folders);
    let mut seen = file_names(&w.other_files);
    seen.extend(file_names(
        &w.candidates
            .iter()
            .map(|c| c.path.clone())
            .collect::<Vec<_>>(),
    ));
    seen.sort();
    assert_eq!(seen, ["Cave.pxm", "Doukutsu.exe"]);
}

#[test]
fn scummvm_launcher_keeps_its_folder() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "Monkey/monkey.scummvm", b"monkey\n");
    put(tmp.path(), "Monkey/MONKEY.000", &[0u8, 1, 2, 3]);
    let w = run(tmp.path(), &NoCloud);
    assert_eq!(
        folder_games(&w),
        [(
            "Monkey".to_string(),
            "scummvm".to_string(),
            "SCUMMVM".to_string()
        )]
    );
    assert_eq!(w.left.len(), 1);
    assert!(w.candidates.is_empty() && w.other_files.is_empty());
}

#[test]
fn solarus_and_lutro_folders_are_one_item() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "Zelda ROTH/zsdx.solarus", b"PK\x03\x04");
    put(tmp.path(), "Zelda ROTH/manual.pdf", b"%PDF");
    put(tmp.path(), "Pong/pong.lutro", b"PK\x03\x04");
    put(
        tmp.path(),
        "Platformer/main.lua",
        b"function lutro.draw() end\n",
    );
    put(
        tmp.path(),
        "Platformer/conf.lua",
        b"function lutro.conf(t) end\n",
    );
    put(tmp.path(), "Script/main.lua", b"print(1)\n");
    let mut got = folder_games(&run(tmp.path(), &NoCloud));
    got.sort();
    assert_eq!(
        got,
        [
            ("Platformer".into(), "lutro".into(), "LUTRO".into()),
            ("Pong".into(), "lutro".into(), "LUTRO".into()),
            ("Zelda ROTH".into(), "solarus".into(), "SOLARUS".into()),
        ]
    );
}

#[test]
fn a_folder_game_alias_folder_stays_already_sorted() {
    // A folder named by the system (`prboom/`, `scummvm/`) is sorted as
    // today, not a folder game.
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "prboom/freedoom1.wad", &wad(b"IWAD"));
    put(tmp.path(), "scummvm/Monkey/monkey.scummvm", b"monkey\n");
    let w = run(tmp.path(), &NoCloud);
    assert!(w.left.is_empty(), "{:?}", w.left);
    let mut ids: Vec<&str> = w.sorted_folders.iter().map(|(_, id)| id.as_str()).collect();
    ids.sort();
    assert_eq!(ids, ["doom", "scummvm"]);
}

#[test]
fn mame_chd_folder_is_kept_with_its_set() {
    // D16: `sfiii/` holding only `.chd` beside `sfiii.zip` is the set's
    // CHD folder: its files are not candidates of their own. A folder
    // with anything else, or with no set beside it, is walked as usual.
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "sfiii.zip", b"PK\x03\x04");
    let chd = put(tmp.path(), "sfiii/sfiii.chd", b"MComprHD");
    put(tmp.path(), "sfiii/.DS_Store", b"\0\0\0\x01Bud1");
    put(tmp.path(), "kof.zip", b"PK\x03\x04");
    put(tmp.path(), "kof/kof.chd", b"MComprHD");
    put(tmp.path(), "kof/readme.txt", b"hello");
    put(tmp.path(), "lone/lone.chd", b"MComprHD");
    let w = run(tmp.path(), &NoCloud);
    assert_eq!(
        w.chd_folders,
        [(tmp.path().join("sfiii.zip"), vec![chd.clone()])]
    );
    let names = file_names(
        &w.candidates
            .iter()
            .map(|c| c.path.clone())
            .collect::<Vec<_>>(),
    );
    assert_eq!(names, ["kof.chd", "kof.zip", "lone.chd", "sfiii.zip"]);
}

#[test]
fn a_console_game_folder_of_chds_beside_its_zip_is_walked() {
    // D16 is MAME's layout: a set name has no spaces or brackets. A
    // multi-disc console game unpacked beside its zip keeps its CHDs as
    // candidates, or they would be left unknown when the zip is not an
    // arcade set.
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "Final Fantasy VII (USA).zip", b"PK\x03\x04");
    put(
        tmp.path(),
        "Final Fantasy VII (USA)/Final Fantasy VII (USA) (Disc 1).chd",
        b"MComprHD",
    );
    let w = run(tmp.path(), &NoCloud);
    assert!(w.chd_folders.is_empty(), "{:?}", w.chd_folders);
    let names = file_names(
        &w.candidates
            .iter()
            .map(|c| c.path.clone())
            .collect::<Vec<_>>(),
    );
    assert_eq!(
        names,
        [
            "Final Fantasy VII (USA) (Disc 1).chd",
            "Final Fantasy VII (USA).zip"
        ]
    );
}

#[test]
fn key_material_is_left_before_any_read() {
    // Batch 2 D4: key and licence files are left by name.
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let keys = [
        "prod.keys",
        "title.keys",
        "NPUB30024.rap",
        "work.bin",
        "x.tik",
    ];
    for name in keys {
        put(root, name, &[7u8; 64]);
    }
    put(root, "keys.txt", b"just notes");
    put(root, "Game.iso", &[0u8; 4096]);
    let w = run(root, &NoCloud);
    for name in keys {
        assert_eq!(reason_of(&w, name), Some(LeftReason::KeyMaterial), "{name}");
        assert!(
            !w.candidates
                .iter()
                .any(|c| c.path.file_name().unwrap() == name),
            "{name} is no candidate"
        );
    }
    // `keys.txt` is key material since game folders D17 (the owner's
    // brief names it): left by name, even when it is only notes.
    assert_eq!(reason_of(&w, "keys.txt"), Some(LeftReason::KeyMaterial));
    assert!(!w
        .companions
        .iter()
        .chain(&w.other_files)
        .any(|p| p.file_name().unwrap() == "keys.txt"));
    assert!(w
        .candidates
        .iter()
        .any(|c| c.path.file_name().unwrap() == "Game.iso"));
}

#[test]
fn emulator_data_roots_are_left() {
    // Batch 2 §12: Vita3K, RPCS3, Cemu, Azahar and Ryujinx/yuzu data trees.
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    put(root, "ux0/app/PCSB00245/eboot.bin", &[1u8; 64]);
    put(root, "dev_hdd0/game/X/PARAM.SFO", &[1u8; 64]);
    put(root, "mlc01/usr/title/x.rpx", &[1u8; 64]);
    put(root, "sdmc/Nintendo 3DS/a.cia", &[1u8; 64]);
    put(root, "nand/system/x.nca", &[1u8; 64]);
    put(root, "other/sdmc/other.gba", &[1u8; 64]);
    let w = run(root, &NoCloud);
    for folder in ["ux0", "dev_hdd0", "mlc01", "sdmc", "nand"] {
        assert_eq!(
            reason_of(&w, folder),
            Some(LeftReason::EmulatorData {
                folder: folder.to_string()
            }),
            "{folder}"
        );
    }
    let candidates = file_names(
        &w.candidates
            .iter()
            .map(|c| c.path.clone())
            .collect::<Vec<_>>(),
    );
    assert_eq!(candidates, vec!["other.gba".to_string()]);
    // An `sdmc` folder without `Nintendo 3DS` is walked normally.
    let sdmc = w
        .left
        .iter()
        .filter(|(p, _)| p.file_name().unwrap() == "sdmc")
        .count();
    assert_eq!(sdmc, 1, "only the root sdmc is left");
}

#[test]
fn a_wiiu_folder_carries_its_title_id_from_meta_xml() {
    use coverly_core::consoles::testing::wiiu_folder;
    use coverly_core::consoles::IdSource;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Super Mario 3D World [0005000010145D00]");
    wiiu_folder(
        &dir,
        "0005000010145D00",
        "WUP-P-ARDP",
        "Super Mario 3D World",
    );
    let w = run(tmp.path(), &NoCloud);
    assert_eq!(w.folder_games.len(), 1, "{:?}", w.folder_games);
    let game = &w.folder_games[0];
    assert_eq!(game.path, dir);
    assert_eq!(game.id.title_id.as_deref(), Some("0005000010145D00"));
    assert_eq!(game.id.id_source, Some(IdSource::MetaXml));
    assert_eq!(game.probe, Path::new("meta").join("meta.xml"));
    assert!(w.candidates.is_empty(), "{:?}", w.candidates);
}

/// Candidate file names of a walk.
fn candidate_names(w: &Walked) -> Vec<String> {
    file_names(
        &w.candidates
            .iter()
            .map(|c| c.path.clone())
            .collect::<Vec<_>>(),
    )
}

/// Whether `path` lies below `dir`, compared by component (Windows CI).
fn below(path: &Path, dir: &Path) -> bool {
    path.starts_with(dir) && path != dir
}

const BLOODBORNE: &str = "UP9000-CUSA00900_00-BLOODBORNE000000";

#[test]
fn shadps4_user_dir_is_emulator_data() {
    // Systems batch 3 D25: a folder holding both `sys_modules/` and
    // `game_data/` (any case) is shadPS4's user dir; its `addcont/` tree
    // is never moved.
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    put(root, "shadPS4/sys_modules/libSceNgs2.sprx", &[1u8; 64]);
    put(root, "shadPS4/Game_Data/CUSA00900/x.bin", &[1u8; 64]);
    put(root, "shadPS4/addcont/CUSA00900/x/a.bin", &[1u8; 64]);
    let w = run(root, &NoCloud);
    assert_eq!(
        w.left,
        vec![(
            root.join("shadPS4"),
            LeftReason::EmulatorData {
                folder: "shadPS4".into()
            }
        )]
    );
    assert!(w.candidates.is_empty(), "{:?}", w.candidates);
    assert!(w.folder_games.is_empty(), "{:?}", w.folder_games);
    assert!(w.other_files.is_empty(), "{:?}", w.other_files);

    // `game_data/` alone is no user dir.
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "Stuff/game_data/x.bin", &[1u8; 64]);
    let w = run(tmp.path(), &NoCloud);
    assert!(w.left.is_empty(), "{:?}", w.left);
    assert_eq!(candidate_names(&w), ["x.bin"]);
}

#[test]
fn loose_sys_modules_is_emulator_data() {
    // D25: decrypted firmware modules are never Coverly's to move.
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    put(root, "Firmware/SYS_MODULES/libSceNgs2.sprx", &[1u8; 64]);
    put(root, "Firmware/other.bin", &[1u8; 64]);
    let w = run(root, &NoCloud);
    assert_eq!(
        w.left,
        vec![(
            root.join("Firmware").join("SYS_MODULES"),
            LeftReason::EmulatorData {
                folder: "SYS_MODULES".into()
            }
        )]
    );
    assert_eq!(candidate_names(&w), ["other.bin"]);
}

#[test]
fn mods_beside_base_is_left_not_descended() {
    // D11 (d): a `-mods` folder beside its base stays where it is and its
    // loose files are neither opened nor candidates.
    use coverly_core::consoles::testing::ps4_app;
    use coverly_core::consoles::{start_open_log, take_open_log};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    ps4_app(&root.join("CUSA00900"), "CUSA00900", "gd", BLOODBORNE);
    put(root, "CUSA00900-mods/eboot.bin", &[1u8; 64]);
    put(root, "CUSA00900-mods/x.bin", &[1u8; 64]);
    let mods = root.join("CUSA00900-mods");
    start_open_log();
    let w = run(root, &NoCloud);
    let opened = take_open_log();
    assert!(
        !opened.iter().any(|p| below(p, &mods)),
        "opened under -mods: {opened:?}"
    );
    // A mod of its base (mods spec D4): an addon filed under the base,
    // never walked.
    assert!(w.left.is_empty(), "{:?}", w.left);
    assert_eq!(w.addons.len(), 1, "{:?}", w.addons);
    assert_eq!(w.addons[0].path, mods);
    assert_eq!(
        w.addons[0].format,
        coverly_core::addons::AddonFormat::Shadps4Mods
    );
    assert_eq!(
        w.addons[0].filed_under.as_deref(),
        Some(root.join("CUSA00900").as_path())
    );
    assert!(w.candidates.is_empty(), "{:?}", w.candidates);
    assert!(!w.other_files.iter().any(|p| below(p, &mods)));
    assert_eq!(w.folder_games.len(), 1, "{:?}", w.folder_games);
    assert_eq!(w.folder_games[0].path, root.join("CUSA00900"));

    // The suffix is matched in any case and the base keeps its spelling.
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    ps4_app(&root.join("Bloodborne"), "CUSA00900", "gd", BLOODBORNE);
    put(root, "Bloodborne-MODS/x.bin", &[1u8; 64]);
    let w = run(root, &NoCloud);
    assert_eq!(w.addons.len(), 1, "{:?}", w.addons);
    assert_eq!(w.addons[0].path, root.join("Bloodborne-MODS"));
    assert_eq!(w.addons[0].key, coverly_core::addons::AddonKey::None);
    assert_eq!(
        w.addons[0].filed_under.as_deref(),
        Some(root.join("Bloodborne").as_path())
    );
    assert!(w.candidates.is_empty(), "{:?}", w.candidates);
}

#[test]
fn update_without_param_sfo_beside_base_is_left() {
    // D11 (d): an `-UPDATE`/`-patch` folder no probe proves, beside its
    // base, is left as an overlay; one with its own `param.sfo` is an
    // ordinary folder game (Task 9 pairs it).
    use coverly_core::consoles::testing::ps4_app;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    ps4_app(&root.join("CUSA00900"), "CUSA00900", "gd", BLOODBORNE);
    put(root, "CUSA00900-UPDATE/eboot.bin", &[1u8; 64]);
    put(root, "CUSA00900-UPDATE/sce_sys/icon0.png", &[1u8; 64]);
    put(root, "CUSA00900-UPDATE/x.bin", &[1u8; 64]);
    ps4_app(&root.join("CUSA00900-patch"), "CUSA00900", "gp", BLOODBORNE);
    let w = run(root, &NoCloud);
    assert_eq!(
        w.left,
        vec![(
            root.join("CUSA00900-UPDATE"),
            LeftReason::GameOverlay {
                of: "CUSA00900".into()
            }
        )]
    );
    assert!(w.candidates.is_empty(), "{:?}", w.candidates);
    let games: Vec<String> = file_names(
        &w.folder_games
            .iter()
            .map(|g| g.path.clone())
            .collect::<Vec<_>>(),
    );
    assert_eq!(games, ["CUSA00900", "CUSA00900-patch"]);
}

#[test]
fn mods_without_base_is_walked() {
    // D11: no base beside it (or a base without `sce_sys/`) → an ordinary
    // folder.
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    put(root, "CUSA00900-mods/x.bin", &[1u8; 64]);
    put(root, "Zelda/readme.txt", b"notes");
    put(root, "Zelda-mods/y.bin", &[1u8; 64]);
    let w = run(root, &NoCloud);
    assert!(w.left.is_empty(), "{:?}", w.left);
    assert_eq!(candidate_names(&w), ["x.bin", "y.bin"]);
}

fn leave_id() -> coverly_core::consoles::ConsoleId {
    coverly_core::consoles::ConsoleId::proven("xboxone", "test probe")
}

fn not_a_rom_probe(
    listing: &coverly_core::consoles::DirListing,
) -> Option<coverly_core::consoles::FolderMatch> {
    use coverly_core::consoles::{FolderLeave, FolderMatch};
    use coverly_core::identify::sniff::NotARom;
    let has = |want: &str| listing.names.iter().any(|n| n.eq_ignore_ascii_case(want));
    if has("PC.PROBE") {
        return Some(FolderMatch {
            id: leave_id(),
            probe: PathBuf::from("PC.PROBE"),
            leave: Some(FolderLeave::NotARom(NotARom::PcGameData)),
        });
    }
    has("ACL.PROBE").then(|| FolderMatch {
        id: leave_id(),
        probe: PathBuf::from("ACL.PROBE"),
        leave: Some(FolderLeave::Unreadable),
    })
}

/// Sets [`not_a_rom_probe`] on this thread and clears it on drop.
struct LeaveProbe;

impl LeaveProbe {
    fn new() -> LeaveProbe {
        coverly_core::consoles::set_extra_probe(Some(not_a_rom_probe));
        LeaveProbe
    }
}

impl Drop for LeaveProbe {
    fn drop(&mut self) {
        coverly_core::consoles::set_extra_probe(None);
    }
}

#[test]
fn probe_leave_not_a_rom_is_one_left_item() {
    // Plan P-2: a probe that recognises a folder and leaves it makes one
    // left item; the walk does not descend into it.
    use coverly_core::identify::sniff::NotARom;
    let _g = LeaveProbe::new();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    put(root, "Halo PC/PC.PROBE", b"x");
    put(root, "Halo PC/Content/x.bin", &[1u8; 64]);
    let w = run(root, &NoCloud);
    assert_eq!(
        w.left,
        vec![(
            root.join("Halo PC"),
            LeftReason::NotARom {
                what: NotARom::PcGameData
            }
        )]
    );
    assert!(w.candidates.is_empty(), "{:?}", w.candidates);
    assert!(w.folder_games.is_empty(), "{:?}", w.folder_games);
    assert!(w.other_files.is_empty(), "{:?}", w.other_files);
}

#[test]
fn probe_leave_unreadable() {
    let _g = LeaveProbe::new();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    put(root, "XboxGames/Halo/ACL.PROBE", b"x");
    put(root, "XboxGames/Halo/x.bin", &[1u8; 64]);
    let w = run(root, &NoCloud);
    assert_eq!(
        w.left,
        vec![(root.join("XboxGames").join("Halo"), LeftReason::Unreadable)]
    );
    assert!(w.candidates.is_empty(), "{:?}", w.candidates);
    assert!(w.folder_games.is_empty(), "{:?}", w.folder_games);
}

/// Systems batch 3 D19: an extensionless file named like a GUID is an
/// XVC candidate only with the `msft-xvd` magic at 0x200 and at least
/// 4 KiB; a cache blob with a GUID name is another file, key material
/// is left by name first, and a cloud placeholder is never peeked.
#[test]
fn guid_named_files_are_candidates_only_with_the_xvd_magic() {
    use coverly_core::consoles::testing::xvd_head;
    let tmp = tempfile::tempdir().unwrap();
    let xvc = "4f0b3e0a-1c2d-4e5f-8a9b-c1d2e3f4a5b6";
    let blob = "0a1b2c3d-4e5f-6071-8293-a4b5c6d7e8f9";
    let small = "11111111-2222-3333-4444-555555555555";
    let cloud = "99999999-8888-7777-6666-555555555555";
    put(tmp.path(), xvc, &xvd_head(0x01).bytes());
    put(tmp.path(), blob, &[0x42u8; 8192]);
    put(tmp.path(), small, &xvd_head(0x01).bytes()[..2048]);
    put(tmp.path(), cloud, &xvd_head(0x01).bytes());
    put(
        tmp.path(),
        "abcdef01-2345-6789-abcd-ef0123456789.cik",
        &[1u8; 0x30],
    );

    let w = run(
        tmp.path(),
        &CloudNamed("99999999-8888-7777-6666-555555555555"),
    );
    let names: Vec<String> = w
        .candidates
        .iter()
        .map(|c| c.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, [xvc], "{w:#?}");
    assert_eq!(w.candidates[0].ext, "");
    let others: Vec<String> = w
        .other_files
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    for name in [blob, small, cloud] {
        assert!(others.iter().any(|o| o == name), "{name}: {others:?}");
    }
    assert_eq!(
        reason_of(&w, "abcdef01-2345-6789-abcd-ef0123456789.cik"),
        Some(LeftReason::KeyMaterial)
    );
}

#[test]
fn firmware_shader_caches_and_emulator_configs_are_not_games() {
    use coverly_core::identify::sniff::NotARom;
    let tmp = tempfile::tempdir().unwrap();
    for name in [
        "PS3UPDAT.PUP",
        "PS4UPDATE.PUP",
        "PS5UPDATE.PUP",
        "PSP2UPDAT.PUP",
    ] {
        put(tmp.path(), name, b"SCEUF\0\0\0");
    }
    put(tmp.path(), "shadercache/x.bin", &[1u8; 64]);
    put(tmp.path(), "emu/Shader_Cache/y.bin", &[1u8; 64]);
    put(tmp.path(), "GLCache/z.bin", &[1u8; 64]);
    put(tmp.path(), "Game.shadercache", &[1u8; 64]);
    put(tmp.path(), "Game.pipelinecache", &[1u8; 64]);
    put(tmp.path(), "Game.opt", b"x = y\n");
    put(tmp.path(), "Game.rmp", b"x");
    put(tmp.path(), "crt.slangp", b"x");
    put(tmp.path(), "GameSettings/GM8E01.ini", b"[Core]\n");
    put(
        tmp.path(),
        "gameProfiles/0005000010101C00.ini",
        b"[Graphics]\n",
    );
    put(
        tmp.path(),
        "config/custom_configs/BLUS30001.yml",
        b"Core:\n",
    );
    put(tmp.path(), "ULUS10041_ppsspp.ini", b"[Graphics]\n");
    put(tmp.path(), "custom/0100ABCD12340000.ini", b"[Renderer]\n");
    put(tmp.path(), "Game.gba", &[0u8; 512]);
    let w = run(tmp.path(), &NoCloud);
    let what = |name: &str| match reason_of(&w, name) {
        Some(LeftReason::NotARom { what }) => Some(what),
        other => panic!("{name}: {other:?}"),
    };
    for name in [
        "PS3UPDAT.PUP",
        "PS4UPDATE.PUP",
        "PS5UPDATE.PUP",
        "PSP2UPDAT.PUP",
    ] {
        assert_eq!(what(name), Some(NotARom::ConsoleSystem), "{name}");
    }
    for name in [
        "x.bin",
        "y.bin",
        "z.bin",
        "Game.shadercache",
        "Game.pipelinecache",
    ] {
        assert_eq!(what(name), Some(NotARom::EmulatorCache), "{name}");
    }
    for name in [
        "Game.opt",
        "Game.rmp",
        "crt.slangp",
        "GM8E01.ini",
        "0005000010101C00.ini",
        "BLUS30001.yml",
        "ULUS10041_ppsspp.ini",
        "0100ABCD12340000.ini",
    ] {
        assert_eq!(what(name), Some(NotARom::EmulatorConfig), "{name}");
    }
    assert_eq!(
        file_names(
            &w.candidates
                .iter()
                .map(|c| c.path.clone())
                .collect::<Vec<_>>()
        ),
        vec!["Game.gba".to_string()]
    );
}

#[test]
fn a_psp_eboot_is_never_firmware_by_name() {
    use coverly_core::consoles::testing::psp_pbp;
    let tmp = tempfile::tempdir().unwrap();
    put(
        tmp.path(),
        "EBOOT.PBP",
        &psp_pbp("UG", "ULUS10041", "01.00"),
    );
    let w = run(tmp.path(), &NoCloud);
    assert_eq!(reason_of(&w, "EBOOT.PBP"), None);
    assert_eq!(
        file_names(
            &w.candidates
                .iter()
                .map(|c| c.path.clone())
                .collect::<Vec<_>>()
        ),
        vec!["EBOOT.PBP".to_string()]
    );
}

#[test]
fn the_new_key_names_are_left_by_name() {
    let tmp = tempfile::tempdir().unwrap();
    for (n, name) in [
        "keys.txt",
        "otp.bin",
        "ticket.db",
        "eeprom.bin",
        "Game.edat",
    ]
    .iter()
    .enumerate()
    {
        put(tmp.path(), &format!("k{n}/{name}"), &[7u8; 64]);
        let w = run(tmp.path(), &NoCloud);
        assert_eq!(reason_of(&w, name), Some(LeftReason::KeyMaterial), "{name}");
    }
}

/// Writes `bytes` at `rel` below `root` with a pinned mtime (Windows CI).
fn put_pinned(root: &Path, rel: &str, bytes: &[u8], n: u64) -> PathBuf {
    let p = rel.split('/').fold(root.to_path_buf(), |p, c| p.join(c));
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, bytes).unwrap();
    coverly_core::dedupe::testing::pin_mtime(&p, n);
    p
}

fn game_folder_rows(w: &Walked) -> Vec<(String, FixedFolder, String)> {
    w.left
        .iter()
        .filter_map(|(p, r)| match r {
            LeftReason::GameFolderContent { folder, of } => Some((
                p.file_name().unwrap().to_string_lossy().into_owned(),
                *folder,
                of.clone(),
            )),
            _ => None,
        })
        .collect()
}

use coverly_core::game_folder::{ChildRole, FixedFolder};

fn pokemon_game_folder(root: &Path) {
    for (n, rel) in [
        "Pokemon/Pokemon.cia",
        "Pokemon/Updates/u.cia",
        "Pokemon/DLC/d.cia",
        "Pokemon/Mods/m.ips",
        "Pokemon/Saves/s.sav",
        "Pokemon/Extras/ost.cia",
    ]
    .iter()
    .enumerate()
    {
        put_pinned(root, rel, &[7u8; 64], n as u64);
    }
}

#[test]
fn a_game_folder_keeps_its_fixed_folders() {
    let tmp = tempfile::tempdir().unwrap();
    pokemon_game_folder(tmp.path());
    let w = run(tmp.path(), &NoCloud);
    let mut names = candidate_names(&w);
    names.sort();
    assert_eq!(names, vec!["Pokemon.cia", "d.cia", "u.cia"]);
    assert_eq!(
        game_folder_rows(&w),
        vec![
            (
                "Extras".to_string(),
                FixedFolder::Extras,
                "Pokemon".to_string()
            ),
            ("Mods".to_string(), FixedFolder::Mods, "Pokemon".to_string()),
            (
                "Saves".to_string(),
                FixedFolder::Saves,
                "Pokemon".to_string()
            ),
        ]
    );
    // Nothing from inside them: no patch, save or game row.
    let inside = |p: &Path| {
        p.components().any(|c| {
            ["Mods", "Saves", "Extras"]
                .iter()
                .any(|f| c.as_os_str() == *f)
        }) && p
            .file_name()
            .is_some_and(|n| n != "Mods" && n != "Saves" && n != "Extras")
    };
    assert!(w.left.iter().all(|(p, _)| !inside(p)), "{:?}", w.left);
    assert!(w.companions.iter().all(|p| !inside(p)));
    assert!(w.other_files.iter().all(|p| !inside(p)));
    let game = tmp.path().join("Pokemon");
    assert_eq!(
        w.child_dirs
            .iter()
            .map(|c| (
                c.dir.file_name().unwrap().to_string_lossy().into_owned(),
                c.role,
                c.game_dir.clone()
            ))
            .collect::<Vec<_>>(),
        vec![
            ("DLC".to_string(), ChildRole::Dlc, Some(game.clone())),
            ("Updates".to_string(), ChildRole::Update, Some(game)),
        ]
    );
}

#[test]
fn a_pile_that_is_a_game_folder_keeps_its_fixed_folders() {
    let tmp = tempfile::tempdir().unwrap();
    pokemon_game_folder(tmp.path());
    let w = run(&tmp.path().join("Pokemon"), &NoCloud);
    let mut names = candidate_names(&w);
    names.sort();
    assert_eq!(names, vec!["Pokemon.cia", "d.cia", "u.cia"]);
    assert_eq!(game_folder_rows(&w).len(), 3);
    assert_eq!(w.child_dirs.len(), 2);
}

#[test]
fn a_folder_of_several_games_walks_its_mods_as_today() {
    let tmp = tempfile::tempdir().unwrap();
    put_pinned(tmp.path(), "Hacks/a.sfc", &[1u8; 64], 1);
    put_pinned(tmp.path(), "Hacks/b.sfc", &[2u8; 64], 2);
    put_pinned(tmp.path(), "Hacks/Mods/x.sfc", &[3u8; 64], 3);
    let w = run(tmp.path(), &NoCloud);
    let mut names = candidate_names(&w);
    names.sort();
    assert_eq!(names, vec!["a.sfc", "b.sfc", "x.sfc"]);
    assert!(game_folder_rows(&w).is_empty());
    assert!(w.child_dirs.is_empty());
}

#[test]
fn updates_of_a_folder_of_several_games_still_get_their_role() {
    let tmp = tempfile::tempdir().unwrap();
    put_pinned(tmp.path(), "Mix/a.cia", &[1u8; 64], 1);
    put_pinned(tmp.path(), "Mix/b.cia", &[2u8; 64], 2);
    put_pinned(tmp.path(), "Mix/updates/u.cia", &[3u8; 64], 3);
    put_pinned(tmp.path(), "Mix/Saves/s.cia", &[4u8; 64], 4);
    let w = run(tmp.path(), &NoCloud);
    assert_eq!(w.child_dirs.len(), 1);
    assert_eq!(w.child_dirs[0].role, ChildRole::Update);
    assert_eq!(w.child_dirs[0].game_dir, None);
    assert_eq!(
        w.child_dirs[0].dir.file_name().unwrap(),
        "updates",
        "the on-disk spelling"
    );
    // `saves` is an ignored folder name: walked as today, so left out.
    assert!(game_folder_rows(&w).is_empty());
    assert!(candidate_names(&w).iter().all(|n| n != "s.cia"));
}

#[test]
fn a_sheet_set_is_one_base_of_a_game_folder() {
    let tmp = tempfile::tempdir().unwrap();
    put_pinned(
        tmp.path(),
        "Game/Game.cue",
        b"FILE \"Game (Track 1).bin\" BINARY\n",
        1,
    );
    put_pinned(tmp.path(), "Game/Game (Track 1).bin", &[1u8; 64], 2);
    put_pinned(tmp.path(), "Game/Game (Track 2).bin", &[2u8; 64], 3);
    put_pinned(tmp.path(), "Game/Cheats/c.cht", &[3u8; 64], 4);
    let w = run(tmp.path(), &NoCloud);
    assert_eq!(
        game_folder_rows(&w),
        vec![(
            "Cheats".to_string(),
            FixedFolder::Cheats,
            "Game".to_string()
        )]
    );
}

#[test]
fn a_pile_that_is_a_system_folder_keeps_its_fixed_folders_as_today() {
    // Batocera `3ds/DLC/…` picked as the pile itself: a fixed folder
    // directly under a system folder is never a game's (D3, §8.1).
    let tmp = tempfile::tempdir().unwrap();
    put_pinned(tmp.path(), "3ds/Game.cia", &[1u8; 64], 1);
    put_pinned(tmp.path(), "3ds/DLC/d.cia", &[2u8; 64], 2);
    put_pinned(tmp.path(), "3ds/Mods/m.cia", &[3u8; 64], 3);
    let w = run(&tmp.path().join("3ds"), &NoCloud);
    assert!(w.child_dirs.is_empty(), "{:?}", w.child_dirs);
    assert!(game_folder_rows(&w).is_empty());
    let mut names = candidate_names(&w);
    names.sort();
    assert_eq!(names, vec!["Game.cia", "d.cia", "m.cia"]);
}

/// Extras D8: what an Extras job set aside in `.coverly-trash/` is never
/// a candidate, a left file, a companion or anything else Organizar
/// would move, at the pile's root or deeper.
#[test]
fn organize_never_walks_coverly_trash() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "Tetris.gb", b"\0\x01\x02\x03");
    put(
        tmp.path(),
        ".coverly-trash/job-1/GB/Set Aside.gb",
        b"\0\x04",
    );
    put(tmp.path(), "pile/.coverly-trash/job-2/Inner.gb", b"\0\x05");
    put(tmp.path(), ".coverly-trash/job-1/notes.txt", b"x");
    let w = run(tmp.path(), &NoCloud);
    assert_eq!(w.candidates.len(), 1, "{:?}", w.candidates);
    let seen = format!("{w:?}");
    assert!(!seen.contains(".coverly-trash"), "{seen}");
}

#[test]
fn music_rips_are_left_as_music_never_other_files() {
    use coverly_core::extras::testing as rips;
    use coverly_core::extras::{ExtrasCategory, Provenance};
    use coverly_core::identify::sniff::NotARom;
    let tmp = tempfile::tempdir().unwrap();
    let mut tagged = Vec::new();
    for (name, bytes) in rips::all_rips() {
        put(tmp.path(), name, &bytes);
        tagged.push(name);
    }
    put(tmp.path(), "a.QSF", b"PSF\x41");
    put(
        tmp.path(),
        "untagged.spc",
        &rips::spc("Boss", "Super Metroid", "Kenji Yamamoto", false),
    );
    put(tmp.path(), "a.rsn", b"Rar!\x1a\x07\x00");
    let w = run(tmp.path(), &NoCloud);
    // A rip whose tags name a game is an extra the plan may file (extras
    // spec D15); the plan leaves it as music until then.
    for name in tagged {
        let x = w
            .extras
            .iter()
            .find(|x| x.path.ends_with(name))
            .unwrap_or_else(|| panic!("{name}: {:?}", w.extras));
        assert_eq!(x.provenance, Provenance::User, "{name}");
        assert_eq!(x.category, ExtrasCategory::Soundtrack, "{name}");
        assert!(x.rip.as_ref().is_some_and(|r| r.game.is_some()), "{name}");
        assert_eq!(reason_of(&w, name), None, "{name}");
        assert!(!w.other_files.iter().any(|p| p.ends_with(name)), "{name}");
    }
    // Without tags: left as music, never read again by the plan.
    for name in ["a.QSF", "untagged.spc"] {
        assert_eq!(
            reason_of(&w, name),
            Some(LeftReason::NotARom {
                what: NotARom::Music
            }),
            "{name}"
        );
        assert!(!w.other_files.iter().any(|p| p.ends_with(name)), "{name}");
    }
    // An `.rsn` (a RAR of SPCs) is not music: it goes on as an archive.
    assert_ne!(
        reason_of(&w, "a.rsn"),
        Some(LeftReason::NotARom {
            what: NotARom::Music
        })
    );
}
