//! Collections in the app (tanda 3.3 spec §7.1): entries carry their
//! library game id, collection commands with undo, refusals for a drive
//! that is not connected, export never into a location, import preview
//! then apply then expiry, and the location removal note.

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use common::write;
use coverly_core::credentials::MemoryStore;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::library::collections::{CollectionPatchIn, ExportOptions, ImportTarget};
use coverly_roms_lib::library::view::LibraryView;
use coverly_roms_lib::state::AppState;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    resolver: Arc<FakeResolver>,
}

impl Fx {
    fn new() -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let resolver = Arc::new(FakeResolver::new([(base.as_path(), "uuid:DISK")]));
        Fx {
            _tmp: tmp,
            base,
            resolver,
        }
    }

    fn main(&self) -> PathBuf {
        self.base.join("ROMS")
    }

    fn tiny(&self) -> PathBuf {
        self.base.join("TinyExt")
    }

    fn state(&self) -> AppState {
        let cfg = FillConfig::new(self.base.join("cache"), self.base.join("data"));
        AppState::new(self.base.join("config"), cfg)
            .with_volume_resolver(self.resolver.clone())
            .with_credentials(Arc::new(MemoryStore::default()))
    }

    /// A library with two locations: SFC games on the main one, a GBA
    /// game on a second drive.
    fn library(&self) -> (AppState, LibraryView) {
        write(&self.main(), "SFC/Chrono Trigger (USA).sfc", b"chrono");
        write(&self.main(), "SFC/Super Metroid (Japan).sfc", b"metroid");
        write(&self.tiny(), "GBA/Metroid Fusion (Europe).gba", b"fusion");
        self.resolver.mount(&self.tiny(), "uuid:TINY");
        let st = self.state();
        st.create_library(
            "Mi biblioteca",
            "coverly-library",
            &[self.main().display().to_string()],
        )
        .unwrap();
        st.add_library_root(&self.tiny().display().to_string())
            .unwrap();
        let view = st.open_my_library(&mut |_| {}).unwrap();
        (st, view)
    }
}

fn game_id(view: &LibraryView, name: &str) -> String {
    view.entries
        .iter()
        .find(|e| e.name == name)
        .and_then(|e| e.game_id.clone())
        .unwrap_or_else(|| panic!("no game id for {name}"))
}

#[test]
fn entries_carry_game_id_and_added_live_and_snapshot() {
    let f = Fx::new();
    let (st, view) = f.library();
    assert_eq!(view.entries.len(), 3);
    for e in &view.entries {
        assert!(e.game_id.as_deref().is_some_and(|g| !g.is_empty()), "{e:?}");
        assert!(e.added.is_some_and(|a| a > 0), "{e:?}");
    }
    let fusion = game_id(&view, "Metroid Fusion (Europe)");
    // The second drive goes away: its game comes from the snapshot with
    // the same id.
    f.resolver.unmount(&f.tiny());
    fs::rename(f.tiny(), f.base.join("away")).unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    assert_eq!(game_id(&view, "Metroid Fusion (Europe)"), fusion);
    let json = serde_json::to_value(&view.entries[0]).unwrap();
    assert!(json["game_id"].is_string());
    assert!(json["added"].is_number());
}

#[test]
fn folder_mode_has_no_game_id() {
    let f = Fx::new();
    write(&f.main(), "SFC/Chrono Trigger (USA).sfc", b"chrono");
    let st = f.state();
    let view = st
        .open(
            &f.main(),
            Some("coverly-library"),
            &SystemDb::builtin(),
            &mut |_| {},
        )
        .unwrap();
    assert!(!view.entries.is_empty());
    for e in &view.entries {
        assert_eq!(e.game_id, None);
        assert_eq!(e.added, None);
        let json = serde_json::to_value(e).unwrap();
        assert!(json.get("game_id").is_none() && json.get("added").is_none());
    }
    assert!(matches!(st.library_collections(), Err(IpcError::NoLibrary)));
}

#[test]
fn create_add_undo_roundtrip() {
    let f = Fx::new();
    let (st, view) = f.library();
    let chrono = game_id(&view, "Chrono Trigger (USA)");
    let metroid = game_id(&view, "Super Metroid (Japan)");
    let start = st.library_collections().unwrap();
    assert_eq!(start.collections.len(), 2, "Favorites and Hidden");
    assert_eq!(
        start.shelves.len(),
        4,
        "the built-in shelves, «Seguir jugando» first"
    );
    assert_eq!(start.shelves[0].key, "continue");
    let made = st
        .create_collection(
            "RPG pendientes",
            "manual",
            None,
            Some("trophy".into()),
            Some("chart-2".into()),
            vec![chrono.clone()],
        )
        .unwrap();
    let rpg = made
        .view
        .collections
        .iter()
        .find(|c| c.name == "RPG pendientes")
        .unwrap()
        .clone();
    assert_eq!(rpg.members.as_deref(), Some(&[chrono.clone()][..]));
    let added = st
        .set_collection_members(&rpg.id, std::slice::from_ref(&metroid), &[])
        .unwrap();
    assert!(added.undo > 0);
    let members = |v: &coverly_roms_lib::library::collections::CollectionsView| {
        v.collections
            .iter()
            .find(|c| c.id == rpg.id)
            .and_then(|c| c.members.clone())
    };
    assert_eq!(members(&added.view).unwrap().len(), 2);
    let back = st.undo_collection_change(added.undo).unwrap();
    assert_eq!(members(&back).unwrap(), vec![chrono.clone()]);
    assert!(matches!(
        st.undo_collection_change(added.undo),
        Err(IpcError::UndoExpired)
    ));
    // A clash, a system rename and a bad rule are refused with their codes.
    assert!(matches!(
        st.create_collection("rpg PENDIENTES", "manual", None, None, None, vec![]),
        Err(IpcError::CollectionExists)
    ));
    let favorites = start.collections[0].id.clone();
    assert!(matches!(
        st.update_collection(
            &favorites,
            CollectionPatchIn {
                name: Some("Mine".into()),
                ..Default::default()
            }
        ),
        Err(IpcError::SystemCollection)
    ));
    assert!(matches!(
        st.create_collection(
            "Bad",
            "smart",
            Some(&serde_json::json!({"v": 1, "all": [{"field": "nope", "in": ["x"]}]})),
            None,
            None,
            vec![]
        ),
        Err(IpcError::BadRule(_))
    ));
    // A smart collection keeps its rule; a pin adds its shelf.
    let smart = st
        .create_collection(
            "Solo SNES",
            "smart",
            Some(&serde_json::json!({"v": 1, "all": [{"field": "system", "in": ["snes"]}]})),
            None,
            None,
            vec![],
        )
        .unwrap();
    let s = smart
        .view
        .collections
        .iter()
        .find(|c| c.name == "Solo SNES")
        .unwrap()
        .clone();
    assert!(s.rule.is_some() && s.members.is_none());
    let pinned = st
        .update_collection(
            &s.id,
            CollectionPatchIn {
                pinned: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(pinned
        .view
        .shelves
        .iter()
        .any(|sh| sh.collection_id.as_deref() == Some(s.id.as_str())));
    let deleted = st.delete_collection(&rpg.id).unwrap();
    assert!(deleted.view.collections.iter().all(|c| c.id != rpg.id));
    let restored = st.undo_collection_change(deleted.undo).unwrap();
    assert_eq!(members(&restored).unwrap(), vec![chrono]);
}

#[test]
fn offline_member_change_refused() {
    let f = Fx::new();
    let (st, view) = f.library();
    let fusion = game_id(&view, "Metroid Fusion (Europe)");
    let favorites = st.library_collections().unwrap().collections[0].id.clone();
    f.resolver.unmount(&f.tiny());
    fs::rename(f.tiny(), f.base.join("away")).unwrap();
    match st.set_collection_members(&favorites, std::slice::from_ref(&fusion), &[]) {
        Err(IpcError::LocationOffline { volume }) => assert!(!volume.is_empty()),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        st.create_collection("Lejos", "manual", None, None, None, vec![fusion]),
        Err(IpcError::LocationOffline { .. })
    ));
}

#[test]
fn export_refuses_location() {
    let f = Fx::new();
    let (st, view) = f.library();
    let chrono = game_id(&view, "Chrono Trigger (USA)");
    let made = st
        .create_collection("RPG", "manual", None, None, None, vec![chrono])
        .unwrap();
    let id = made
        .view
        .collections
        .iter()
        .find(|c| c.name == "RPG")
        .unwrap()
        .id
        .clone();
    let inside = f.main().join("SFC/custom-RPG.cfg");
    assert!(matches!(
        st.export_collections(
            std::slice::from_ref(&id),
            "esde",
            &inside.display().to_string(),
            ExportOptions::default()
        ),
        Err(IpcError::ForbiddenDir)
    ));
    assert!(!inside.exists());
    let out = f.base.join("out");
    fs::create_dir_all(&out).unwrap();
    let report = st
        .export_collections(
            std::slice::from_ref(&id),
            "esde",
            &out.display().to_string(),
            ExportOptions::default(),
        )
        .unwrap();
    assert_eq!(report.games, 1);
    assert_eq!(
        fs::read_to_string(out.join("custom-RPG.cfg")).unwrap(),
        "%ROMPATH%/snes/Chrono Trigger (USA).sfc\n"
    );

    // Miguel (Q3): the app asks before replacing. It first lists the
    // files that are already there; nothing is written by asking.
    let conflicts = st
        .export_conflicts(
            std::slice::from_ref(&id),
            "esde",
            &out.display().to_string(),
            ExportOptions::default(),
        )
        .unwrap();
    assert_eq!(conflicts.len(), 1);
    assert!(conflicts[0].ends_with("custom-RPG.cfg"));
    assert!(st
        .export_conflicts(
            std::slice::from_ref(&id),
            "retroarch",
            &out.display().to_string(),
            ExportOptions::default(),
        )
        .unwrap()
        .is_empty());
    fs::write(out.join("custom-RPG.cfg"), "the user's list\n").unwrap();
    // Confirmed: the same file is replaced, no «(2)».
    let report = st
        .export_collections(
            std::slice::from_ref(&id),
            "esde",
            &out.display().to_string(),
            ExportOptions {
                overwrite: true,
                ..ExportOptions::default()
            },
        )
        .unwrap();
    assert_eq!(report.renamed, 0);
    assert_eq!(
        fs::read_to_string(out.join("custom-RPG.cfg")).unwrap(),
        "%ROMPATH%/snes/Chrono Trigger (USA).sfc\n"
    );
    assert!(!out.join("custom-RPG (2).cfg").exists());
}

#[test]
fn import_preview_then_apply_then_expired() {
    let f = Fx::new();
    let (st, _) = f.library();
    let lpl = f.base.join("content_favorites.lpl");
    fs::write(
        &lpl,
        r#"{"version":"1.5","items":[
            {"path":"/x/snes/Super Metroid (Japan).sfc","label":"Super Metroid (Japan)","db_name":"Nintendo - Super Nintendo Entertainment System.lpl"},
            {"path":"/x/snes/Nope (USA).sfc","label":"Nope (USA)","db_name":"Nintendo - Super Nintendo Entertainment System.lpl"}
        ]}"#,
    )
    .unwrap();
    let before = st.library_collections().unwrap();
    let preview = st
        .preview_collection_import(&lpl.display().to_string(), "retroarch-favorites")
        .unwrap();
    assert_eq!(preview.collections.len(), 1);
    let items = &preview.collections[0].items;
    assert_eq!(items.len(), 2);
    assert!(items[0].game_id.is_some());
    assert!(!items[0].ticked, "a name-only match starts unticked");
    assert!(items[1].game_id.is_none());
    // Nothing was written by the preview.
    assert_eq!(st.library_collections().unwrap(), before);
    let applied = st
        .apply_collection_import(
            &preview.token,
            &[ImportTarget {
                index: 0,
                into: None,
                exclude: vec![],
            }],
        )
        .unwrap();
    let favorites = &applied.view.collections[0];
    assert_eq!(favorites.members.as_ref().unwrap().len(), 1);
    // A token is used once.
    assert!(matches!(
        st.apply_collection_import(&preview.token, &[]),
        Err(IpcError::ImportExpired)
    ));
    // A preview older than ten minutes is refused.
    let again = st
        .preview_collection_import(&lpl.display().to_string(), "retroarch-favorites")
        .unwrap();
    st.import_previews()
        .lock()
        .unwrap()
        .age(Duration::from_secs(11 * 60));
    assert!(matches!(
        st.apply_collection_import(&again.token, &[]),
        Err(IpcError::ImportExpired)
    ));
    // A file in another format is refused.
    assert!(matches!(
        st.preview_collection_import(&lpl.display().to_string(), "esde-favorites"),
        Err(IpcError::ImportFormat(_))
    ));
}

#[test]
fn location_collection_count_counts_distinct_collections() {
    let f = Fx::new();
    let (st, view) = f.library();
    let fusion = game_id(&view, "Metroid Fusion (Europe)");
    let chrono = game_id(&view, "Chrono Trigger (USA)");
    let home = st.library_home().unwrap();
    let tiny = home
        .roots
        .iter()
        .find(|l| !l.main)
        .map(|l| l.id.clone())
        .unwrap();
    assert_eq!(st.location_collection_count(&tiny).unwrap(), 0);
    let favorites = st.library_collections().unwrap().collections[0].id.clone();
    st.set_collection_members(&favorites, std::slice::from_ref(&fusion), &[])
        .unwrap();
    st.create_collection("A", "manual", None, None, None, vec![fusion.clone()])
        .unwrap();
    st.create_collection("B", "manual", None, None, None, vec![chrono])
        .unwrap();
    assert_eq!(st.location_collection_count(&tiny).unwrap(), 2);
}

fn names(st: &AppState) -> Vec<String> {
    st.library_collections()
        .unwrap()
        .collections
        .iter()
        .map(|c| c.name.clone())
        .filter(|n| !n.is_empty())
        .collect()
}

#[test]
fn import_of_several_lists_retries_and_undoes_as_one() {
    let f = Fx::new();
    let (st, view) = f.library();
    let chrono = game_id(&view, "Chrono Trigger (USA)");
    let fusion = game_id(&view, "Metroid Fusion (Europe)");
    st.create_collection("A", "manual", None, None, None, vec![chrono])
        .unwrap();
    st.create_collection("B", "manual", None, None, None, vec![fusion])
        .unwrap();
    let id_of = |name: &str| {
        st.library_collections()
            .unwrap()
            .collections
            .iter()
            .find(|c| c.name == name)
            .unwrap()
            .id
            .clone()
    };
    let (a_id, b_id) = (id_of("A"), id_of("B"));
    let out = f.base.join("out");
    fs::create_dir_all(&out).unwrap();
    let json = out.join("backup.json");
    st.export_collections(
        &[a_id.clone(), b_id.clone()],
        "json",
        &json.display().to_string(),
        ExportOptions::default(),
    )
    .unwrap();
    st.delete_collection(&a_id).unwrap();
    st.delete_collection(&b_id).unwrap();
    assert!(names(&st).is_empty());
    let preview = st
        .preview_collection_import(&json.display().to_string(), "json")
        .unwrap();
    assert_eq!(preview.collections.len(), 2);
    let targets = [
        ImportTarget {
            index: 0,
            into: None,
            exclude: vec![],
        },
        ImportTarget {
            index: 1,
            into: None,
            exclude: vec![],
        },
    ];
    // B's game is on a drive that is not connected: nothing is written and
    // the preview stays for a retry.
    f.resolver.unmount(&f.tiny());
    assert!(matches!(
        st.apply_collection_import(&preview.token, &targets),
        Err(IpcError::LocationOffline { .. })
    ));
    assert!(names(&st).is_empty());
    f.resolver.mount(&f.tiny(), "uuid:TINY");
    let applied = st
        .apply_collection_import(&preview.token, &targets)
        .unwrap();
    let mut got = names(&st);
    got.sort();
    assert_eq!(got, vec!["A".to_string(), "B".to_string()]);
    // One undo takes back both lists.
    st.undo_collection_change(applied.undo).unwrap();
    assert!(names(&st).is_empty());
}
