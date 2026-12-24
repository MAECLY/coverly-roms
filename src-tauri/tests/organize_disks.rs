//! Another disk at the path of a location, between a plan and its apply or
//! between an apply and its undo: nothing is written on it, and the right
//! one is undone later (storage spec, third check).
#![cfg(unix)]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use coverly_core::identify::sniff::fixtures::gba_tagged;
use coverly_core::organize::TransferMode;
use coverly_core::volumes::testing::FakeResolver;
use coverly_core::write::trash::FakeTrash;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::library_db::ImportRequest;
use coverly_roms_lib::organize::view::*;
use coverly_roms_lib::organize::OrganizeEvents;
use coverly_roms_lib::state::AppState;
use tempfile::TempDir;

#[derive(Default)]
struct End(Mutex<Option<OrganizeJobView>>);

impl OrganizeEvents for End {
    fn progress(&self, _: OrganizeProgressEvent) {}
    fn changed(&self, view: OrganizeJobView) {
        if view.state != OrganizeJobState::Applying {
            *self.0.lock().unwrap() = Some(view);
        }
    }
}

impl End {
    fn job(&self) -> String {
        self.view().report.unwrap().job.unwrap()
    }

    fn view(&self) -> OrganizeJobView {
        for _ in 0..2000 {
            if let Some(view) = self.0.lock().unwrap().clone() {
                return view;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("never ended")
    }
}

type Tree = BTreeMap<String, Vec<u8>>;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    resolver: Arc<FakeResolver>,
    st: AppState,
    id: String,
    /// The identity of the other card: a copy of the first has the same.
    other: &'static str,
}

impl Fx {
    /// A library over `CARD`, another card in `CARD-B`, loose files to
    /// import in `pile` and one in the card.
    fn new(other: &'static str) -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        for (rel, tag) in [
            ("CARD/GBA/Zeta/Zeta.gba", b'Z'),
            ("CARD/Loose (USA).gba", b'L'),
            ("CARD-B/GBA/Zeta/Zeta.gba", b'Z'),
            ("CARD-B/Loose (USA).gba", b'L'),
            ("pile/Alpha (USA).gba", b'A'),
        ] {
            common::write(&base, rel, &gba_tagged(tag));
            fs::File::options()
                .write(true)
                .open(base.join(rel))
                .unwrap()
                .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_600_000_000))
                .unwrap();
        }
        let resolver = Arc::new(FakeResolver::new([(base.as_path(), "uuid:HOME")]));
        resolver.mount(&base.join("CARD"), "uuid:A");
        let fill = FillConfig::new(base.join("cache"), base.join("data"));
        let st = AppState::new(base.join("config"), fill)
            .with_volume_resolver(resolver.clone())
            .with_trash(Arc::new(FakeTrash::new(base.join("trash"))));
        let card = base.join("CARD").display().to_string();
        st.create_library("L", "coverly-library", &[card]).unwrap();
        let view = st.open_my_library(&mut |_| {}).unwrap();
        let id = view.locations[0].id.clone().unwrap();
        Fx {
            _tmp: tmp,
            base,
            resolver,
            st,
            id,
            other,
        }
    }

    fn tree(&self, dir: &str) -> Tree {
        let root = self.base.join(dir);
        let mut out = Tree::new();
        let mut todo = vec![root.clone()];
        while let Some(dir) = todo.pop() {
            for e in fs::read_dir(dir).unwrap().flatten() {
                if e.path().is_dir() {
                    todo.push(e.path());
                } else {
                    let rel = e.path().strip_prefix(&root).unwrap().display().to_string();
                    out.insert(rel, fs::read(e.path()).unwrap());
                }
            }
        }
        out
    }

    /// The card leaves and the other one takes its path, or back.
    fn swap(&self, to: &str, from: &str, id: &str) {
        let card = self.base.join("CARD");
        self.resolver.unmount(&card);
        fs::rename(&card, self.base.join(to)).unwrap();
        self.st.location_gone(&self.id);
        fs::rename(self.base.join(from), &card).unwrap();
        self.resolver.mount(&card, id);
    }

    fn other_in(&self) {
        self.swap("CARD-A", "CARD-B", self.other);
    }

    fn right_in(&self) {
        self.swap("CARD-B", "CARD-A", "uuid:A");
    }

    fn plan(&self, import: bool) -> u64 {
        let at = |dir: &str| self.base.join(dir).display().to_string();
        let req = match import {
            true => OrganizeRequest {
                source: at("pile"),
                offline: Some(true),
                mode: Some(TransferMode::Move),
                import: Some(ImportRequest {
                    root_id: self.id.clone(),
                    rules: Default::default(),
                }),
                ..Default::default()
            },
            false => OrganizeRequest {
                source: at("CARD"),
                target: Some(at("CARD")),
                layout: Some("coverly-library".into()),
                offline: Some(true),
                ..Default::default()
            },
        };
        let plan = self.st.organize_plan(&req, &[], Arc::new(End::default()));
        plan.unwrap().plan_id
    }

    fn apply(&self, plan: u64) -> Result<String, String> {
        let end = Arc::new(End::default());
        self.st
            .organize_apply(plan, &[], None, end.clone())
            .map_err(|e| format!("{e:?}"))?;
        Ok(end.job())
    }
}

#[test]
fn a_plan_is_not_applied_to_another_disk() {
    for import in [true, false] {
        let f = Fx::new("uuid:B");
        let plan = f.plan(import);
        f.other_in();
        let (card, pile) = (f.tree("CARD"), f.tree("pile"));
        f.apply(plan).unwrap_err();
        assert_eq!((f.tree("CARD"), f.tree("pile")), (card, pile), "{import}");
        // The right one back, a new plan is applied as ever.
        f.right_in();
        f.apply(f.plan(import)).unwrap();
        assert!(!f.base.join("pile/Alpha (USA).gba").exists() || !import);
    }
}

/// Another card, and a copy of the card with its very identity: an undo
/// there changes nothing and is still there for the right one.
#[test]
fn an_undo_waits_for_the_disk_of_the_job() {
    for other in ["uuid:B", "uuid:A"] {
        for import in [true, false] {
            let f = Fx::new(other);
            let before = (f.tree("CARD"), f.tree("pile"));
            let job = f.apply(f.plan(import)).unwrap();
            let after = f.tree("CARD");
            assert_ne!(after, before.0);
            f.other_in();
            let (card, pile) = (f.tree("CARD"), f.tree("pile"));
            f.st.organize_undo(&job, false).unwrap_err();
            assert_eq!((f.tree("CARD"), f.tree("pile")), (card, pile));
            f.right_in();
            f.st.organize_undo(&job, false).unwrap();
            assert_eq!((f.tree("CARD"), f.tree("pile")), before, "{other} {import}");
        }
    }
}

/// The first import of the day copies the library's database once it has
/// looked at the disks: another card that takes the path meanwhile gets
/// nothing, and the import can be made again. So does one that takes it
/// right after the last look.
#[test]
fn an_import_looks_at_the_disks_after_the_copy_of_the_database() {
    for after_the_look in [false, true] {
        import_with_a_swap(after_the_look);
    }
}

fn import_with_a_swap(after_the_look: bool) {
    let f = Fx::new("uuid:B");
    let backups = f.st.library_dir().join("backups");
    let (base, volumes) = (f.base.clone(), f.resolver.clone());
    let swap = move || {
        let card = base.join("CARD");
        volumes.unmount(&card);
        fs::rename(&card, base.join("CARD-A")).unwrap();
        fs::rename(base.join("CARD-B"), &card).unwrap();
        volumes.mount(&card, "uuid:B");
    };
    let during = Arc::new(common::DuringTheClaim {
        volumes: f.resolver.clone(),
        backups: backups.clone(),
        act: Mutex::new(None),
        last: after_the_look.then(|| f.base.join("pile")),
    });
    let fill = FillConfig::new(f.base.join("cache"), f.base.join("data"));
    let st = AppState::new(f.base.join("config"), fill)
        .with_volume_resolver(during.clone())
        .with_trash(Arc::new(FakeTrash::new(f.base.join("trash"))));
    st.open_my_library(&mut |_| {}).unwrap();
    let f = Fx { st, ..f };
    let plan = f.plan(true);
    let _ = fs::remove_dir_all(&backups);
    *during.act.lock().unwrap() = Some(Box::new(swap));
    let (other, pile) = (f.tree("CARD-B"), f.tree("pile"));
    let end = Arc::new(End::default());
    match f.st.organize_apply(plan, &[], None, end.clone()) {
        Err(e) => assert!(format!("{e:?}").contains("DiskUnconfirmed"), "{e:?}"),
        Ok(_) => assert!(after_the_look && end.view().error.is_some()),
    }
    assert!(during.act.lock().unwrap().is_none());
    assert_eq!((f.tree("CARD"), f.tree("pile")), (other, pile));
    f.right_in();
    f.apply(f.plan(true)).unwrap();
    assert!(!f.base.join("pile/Alpha (USA).gba").exists());
}
