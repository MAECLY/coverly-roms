//! An import from a device that stopped before its end, seen from the app
//! backend: it waits for its card, and the ways of other jobs leave it as it is.

mod device_app;
#[path = "../../crates/coverly-core/tests/devices_fx/mod.rs"]
mod devices_fx;

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;

use coverly_core::dedupe::source::NoDats;
use coverly_core::devices::bring::{plan_bring, BringQuery};
use coverly_core::devices::bring_job::{
    bring_games, resume_bring, BringEnv, BringOrder, BringReport,
};
use coverly_core::devices::card_file::WriteEnv;
use coverly_core::devices::copy::{set_copy_cut, Step};
use coverly_core::devices::identity::Answers;
use coverly_core::devices::DeviceError;
use coverly_core::library::{ForbiddenDirs, LibraryDb};
use coverly_core::profiles::builtin_profiles;
use coverly_core::scan::ScanOptions;
use coverly_core::systems::SystemDb;
use coverly_core::write::list_jobs;
use coverly_roms_lib::device_copy::{JobGoes, JobRequest, Task};
use coverly_roms_lib::error::IpcError;
use device_app::{names, Fx};

fn with_env<R>(f: &Fx, run: impl FnOnce(&mut LibraryDb, &BringEnv) -> R) -> R {
    let mut db = LibraryDb::open(f.st.library_dir()).unwrap();
    let layout = (builtin_profiles().into_iter())
        .find(|p| p.id == "coverly-library")
        .unwrap();
    let env = BringEnv {
        write: WriteEnv {
            resolver: &*f.resolver,
            answers: &Answers::default(),
            forbidden: &ForbiddenDirs::default(),
        },
        library_dir: f.st.library_dir(),
        data_dir: &f.base.join("data"),
        systems: &SystemDb::builtin(),
        layout: &layout,
        scan: &ScanOptions::default(),
        dats: &NoDats,
        cancel: &AtomicBool::new(false),
        progress: &|_| {},
    };
    run(&mut db, &env)
}

/// Every game that only the card has.
fn bring(f: &Fx) -> Result<BringReport, DeviceError> {
    let rows = f.rows().into_iter().filter(|r| r.library.is_none());
    let games: Vec<String> = rows.filter_map(|r| Some(r.device?.id)).collect();
    let none = HashSet::new();
    with_env(f, |db, env| {
        let device = db.device(&f.id)?;
        let query = BringQuery {
            systems: env.systems,
            resolver: env.write.resolver,
            layout: env.layout,
            also_incomplete: &none,
            other_name: &none,
            cancel: env.cancel,
        };
        let plan = plan_bring(db, &device, &f.card(), &games, &query)?;
        let order = BringOrder {
            device: &f.id,
            games: &games,
            also_incomplete: &none,
            other_name: &none,
            stamp: &plan.stamp,
        };
        bring_games(db, &order, env)
    })
}

#[test]
fn one_that_stopped_waits_for_its_card() {
    let f = Fx::new(2, true);
    let (card, library) = (names(&f.card()), f.base.join("Library"));
    set_copy_cut(Some((Step::Done, 4)));
    let cut = bring(&f);
    set_copy_cut(None);
    assert!(cut.is_err());

    let waits = f.device().job.expect("a job that waits");
    assert_eq!((waits.task, waits.of), (Task::Bring, 20));
    assert!(waits.done > 0 && waits.done < 20 && !waits.undoing);
    let said = f.st.job_history().unwrap();
    let said = said.iter().find(|j| j.job == waits.job).unwrap();
    let of = said.device.as_ref().unwrap();
    assert_eq!((of.task, of.games, of.of), (Task::Bring, waits.done, 20));
    assert_eq!(of.nickname, "Mi consola");

    // Every other way leaves the library, the card and the journal alone.
    let journal = f.base.join(format!("data/jobs/{}.jsonl", waits.job));
    let now = || (names(&library), std::fs::read(&journal).unwrap());
    let before = now();
    assert_eq!(
        f.st.plan_device_sync(&f.id, false).unwrap_err(),
        IpcError::DeviceJobWaiting
    );
    let request = JobRequest {
        job: waits.job.clone(),
        ..JobRequest::default()
    };
    assert!(f.go(JobGoes::On, &request).is_err());
    assert!(f.go(JobGoes::Back, &request).is_err());
    assert!(f.st.organize_undo(&waits.job, true).is_err());
    assert!(now() == before);

    let end = with_env(&f, |db, env| resume_bring(db, &waits.job, env)).unwrap();
    assert!(end.paused.is_none() && end.left.is_empty(), "{end:?}");
    assert_eq!(f.device().job, None);
    let all = names(&library);
    assert_eq!(all.iter().filter(|n| n.contains("Stock")).count(), 20);
    assert_eq!(names(&f.card()), card);
    let jobs = list_jobs(&f.base.join("data")).unwrap();
    assert!(jobs.iter().all(|j| j.complete));
    // The generic undo does not take it, and takes nothing.
    assert!(f.st.organize_undo(&waits.job, true).is_err());
    assert!(names(&library) == all);
}
