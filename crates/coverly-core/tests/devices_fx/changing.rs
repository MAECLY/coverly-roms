//! Changing the version of the games of a card.
#![allow(dead_code)]

use coverly_core::devices::change::{
    change_games, plan_change, resume_change, ChangePlan, ChangeQuery, ChangeReport,
};
use coverly_core::devices::plan::{ArtQuery, PlanQuery};
use coverly_core::devices::put_back::{undo_removal, RemovalUndo};
use coverly_core::devices::DeviceError;
use coverly_core::profiles::builtin_profiles;

use crate::copying::Copying;
use crate::devices_fx::tree;
use crate::pair::all;

/// Of every game that has a pair in the library. It writes nothing.
pub fn plan_of(c: &Copying) -> ChangePlan {
    let layout = (builtin_profiles().into_iter())
        .find(|p| p.id == "coverly-library")
        .unwrap();
    let q = ChangeQuery {
        plan: PlanQuery {
            systems: &c.p.systems,
            resolver: &c.p.f.fake,
            roots: &c.roots(),
            base: &all(),
            art: Some(ArtQuery {
                library_dir: &c.p.path("db"),
                layout: &layout,
                of_all: false,
            }),
            cancel: &c.p.cancel,
        },
        data_dir: &c.data(),
    };
    let device = c.p.f.db.device(&c.d.id).unwrap();
    let conn = c.p.f.db.conn();
    let mut paired = conn
        .prepare("SELECT id FROM device_games WHERE game_id IS NOT NULL ORDER BY rel_path")
        .unwrap();
    let ids: Vec<String> = (paired.query_map([], |r| r.get(0)).unwrap())
        .map(Result::unwrap)
        .collect();
    assert!(!ids.is_empty());
    let before = (tree(&c.card()), tree(&c.data()));
    let plan = plan_change(&c.p.f.db, &device, &c.card(), &ids, &q).unwrap();
    assert_eq!((tree(&c.card()), tree(&c.data())), before);
    plan
}

pub fn try_change(c: &mut Copying, plan: &ChangePlan) -> Result<ChangeReport, DeviceError> {
    let leave = c.try_leave()?;
    c.with(|db, env| change_games(db, leave, plan, env))
}

pub fn go_on(c: &mut Copying) -> ChangeReport {
    let (job, leave) = (c.job_id(), c.leave());
    c.with(|db, env| resume_change(db, leave, &job, env))
        .unwrap()
}

pub fn undo(c: &mut Copying) -> RemovalUndo {
    let (job, leave) = (c.job_id(), c.leave());
    c.with(|db, env| undo_removal(db, leave, &job, false, env))
        .unwrap()
}
