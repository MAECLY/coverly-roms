//! Tests that pull a disk out: a step that the system never ends stops the
//! run and says which one it was.
#![allow(dead_code)]

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

/// No step here takes more than some seconds on a slow machine.
const STUCK: Duration = Duration::from_secs(90);

/// What is being done now, by any thread, and since when.
static DOING: Mutex<Vec<(usize, String, Instant)>> = Mutex::new(Vec::new());

/// Does `f`, which has a name while it lasts. A system call on a disk that
/// left may never return: one that takes more than [`STUCK`] ends the run,
/// with the names of what was being done and where each thread is.
pub fn during<R>(what: impl Into<String>, f: impl FnOnce() -> R) -> R {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    static GUARD: Once = Once::new();
    GUARD.call_once(|| drop(std::thread::spawn(guard)));
    /// It also ends when `f` panics.
    struct Done(usize);
    impl Drop for Done {
        fn drop(&mut self) {
            DOING.lock().unwrap().retain(|(id, ..)| *id != self.0);
        }
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    DOING
        .lock()
        .unwrap()
        .push((id, what.into(), Instant::now()));
    let _done = Done(id);
    f()
}

fn guard() {
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let doing = DOING.lock().unwrap().clone();
        if doing.iter().all(|(.., since)| since.elapsed() < STUCK) {
            continue;
        }
        let pid = std::process::id();
        eprintln!("STUCK: process {pid} does not go on. It was doing:");
        for (_, what, since) in &doing {
            eprintln!("  {what}, for {} s", since.elapsed().as_secs());
        }
        // The script says more of it, and does not wait for a process that
        // the system cannot end.
        if let Ok(file) = std::env::var("COVERLY_STUCK_FILE") {
            let _ = fs::write(file, pid.to_string());
            std::thread::sleep(Duration::from_secs(60));
        }
        std::process::exit(1);
    }
}
