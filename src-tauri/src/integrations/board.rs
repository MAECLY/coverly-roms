//! What Coverly saw of each service this session, in one place (status
//! spec §2.3): every run and every check reports here, once per service,
//! and the screens are told. Memory only: after a restart, «not checked»
//! is the truth.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use coverly_core::gather::CATALOGUES_ID;
use coverly_core::integrations;
use coverly_core::integrations::status::{Origin, Seen};
use coverly_core::integrations::watch::Watched;
use coverly_core::net::{BodySink, Http, HttpRequest, HttpResponse, NetError};

use super::HealthBook;
use crate::jobs::FillConfig;
use crate::state::now_unix;

/// Tells the webview that the status of the services changed.
type Notify = Arc<dyn Fn() + Send + Sync>;

/// The shared book, and who to tell.
#[derive(Default)]
pub(crate) struct Board {
    book: Mutex<HealthBook>,
    /// The key generation in use ([`crate::state::AppState::key_generation`]).
    generation: AtomicU64,
    notify: OnceLock<Notify>,
}

impl Board {
    pub(crate) fn book(&self) -> MutexGuard<'_, HealthBook> {
        self.book.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn set_generation(&self, generation: u64) {
        self.generation.store(generation, Ordering::SeqCst);
    }

    pub(crate) fn on_change(&self, notify: Notify) {
        let _ = self.notify.set(notify);
    }

    pub(crate) fn changed(&self) {
        if let Some(notify) = self.notify.get() {
            notify();
        }
    }
}

/// Reports to the board what a run sees with the keys it started with.
#[derive(Clone)]
pub struct Observer {
    board: Arc<Board>,
    generation: u64,
}

impl fmt::Debug for Observer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Observer").finish_non_exhaustive()
    }
}

struct Service<'a> {
    id: &'a str,
    /// An account or a key goes with it.
    keyed: bool,
    /// Its card tells what the last run was answered.
    on_card: bool,
}

/// The service that `id`, a source or a service, belongs to.
fn service(id: &str) -> Option<Service<'_>> {
    if id == CATALOGUES_ID {
        return Some(Service {
            id,
            keyed: false,
            on_card: false,
        });
    }
    let entry =
        integrations::for_source(id).or_else(|| integrations::working().find(|e| e.id == id))?;
    let keyed = !entry.fields.is_empty();
    Some(Service {
        id: &entry.id,
        keyed,
        on_card: keyed || entry.source.is_some(),
    })
}

impl Observer {
    pub(crate) fn new(board: Arc<Board>, generation: u64) -> Observer {
        Observer { board, generation }
    }

    /// Notes one summary per service. What an old key was answered says
    /// nothing of the one stored now.
    pub fn observe<S: AsRef<str>>(&self, seen: &[(S, Seen)], origin: Origin) {
        let now = now_unix();
        let mut noted = false;
        {
            let mut book = self.board.book();
            let stale = self.board.generation.load(Ordering::SeqCst) != self.generation;
            for (id, seen) in seen {
                let Some(service) = service(id.as_ref()) else {
                    continue;
                };
                if service.keyed && stale {
                    continue;
                }
                let observed = book.observed.entry(service.id.to_string()).or_default();
                observed.note(*seen, now, origin);
                noted = true;
                if service.on_card {
                    book.note_card(service.id, *seen, now);
                }
            }
        }
        if noted {
            self.board.changed();
        }
    }
}

/// The HTTP client of one run, which reports what it saw when it ends.
pub(crate) struct Asking<'a> {
    watched: Watched<'a>,
    observer: Option<Observer>,
}

impl<'a> Asking<'a> {
    pub(crate) fn new(http: &'a dyn Http, cfg: &FillConfig) -> Asking<'a> {
        Asking {
            watched: Watched::new(http, &cfg.endpoints),
            observer: cfg.observer.clone(),
        }
    }

    /// Watches the addresses that start with `base` too.
    pub(crate) fn with(mut self, base: &str, id: &'static str) -> Asking<'a> {
        self.watched.add(base, id);
        self
    }
}

impl Http for Asking<'_> {
    fn get(&self, req: &HttpRequest) -> Result<HttpResponse, NetError> {
        self.watched.get(req)
    }

    fn get_stream(&self, req: &HttpRequest, sink: &mut BodySink) -> Result<HttpResponse, NetError> {
        self.watched.get_stream(req, sink)
    }
}

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        if let Some(observer) = &self.observer {
            observer.observe(&self.watched.seen(), Origin::Run);
        }
    }
}
