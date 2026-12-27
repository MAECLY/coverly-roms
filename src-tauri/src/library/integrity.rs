//! «Comprobar la biblioteca» in the app (tanda D spec §7.1): one check at
//! a time on its own thread, with progress and done events, and the
//! sheet's «Integridad» block. Read-only on the locations.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use coverly_core::cache::Cache;
use coverly_core::identify::dat::DatStore;
use coverly_core::library::check::{
    run_check, CheckOptions, CheckPhase, CheckProgress, CheckScope, CheckSummary,
};
use coverly_core::library::integrity::{is_stale, DetailState, IntegrityStatus};
use coverly_core::library::LibraryDb;
use coverly_core::net::{PoliteHttp, UreqHttp};
use serde::{Deserialize, Serialize};

use super::achievements::require_game;
use crate::error::IpcError;
use crate::integrations::board::Asking;
use crate::state::AppState;

/// The progress event's name.
pub const CHECK_PROGRESS_EVENT: &str = "library-check-progress";
/// The end event's name.
pub const CHECK_DONE_EVENT: &str = "library-check-done";

/// At most one progress event in this time (the first, the change from
/// the catalogues to the files and to RetroAchievements, and the end
/// always go).
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// Which games a check covers, as the webview sends it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ScopeArg {
    All,
    Games { ids: Vec<String> },
    Location { id: String },
}

impl From<ScopeArg> for CheckScope {
    fn from(s: ScopeArg) -> CheckScope {
        match s {
            ScopeArg::All => CheckScope::All,
            ScopeArg::Games { ids } => CheckScope::Games(ids),
            ScopeArg::Location { id } => CheckScope::Location(id),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct CheckStarted {
    pub task: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CheckProgressEvent {
    pub task: u64,
    pub done: usize,
    pub total: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    pub phase: CheckPhase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct CheckDoneEvent {
    pub task: u64,
    pub summary: CheckSummary,
    /// Why some achievements could not be asked (`offline`, `bad-key`, …).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ra_error: Option<&'static str>,
}

/// Where a check's events go (Tauri events in the app, a recorder in
/// tests).
pub trait CheckEvents: Send + Sync {
    fn progress(&self, event: CheckProgressEvent);
    fn done(&self, event: CheckDoneEvent);
}

/// The running library check.
#[derive(Default)]
pub struct CheckManager {
    next: AtomicU64,
    running: Mutex<Option<(u64, Arc<AtomicBool>)>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl CheckManager {
    /// A new task id and its cancel flag; `busy` while another runs.
    fn begin(&self) -> Result<(u64, Arc<AtomicBool>), IpcError> {
        let mut running = lock(&self.running);
        if running.is_some() {
            return Err(IpcError::Busy);
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let flag = Arc::new(AtomicBool::new(false));
        *running = Some((id, Arc::clone(&flag)));
        Ok((id, flag))
    }

    fn finish(&self, id: u64) {
        let mut running = lock(&self.running);
        if running.as_ref().is_some_and(|(r, _)| *r == id) {
            *running = None;
        }
    }

    fn cancel(&self, id: u64) {
        if let Some((r, flag)) = lock(&self.running).as_ref() {
            if *r == id {
                flag.store(true, Ordering::Relaxed);
            }
        }
    }
}

/// One file of the sheet's «Integridad» block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct IntegrityFileView {
    pub rel_path: String,
    /// `ok`, `mismatch`, `missing`, `changed` or `unknown`.
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crc32: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_crc32: Option<String>,
}

/// The sheet's «Integridad» block (spec §7.2).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct IntegrityView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dat: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dat_game: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<i64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
    pub files: Vec<IntegrityFileView>,
}

/// The «Integridad» view of `game` from the stored check and its files.
pub(crate) fn integrity_view(db: &LibraryDb, game: &str) -> Result<IntegrityView, IpcError> {
    let row = db.integrity(game)?;
    let lines = db.file_lines(game)?;
    let stamps: Vec<(String, u64, i64, Option<i64>)> = lines
        .iter()
        .filter(|l| !l.4)
        .map(|(p, s, m, c, _)| (p.clone(), *s, *m, *c))
        .collect();
    let mut view = IntegrityView::default();
    let mut detail = HashMap::new();
    if let Some(r) = &row {
        view.status = Some(r.verdict.status.as_str());
        view.reason = Some(r.verdict.reason.as_str());
        view.dat = r.verdict.dat.clone();
        view.dat_game = r.verdict.dat_game.clone();
        view.checked_at = Some(r.checked_at);
        view.stale = is_stale(r, &stamps);
        for d in &r.verdict.detail {
            detail.insert(d.rel_path.as_str(), d);
        }
    }
    let checked_at = row.as_ref().map(|r| r.checked_at);
    let stamped: HashMap<&str, (u64, i64)> = row
        .as_ref()
        .map(|r| {
            r.stamp
                .iter()
                .map(|(p, s, m)| (p.as_str(), (*s, *m)))
                .collect()
        })
        .unwrap_or_default();
    for (path, size, mtime, changed, missing) in &lines {
        let d = detail.get(path.as_str());
        let state = if *missing {
            "missing"
        } else if checked_at.is_some_and(|at| changed.is_some_and(|c| c > at))
            || stamped
                .get(path.as_str())
                .is_some_and(|s| *s != (*size, *mtime))
        {
            "changed"
        } else if d.is_some_and(|d| d.state == DetailState::Mismatch) {
            "mismatch"
        } else if d.is_some_and(|d| d.state == DetailState::Missing) {
            "missing"
        } else {
            match row.as_ref().map(|r| r.verdict.status) {
                Some(IntegrityStatus::Good | IntegrityStatus::Bad) => "ok",
                _ => "unknown",
            }
        };
        view.files.push(IntegrityFileView {
            rel_path: path.clone(),
            state,
            crc32: d.and_then(|d| d.crc32.clone()),
            expected_crc32: d.and_then(|d| d.expected_crc32.clone()),
        });
    }
    Ok(view)
}

/// Sends progress at most every [`PROGRESS_EVERY`]. Each game saves after
/// its files, so that change is no news of its own.
struct Throttle {
    task: u64,
    events: Arc<dyn CheckEvents>,
    last: Mutex<Option<(Instant, CheckPhase)>>,
}

impl Throttle {
    fn send(&self, p: &CheckProgress) {
        let mut last = lock(&self.last);
        // The files of a game and its saving are one step here.
        let step = |c: CheckPhase| match c {
            CheckPhase::Saving => CheckPhase::Files,
            other => other,
        };
        let end = p.phase == CheckPhase::Saving && p.done == p.total;
        let due = match *last {
            None => true,
            Some((at, phase)) => {
                end || step(phase) != step(p.phase) || at.elapsed() >= PROGRESS_EVERY
            }
        };
        if !due {
            return;
        }
        *last = Some((Instant::now(), p.phase));
        drop(last);
        self.events.progress(CheckProgressEvent {
            task: self.task,
            done: p.done,
            total: p.total,
            current: p.current.clone(),
            phase: p.phase,
        });
    }
}

impl AppState {
    /// «Comprobar la biblioteca» (spec §7.1): starts a check on its own
    /// thread; `busy` while another runs. The RetroAchievements hashes are
    /// only computed when achievements are on and an account is connected.
    pub fn start_library_check(
        &self,
        scope: ScopeArg,
        integrity: bool,
        ra: bool,
        download_dats: bool,
        events: Arc<dyn CheckEvents>,
    ) -> Result<CheckStarted, IpcError> {
        // The library must exist before a task id is taken.
        drop(self.collections_db()?);
        let net = (ra && self.settings().sources.achievements.retroachievements)
            .then(|| self.ra_net())
            .flatten();
        let ra = net.is_some();
        let opts = CheckOptions {
            integrity,
            ra,
            download_dats,
        };
        let (task, cancel) = self.checks.begin()?;
        let dir = self.library_dir().to_path_buf();
        let cfg = self.fill_config();
        let resolver = self.resolver();
        let scope: CheckScope = scope.into();
        let checks = Arc::clone(&self.checks);
        let handle = std::thread::spawn(move || {
            let throttle = Throttle {
                task,
                events: Arc::clone(&events),
                last: Mutex::new(None),
            };
            let mut ra_error = None;
            let summary = (|| -> Option<CheckSummary> {
                let mut db = LibraryDb::open_existing(&dir).ok()??;
                std::fs::create_dir_all(&cfg.cache_dir).ok()?;
                let cache =
                    Cache::open(&cfg.cache_dir.join(coverly_core::cache::CACHE_FILE)).ok()?;
                let http = PoliteHttp::new(UreqHttp::new(&cfg.net), &cfg.net);
                let http = Asking::new(&http, &cfg);
                let dats = DatStore::new(&http, &cache, cfg.endpoints.database.clone());
                let summary = run_check(
                    &mut db,
                    &cache,
                    Some(&dats),
                    &*resolver,
                    &scope,
                    &opts,
                    &|p| throttle.send(p),
                    &cancel,
                )
                .map_err(|e| log::warn!("library check {task}: {e}"))
                .ok()?;
                if let (Some(net), false) = (&net, summary.cancelled) {
                    throttle.send(&CheckProgress {
                        done: 0,
                        total: 0,
                        current: None,
                        phase: CheckPhase::Achievements,
                    });
                    ra_error = net
                        .sync(&mut db, &cache, &scope, true, &cancel)
                        .map(|e| e.code());
                }
                Some(summary)
            })();
            let summary = summary.unwrap_or(CheckSummary {
                cancelled: cancel.load(Ordering::Relaxed),
                ..CheckSummary::default()
            });
            log::info!(
                "library check {task}: {} checked, {} bad, {} offline skipped{}",
                summary.checked,
                summary.bad,
                summary.offline_skipped,
                if summary.cancelled { ", cancelled" } else { "" }
            );
            checks.finish(task);
            events.done(CheckDoneEvent {
                task,
                summary,
                ra_error,
            });
        });
        *lock(&self.checks.thread) = Some(handle);
        Ok(CheckStarted { task })
    }

    /// Stops check `task` between two games.
    pub fn cancel_library_check(&self, task: u64) {
        self.checks.cancel(task);
    }

    /// Waits for the running check (tests).
    #[doc(hidden)]
    pub fn wait_library_check(&self) {
        let handle = lock(&self.checks.thread).take();
        if let Some(h) = handle {
            let _ = h.join();
        }
    }

    /// The sheet's «Integridad» block (no file is read).
    pub fn game_integrity(&self, game: &str) -> Result<IntegrityView, IpcError> {
        let db = self.collections_db()?;
        require_game(&db, game)?;
        integrity_view(&db, game)
    }
}
