//! Duplicates set aside in an open folder are put back on their own disk
//! only: another card at the same place is left alone.
#![cfg(unix)]

mod common;

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use coverly_core::identify::sniff::fixtures::gba_tagged;
use coverly_core::volumes::testing::FakeResolver;
use coverly_core::write::trash::FakeTrash;
use coverly_roms_lib::dedupe::{keepers, view::*, DedupeEvents};
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::state::AppState;

#[derive(Default)]
struct End(Mutex<Option<DedupeJobView>>);

impl DedupeEvents for End {
    fn progress(&self, _: DedupeProgressEvent) {}
    fn changed(&self, view: DedupeJobView) {
        if view.state != DedupeJobState::Applying {
            *self.0.lock().unwrap() = Some(view);
        }
    }
}

impl End {
    fn job(&self) -> String {
        for _ in 0..2000 {
            if let Some(view) = self.0.lock().unwrap().clone() {
                return view.report.unwrap().job.unwrap();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("never ended")
    }
}

fn tree(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            match e.path().is_dir() {
                true => todo.push(e.path()),
                false => out.push(e.path().strip_prefix(root).unwrap().display().to_string()),
            }
        }
    }
    out.sort();
    out
}

/// The card at `CARD` goes to `to` and the one at `from` takes its place.
fn swap(base: &Path, r: &FakeResolver, to: &str, from: &str, id: &str) {
    let card = base.join("CARD");
    r.unmount(&card);
    fs::rename(&card, base.join(to)).unwrap();
    fs::rename(base.join(from), &card).unwrap();
    r.mount(&card, id);
}

fn undone_on_its_own_card(quarantine_elsewhere: bool) {
    let tmp = tempfile::TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    common::write(&base, "CARD/Roms/GBA/Alpha (USA).gba", &gba_tagged(b'A'));
    common::write(
        &base,
        "CARD/Roms/GBA/Alpha (USA) copy.gba",
        &gba_tagged(b'A'),
    );
    common::write(&base, "CARD-B/Roms/GBA/Other.gba", &gba_tagged(b'X'));
    let card = base.join("CARD");
    let before = tree(&card);
    let r = Arc::new(FakeResolver::new([(base.as_path(), "uuid:HOME")]));
    r.mount(&card, "uuid:A");
    let fill = FillConfig::new(base.join("cache"), base.join("data"));
    let st = AppState::new(base.join("config"), fill)
        .with_volume_resolver(r.clone())
        .with_trash(Arc::new(FakeTrash::new(base.join("trash"))));
    let mut req = DedupeRequest {
        profile: Some("anbernic-stock".into()),
        offline: Some(true),
        ..Default::default()
    };
    if quarantine_elsewhere {
        let folder = serde_json::json!({ "kind": "folder", "path": base.join("q") });
        req.quarantine = Some(serde_json::from_value(folder).unwrap());
    }
    let plan = st
        .dedupe_plan(card.as_path(), &req, Arc::new(End::default()))
        .unwrap();
    let end = Arc::new(End::default());
    let shown: Vec<_> = keepers(&plan.plan).into_iter().collect();
    st.dedupe_apply(plan.plan_id, &shown, end.clone()).unwrap();
    let job = end.job();
    assert_ne!(tree(&card), before);
    let aside = tree(&base.join("q"));
    assert_eq!(aside.is_empty(), !quarantine_elsewhere);

    swap(&base, &r, "CARD-A", "CARD-B", "uuid:B");
    assert!(st.organize_undo(&job, false).is_err());
    assert_eq!(tree(&card), ["Roms/GBA/Other.gba"]);
    assert_eq!(tree(&base.join("q")), aside);

    swap(&base, &r, "CARD-B", "CARD-A", "uuid:A");
    st.organize_undo(&job, false).unwrap();
    assert_eq!(tree(&card), before);
}

#[test]
fn set_aside_in_the_folder() {
    undone_on_its_own_card(false);
}

#[test]
fn set_aside_on_another_disk() {
    undone_on_its_own_card(true);
}
