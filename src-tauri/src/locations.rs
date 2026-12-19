//! The location monitor (library A.2 §6.2, D28): a background thread
//! that notices drives coming and going while the library is open.
//!
//! It waits on the OS mount watcher (5 s at most), debounces bursts, and
//! re-resolves the library's locations only when the mounted volumes or
//! the library changed: an idle tick opens no database. A location that
//! goes offline marks its live part gone (writes refuse it at once); one
//! that comes back is announced, and the webview asks `refresh_location`
//! to read it again. No AppState lock is held while resolving.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use coverly_core::library::{LibraryDb, LocationRow, RootState};
use coverly_core::volumes::watch::{fingerprint, MountWatcher, Wake};
use serde::Serialize;

use crate::library::view::LocationView;
use crate::state::AppState;

/// The event the webview listens to.
pub const LOCATIONS_EVENT: &str = "library-locations";

/// How long the thread waits for the OS before looking anyway.
const TICK: Duration = Duration::from_secs(5);
/// Bursts of mount events settle for this long first.
const DEBOUNCE: Duration = Duration::from_millis(400);
/// The thread checks its shutdown flag at least this often.
const SLICE: Duration = Duration::from_millis(250);

/// Payload of `library-locations`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocationsEvent {
    /// The open library's generation, when a library is open.
    pub generation: Option<u64>,
    /// Every location of the open view, with its state now.
    pub locations: Vec<LocationView>,
    pub changed: Vec<LocationChange>,
}

/// One location whose state changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocationChange {
    pub id: String,
    pub from: RootState,
    pub to: RootState,
}

/// Gives the monitor thread the app state (the Tauri app's managed state,
/// or an `Arc` in tests).
pub trait StateHost: Send + 'static {
    fn state(&self) -> &AppState;
}

impl StateHost for Arc<AppState> {
    fn state(&self) -> &AppState {
        self
    }
}

/// The running monitor; [`LocationMonitor::stop`] ends its thread.
pub struct LocationMonitor {
    handle: Option<JoinHandle<()>>,
    shutdown: Arc<AtomicBool>,
    nudged: Arc<AtomicBool>,
    db_opens: Arc<AtomicU64>,
}

type Emit = Arc<dyn Fn(LocationsEvent) + Send + Sync>;

impl LocationMonitor {
    pub fn start<H: StateHost>(
        host: H,
        watcher: Box<dyn MountWatcher>,
        emit: Emit,
    ) -> LocationMonitor {
        let shutdown = Arc::new(AtomicBool::new(false));
        let nudged = Arc::new(AtomicBool::new(false));
        let db_opens = Arc::new(AtomicU64::new(0));
        let n = Arc::clone(&nudged);
        host.state()
            .set_monitor_nudge(Arc::new(move || n.store(true, Ordering::SeqCst)));
        let mut looper = Looper {
            watcher,
            emit,
            shutdown: Arc::clone(&shutdown),
            nudged: Arc::clone(&nudged),
            db_opens: Arc::clone(&db_opens),
            rows: None,
            rev: None,
            fp: None,
            states: HashMap::new(),
        };
        let handle = std::thread::Builder::new()
            .name("coverly-locations".into())
            .spawn(move || looper.run(&host))
            .ok();
        LocationMonitor {
            handle,
            shutdown,
            nudged,
            db_opens,
        }
    }

    /// Looks again at once (window focus, a write that found a drive gone).
    pub fn wake(&self) {
        self.nudged.store(true, Ordering::SeqCst);
    }

    /// Ends the thread and waits for it.
    pub fn stop(mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }

    /// How many times the thread read the library database (tests).
    #[doc(hidden)]
    pub fn db_opens(&self) -> u64 {
        self.db_opens.load(Ordering::SeqCst)
    }
}

impl Drop for LocationMonitor {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
    }
}

struct Looper {
    watcher: Box<dyn MountWatcher>,
    emit: Emit,
    shutdown: Arc<AtomicBool>,
    nudged: Arc<AtomicBool>,
    db_opens: Arc<AtomicU64>,
    rows: Option<Vec<LocationRow>>,
    rev: Option<u64>,
    fp: Option<u64>,
    states: HashMap<String, RootState>,
}

impl Looper {
    fn run<H: StateHost>(&mut self, host: &H) {
        self.check(host.state(), true);
        while !self.shutdown.load(Ordering::SeqCst) {
            let started = Instant::now();
            let mut event = false;
            // Wait in slices so a stop or a nudge is seen promptly.
            while started.elapsed() < TICK {
                if self.shutdown.load(Ordering::SeqCst) {
                    return;
                }
                if self.nudged.swap(false, Ordering::SeqCst) {
                    event = true;
                    break;
                }
                if self.watcher.wait(SLICE) == Wake::Event {
                    event = true;
                    break;
                }
            }
            if event {
                std::thread::sleep(DEBOUNCE);
                // Events that came during the debounce are this one.
                while self.watcher.wait(Duration::ZERO) == Wake::Event {}
            }
            if self.shutdown.load(Ordering::SeqCst) {
                return;
            }
            self.check(host.state(), event);
        }
    }

    /// Resolves the locations again when something may have changed and
    /// tells the webview what did.
    fn check(&mut self, state: &AppState, event: bool) {
        let resolver = state.resolver();
        let fp = fingerprint(&resolver.mounted());
        let rev = state.library_rev();
        let same = self.fp == Some(fp) && self.rev == Some(rev) && self.rows.is_some();
        if same && !event {
            return;
        }
        if self.rows.is_none() || self.rev != Some(rev) {
            self.db_opens.fetch_add(1, Ordering::SeqCst);
            self.rows = Some(state.location_rows().unwrap_or_default());
        }
        self.fp = Some(fp);
        self.rev = Some(rev);
        let rows = self.rows.as_deref().unwrap_or_default();
        let resolved = LibraryDb::resolve_rows(rows, &*resolver);
        let mut changed = Vec::new();
        for (id, now, _) in &resolved {
            let before = self.states.insert(id.clone(), *now);
            if let Some(from) = before.filter(|b| b != now) {
                changed.push(LocationChange {
                    id: id.clone(),
                    from,
                    to: *now,
                });
            }
            if *now != RootState::Online {
                state.location_gone(id);
            }
        }
        self.states
            .retain(|id, _| resolved.iter().any(|(r, _, _)| r == id));
        if changed.is_empty() {
            return;
        }
        for c in &changed {
            log::info!("location {}: {:?} → {:?}", c.id, c.from, c.to);
        }
        let (generation, mut locations) = state.open_locations();
        for l in &mut locations {
            if let Some((_, s, _)) = resolved.iter().find(|(id, _, _)| l.id.as_ref() == Some(id)) {
                l.state = *s;
                if *s != RootState::Online {
                    l.writable = false;
                }
            }
        }
        (self.emit)(LocationsEvent {
            generation,
            locations,
            changed,
        });
    }
}
