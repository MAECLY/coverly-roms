//! Both directions at once, with the answers of the user.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use coverly_core::devices::both::{
    keep_answers, plan_both, then_bring, Answer, Answers, BothPlan, BothQuery, Conflict, Shown,
    ThenBring,
};
use coverly_core::devices::bring::BringQuery;
use coverly_core::devices::bring_job::BringReport;
use coverly_core::devices::copy::CopyReport;
use coverly_core::devices::follow::Followed;
use coverly_core::devices::plan::{ArtQuery, PlanQuery};
use coverly_core::devices::DeviceError;
use coverly_core::volumes::{MountedVolume, VolumeIdentity, VolumeResolver};

use crate::bringing::{bring_plan, library_layout, Asked};
use crate::copying::Copying;
use crate::devices_fx::{tree, Entry};
use crate::pair::all;

pub fn kind(of: Conflict, answer: Answer) -> Answers {
    Answers {
        of_kind: [(of, answer)].into(),
        ..Answers::default()
    }
}

pub fn one(id: &str, answer: Answer) -> Answers {
    Answers {
        of_game: [(id.to_string(), answer)].into(),
        ..Answers::default()
    }
}

/// The rows of a table, each one as text.
fn rows_of(c: &Copying, sql: &str, columns: usize) -> Vec<Vec<String>> {
    let mut query = c.p.f.db.conn().prepare(sql).unwrap();
    let rows = query.query_map([], |r| {
        (0..columns)
            .map(|n| Ok(format!("{:?}", r.get_ref(n)?)))
            .collect()
    });
    rows.unwrap().map(Result::unwrap).collect()
}

/// What the user said of each game: taken, as it is, beside.
pub fn picks(c: &Copying) -> Vec<Vec<String>> {
    let sql = "SELECT p.game_id, take, as_is, beside FROM device_picks p
               JOIN games g ON g.id = p.game_id WHERE g.missing_since IS NULL
               ORDER BY device_id, p.game_id";
    rows_of(c, sql, 4)
}

/// Which game each one of the card is.
pub fn pairs(c: &Copying) -> Vec<Vec<String>> {
    let sql = "SELECT rel_path, game_id, by_user, relation FROM device_games
               WHERE missing_since IS NULL ORDER BY rel_path";
    rows_of(c, sql, 4)
}

type Trees = [BTreeMap<String, Entry>; 3];

/// Everything that an answer could change.
pub fn state(c: &Copying) -> (Trees, Vec<Vec<String>>, Vec<Vec<String>>) {
    let trees = [tree(&c.card()), tree(&c.p.root()), tree(&c.data())];
    (trees, picks(c), pairs(c))
}

fn with_query<R>(c: &Copying, f: impl FnOnce(&BothQuery) -> R) -> R {
    query_at(c, &c.p.f.fake, f)
}

fn query_at<R>(c: &Copying, volumes: &dyn VolumeResolver, f: impl FnOnce(&BothQuery) -> R) -> R {
    let (layout, none) = (library_layout(), HashSet::new());
    let library_dir: PathBuf = c.p.path("db");
    f(&BothQuery {
        copy: PlanQuery {
            systems: &c.p.systems,
            resolver: volumes,
            roots: &c.roots(),
            base: &all(),
            art: Some(ArtQuery {
                library_dir: &library_dir,
                layout: &layout,
                of_all: c.every_picture,
            }),
            cancel: &c.p.cancel,
        },
        bring: BringQuery {
            systems: &c.p.systems,
            resolver: volumes,
            layout: &layout,
            also_incomplete: &none,
            other_name: &none,
            cancel: &c.p.cancel,
        },
    })
}

/// The preview with the answers `a`, and the proof that it wrote nothing.
pub fn try_both(c: &Copying, a: &Answers) -> Result<BothPlan, DeviceError> {
    let before = state(c);
    let device = c.p.f.db.device(&c.d.id).unwrap();
    let plan = with_query(c, |q| plan_both(&c.p.f.db, &device, &c.card(), a, q));
    assert!(state(c) == before, "a preview wrote something");
    plan
}

/// The volumes of `c`, and something else that happens each time they are
/// looked at.
struct Meanwhile<'a> {
    real: &'a dyn VolumeResolver,
    other: &'a (dyn Fn() + Send + Sync),
}

impl VolumeResolver for Meanwhile<'_> {
    fn mounted(&self) -> Vec<MountedVolume> {
        (self.other)();
        self.real.mounted()
    }

    fn identity(&self, path: &Path) -> Option<VolumeIdentity> {
        (self.other)();
        self.real.identity(path)
    }
}

/// The preview while `other` happens.
pub fn both_while(
    c: &Copying,
    a: &Answers,
    other: &(dyn Fn() + Send + Sync),
) -> Result<BothPlan, DeviceError> {
    let device = c.p.f.db.device(&c.d.id).unwrap();
    let real = &c.p.f.fake;
    query_at(c, &Meanwhile { real, other }, |q| {
        plan_both(&c.p.f.db, &device, &c.card(), a, q)
    })
}

pub fn both(c: &Copying, a: &Answers) -> BothPlan {
    try_both(c, a).unwrap()
}

/// The only one of a kind.
pub fn shown(plan: &BothPlan, of: Conflict) -> Shown {
    let found: Vec<&Shown> = (plan.conflicts.iter())
        .filter(|s| s.conflict == of)
        .collect();
    assert_eq!(found.len(), 1, "{of:?}: {:#?}", plan.conflicts);
    found[0].clone()
}

#[derive(Debug)]
pub struct Ran {
    pub copied: Option<CopyReport>,
    pub then: ThenBring,
    pub brought: Option<BringReport>,
}

/// What the app does when the user says yes to the preview: what they said is
/// kept, then the copy, and then the import if it is still the one shown.
pub fn run_with(
    c: &mut Copying,
    a: &Answers,
    copy: impl FnOnce(&mut Copying, &BothPlan) -> Option<CopyReport>,
) -> Ran {
    let plan = both(c, a);
    let device = c.d.id.clone();
    keep_answers(&mut c.p.f.db, &device, &plan, &Followed::default()).unwrap();
    assert_eq!(c.plan().stamp, plan.copy.stamp, "the copy is another one");
    let copied = copy(c, &plan);
    let now = c.p.f.db.device(&device).unwrap();
    let then = with_query(c, |q| {
        then_bring(&c.p.f.db, &now, &c.card(), &plan, copied.as_ref(), &q.bring)
    })
    .unwrap();
    let brought = match &then {
        ThenBring::Go { plan: now } => {
            let asked = Asked {
                also_incomplete: plan.answers.also_incomplete.clone(),
                other_name: plan.answers.other_name.clone(),
            };
            Some(bring_plan(c, now, &plan.answers.bring, &asked).unwrap())
        }
        _ => None,
    };
    Ran {
        copied,
        then,
        brought,
    }
}

pub fn run(c: &mut Copying, a: &Answers) -> Ran {
    run_with(c, a, |c, plan| {
        (!plan.copy.is_empty()).then(|| c.try_copy_of(&plan.copy).unwrap())
    })
}
