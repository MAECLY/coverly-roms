//! Tags, player state, variants and play import in the app (tanda C spec
//! §7.1): commands with undo, refusals for a drive that is not connected,
//! a play-import preview then apply then undo, and preview expiry.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::write;
use coverly_core::credentials::MemoryStore;
use coverly_core::volumes::testing::FakeResolver;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::library::view::LibraryView;
use coverly_roms_lib::state::AppState;
use serde_json::json;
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

    /// SFC games on the main location, a GBA game on a second drive.
    fn library(&self) -> (AppState, LibraryView) {
        write(&self.main(), "SFC/Chrono Trigger (USA).sfc", b"chrono");
        write(
            &self.main(),
            "SFC/Super Metroid (Japan, USA) (En,Ja).sfc",
            b"metroid",
        );
        write(&self.main(), "SFC/Mario Hack (USA) (Hack).sfc", b"hack");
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

    fn unplug_tiny(&self) {
        self.resolver.unmount(&self.tiny());
    }
}

fn game_id(view: &LibraryView, name: &str) -> String {
    view.entries
        .iter()
        .find(|e| e.name == name)
        .and_then(|e| e.game_id.clone())
        .unwrap_or_else(|| panic!("no game id for {name}"))
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/coverly-core/tests/fixtures/play")
}

// ---- tags ----

#[test]
fn tag_commands_roundtrip() {
    let f = Fx::new();
    let (st, view) = f.library();
    let chrono = game_id(&view, "Chrono Trigger (USA)");
    let metroid = game_id(&view, "Super Metroid (Japan, USA) (En,Ja)");
    assert!(st.library_tags().unwrap().is_empty());
    let made = st.create_tag("Difícil").unwrap();
    assert_eq!(made.tags.len(), 1);
    assert!(made.undo > 0);
    // The same name (case folded) is the same tag: nothing to undo.
    assert_eq!(st.create_tag("difícil").unwrap().undo, 0);
    let id = made.tags[0].id.clone();
    let tagged = st
        .tag_games(
            &[chrono.clone(), metroid.clone()],
            &["Difícil".into(), "Con amigos".into()],
            &[],
        )
        .unwrap();
    assert_eq!(tagged.tags.len(), 2);
    let facts = st.library_game_facts().unwrap();
    assert!(facts[&chrono].tags.contains(&id));
    assert!(facts[&metroid].tags.contains(&id));
    let renamed = st.rename_tag(&id, "Muy difícil").unwrap();
    assert!(renamed.tags.iter().any(|t| t.name == "Muy difícil"));
    let back = st.undo_tag_change(renamed.undo).unwrap();
    assert!(back.iter().any(|t| t.name == "Difícil"));
    let after = st.undo_tag_change(tagged.undo).unwrap();
    assert_eq!(after.len(), 1, "the tag made by tagging goes with the undo");
    assert!(st
        .library_game_facts()
        .unwrap()
        .get(&chrono)
        .is_none_or(|f| f.tags.is_empty()));
    assert_eq!(st.undo_tag_change(tagged.undo), Err(IpcError::UndoExpired));
    assert_eq!(st.create_tag("  "), Err(IpcError::BadTagName));
    assert_eq!(st.rename_tag("nope", "X"), Err(IpcError::UnknownTag));
    let deleted = st.delete_tag(&id).unwrap();
    assert!(deleted.tags.is_empty());
    let json = serde_json::to_value(&deleted).unwrap();
    assert!(json["undo"].as_i64().unwrap() > 0);
}

#[test]
fn folder_mode_has_no_tags() {
    let f = Fx::new();
    let st = f.state();
    assert_eq!(st.library_tags(), Err(IpcError::NoLibrary));
    assert_eq!(st.game_player("g"), Err(IpcError::NoLibrary));
}

#[test]
fn offline_tagging_refused() {
    let f = Fx::new();
    let (st, view) = f.library();
    let fusion = game_id(&view, "Metroid Fusion (Europe)");
    f.unplug_tiny();
    match st.tag_games(std::slice::from_ref(&fusion), &["X".into()], &[]) {
        Err(IpcError::LocationOffline { volume }) => assert!(!volume.is_empty()),
        other => panic!("{other:?}"),
    }
    assert!(st.library_tags().unwrap().is_empty(), "nothing written");
    let p = st.game_player(&fusion).unwrap();
    assert!(!p.editable);
    assert!(p.offline_volume.is_some());
    assert!(matches!(
        st.set_player_field(&fusion, "rating", Some(&json!(4)), "set"),
        Err(IpcError::LocationOffline { .. })
    ));
}

// ---- player state ----

#[test]
fn set_revert_clear_player_field() {
    let f = Fx::new();
    let (st, view) = f.library();
    let chrono = game_id(&view, "Chrono Trigger (USA)");
    let p = st.game_player(&chrono).unwrap();
    assert!(p.editable);
    let json = serde_json::to_value(&p).unwrap();
    assert_eq!(json["fields"][0]["field"], "status");
    assert_eq!(json["fields"][0]["value"], "not-played");
    assert!(json["fields"][0].get("source").is_none());
    let p = st
        .set_player_field(&chrono, "status", Some(&json!("completed")), "set")
        .unwrap();
    let json = serde_json::to_value(&p).unwrap();
    assert_eq!(json["fields"][0]["value"], "completed");
    assert_eq!(json["fields"][0]["source"], "user");
    let p = st
        .set_player_field(&chrono, "rating", Some(&json!(5)), "set")
        .unwrap();
    assert_eq!(serde_json::to_value(&p).unwrap()["fields"][1]["value"], 5);
    assert_eq!(
        st.set_player_field(&chrono, "rating", Some(&json!(6)), "set"),
        Err(IpcError::BadPlayValue)
    );
    assert_eq!(
        st.set_player_field(&chrono, "rating", Some(&json!("five")), "set"),
        Err(IpcError::BadPlayValue)
    );
    assert_eq!(
        st.set_player_field(&chrono, "mood", Some(&json!(1)), "set"),
        Err(IpcError::BadPlayValue)
    );
    let p = st
        .set_player_field(&chrono, "rating", None, "clear")
        .unwrap();
    let json = serde_json::to_value(&p).unwrap();
    assert_eq!(json["fields"][1]["value"], serde_json::Value::Null);
    assert_eq!(json["fields"][1]["source"], "user");
    let p = st
        .set_player_field(&chrono, "rating", None, "revert")
        .unwrap();
    let json = serde_json::to_value(&p).unwrap();
    assert!(json["fields"][1].get("source").is_none());
    let facts = st.library_game_facts().unwrap();
    assert_eq!(facts[&chrono].play.as_ref().unwrap().status, "completed");
    assert!(matches!(
        st.game_player("nope"),
        Err(IpcError::UnknownGame(_))
    ));
}

#[test]
fn variants_set_and_revert() {
    let f = Fx::new();
    let (st, view) = f.library();
    let hack = game_id(&view, "Mario Hack (USA) (Hack)");
    let v = st.game_variants(&hack).unwrap();
    let json = serde_json::to_value(&v).unwrap();
    assert_eq!(json["variants"], json!(["hack"]));
    assert_eq!(json["source"], "scan");
    let v = st.set_game_variants(&hack, Some(&[])).unwrap();
    let json = serde_json::to_value(&v).unwrap();
    assert_eq!(json["variants"], json!([]));
    assert_eq!(json["source"], "user");
    assert_eq!(json["others"][0]["source"], "scan");
    assert!(st
        .library_game_facts()
        .unwrap()
        .get(&hack)
        .is_none_or(|f| f.variants.is_empty()));
    assert_eq!(
        st.set_game_variants(&hack, Some(&["retail".into()])),
        Err(IpcError::BadVariant)
    );
    let v = st.set_game_variants(&hack, None).unwrap();
    assert_eq!(serde_json::to_value(&v).unwrap()["source"], "scan");
    assert_eq!(
        st.library_game_facts().unwrap()[&hack].variants,
        vec!["hack".to_string()]
    );
}

#[test]
fn facts_include_play_and_variants() {
    let f = Fx::new();
    let (st, view) = f.library();
    let chrono = game_id(&view, "Chrono Trigger (USA)");
    let hack = game_id(&view, "Mario Hack (USA) (Hack)");
    st.set_player_field(&chrono, "last_played", Some(&json!(1_765_000_000)), "set")
        .unwrap();
    let facts = st.library_game_facts().unwrap();
    let json = serde_json::to_value(&facts).unwrap();
    assert_eq!(json[&chrono]["play"]["last_played"], 1_765_000_000);
    assert_eq!(json[&chrono]["play"]["status"], "played");
    assert_eq!(json[&hack]["variants"], json!(["hack"]));
}

// ---- play import ----

#[test]
fn preview_apply_undo_play_import() {
    let f = Fx::new();
    let (st, view) = f.library();
    let chrono = game_id(&view, "Chrono Trigger (USA)");
    let metroid = game_id(&view, "Super Metroid (Japan, USA) (En,Ja)");
    let esde = f.base.join("esde-copy");
    copy_dir(&fixtures().join("esde"), &esde);
    let before = fs::read(esde.join("snes/gamelist.xml")).unwrap();
    assert_eq!(
        st.preview_play_import("esde", &esde.display().to_string(), 841),
        Err(IpcError::BadPlayValue)
    );
    let preview = st
        .preview_play_import("esde", &esde.display().to_string(), 60)
        .unwrap();
    assert!(preview.local_time_note);
    let item = preview
        .items
        .iter()
        .find(|i| i.game_id.as_deref() == Some(chrono.as_str()))
        .expect("chrono matched");
    assert!(item.ticked);
    assert_eq!(item.play_count, Some(9));
    // 2026-12-02 21:15:09 at +01:00.
    assert_eq!(item.last_played, Some(1_796_242_509));
    let applied = st
        .apply_play_import(&preview.token, std::slice::from_ref(&metroid), &[])
        .unwrap();
    assert_eq!(applied.applied, 1);
    assert_eq!(applied.offline_skipped, 0);
    let p = serde_json::to_value(st.game_player(&chrono).unwrap()).unwrap();
    assert_eq!(p["fields"][0]["value"], "played");
    assert_eq!(p["fields"][0]["source"], "esde");
    let m = serde_json::to_value(st.game_player(&metroid).unwrap()).unwrap();
    assert_eq!(m["fields"][0]["value"], "not-played", "excluded");
    // A token is used once.
    assert_eq!(
        st.apply_play_import(&preview.token, &[], &[]),
        Err(IpcError::ImportExpired)
    );
    st.undo_play_import(applied.undo).unwrap();
    let p = serde_json::to_value(st.game_player(&chrono).unwrap()).unwrap();
    assert_eq!(p["fields"][0]["value"], "not-played");
    assert_eq!(
        st.undo_play_import(applied.undo),
        Err(IpcError::UndoExpired)
    );
    assert_eq!(fs::read(esde.join("snes/gamelist.xml")).unwrap(), before);
}

#[test]
fn preview_expires() {
    let f = Fx::new();
    let (st, _) = f.library();
    let logs = f.base.join("logs-copy");
    copy_dir(&fixtures().join("logs"), &logs);
    let preview = st
        .preview_play_import("retroarch-logs", &logs.display().to_string(), 0)
        .unwrap();
    st.play_previews()
        .lock()
        .unwrap()
        .age(Duration::from_secs(11 * 60));
    assert_eq!(
        st.apply_play_import(&preview.token, &[], &[]),
        Err(IpcError::ImportExpired)
    );
}

#[test]
fn key_file_is_refused_by_name() {
    let f = Fx::new();
    let (st, _) = f.library();
    let keys = f.base.join("prod.keys");
    fs::write(&keys, b"not read").unwrap();
    assert!(matches!(
        st.preview_play_import("esde", &keys.display().to_string(), 0),
        Err(IpcError::ImportFormat(_))
    ));
}
