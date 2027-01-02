//! Duplicates of the whole library (storage spec S30): the plan is one,
//! each location that loses copies is applied in turn into its own
//! journal, under one group. A drive that leaves pauses its own part; the
//! others go on.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use coverly_core::cache::{Cache, CACHE_FILE};
use coverly_core::dedupe::{
    apply_dedupe, set_aside_rels, split_by_location, with_decisions, DedupeApplyEnv,
    DedupeDecisions, DedupeItemStatus, DedupeOutcome, DedupePlan, DedupeReport, DedupeSkip,
    GroupAction,
};
use coverly_core::jobs::ItemErrorKind;
use coverly_core::library::job_disks::{check_keepers, dedupe_disks};
use coverly_core::library::moves::check_place;
use coverly_core::library::{location_names, LibraryDbError, RootState};
use coverly_core::organize::apply::ApplyError;
use coverly_core::profiles::Profile;
use coverly_core::write::{new_group_id, JournalTag, LocationTag};

use super::view::DedupeJobView;
use super::{ApplyStart, DedupeEvents};
use crate::error::IpcError;
use crate::library_db::rescan_root;
use crate::state::{check_organize_data_dir, AppState};
use crate::storage::LibraryHandle;

/// Which part of a job is running and which drives left.
#[derive(Default, Debug)]
pub struct Parts(Mutex<PartsNow>);

#[derive(Default, Debug)]
struct PartsNow {
    /// The folders of the running part; empty for a job of one folder.
    current: Vec<PathBuf>,
    gone: Vec<PathBuf>,
}

impl PartsNow {
    fn is_gone(&self) -> bool {
        self.gone
            .iter()
            .any(|g| self.current.is_empty() || self.current.iter().any(|c| c.starts_with(g)))
    }
}

impl Parts {
    /// The drive at `root` left: `flag` stops the running part when it is
    /// on it; a later part on it will not start.
    pub fn lost(&self, root: PathBuf, flag: &AtomicBool) {
        let mut now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        now.gone.push(root);
        if now.is_gone() {
            flag.store(true, Ordering::SeqCst);
        }
    }

    /// The part writing in `folders` starts.
    fn enter(&self, folders: &[PathBuf], flag: Option<&AtomicBool>) {
        let mut now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        now.current = crate::locations::path_forms(folders);
        if let Some(flag) = flag {
            flag.store(now.is_gone(), Ordering::SeqCst);
        }
    }
}

/// What the library does once a part ended: its location is read again,
/// and the copies set aside are not missing files.
pub(crate) struct PartEnd {
    lib: LibraryHandle,
    layout: Profile,
    root_id: String,
}

impl PartEnd {
    /// The location of `part`, and those with the copies that stay, are
    /// where the plan `whole` saw them.
    fn check(&self, whole: &DedupePlan, part: &DedupePlan) -> Result<(), LibraryDbError> {
        let db = self.lib.open()?;
        db.no_import_runs()?;
        check_place(&db, &*self.lib.resolver, &self.root_id, &part.root)?;
        check_keepers(&db, &*self.lib.resolver, whole, part)
    }

    pub fn finish(&self, plan: &DedupePlan, report: &DedupeReport) {
        let done = self.lib.open().and_then(|mut db| {
            rescan_root(
                &mut db,
                &self.root_id,
                &self.layout,
                &self.lib.scan,
                &self.lib.data_dir,
                &*self.lib.resolver,
            )?;
            db.forget_set_aside(&self.root_id, &set_aside_rels(plan, report))
        });
        if let Err(e) = done {
            log::warn!(
                "location {}: not read again after its duplicates: {e}",
                self.root_id
            );
        }
    }
}

/// The copies `part` sets aside.
fn extras(part: &DedupePlan) -> Vec<(u64, usize)> {
    part.groups
        .iter()
        .filter(|g| g.action == GroupAction::Act)
        .flat_map(|g| {
            g.members
                .iter()
                .filter(|m| m.id != g.keeper && m.unit.primary.starts_with(&part.root))
                .map(|m| (g.id, m.id))
        })
        .collect()
}

/// Adds the report of the next part. The job is the first one that
/// paused, which `dedupe_resume` continues, else the last that wrote. A
/// part paused before it wrote anything has no journal to continue: the
/// caller reports its copies as not done.
fn absorb(out: &mut DedupeReport, part: DedupeReport) {
    if out.paused.is_none() {
        out.job = part.job.or(out.job.take());
        out.paused = part.paused;
        out.resumable = part.resumable;
    }
    out.bytes_out += part.bytes_out;
    out.art_left.extend(part.art_left);
    out.notes.extend(part.notes);
    // Each part also lists the groups left alone in the whole plan.
    for o in part.outcomes {
        if !out
            .outcomes
            .iter()
            .any(|k| (k.group, k.member) == (o.group, o.member))
        {
            out.outcomes.push(o);
        }
    }
}

fn not_done(out: &mut DedupeReport, part: &DedupePlan, status: &DedupeItemStatus) {
    for (group, member) in extras(part) {
        out.outcomes.push(DedupeOutcome {
            group,
            member,
            status: status.clone(),
            files: Vec::new(),
        });
    }
}

struct Run {
    plan: DedupePlan,
    parts: Vec<(DedupePlan, PartEnd, JournalTag)>,
    watch: Arc<Parts>,
}

impl Run {
    fn run(&self, env: &DedupeApplyEnv) -> Result<DedupeReport, ApplyError> {
        let total: usize = self.parts.iter().map(|(p, _, _)| extras(p).len()).sum();
        let mut out = DedupeReport::default();
        let mut base = 0;
        let mut ran = false;
        let mut unstarted = None;
        for (part, end, tag) in &self.parts {
            if env.cancel.load(Ordering::SeqCst) {
                let status = DedupeItemStatus::Skipped {
                    reason: DedupeSkip::Cancelled,
                };
                not_done(&mut out, part, &status);
                continue;
            }
            self.watch.enter(
                &[part.root.clone(), part.quarantine.clone()],
                env.volume_lost,
            );
            // The disk as it is now: another one may be mounted where the
            // plan saw this location.
            if let Err(e) = end.check(&self.plan, part) {
                log::warn!("duplicates of {}: {e}", part.root.display());
                let status = DedupeItemStatus::Failed {
                    kind: ItemErrorKind::VolumeGone,
                    detail: e.to_string(),
                };
                not_done(&mut out, part, &status);
                base += extras(part).len();
                ran = true;
                continue;
            }
            let progress = |done: usize, _: usize| (env.progress)(base + done, total);
            let outcome = apply_dedupe(
                part,
                &DedupeDecisions::default(),
                &DedupeApplyEnv {
                    tag: tag.clone(),
                    progress: &progress,
                    ..*env
                },
            );
            base += extras(part).len();
            match outcome {
                Ok(mut report) => {
                    if report.job.is_none() {
                        if let Some(kind) = report.paused.take() {
                            unstarted.get_or_insert(kind);
                            let status = DedupeItemStatus::Failed {
                                kind,
                                detail: part.root.display().to_string(),
                            };
                            not_done(&mut out, part, &status);
                        }
                    }
                    end.finish(part, &report);
                    absorb(&mut out, report);
                }
                Err(e) if !ran => return Err(e),
                // One location that cannot start leaves the others done.
                Err(e) => {
                    log::warn!("duplicates of {}: {e}", part.root.display());
                    let status = DedupeItemStatus::Failed {
                        kind: match &e {
                            ApplyError::NoSpace { .. } => ItemErrorKind::DiskFull,
                            ApplyError::Write(w) => w.into(),
                            _ => ItemErrorKind::Io,
                        },
                        detail: e.to_string(),
                    };
                    not_done(&mut out, part, &status);
                }
            }
            ran = true;
        }
        // No part wrote anything: the whole job stopped before it began.
        if out.job.is_none() {
            out.paused = unstarted;
        }
        Ok(out)
    }
}

/// A connected location of the library.
pub(crate) struct Connected {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
}

impl AppState {
    /// The library's layout and its connected locations, main first;
    /// `location-offline` when none is.
    pub(crate) fn connected_locations(&self) -> Result<(Profile, Vec<Connected>), IpcError> {
        let (mut db, library) = self.require_library_db()?;
        let layout = self.library_layout(&library)?;
        self.settle_imports(&mut db);
        let roots = db.roots(&*self.resolver())?;
        let names = location_names(&roots);
        let first = names.first().cloned().unwrap_or_default();
        let connected: Vec<Connected> = roots
            .into_iter()
            .zip(names)
            .filter(|(r, _)| r.state == RootState::Online)
            .filter_map(|(r, name)| {
                Some(Connected {
                    id: r.id,
                    name,
                    path: r.path?,
                })
            })
            .collect();
        if connected.is_empty() {
            return Err(IpcError::LocationOffline { volume: first });
        }
        Ok((layout, connected))
    }

    /// What ends a duplicates job of location `at`; `None` when it is not
    /// one of this library any more.
    pub(crate) fn dedupe_part_end(&self, at: &LocationTag) -> Option<PartEnd> {
        let (_, library) = self.require_library_db().ok()?;
        let layout = self.library_layout(&library).ok()?;
        (library.id == at.library_id).then(|| PartEnd {
            lib: self.library_handle(),
            layout,
            root_id: at.root_id.clone(),
        })
    }

    /// Applies `plan`, one over the library, location by location.
    pub(crate) fn dedupe_apply_library(
        &self,
        plan_id: u64,
        plan: &DedupePlan,
        decisions: &DedupeDecisions,
        events: Arc<dyn DedupeEvents>,
    ) -> Result<DedupeJobView, IpcError> {
        let cfg = self.fill_config();
        let cache = Cache::open(&cfg.cache_dir.join(CACHE_FILE))
            .map_err(|e| IpcError::Io(e.to_string()))?;
        let plan = with_decisions(plan, decisions, &cache)?;
        let split = split_by_location(&plan);
        if split.is_empty() {
            return Err(IpcError::BadRequest("no copy of this plan moves".into()));
        }
        let mut roots = Vec::new();
        for (_, part) in &split {
            check_organize_data_dir(&cfg, &[&part.root, &part.quarantine])?;
            roots.push(part.root.clone());
            if !part.trash {
                roots.push(part.quarantine.clone());
            }
        }
        let guard = self.organize_guard()?;
        std::fs::create_dir_all(&cfg.data_dir).map_err(|e| IpcError::Io(e.to_string()))?;
        let (db, library) = self.require_library_db()?;
        db.no_import_runs()?;
        for (id, part) in &split {
            check_place(&db, &*self.resolver(), id, &part.root)?;
            check_keepers(&db, &*self.resolver(), &plan, part)?;
        }
        drop(db);
        let layout = self.library_layout(&library)?;
        let lib = self.library_handle();
        let group = (split.len() > 1).then(new_group_id);
        self.dedupe().forget_all();
        self.move_plans().forget_all();
        log::info!(
            "duplicates plan {plan_id}: setting aside {} copies in {} locations",
            plan.totals.extras,
            split.len()
        );
        let watch: Arc<Parts> = Arc::default();
        let start = ApplyStart {
            plan_id,
            job: None,
            root: split[0].1.root.display().to_string(),
            quarantine: split[0].1.quarantine.display().to_string(),
            trash: plan.trash,
            data_dir: cfg.data_dir.clone(),
            cache_dir: cfg.cache_dir.clone(),
            backend: self.trash_backend(),
            roots,
            parts: Arc::clone(&watch),
        };
        let run = Run {
            parts: split
                .into_iter()
                .map(|(root_id, part)| {
                    let tag = JournalTag {
                        group: group.clone(),
                        location: Some(LocationTag {
                            library_id: library.id.clone(),
                            root_id: root_id.clone(),
                        }),
                        disks: dedupe_disks(&*lib.resolver, &plan, &part),
                        held: None,
                    };
                    let end = PartEnd {
                        lib: lib.clone(),
                        layout: layout.clone(),
                        root_id,
                    };
                    (part, end, tag)
                })
                .collect(),
            plan,
            watch,
        };
        Ok(self
            .dedupe()
            .spawn_apply(start, guard, events, move |env| run.run(env)))
    }
}
