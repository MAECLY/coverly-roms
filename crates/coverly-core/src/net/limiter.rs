//! One limiter shared by every request of a job (spec §16.5): at most
//! `concurrency` requests in flight (1–6) and at least `min_interval`
//! between two request starts.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// How often a waiting turn looks whether it should give up.
const STOP_POLL: Duration = Duration::from_millis(100);

pub struct Limiter {
    state: Mutex<State>,
    freed: Condvar,
    capacity: usize,
    min_interval: Duration,
}

struct State {
    in_flight: usize,
    next_start: Instant,
}

/// A slot in the limiter; dropping it frees the slot.
#[must_use = "the slot is released as soon as the permit is dropped"]
pub struct Permit<'a> {
    limiter: &'a Limiter,
}

impl Limiter {
    pub fn new(concurrency: usize, min_interval: Duration) -> Arc<Limiter> {
        Arc::new(Limiter {
            state: Mutex::new(State {
                in_flight: 0,
                next_start: Instant::now(),
            }),
            freed: Condvar::new(),
            capacity: concurrency.clamp(1, 6),
            min_interval,
        })
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn acquire(&self) -> Permit<'_> {
        self.acquire_unless(&|| false)
            .expect("a wait nobody stops ends with a permit")
    }

    /// [`acquire`](Self::acquire), given up (`None`) soon after `stop` says
    /// so: a wait may be half a minute long, and a person who cancels must
    /// not sit through it. A turn given up is free for the next one.
    pub fn acquire_unless(&self, stop: &dyn Fn() -> bool) -> Option<Permit<'_>> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        while state.in_flight >= self.capacity {
            if stop() {
                return None;
            }
            state = self
                .freed
                .wait_timeout(state, STOP_POLL)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
        if stop() {
            return None;
        }
        state.in_flight += 1;
        let start = state.next_start.max(Instant::now());
        let next = start + self.min_interval;
        state.next_start = next;
        drop(state);
        // Frees the slot whichever way this ends.
        let permit = Permit { limiter: self };
        loop {
            let left = start.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Some(permit);
            }
            if stop() {
                let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                // Nobody queued behind this turn: it was never used.
                if state.next_start == next {
                    state.next_start = start;
                }
                return None;
            }
            std::thread::sleep(left.min(STOP_POLL));
        }
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        let mut state = self.limiter.state.lock().unwrap_or_else(|p| p.into_inner());
        state.in_flight -= 1;
        self.limiter.freed.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn a_wait_ends_when_it_is_stopped_and_its_turn_is_free_again() {
        let hour = Duration::from_secs(3600);
        let limiter = Limiter::new(1, hour);
        drop(limiter.acquire());
        let stop = AtomicBool::new(false);
        // One waits for its start and the other for the slot: neither may
        // wait the hour.
        std::thread::scope(|s| {
            let waits: Vec<_> = (0..2)
                .map(|_| {
                    s.spawn(|| {
                        limiter
                            .acquire_unless(&|| stop.load(Ordering::SeqCst))
                            .is_none()
                    })
                })
                .collect();
            stop.store(true, Ordering::SeqCst);
            assert!(waits.into_iter().all(|w| w.join().unwrap()));
        });
        let state = limiter.state.lock().unwrap();
        assert_eq!(state.in_flight, 0);
        assert!(
            state.next_start <= Instant::now() + hour,
            "the turns given up cost nobody an hour more"
        );
    }
}
