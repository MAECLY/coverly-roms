//! The location monitor (library A.2 §6.2) with a fake mount watcher and
//! a fake resolver: unplug and replug are seen without a reopen, and an
//! idle tick reads no database.

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::write;
use coverly_core::identify::sniff::fixtures;
use coverly_core::library::RootState;
use coverly_core::volumes::testing::FakeResolver;
use coverly_core::volumes::watch::testing::FakeWatcher;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::locations::{LocationMonitor, LocationsEvent};
use coverly_roms_lib::state::AppState;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    resolver: Arc<FakeResolver>,
}

fn setup() -> (Fx, Arc<AppState>, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let resolver = Arc::new(FakeResolver::new([(base.as_path(), "uuid:DISK")]));
    let main = base.join("ROMS");
    let tiny = base.join("TinyExt");
    write(&main, "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write(
        &tiny,
        "Arcade/GBA/Delta (USA).gba",
        &fixtures::gba_tagged(4),
    );
    resolver.mount(&tiny, "uuid:TINY");
    let st = AppState::new(
        base.join("config"),
        FillConfig::new(base.join("cache"), base.join("data")),
    )
    .with_volume_resolver(resolver.clone());
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[main.display().to_string()],
    )
    .unwrap();
    st.add_library_root(&tiny.join("Arcade").display().to_string())
        .unwrap();
    st.open_my_library(&mut |_| {}).unwrap();
    (
        Fx {
            _tmp: tmp,
            base,
            resolver,
        },
        Arc::new(st),
        tiny,
    )
}

type Events = Arc<Mutex<Vec<LocationsEvent>>>;

fn start(
    st: &Arc<AppState>,
) -> (
    LocationMonitor,
    coverly_core::volumes::watch::testing::FakeWake,
    Events,
) {
    let events: Events = Arc::default();
    let sink = Arc::clone(&events);
    let watcher = FakeWatcher::new();
    let wake = watcher.handle();
    let monitor = LocationMonitor::start(
        Arc::clone(st),
        Box::new(watcher),
        Arc::new(move |e| sink.lock().unwrap().push(e)),
    );
    (monitor, wake, events)
}

fn wait_until(what: impl Fn() -> bool) {
    let t = Instant::now();
    while !what() {
        assert!(t.elapsed() < Duration::from_secs(5), "timed out");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn unmount_marks_the_part_gone_and_announces_it() {
    let (f, st, tiny) = setup();
    let (monitor, wake, events) = start(&st);
    wait_until(|| monitor.db_opens() >= 1);
    f.resolver.unmount(&tiny);
    fs::rename(&tiny, f.base.join("away")).unwrap();
    wake.wake();
    wait_until(|| !events.lock().unwrap().is_empty());
    let e = events.lock().unwrap()[0].clone();
    assert_eq!(e.changed.len(), 1);
    assert_eq!(e.changed[0].to, RootState::Offline);
    assert_eq!(e.locations[1].state, RootState::Offline);
    let (generation, _) = st.open_locations();
    let library = st.open_library(generation.unwrap()).unwrap();
    assert!(library.slots[1].part.is_gone());
    monitor.stop();
}

#[test]
fn remount_announces_online_and_keeps_the_view() {
    let (f, st, tiny) = setup();
    let (generation, _) = st.open_locations();
    let (monitor, wake, events) = start(&st);
    wait_until(|| monitor.db_opens() >= 1);
    f.resolver.unmount(&tiny);
    wake.wake();
    wait_until(|| events.lock().unwrap().len() == 1);
    f.resolver.mount(&tiny, "uuid:TINY");
    wake.wake();
    wait_until(|| events.lock().unwrap().len() == 2);
    let e = events.lock().unwrap()[1].clone();
    assert_eq!(e.changed[0].to, RootState::Online);
    assert_eq!(
        e.generation, generation,
        "no new view until refresh_location"
    );
    monitor.stop();
}

#[test]
fn idle_ticks_read_no_database() {
    let (_f, st, _) = setup();
    let (monitor, wake, _) = start(&st);
    wait_until(|| monitor.db_opens() >= 1);
    for _ in 0..3 {
        wake.wake();
        std::thread::sleep(Duration::from_millis(500));
    }
    assert_eq!(monitor.db_opens(), 1);
    monitor.stop();
}

#[test]
fn stop_ends_the_thread_promptly() {
    let (_f, st, _) = setup();
    let (monitor, _, _) = start(&st);
    let t = Instant::now();
    monitor.stop();
    assert!(t.elapsed() < Duration::from_secs(2));
}

#[test]
fn a_part_marked_gone_while_its_drive_is_here_is_announced_again() {
    let (_f, st, _) = setup();
    let (monitor, wake, events) = start(&st);
    wait_until(|| monitor.db_opens() >= 1);
    // A write found the folder missing for a moment (a sleeping drive):
    // the part is gone, the drive is still mounted.
    let (_, locations) = st.open_locations();
    let id = locations[1].id.clone().unwrap();
    st.location_gone(&id);
    wake.wake();
    wait_until(|| !events.lock().unwrap().is_empty());
    let e = events.lock().unwrap()[0].clone();
    assert_eq!(e.changed.len(), 1);
    assert_eq!(e.changed[0].id, id);
    assert_eq!(e.changed[0].from, RootState::Offline);
    assert_eq!(e.changed[0].to, RootState::Online);
    monitor.stop();
}

#[test]
fn a_part_shown_online_after_its_drive_left_is_marked_gone() {
    let (f, st, tiny) = setup();
    let (monitor, wake, events) = start(&st);
    wait_until(|| monitor.db_opens() >= 1);
    f.resolver.unmount(&tiny);
    wake.wake();
    wait_until(|| events.lock().unwrap().len() == 1);
    // A reopen installed just after the unplug, still reading it online.
    f.resolver.mount(&tiny, "uuid:TINY");
    st.open_my_library(&mut |_| {}).unwrap();
    f.resolver.unmount(&tiny);
    wake.wake();
    // The monitor's last word was already «offline»: no state change,
    // yet the new part must not stay writable.
    let (generation, _) = st.open_locations();
    wait_until(|| {
        let library = st.open_library(generation.unwrap()).unwrap();
        library.slots[1].part.is_gone()
    });
    monitor.stop();
}
