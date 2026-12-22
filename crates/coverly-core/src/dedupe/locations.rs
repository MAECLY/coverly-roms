//! One plan over every connected location of the library (storage spec
//! S30): copies are compared across disks and shown together. Each
//! location keeps its own quarantine and gets its own journal, so undo and
//! resume never need two disks for one job.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::plan::{plan_places, PlaceInput};
use super::{
    DedupeEnv, DedupeError, DedupeItemStatus, DedupeOptions, DedupeOutcome, DedupePlan,
    DedupeReport, GroupAction,
};
use crate::profiles::Profile;
use crate::scan::LibraryScan;

/// One connected location to look in.
pub struct DedupePart<'a> {
    pub root_id: String,
    pub label: String,
    pub scan: &'a LibraryScan,
    /// The layout as it is in this location.
    pub profile: &'a Profile,
}

/// A location of a plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanLocation {
    pub root_id: String,
    pub label: String,
    pub root: PathBuf,
    pub roms_dir: PathBuf,
    pub quarantine: PathBuf,
    /// The quarantine shares the location's volume (moving frees nothing).
    pub same_volume: bool,
    pub removable: bool,
}

/// Plans the duplicates of `parts` as one library, in their order: a tie
/// keeps the copy of the first one. A dry run, like
/// [`plan_dedupe`](super::plan_dedupe).
pub fn plan_dedupe_locations(
    parts: &[DedupePart],
    opts: &DedupeOptions,
    env: &DedupeEnv,
) -> Result<DedupePlan, DedupeError> {
    let inputs: Vec<PlaceInput> = parts
        .iter()
        .map(|p| {
            let location = (p.root_id.clone(), p.label.clone());
            (p.scan, p.profile, Some(location))
        })
        .collect();
    plan_places(&inputs, opts, env)
}

/// What to apply for `plan` (decisions already in it): one plan per
/// location that loses copies, in location order. Groups and member ids
/// are the whole plan's.
pub fn split_by_location(plan: &DedupePlan) -> Vec<(String, DedupePlan)> {
    plan.locations
        .iter()
        .filter(|l| {
            plan.groups
                .iter()
                .filter(|g| g.action == GroupAction::Act)
                .flat_map(|g| g.members.iter().filter(|m| m.id != g.keeper))
                .any(|m| m.unit.primary.starts_with(&l.root))
        })
        .map(|l| {
            let part = DedupePlan {
                root: l.root.clone(),
                roms_dir: l.roms_dir.clone(),
                quarantine: l.quarantine.clone(),
                same_volume: l.same_volume,
                removable: l.removable,
                locations: vec![l.clone()],
                ..plan.clone()
            };
            (l.root_id.clone(), part)
        })
        .collect()
}

/// The files a run set aside, relative to the location, for the library to
/// forget them
/// ([`forget_set_aside`](crate::library::LibraryDb::forget_set_aside)).
pub fn set_aside_rels(plan: &DedupePlan, report: &DedupeReport) -> Vec<String> {
    let gone = |s: &DedupeItemStatus| {
        matches!(
            s,
            DedupeItemStatus::Quarantined { .. } | DedupeItemStatus::Trashed { .. }
        )
    };
    let member = |o: &DedupeOutcome| {
        let group = plan.groups.iter().find(|g| g.id == o.group)?;
        group.members.iter().find(|m| m.id == o.member)
    };
    report
        .outcomes
        .iter()
        .filter(|o| gone(&o.status))
        .filter_map(member)
        .flat_map(|m| m.unit.files.iter().chain(m.travels.iter().map(|t| &t.from)))
        .filter_map(|f| f.strip_prefix(&plan.root).ok())
        .map(|rel| {
            rel.iter()
                .map(|c| c.to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        })
        .collect()
}
