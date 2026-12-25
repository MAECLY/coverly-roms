//! Wakes the app when volumes may have been mounted or unmounted (library
//! A.2 D35). A wake only means «look again»: the truth is always what
//! [`super::VolumeResolver::mounted`] answers, so a missed event costs at
//! most one poll interval and a spurious one costs one cheap listing.
//!
//! - macOS: a `kqueue` with an `EVFILT_FS` filter (mount, unmount, dead).
//! - Linux: `poll` on `/proc/self/mountinfo` for `POLLPRI` (the kernel
//!   flags it on every change of the mount table).
//! - Windows: the `GetLogicalDrives()` bit mask, sampled every second.
//! - Elsewhere, or when a source fails: sleeping the timeout.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Duration;

use super::MountedVolume;

/// Why [`MountWatcher::wait`] returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wake {
    /// The OS said something may have changed (or a test woke it).
    Event,
    /// The timeout passed with no event.
    Timeout,
}

/// A source of «volumes may have changed» wake-ups.
pub trait MountWatcher: Send {
    /// Blocks until something may have changed, or `timeout`. Never
    /// errors: a broken source degrades to sleeping `timeout`.
    fn wait(&mut self, timeout: Duration) -> Wake;
}

/// The watcher for this OS.
pub fn os_watcher() -> Box<dyn MountWatcher> {
    #[cfg(target_os = "macos")]
    {
        if let Some(w) = macos::KqueueWatcher::new() {
            return Box::new(w);
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(w) = linux::MountinfoWatcher::new() {
            return Box::new(w);
        }
    }
    #[cfg(windows)]
    {
        return Box::new(windows::DriveMaskWatcher::new());
    }
    #[allow(unreachable_code)]
    Box::new(SleepWatcher)
}

/// Sleeps the whole timeout: the fallback when no OS source works.
#[derive(Debug, Default)]
pub struct SleepWatcher;

impl MountWatcher for SleepWatcher {
    fn wait(&mut self, timeout: Duration) -> Wake {
        std::thread::sleep(timeout);
        Wake::Timeout
    }
}

/// An order-free hash of the mounted volumes (mount point and volume id):
/// equal when the same volumes are mounted at the same places.
pub fn fingerprint(mounted: &[MountedVolume]) -> u64 {
    let mut pairs: Vec<(&std::path::Path, &str)> = mounted
        .iter()
        .map(|m| (m.mount.as_path(), m.identity.id.as_str()))
        .collect();
    pairs.sort_unstable();
    let mut h = DefaultHasher::new();
    pairs.hash(&mut h);
    h.finish()
}

/// Whether two `GetLogicalDrives()` masks differ (a drive letter came or
/// went). Pure, so it is tested on every OS.
pub fn mask_changed(old: u32, new: u32) -> bool {
    old != new
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{MountWatcher, Wake};
    use std::time::Duration;

    // Any EVFILT_FS event is a wake: its `fflags` (VQ_MOUNT 0x08,
    // VQ_UNMOUNT 0x10, VQ_DEAD 0x20, VQ_NOTRESP 0x01 in <sys/mount.h>)
    // are not needed, the resolver is asked again either way.

    pub(super) struct KqueueWatcher {
        kq: libc::c_int,
    }

    // The descriptor is only used by the thread that owns the watcher.
    unsafe impl Send for KqueueWatcher {}

    impl KqueueWatcher {
        pub(super) fn new() -> Option<Self> {
            // SAFETY: plain syscalls on a descriptor this function owns.
            unsafe {
                let kq = libc::kqueue();
                if kq < 0 {
                    return None;
                }
                let change = libc::kevent {
                    ident: 0,
                    filter: libc::EVFILT_FS,
                    flags: libc::EV_ADD | libc::EV_CLEAR,
                    fflags: 0,
                    data: 0,
                    udata: std::ptr::null_mut(),
                };
                let rc = libc::kevent(kq, &change, 1, std::ptr::null_mut(), 0, std::ptr::null());
                if rc < 0 {
                    libc::close(kq);
                    return None;
                }
                Some(KqueueWatcher { kq })
            }
        }
    }

    impl MountWatcher for KqueueWatcher {
        fn wait(&mut self, timeout: Duration) -> Wake {
            let ts = libc::timespec {
                tv_sec: libc::time_t::try_from(timeout.as_secs()).unwrap_or(libc::time_t::MAX),
                tv_nsec: libc::c_long::from(timeout.subsec_nanos() as i32),
            };
            let mut out = libc::kevent {
                ident: 0,
                filter: 0,
                flags: 0,
                fflags: 0,
                data: 0,
                udata: std::ptr::null_mut(),
            };
            // SAFETY: `out` is one valid kevent; the descriptor is ours.
            let n = unsafe { libc::kevent(self.kq, std::ptr::null(), 0, &mut out, 1, &ts) };
            if n > 0 {
                Wake::Event
            } else if n == 0 {
                Wake::Timeout
            } else {
                // EINTR or a broken queue: behave like a timeout without
                // spinning.
                std::thread::sleep(timeout);
                Wake::Timeout
            }
        }
    }

    impl Drop for KqueueWatcher {
        fn drop(&mut self) {
            // SAFETY: closing our own descriptor once.
            unsafe {
                libc::close(self.kq);
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{MountWatcher, Wake};
    use std::fs::File;
    use std::io::{Read, Seek, SeekFrom};
    use std::os::fd::AsRawFd;
    use std::time::Duration;

    pub(super) struct MountinfoWatcher {
        file: File,
    }

    impl MountinfoWatcher {
        pub(super) fn new() -> Option<Self> {
            let mut file = File::open("/proc/self/mountinfo").ok()?;
            drain(&mut file);
            Some(MountinfoWatcher { file })
        }
    }

    /// Reads the table to its end: the kernel re-arms `POLLPRI` on read.
    fn drain(file: &mut File) {
        let _ = file.seek(SeekFrom::Start(0));
        let mut sink = Vec::new();
        let _ = file.read_to_end(&mut sink);
    }

    impl MountWatcher for MountinfoWatcher {
        fn wait(&mut self, timeout: Duration) -> Wake {
            let mut fd = libc::pollfd {
                fd: self.file.as_raw_fd(),
                events: libc::POLLPRI | libc::POLLERR,
                revents: 0,
            };
            let ms = libc::c_int::try_from(timeout.as_millis()).unwrap_or(libc::c_int::MAX);
            // SAFETY: one valid pollfd for a descriptor we own.
            let n = unsafe { libc::poll(&mut fd, 1, ms) };
            if n > 0 {
                drain(&mut self.file);
                Wake::Event
            } else if n == 0 {
                Wake::Timeout
            } else {
                std::thread::sleep(timeout);
                Wake::Timeout
            }
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::{mask_changed, MountWatcher, Wake};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;

    pub(super) struct DriveMaskWatcher {
        mask: u32,
    }

    impl DriveMaskWatcher {
        pub(super) fn new() -> Self {
            // SAFETY: no arguments; returns a bit mask.
            DriveMaskWatcher {
                mask: unsafe { GetLogicalDrives() },
            }
        }
    }

    impl MountWatcher for DriveMaskWatcher {
        fn wait(&mut self, timeout: Duration) -> Wake {
            let end = Instant::now() + timeout;
            loop {
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Wake::Timeout;
                }
                std::thread::sleep(left.min(Duration::from_secs(1)));
                // SAFETY: as above.
                let now = unsafe { GetLogicalDrives() };
                if mask_changed(self.mask, now) {
                    self.mask = now;
                    return Wake::Event;
                }
            }
        }
    }
}

/// A watcher woken on demand, for tests of the app's monitor.
#[cfg(any(test, feature = "test-util"))]
pub mod testing {
    use super::{MountWatcher, Wake};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;

    #[derive(Debug, Default)]
    struct State {
        wakes: u32,
        /// Nobody is at work on a wake.
        idle: bool,
    }

    type Shared = Arc<(Mutex<State>, Condvar)>;

    /// Returns [`Wake::Event`] once per [`FakeWake::wake`], else times out.
    #[derive(Debug, Default)]
    pub struct FakeWatcher {
        shared: Shared,
    }

    /// Wakes a [`FakeWatcher`] from any thread.
    #[derive(Clone, Debug)]
    pub struct FakeWake {
        shared: Shared,
    }

    impl FakeWatcher {
        pub fn new() -> Self {
            Self::default()
        }

        pub fn handle(&self) -> FakeWake {
            FakeWake {
                shared: Arc::clone(&self.shared),
            }
        }
    }

    impl FakeWake {
        pub fn wake(&self) {
            let (state, cv) = &*self.shared;
            let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
            state.wakes += 1;
            state.idle = false;
            cv.notify_all();
        }

        /// Whether whoever waits on the watcher has ended what every wake
        /// so far asked of it, and waits again.
        pub fn is_done(&self) -> bool {
            let state = self.shared.0.lock().unwrap_or_else(|e| e.into_inner());
            state.idle
        }
    }

    impl MountWatcher for FakeWatcher {
        fn wait(&mut self, timeout: Duration) -> Wake {
            let (state, cv) = &*self.shared;
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            // Without a timeout it only empties the queue, before its work.
            guard.idle = guard.idle || (guard.wakes == 0 && !timeout.is_zero());
            let (mut guard, _) = cv
                .wait_timeout_while(guard, timeout, |s| s.wakes == 0)
                .unwrap_or_else(|e| e.into_inner());
            if guard.wakes > 0 {
                guard.wakes = 0;
                Wake::Event
            } else {
                Wake::Timeout
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_drive_mask_diff() {
        assert!(!mask_changed(0b0110, 0b0110));
        assert!(mask_changed(0b0110, 0b0100));
        assert!(mask_changed(0b0110, 0b1110));
    }

    #[test]
    fn sleep_watcher_times_out() {
        assert_eq!(SleepWatcher.wait(Duration::from_millis(5)), Wake::Timeout);
    }
}
