//! The background pass that reads serials and title ids after a scan
//! (block 3.1, tanda 2 §5.1). A scan opens no game file and must stay so:
//! the headers are read later, in one thread, one location after another,
//! and remembered. No request is made and nothing is told to the person.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use coverly_core::cache::Cache;
use coverly_core::library::check::ids_pass;
use coverly_core::library::LibraryDb;
use coverly_core::systems::SystemDb;

use crate::state::AppState;

/// The passes of this process.
#[derive(Default)]
pub struct IdsRuntime {
    /// Raised by [`IdsRuntime::stop`]: a pass started before it ends.
    epoch: Arc<AtomicU64>,
    /// One pass reads at a time.
    turn: Arc<Mutex<()>>,
    running: Mutex<Vec<JoinHandle<()>>>,
}

impl IdsRuntime {
    /// Ends every pass before its next file.
    pub(crate) fn stop(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
    }
}

impl Drop for IdsRuntime {
    fn drop(&mut self) {
        self.stop();
    }
}

impl AppState {
    /// Reads the ids of the games of location `root_id` in the background.
    pub(crate) fn spawn_ids_pass(&self, root_id: &str) {
        let dir = self.library_dir().to_path_buf();
        let cache_file = self.base_dirs().0.join(coverly_core::cache::CACHE_FILE);
        let resolver = self.resolver();
        let root = root_id.to_string();
        let epoch = Arc::clone(&self.ids.epoch);
        let started = epoch.load(Ordering::SeqCst);
        let turn = Arc::clone(&self.ids.turn);
        let handle = std::thread::spawn(move || {
            let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
            let stop = || epoch.load(Ordering::SeqCst) != started;
            if stop() {
                return;
            }
            let (Ok(Some(db)), Ok(cache)) =
                (LibraryDb::open_existing(&dir), Cache::open(&cache_file))
            else {
                return;
            };
            match ids_pass(&db, &cache, &SystemDb::builtin(), &*resolver, &root, &stop) {
                Ok(n) => log::debug!("title ids: {n} games read after a scan"),
                Err(e) => log::debug!("title ids: post-scan pass failed: {e}"),
            }
        });
        let mut running = self
            .ids
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        running.retain(|h| !h.is_finished());
        running.push(handle);
    }

    /// Waits for the background passes (tests).
    #[doc(hidden)]
    pub fn wait_ids_pass(&self) {
        let handles = std::mem::take(
            &mut *self
                .ids
                .running
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        for h in handles {
            let _ = h.join();
        }
    }
}
