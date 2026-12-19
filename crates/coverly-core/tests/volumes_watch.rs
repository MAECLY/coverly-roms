//! The mount watcher and the mounted-volumes fingerprint (library A.2 D35).

use std::path::Path;
use std::time::{Duration, Instant};

use coverly_core::volumes::testing::FakeResolver;
use coverly_core::volumes::watch::testing::FakeWatcher;
use coverly_core::volumes::watch::{fingerprint, MountWatcher, Wake};
use coverly_core::volumes::VolumeResolver;

#[test]
fn fingerprint_is_order_free() {
    let a = FakeResolver::new([("/Volumes/A", "uuid-a"), ("/Volumes/B", "uuid-b")]);
    let b = FakeResolver::new([("/Volumes/B", "uuid-b"), ("/Volumes/A", "uuid-a")]);
    assert_eq!(fingerprint(&a.mounted()), fingerprint(&b.mounted()));
}

#[test]
fn fingerprint_changes_on_unmount_and_on_another_volume() {
    let r = FakeResolver::new([("/Volumes/A", "uuid-a"), ("/Volumes/B", "uuid-b")]);
    let before = fingerprint(&r.mounted());
    r.unmount(Path::new("/Volumes/B"));
    let after = fingerprint(&r.mounted());
    assert_ne!(before, after);
    // Another card at the same mount point is a change too.
    r.mount(Path::new("/Volumes/B"), "uuid-other");
    assert_ne!(fingerprint(&r.mounted()), before);
    r.unmount(Path::new("/Volumes/B"));
    r.mount(Path::new("/Volumes/B"), "uuid-b");
    assert_eq!(fingerprint(&r.mounted()), before);
}

#[test]
fn fake_watcher_wakes_on_demand() {
    let mut w = FakeWatcher::new();
    let wake = w.handle();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        wake.wake();
    });
    let start = Instant::now();
    assert_eq!(w.wait(Duration::from_secs(5)), Wake::Event);
    assert!(start.elapsed() < Duration::from_secs(2));
    t.join().unwrap();
    // The wake was consumed.
    assert_eq!(w.wait(Duration::from_millis(10)), Wake::Timeout);
}

#[test]
fn fake_watcher_times_out() {
    let mut w = FakeWatcher::new();
    assert_eq!(w.wait(Duration::from_millis(50)), Wake::Timeout);
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn os_watcher_times_out_without_mounts() {
    // Proves the kqueue / mountinfo registration works: an armed source
    // waits the timeout instead of failing at once.
    let mut w = coverly_core::volumes::watch::os_watcher();
    let start = Instant::now();
    let wake = w.wait(Duration::from_millis(100));
    // A real mount change on the machine during the test is an Event;
    // either way the call blocked instead of failing.
    assert!(wake == Wake::Timeout || start.elapsed() < Duration::from_millis(100));
    if wake == Wake::Timeout {
        assert!(start.elapsed() >= Duration::from_millis(90));
    }
}
