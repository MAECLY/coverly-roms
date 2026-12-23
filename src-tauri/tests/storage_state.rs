//! «Almacenamiento» from the app backend (storage spec): the screen's
//! figures, games moved between locations as one job, and space freed.
//! No Tauri runtime; each location is on its own fake volume.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use common::write;
use coverly_core::consoles::testing::nsp;
use coverly_core::identify::sniff::fixtures;
use coverly_core::jobs::ItemErrorKind;
use coverly_core::library::moves::MoveRefusal;
use coverly_core::library::LibraryDb;
use coverly_core::organize::{ItemStatus, SkipReason};
use coverly_core::volumes::testing::FakeResolver;
use coverly_core::write::trash::FakeTrash;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::organize::view::{OrganizeJobState, OrganizeJobView, OrganizeProgressEvent};
use coverly_roms_lib::organize::OrganizeEvents;
use coverly_roms_lib::state::AppState;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    resolver: Arc<FakeResolver>,
}

impl Fx {
    /// One disk per name, each with a folder `R`.
    fn new(disks: &[&str]) -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let resolver = Arc::new(FakeResolver::new([(base.as_path(), "uuid:HOME")]));
        for d in disks {
            fs::create_dir_all(base.join(d).join("R")).unwrap();
            resolver.mount(&base.join(d), &format!("uuid:{d}"));
            resolver.set_space(&format!("uuid:{d}"), 1_000_000_000, 900_000_000);
        }
        Fx {
            _tmp: tmp,
            base,
            resolver,
        }
    }

    fn root(&self, disk: &str) -> PathBuf {
        self.base.join(disk).join("R")
    }

    fn state(&self) -> Arc<AppState> {
        Arc::new(
            AppState::new(
                self.base.join("config"),
                FillConfig::new(self.base.join("cache"), self.base.join("data")),
            )
            .with_volume_resolver(self.resolver.clone())
            .with_trash(Arc::new(FakeTrash::new(self.base.join("trash")))),
        )
    }

    /// The library over `disks` (the first is the main one), opened once.
    fn library(&self, disks: &[&str]) -> Arc<AppState> {
        let st = self.state();
        let dir = |d: &str| self.root(d).display().to_string();
        st.create_library("Mi biblioteca", "coverly-library", &[dir(disks[0])])
            .unwrap();
        for d in &disks[1..] {
            st.add_library_location(&dir(d)).unwrap();
        }
        st.open_my_library(&mut |_| {}).unwrap();
        st
    }

    fn db(&self, st: &AppState) -> LibraryDb {
        LibraryDb::open_existing(st.library_dir()).unwrap().unwrap()
    }

    fn id(&self, st: &AppState, disk: &str) -> String {
        let root = self.root(disk).display().to_string();
        let home = st.library_home().unwrap();
        home.roots.into_iter().find(|r| r.path == root).unwrap().id
    }

    fn unplug(&self, disk: &str) {
        self.resolver.unmount(&self.base.join(disk));
        fs::rename(self.base.join(disk), self.base.join(format!("{disk}-away"))).unwrap();
    }

    fn plug_at(&self, disk: &str, at: &str) {
        fs::rename(self.base.join(format!("{disk}-away")), self.base.join(at)).unwrap();
        self.resolver
            .mount(&self.base.join(at), &format!("uuid:{disk}"));
    }
}

/// The id and the location of the game titled `title`.
fn game(st: &AppState, title: &str) -> (String, String) {
    let g = st
        .library_storage()
        .unwrap()
        .storage
        .games
        .into_iter()
        .find(|g| g.title.starts_with(title))
        .unwrap_or_else(|| panic!("no game {title}"));
    (g.id, g.root_id)
}

type Hook = Box<dyn Fn(&AppState) + Send + Sync>;

#[derive(Default)]
struct Recorder {
    progress: Mutex<Vec<OrganizeProgressEvent>>,
    ended: Mutex<Option<OrganizeJobView>>,
    /// Runs on every progress event, inside the worker.
    during: OnceLock<(Weak<AppState>, Hook)>,
}

impl Recorder {
    fn with(st: &Arc<AppState>, hook: impl Fn(&AppState) + Send + Sync + 'static) -> Arc<Recorder> {
        let r = Recorder::default();
        let _ = r.during.set((Arc::downgrade(st), Box::new(hook)));
        Arc::new(r)
    }

    fn end(&self) -> OrganizeJobView {
        let start = Instant::now();
        loop {
            if let Some(v) = self.ended.lock().unwrap().clone() {
                return v;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl OrganizeEvents for Recorder {
    fn progress(&self, event: OrganizeProgressEvent) {
        self.progress.lock().unwrap().push(event);
        if let Some((st, hook)) = self.during.get() {
            if let Some(st) = st.upgrade() {
                hook(&st);
            }
        }
    }

    fn changed(&self, view: OrganizeJobView) {
        *self.ended.lock().unwrap() = Some(view);
    }
}

fn gba(f: &Fx, disk: &str, name: &str, tag: u8) {
    write(
        &f.root(disk),
        &format!("GBA/{name} (USA).gba"),
        &fixtures::gba_tagged(tag),
    );
}

/// Two games in `A`, one in `B`, and an empty `C`.
fn three() -> (Fx, Arc<AppState>) {
    let f = Fx::new(&["A", "B", "C"]);
    gba(&f, "A", "Alpha", 1);
    gba(&f, "A", "Beta", 2);
    gba(&f, "B", "Gamma", 3);
    let st = f.library(&["A", "B", "C"]);
    (f, st)
}

fn at(f: &Fx, disk: &str, name: &str) -> bool {
    f.root(disk).join(format!("GBA/{name} (USA).gba")).is_file()
}

#[test]
fn the_screen_says_what_each_location_and_game_takes() {
    let (f, st) = three();
    let c = f.id(&st, "C");
    let view = st.set_location_rule("gba", &c).unwrap();
    assert_eq!(view.storage.locations.len(), 3);
    assert_eq!(view.storage.locations[0].games, 2);
    assert_eq!(view.storage.games.len(), 3);
    assert_eq!(view.rules.len(), 1);
    assert_eq!(view.misplaced[0].games.len(), 3);
    assert_eq!(st.clear_location_rule("gba").unwrap().rules, []);
    let view = st.set_main_location(&c).unwrap();
    assert!(view.storage.locations[0].root.main);
    assert_eq!(view.storage.locations[0].root.id, c);

    f.unplug("B");
    let view = st.library_storage().unwrap();
    assert_eq!(view.storage.games.len(), 3, "an offline location is listed");
}

#[test]
fn move_from_two_locations_runs_in_one_group() {
    let (f, st) = three();
    let (alpha, beta, gamma) = (
        game(&st, "Alpha").0,
        game(&st, "Beta").0,
        game(&st, "Gamma").0,
    );
    let c = f.id(&st, "C");
    let preview = st
        .plan_move(&[alpha.clone(), beta, gamma.clone()], &c)
        .unwrap();
    assert_eq!(preview.legs.len(), 2);
    assert_eq!(preview.refused, []);
    assert!(preview.enough);
    assert!(preview.large.is_none());
    let rec = Arc::new(Recorder::default());
    let started = st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
    assert_eq!(started.plan_id, preview.plan_id);
    let end = rec.end();
    assert_eq!(end.state, OrganizeJobState::Done, "{:?}", end.error);
    let report = end.report.unwrap();
    assert_eq!((report.moved, report.failed, report.skipped), (3, 0, 0));
    let mut items: Vec<usize> = report.items.iter().map(|i| i.item).collect();
    items.sort_unstable();
    items.dedup();
    assert_eq!(items.len(), 3, "item ids are unique across the locations");
    // One bar for the whole move.
    let events = rec.progress.lock().unwrap().clone();
    assert!(events.iter().all(|e| e.total == 3 || e.total == 0));
    assert_eq!(events.last().unwrap().done, 3);
    assert!(at(&f, "C", "Alpha") && at(&f, "C", "Beta") && at(&f, "C", "Gamma"));
    assert_eq!(game(&st, "Alpha"), (alpha, c.clone()));
    assert_eq!(game(&st, "Gamma"), (gamma, c));

    let history = st.job_history().unwrap();
    assert_eq!(history.len(), 2);
    assert!(history[0].group.is_some());
    assert_eq!(history[0].group, history[1].group);
}

#[test]
fn a_plan_is_used_once_and_an_unknown_one_is_refused() {
    let (f, st) = three();
    let c = f.id(&st, "C");
    let preview = st.plan_move(&[game(&st, "Alpha").0], &c).unwrap();
    let rec = Arc::new(Recorder::default());
    st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
    rec.end();
    let again = st.apply_move(preview.plan_id, None, Arc::new(Recorder::default()));
    assert_eq!(again.unwrap_err(), IpcError::NoPlan);
}

#[test]
fn a_game_already_there_is_refused_with_its_reason() {
    let (f, st) = three();
    let preview = st
        .plan_move(&[game(&st, "Alpha").0], &f.id(&st, "A"))
        .unwrap();
    assert!(preview.legs.is_empty());
    assert_eq!(preview.refused[0].why, MoveRefusal::SameLocation);
    let none = st.apply_move(preview.plan_id, None, Arc::new(Recorder::default()));
    assert!(matches!(none, Err(IpcError::BadRequest(_))));
}

#[test]
fn an_offline_destination_is_refused() {
    let (f, st) = three();
    let (alpha, c) = (game(&st, "Alpha").0, f.id(&st, "C"));
    f.unplug("C");
    assert!(matches!(
        st.plan_move(&[alpha], &c),
        Err(IpcError::LocationOffline { .. })
    ));
}

#[test]
fn pause_stops_the_group_and_reports_the_rest() {
    let (f, st) = three();
    let c = f.id(&st, "C");
    let games = [
        game(&st, "Alpha").0,
        game(&st, "Beta").0,
        game(&st, "Gamma").0,
    ];
    let preview = st.plan_move(&games, &c).unwrap();
    // «A» leaves while the first game moves: a rename is instant, so the
    // drive is told gone from inside the run.
    let gone = f.id(&st, "A");
    let rec = Recorder::with(&st, move |st| st.location_gone(&gone));
    st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
    let end = rec.end();
    let report = end.report.unwrap();
    if end.job.is_none() {
        // Paused before anything was journaled.
        assert_eq!(end.state, OrganizeJobState::Failed);
    } else {
        assert_eq!(end.state, OrganizeJobState::Paused);
        assert_eq!(report.pause_reason, Some(ItemErrorKind::VolumeGone));
    }
    // Gamma's leg never began, and the report says so.
    let last = preview.legs[1].games[0].item;
    assert!(report.items.iter().any(|i| i.item == last
        && i.status
            == ItemStatus::Skipped {
                reason: SkipReason::Cancelled
            }));
    assert!(!report.resumable_items.contains(&last));
    assert!(at(&f, "B", "Gamma"));
    assert_eq!(game(&st, "Gamma").1, f.id(&st, "B"));
}

#[test]
fn unplugged_drive_pauses_the_move_and_resume_finishes_it() {
    let (f, st) = three();
    let c = f.id(&st, "C");
    let games = [game(&st, "Alpha").0, game(&st, "Beta").0];
    let preview = st.plan_move(&games, &c).unwrap();
    let gone = c.clone();
    let rec = Recorder::with(&st, move |st| st.location_gone(&gone));
    st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
    let end = rec.end();
    assert_eq!(end.state, OrganizeJobState::Paused, "{:?}", end.error);
    let job = end.job.unwrap();
    let removed = st.remove_library_location(&c, true);
    assert!(matches!(removed, Err(IpcError::LocationBusy { .. })));

    st.open_my_library(&mut |_| {}).unwrap();
    let rec = Arc::new(Recorder::default());
    st.organize_resume(&job, rec.clone()).unwrap();
    let end = rec.end();
    assert_eq!(end.state, OrganizeJobState::Done, "{:?}", end.error);
    assert_eq!(end.report.unwrap().moved, 2);
    assert_eq!(game(&st, "Alpha"), (games[0].clone(), c.clone()));
    assert_eq!(game(&st, "Beta"), (games[1].clone(), c));
}

#[test]
fn resume_at_another_mount_is_location_moved() {
    let (f, st) = three();
    let c = f.id(&st, "C");
    let preview = st
        .plan_move(&[game(&st, "Alpha").0, game(&st, "Beta").0], &c)
        .unwrap();
    let gone = c.clone();
    let rec = Recorder::with(&st, move |st| st.location_gone(&gone));
    st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
    let job = rec.end().job.unwrap();
    f.unplug("C");
    let away = st.organize_resume(&job, Arc::new(Recorder::default()));
    assert!(
        matches!(away, Err(IpcError::LocationOffline { .. })),
        "{away:?}"
    );
    f.plug_at("C", "C 1");
    let moved = st.organize_resume(&job, Arc::new(Recorder::default()));
    let Err(IpcError::LocationMoved { path, .. }) = moved else {
        panic!("{moved:?}");
    };
    assert_eq!(Path::new(&path), f.root("C 1"));
}

#[test]
fn undo_restores_rows_and_view() {
    let (f, st) = three();
    let (alpha, gamma) = (game(&st, "Alpha"), game(&st, "Gamma"));
    let c = f.id(&st, "C");
    let preview = st
        .plan_move(&[alpha.0.clone(), gamma.0.clone()], &c)
        .unwrap();
    let rec = Arc::new(Recorder::default());
    st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
    let job = rec.end().job.unwrap();

    // The whole group: both journals.
    let undone = st.organize_undo(&job, false).unwrap();
    assert_eq!(undone.report.len(), 2);
    assert_eq!(undone.later_jobs, []);
    assert!(at(&f, "A", "Alpha") && at(&f, "B", "Gamma"));
    assert!(!at(&f, "C", "Alpha") && !at(&f, "C", "Gamma"));
    assert_eq!(game(&st, "Alpha"), alpha);
    assert_eq!(game(&st, "Gamma"), gamma);
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let entry = view
        .entries
        .iter()
        .find(|e| e.name.starts_with("Alpha"))
        .unwrap();
    assert_eq!(
        (entry.location, entry.game_id.as_ref()),
        (0, Some(&alpha.0))
    );
}

#[test]
fn undo_with_a_disk_away_is_refused_whole() {
    let (f, st) = three();
    let c = f.id(&st, "C");
    let preview = st
        .plan_move(&[game(&st, "Alpha").0, game(&st, "Gamma").0], &c)
        .unwrap();
    let rec = Arc::new(Recorder::default());
    st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
    let job = rec.end().job.unwrap();
    f.unplug("A");
    assert!(matches!(
        st.organize_undo(&job, false),
        Err(IpcError::LocationOffline { .. })
    ));
    assert!(at(&f, "C", "Alpha") && at(&f, "C", "Gamma"));
}

#[test]
fn open_settles_before_scanning() {
    let (f, st) = three();
    let (alpha, _) = game(&st, "Alpha");
    let c = f.id(&st, "C");
    let preview = st.plan_move(std::slice::from_ref(&alpha), &c).unwrap();
    let rec = Arc::new(Recorder::default());
    st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
    rec.end();
    // As a crash between the files and the database leaves it.
    let a = f.id(&st, "A");
    {
        let db = f.db(&st);
        db.conn()
            .execute_batch(&format!(
                "UPDATE games SET root_id = '{a}' WHERE id = '{alpha}';
                 UPDATE files SET root_id = '{a}' WHERE game_id = '{alpha}';
                 UPDATE imports SET settled = 0;"
            ))
            .unwrap();
    }
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let here: Vec<_> = view
        .entries
        .iter()
        .filter(|e| e.name.starts_with("Alpha"))
        .collect();
    assert_eq!(here.len(), 1);
    assert_eq!(here[0].game_id.as_ref(), Some(&alpha));
    assert_eq!(game(&st, "Alpha"), (alpha, c));
}

#[test]
fn refresh_is_refused_while_moving() {
    let (f, st) = three();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let c = f.id(&st, "C");
    let preview = st.plan_move(&[game(&st, "Alpha").0], &c).unwrap();
    let seen: Arc<Mutex<Vec<IpcError>>> = Arc::default();
    let (seen2, c2, generation) = (seen.clone(), c.clone(), view.generation);
    let rec = Recorder::with(&st, move |st| {
        let mut seen = seen2.lock().unwrap();
        seen.push(
            st.refresh_location(generation, &c2, &mut |_| {})
                .unwrap_err(),
        );
        seen.push(st.location_problems(&c2).unwrap_err());
    });
    st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
    rec.end();
    let seen = seen.lock().unwrap();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|e| *e == IpcError::JobRunning), "{seen:?}");
}

#[test]
fn history_names_both_locations() {
    let (f, st) = three();
    let c = f.id(&st, "C");
    let preview = st
        .plan_move(&[game(&st, "Alpha").0, game(&st, "Beta").0], &c)
        .unwrap();
    let rec = Arc::new(Recorder::default());
    st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
    rec.end();
    let row = st.job_history().unwrap().remove(0);
    let moved = row.moved.unwrap();
    assert_eq!((moved.from.as_str(), moved.to.as_str()), ("A", "C"));
    assert_eq!(moved.games, 2);
}

fn default_follows(stopped: bool) {
    let f = Fx::new(&["A", "B"]);
    for (rev, tag) in [("", 1), (" (Rev 1)", 2)] {
        write(
            &f.root("A"),
            &format!("GBA/Alpha (USA){rev}.gba"),
            &fixtures::gba_tagged(tag),
        );
    }
    let st = f.library(&["A", "B"]);
    let chosen = "GBA/Alpha (USA).gba";
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let id = view
        .entries
        .iter()
        .find(|e| e.rel_path == chosen)
        .unwrap()
        .id;
    st.set_default_revision(view.generation, id).unwrap();
    let group = st
        .settings()
        .revision_defaults_of(&f.root("A"))
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone();
    let games: Vec<String> = st
        .library_storage()
        .unwrap()
        .storage
        .games
        .into_iter()
        .map(|g| g.id)
        .collect();
    let preview = st.plan_move(&games, &f.id(&st, "B")).unwrap();
    if stopped {
        // The rows are written and the end of the move is not, as when
        // the disk of the library fills up between them.
        f.db(&st)
            .conn()
            .execute_batch(
                "CREATE TRIGGER stop BEFORE UPDATE OF settled ON imports WHEN NEW.settled = 1
                 BEGIN SELECT RAISE(ABORT, 'stopped'); END",
            )
            .unwrap();
    }
    let rec = Arc::new(Recorder::default());
    st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
    assert_eq!(rec.end().state, OrganizeJobState::Done);
    if stopped {
        assert_eq!(st.settings().revision_default(&f.root("B"), &group), None);
        f.db(&st).conn().execute_batch("DROP TRIGGER stop").unwrap();
        st.open_my_library(&mut |_| {}).unwrap();
    }
    assert_eq!(
        st.settings().revision_default(&f.root("B"), &group),
        Some(chosen)
    );
}

#[test]
fn default_revision_follows() {
    default_follows(false);
}

/// The games were committed by a run that stopped before it told the
/// settings: the next one does.
#[test]
fn default_revision_follows_after_a_settle_that_stopped() {
    default_follows(true);
}

/// A game with two updates whose names only differ in the version.
fn updates(f: &Fx) {
    let g = "Switch/Aurora";
    write(&f.root("A"), &format!("{g}/Aurora.nsp"), &[1; 4000]);
    for (v, n) in [("65536", 300), ("131072", 200)] {
        write(
            &f.root("A"),
            &format!("{g}/Updates/Aurora [v{v}].nsp"),
            &nsp(&[("a.nca", &vec![2; n])]).bytes(),
        );
    }
}

#[test]
fn reclaim_sends_old_updates_to_the_trash_and_undo_brings_them_back() {
    let f = Fx::new(&["A"]);
    updates(&f);
    let st = f.library(&["A"]);
    let items = st.reclaim_suggestions().unwrap();
    assert_eq!(items.len(), 1, "{items:?}");
    let old = nsp(&[("a.nca", &[2; 300])]).bytes();
    assert_eq!(items[0].bytes, old.len() as u64);
    let old = f.root("A").join(&items[0].files[0]);
    let rec = Arc::new(Recorder::default());
    st.apply_reclaim(&[items[0].id.clone()], true, rec.clone())
        .unwrap();
    let end = rec.end();
    assert_eq!(end.state, OrganizeJobState::Done, "{:?}", end.error);
    assert_eq!(end.report.unwrap().set_aside, 1);
    assert!(!old.exists());
    assert_eq!(st.reclaim_suggestions().unwrap(), []);
    // What the user set aside is not a missing file.
    let a = f.id(&st, "A");
    assert!(st.location_problems(&a).unwrap().is_empty());
    let history = st.job_history().unwrap();
    assert_eq!((history[0].reclaimed, &history[0].moved), (Some(1), &None));

    st.organize_undo(&end.job.unwrap(), false).unwrap();
    assert!(old.is_file());
    assert_eq!(st.reclaim_suggestions().unwrap().len(), 1);
}

#[test]
fn connected_locations_without_a_trash_are_named() {
    let f = Fx::new(&["A", "B"]);
    let st = f.library(&["A", "B"]);
    assert_eq!(
        st.library_storage().unwrap().without_trash,
        Vec::<String>::new()
    );
    let b = f.id(&st, "B");
    drop(st);
    let st = AppState::new(
        f.base.join("config"),
        FillConfig::new(f.base.join("cache"), f.base.join("data")),
    )
    .with_volume_resolver(f.resolver.clone())
    .with_trash(Arc::new(FakeTrash::unavailable(f.base.join("trash"))));
    f.unplug("A");
    assert_eq!(st.library_storage().unwrap().without_trash, [b]);
}

#[test]
fn a_suggestion_that_is_gone_is_refused() {
    let f = Fx::new(&["A"]);
    updates(&f);
    let st = f.library(&["A"]);
    let gone = st.apply_reclaim(&["nope".into()], true, Arc::new(Recorder::default()));
    assert!(matches!(gone, Err(IpcError::BadRequest(_))));
}

#[test]
fn verify_lists_what_the_last_scan_does_not_find() {
    let (f, st) = three();
    let a = f.id(&st, "A");
    assert!(st.location_problems(&a).unwrap().is_empty());
    fs::remove_file(f.root("A").join("GBA/Alpha (USA).gba")).unwrap();
    let p = st.location_problems(&a).unwrap();
    assert_eq!(p.missing.len(), 1);
    assert_eq!(p.missing[0].rel_path, "GBA/Alpha (USA).gba");
    f.unplug("A");
    assert!(matches!(
        st.location_problems(&a),
        Err(IpcError::LocationOffline { .. })
    ));
}

#[test]
fn removing_a_location_with_games_asks_first_and_keeps_the_files() {
    let (f, st) = three();
    let b = f.id(&st, "B");
    assert_eq!(
        st.remove_library_location(&b, false).unwrap_err(),
        IpcError::RootHasGames
    );
    let home = st.remove_library_location(&b, true).unwrap();
    assert_eq!(home.roots.len(), 2);
    assert!(at(&f, "B", "Gamma"));
}

#[test]
fn two_locations_of_one_disk_give_one_notice() {
    let f = Fx::new(&["A"]);
    fs::create_dir_all(f.base.join("A/Two")).unwrap();
    let st = f.library(&["A"]);
    // From before the rule: written straight into the database.
    f.db(&st)
        .conn()
        .execute(
            "INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path, last_path, added_at)
             SELECT 'old', library_id, 1, volume_id, 0, 'Two', ?1, added_at FROM roots LIMIT 1",
            [f.base.join("A/Two").display().to_string()],
        )
        .unwrap();
    let view = st.library_storage().unwrap();
    assert_eq!(view.storage.notices.len(), 1);
    let volume = view.storage.notices[0].volume_id.clone();
    assert_eq!(st.dismiss_disk_notice(&volume).unwrap().storage.notices, []);
}

/// Puts another disk at the path of `disk`, with a folder of the same name.
fn swap(f: &Fx, disk: &str) {
    f.resolver.unmount(&f.base.join(disk));
    f.resolver.mount(&f.base.join(disk), "uuid:OTHER");
}

fn moved(f: &Fx, st: &Arc<AppState>, titles: &[&str], to: &str) -> OrganizeJobView {
    let games: Vec<String> = titles.iter().map(|t| game(st, t).0).collect();
    let preview = st.plan_move(&games, &f.id(st, to)).unwrap();
    let rec = Arc::new(Recorder::default());
    st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
    rec.end()
}

/// What was planned for a disk is not written to the one that took its
/// place, whether the app noticed the change or not.
#[test]
fn a_disk_swapped_after_the_preview_takes_nothing() {
    for noticed in [false, true] {
        let (f, st) = three();
        let c = f.id(&st, "C");
        let games = [game(&st, "Alpha").0, game(&st, "Gamma").0];
        let preview = st.plan_move(&games, &c).unwrap();
        swap(&f, "C");
        let rec = Arc::new(Recorder::default());
        if noticed {
            st.location_gone(&c);
            let err = st.apply_move(preview.plan_id, None, rec).unwrap_err();
            assert_eq!(err, IpcError::NoPlan);
        } else {
            let started = st.apply_move(preview.plan_id, None, rec.clone());
            if started.is_ok() {
                let end = rec.end();
                assert_ne!(end.state, OrganizeJobState::Done);
                assert_eq!(end.report.map_or(0, |r| r.moved), 0);
            }
        }
        assert!(at(&f, "A", "Alpha") && at(&f, "B", "Gamma"));
        assert!(!f.root("C").join("GBA").exists(), "nothing was written");
    }
}

/// The disk of the second leg is swapped while the first one runs.
#[test]
fn a_disk_swapped_between_two_legs_keeps_its_games() {
    let (f, st) = three();
    let c = f.id(&st, "C");
    let games = [game(&st, "Alpha").0, game(&st, "Gamma").0];
    let preview = st.plan_move(&games, &c).unwrap();
    let (resolver, b) = (f.resolver.clone(), f.base.join("B"));
    let rec = Recorder::with(&st, move |_| {
        resolver.unmount(&b);
        resolver.mount(&b, "uuid:OTHER");
    });
    st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
    let report = rec.end().report.unwrap();
    assert_eq!(report.moved, 1);
    let last = preview.legs[1].games[0].item;
    let status = &report.items.iter().find(|i| i.item == last).unwrap().status;
    assert!(
        matches!(
            status,
            ItemStatus::Failed {
                kind: ItemErrorKind::VolumeGone,
                ..
            }
        ),
        "{status:?}"
    );
    assert!(at(&f, "C", "Alpha") && at(&f, "B", "Gamma"));
}

/// Undoing a job with the ones after it looks at every disk first.
#[test]
fn undo_with_later_jobs_checks_every_disk_first() {
    let (f, st) = three();
    let first = moved(&f, &st, &["Alpha"], "B").job.unwrap();
    moved(&f, &st, &["Alpha"], "C");
    swap(&f, "C");
    let told = st.organize_undo(&first, false);
    assert!(matches!(told, Err(IpcError::LaterJobs(_))), "{told:?}");
    let refused = st.organize_undo(&first, true);
    assert!(
        matches!(refused, Err(IpcError::LocationOffline { .. })),
        "{refused:?}"
    );
    assert!(at(&f, "C", "Alpha") && !at(&f, "A", "Alpha"));
    assert!(st.job_history().unwrap().iter().all(|j| !j.undone));
}

/// One journal of a group cannot be undone: the ones before it were, and
/// the library says so.
#[cfg(unix)]
#[test]
fn an_undo_that_stops_halfway_keeps_what_it_did() {
    use std::os::unix::fs::PermissionsExt;
    let (f, st) = three();
    let end = moved(&f, &st, &["Alpha", "Gamma"], "C");
    // Alpha's leg was the first and is undone last.
    let gba = f.root("A").join("GBA");
    let mode = |m| fs::set_permissions(&gba, fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    let stopped = st.organize_undo(&end.job.unwrap(), false);
    mode(0o755);
    assert!(stopped.is_err(), "{stopped:?}");
    let back = [at(&f, "A", "Alpha"), at(&f, "B", "Gamma")];
    assert_eq!(back, [false, true]);
    // Every row is where its file is.
    for (title, home, back) in [("Alpha", "A", back[0]), ("Gamma", "B", back[1])] {
        let there = if back { home } else { "C" };
        assert_eq!(game(&st, title).1, f.id(&st, there), "{title}");
    }
}

/// Moves Alpha from «A» to «C» and answers with the job.
fn alpha_in_c(f: &Fx, st: &Arc<AppState>) -> String {
    let preview = st
        .plan_move(&[game(st, "Alpha").0], &f.id(st, "C"))
        .unwrap();
    let rec = Arc::new(Recorder::default());
    st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
    rec.end().job.unwrap()
}

/// Another disk, with a copy of everything on «C», takes its place.
fn swap_c(f: &Fx, id: &str) {
    f.unplug("C");
    fs::create_dir_all(f.root("C").join("GBA")).unwrap();
    for e in fs::read_dir(f.base.join("C-away/R/GBA")).unwrap().flatten() {
        fs::copy(e.path(), f.root("C").join("GBA").join(e.file_name())).unwrap();
    }
    f.resolver.mount(&f.base.join("C"), id);
}

fn swap_c_back(f: &Fx) {
    f.resolver.unmount(&f.base.join("C"));
    fs::rename(f.base.join("C"), f.base.join("C-other")).unwrap();
    f.plug_at("C", "C");
}

fn refused(st: &AppState, f: &Fx, job: &str) {
    let undone = st.organize_undo(job, false);
    let Err(IpcError::DiskUnconfirmed { path }) = undone else {
        panic!("{undone:?}");
    };
    assert_eq!(Path::new(&path), f.root("C"));
    assert!(at(f, "C", "Alpha") && !at(f, "A", "Alpha"));
}

#[test]
fn undo_of_a_removed_location_asks_for_its_own_disk() {
    let (f, st) = three();
    let job = alpha_in_c(&f, &st);
    let c = f.id(&st, "C");
    st.remove_library_location(&c, true).unwrap();
    swap_c(&f, "uuid:OTHER");
    refused(&st, &f, &job);
    swap_c_back(&f);
    st.organize_undo(&job, false).unwrap();
    assert!(at(&f, "A", "Alpha") && !at(&f, "C", "Alpha"));
}

#[test]
fn undo_after_the_path_was_added_again_with_another_disk_is_refused() {
    let (f, st) = three();
    let job = alpha_in_c(&f, &st);
    let c = f.id(&st, "C");
    st.remove_library_location(&c, true).unwrap();
    swap_c(&f, "uuid:OTHER");
    st.add_library_location(&f.root("C").display().to_string())
        .unwrap();
    refused(&st, &f, &job);
}

#[test]
fn undo_after_the_same_disk_was_added_again_works() {
    let (f, st) = three();
    let job = alpha_in_c(&f, &st);
    let c = f.id(&st, "C");
    st.remove_library_location(&c, true).unwrap();
    st.add_library_location(&f.root("C").display().to_string())
        .unwrap();
    st.organize_undo(&job, false).unwrap();
    assert!(at(&f, "A", "Alpha") && !at(&f, "C", "Alpha"));
}

#[test]
fn undo_without_a_library_still_asks_for_the_disk() {
    let (f, st) = three();
    let job = alpha_in_c(&f, &st);
    fs::remove_dir_all(st.library_dir()).unwrap();
    swap_c(&f, "uuid:OTHER");
    refused(&st, &f, &job);
    swap_c_back(&f);
    st.organize_undo(&job, false).unwrap();
    assert!(at(&f, "A", "Alpha"));
}

#[test]
fn resume_of_a_removed_location_asks_for_its_own_disk() {
    let (f, st) = three();
    let c = f.id(&st, "C");
    let games = [game(&st, "Alpha").0, game(&st, "Beta").0];
    let preview = st.plan_move(&games, &c).unwrap();
    let gone = c.clone();
    let rec = Recorder::with(&st, move |st| st.location_gone(&gone));
    st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
    let job = rec.end().job.unwrap();
    // The library is another one now: it knows nothing of the job.
    fs::remove_dir_all(st.library_dir()).unwrap();
    swap_c(&f, "uuid:OTHER");
    let resumed = st.organize_resume(&job, Arc::new(Recorder::default()));
    assert!(
        matches!(resumed, Err(IpcError::DiskUnconfirmed { .. })),
        "{resumed:?}"
    );
}

/// A volume the system cannot name has the id of whatever is mounted
/// there: its games tell it from another one.
#[cfg(unix)]
#[test]
fn undo_on_a_volume_without_identity_needs_its_games() {
    let f = Fx::new(&["A", "B", "C"]);
    gba(&f, "A", "Alpha", 1);
    for (n, g) in ["Gamma", "Delta", "Sigma"].iter().enumerate() {
        gba(&f, "C", g, n as u8 + 3);
    }
    let id = format!("path:{}", f.base.join("C").display());
    f.resolver.unmount(&f.base.join("C"));
    f.resolver.mount(&f.base.join("C"), &id);
    f.resolver.set_space(&id, 1_000_000_000, 900_000_000);
    let st = f.library(&["A", "B", "C"]);
    let job = alpha_in_c(&f, &st);

    // Another share with other games.
    f.unplug("C");
    gba(&f, "C", "Zeta", 5);
    f.resolver.mount(&f.base.join("C"), &id);
    let undone = st.organize_undo(&job, false);
    assert!(
        matches!(undone, Err(IpcError::DiskUnconfirmed { .. })),
        "{undone:?}"
    );
    f.resolver.unmount(&f.base.join("C"));
    fs::rename(f.base.join("C"), f.base.join("C-other")).unwrap();

    // The same games under another folder number, as after a remount.
    swap_in_again(&f);
    f.resolver.mount(&f.base.join("C"), &id);
    st.organize_undo(&job, false).unwrap();
    assert!(at(&f, "A", "Alpha") && !at(&f, "C", "Alpha"));
}

/// The games of the drive that went away, under a new folder.
#[cfg(unix)]
fn swap_in_again(f: &Fx) {
    let (from, to) = (f.base.join("C-away/R/GBA"), f.root("C").join("GBA"));
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::rename(from, to).unwrap();
}

/// «Deshacer» again after one that stopped halfway: the view keeps the id
/// of the job, whose own journal may be the one already undone.
#[cfg(unix)]
#[test]
fn undo_goes_on_with_a_group_that_stopped_halfway() {
    use std::os::unix::fs::PermissionsExt;
    for blocked in ["A", "B"] {
        let (f, st) = three();
        let c = f.id(&st, "C");
        let games = [game(&st, "Alpha").0, game(&st, "Gamma").0];
        let preview = st.plan_move(&games, &c).unwrap();
        let rec = Arc::new(Recorder::default());
        st.apply_move(preview.plan_id, None, rec.clone()).unwrap();
        let job = rec.end().job.unwrap();
        let mode = |m| {
            let dir = f.root(blocked).join("GBA");
            fs::set_permissions(dir, fs::Permissions::from_mode(m)).unwrap();
        };
        mode(0o555);
        let stopped = st.organize_undo(&job, false);
        mode(0o755);
        assert!(stopped.is_err(), "{stopped:?}");
        st.organize_undo(&job, false).unwrap();
        assert!(at(&f, "A", "Alpha") && at(&f, "B", "Gamma"), "{blocked}");
        assert_eq!(game(&st, "Alpha").1, f.id(&st, "A"));
        assert_eq!(game(&st, "Gamma").1, f.id(&st, "B"));
        assert!(matches!(
            st.organize_undo(&job, false),
            Err(IpcError::NothingToUndo)
        ));
    }
}

/// A change to a game's extras is undone from the job history too.
#[test]
fn undo_of_an_extras_job_asks_for_its_own_disk() {
    use coverly_roms_lib::library::extras::ExtrasAction;
    let f = Fx::new(&["A", "C"]);
    gba(&f, "A", "Beta", 2);
    let dir = "3DS/Alpha (USA)";
    write(&f.root("C"), &format!("{dir}/Alpha (USA).cia"), &[1; 64]);
    write(&f.root("C"), &format!("{dir}/Extras/note.txt"), b"hi");
    let st = f.library(&["A", "C"]);
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let alpha = view.entries.iter().find(|e| e.location == 1).unwrap().id;
    let rev = st.extras_list(view.generation, alpha).unwrap().rev;
    let action = ExtrasAction::CategoryCreate {
        name: "Mapas".into(),
    };
    st.extras_write(view.generation, alpha, rev, action)
        .unwrap();
    let history = st.job_history().unwrap();
    let job = history
        .iter()
        .find(|j| j.kind == coverly_core::write::JobKind::Extras)
        .unwrap()
        .job
        .clone();
    let c = f.id(&st, "C");
    st.remove_library_location(&c, true).unwrap();
    // Another disk with a folder of the same name.
    let made = format!("{dir}/Extras/Mapas");
    f.unplug("C");
    fs::create_dir_all(f.root("C").join(&made)).unwrap();
    f.resolver.mount(&f.base.join("C"), "uuid:OTHER");
    let undone = st.organize_undo(&job, false);
    assert!(
        matches!(undone, Err(IpcError::DiskUnconfirmed { .. })),
        "{undone:?}"
    );
    assert!(f.root("C").join(&made).is_dir());
}

/// The toast's «Deshacer» asks for the disk too: another one there may
/// have a game folder of the same name.
#[test]
fn undo_from_the_extras_panel_asks_for_its_own_disk() {
    use coverly_roms_lib::library::extras::ExtrasAction;
    let f = Fx::new(&["A", "C"]);
    gba(&f, "A", "Beta", 2);
    let dir = "3DS/Alpha (USA)";
    write(&f.root("C"), &format!("{dir}/Alpha (USA).cia"), &[1; 64]);
    write(&f.root("C"), &format!("{dir}/Extras/note.txt"), b"hi");
    let st = f.library(&["A", "C"]);
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let alpha = view.entries.iter().find(|e| e.location == 1).unwrap().id;
    let rev = st.extras_list(view.generation, alpha).unwrap().rev;
    let action = ExtrasAction::CategoryCreate {
        name: "Mapas".into(),
    };
    st.extras_write(view.generation, alpha, rev, action)
        .unwrap();
    let history = st.job_history().unwrap();
    let job = history
        .iter()
        .find(|j| j.kind == coverly_core::write::JobKind::Extras)
        .unwrap()
        .job
        .clone();
    let made = format!("{dir}/Extras/Mapas");
    f.unplug("C");
    write(&f.root("C"), &format!("{dir}/Alpha (USA).cia"), &[1; 64]);
    fs::create_dir_all(f.root("C").join(&made)).unwrap();
    f.resolver.mount(&f.base.join("C"), "uuid:OTHER");
    let undone = st.extras_undo(view.generation, alpha, &job).map(|u| u.job);
    assert!(undone.is_err(), "{undone:?}");
    assert!(f.root("C").join(&made).is_dir());
}

fn tagged(f: &Fx, st: &Arc<AppState>, id: &str) {
    let sql = format!(
        "INSERT INTO tags SELECT 'tt', id, 'tt', 'tt', 1, 1 FROM libraries;
         INSERT INTO game_tags VALUES ('{id}', 'tt', 1);"
    );
    f.db(st).conn().execute_batch(&sql).unwrap();
}

/// Location, missing and tags of every row of the game.
fn rows(f: &Fx, st: &Arc<AppState>, title: &str) -> Vec<(String, bool, i64)> {
    let db = f.db(st);
    let sql = "SELECT g.root_id, g.missing_since IS NOT NULL,
                      (SELECT count(*) FROM game_tags t WHERE t.game_id = g.id)
               FROM games g WHERE g.title LIKE ?1 || '%'";
    let mut q = db.conn().prepare(sql).unwrap();
    q.query_map([title], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// Two moves of one game undone together: its row goes back with it.
#[test]
fn a_chain_of_moves_undone_at_once_keeps_the_tags() {
    let (f, st) = three();
    tagged(&f, &st, &game(&st, "Alpha").0);
    let first = moved(&f, &st, &["Alpha"], "B").job.unwrap();
    moved(&f, &st, &["Alpha"], "C");
    st.organize_undo(&first, true).unwrap();
    st.open_my_library(&mut |_| {}).unwrap();
    assert!(at(&f, "A", "Alpha"));
    assert_eq!(rows(&f, &st, "Alpha"), [(f.id(&st, "A"), false, 1)]);
}

/// A crash before the library knew which job the move was.
#[test]
fn a_move_the_library_lost_the_job_of_is_undone_with_its_tags() {
    let (f, st) = three();
    tagged(&f, &st, &game(&st, "Alpha").0);
    let stop = "CREATE TRIGGER s BEFORE UPDATE OF job_id ON imports
                WHEN OLD.status = 'applying' AND NEW.job_id IS NOT NULL
                 AND NEW.status = 'applying'
                BEGIN SELECT RAISE(ABORT, 'x'); END";
    f.db(&st).conn().execute_batch(stop).unwrap();
    let job = moved(&f, &st, &["Alpha"], "C").job.unwrap();
    f.db(&st).conn().execute_batch("DROP TRIGGER s").unwrap();
    let st = f.state();
    st.open_my_library(&mut |_| {}).unwrap();
    assert_eq!(rows(&f, &st, "Alpha"), [(f.id(&st, "C"), false, 1)]);
    st.organize_undo(&job, false).unwrap();
    st.open_my_library(&mut |_| {}).unwrap();
    assert!(at(&f, "A", "Alpha"));
    assert_eq!(rows(&f, &st, "Alpha"), [(f.id(&st, "A"), false, 1)]);
}

/// The first move of the day copies the library's database once it has
/// looked at the disks: another one that takes the path of «C» meanwhile
/// gets nothing, and the game can be moved once the right one is back. So
/// does one that takes it right after the last look.
#[test]
fn a_move_looks_at_the_disks_after_the_copy_of_the_database() {
    for after_the_look in [false, true] {
        move_with_a_swap(after_the_look);
    }
}

fn move_with_a_swap(after_the_look: bool) {
    let (f, st) = three();
    let backups = st.library_dir().join("backups");
    drop(st);
    let during = Arc::new(common::DuringTheClaim {
        volumes: f.resolver.clone(),
        backups: backups.clone(),
        act: Mutex::new(None),
        last: after_the_look.then(|| f.root("A")),
    });
    let st = Arc::new(
        AppState::new(
            f.base.join("config"),
            FillConfig::new(f.base.join("cache"), f.base.join("data")),
        )
        .with_volume_resolver(during.clone())
        .with_trash(Arc::new(FakeTrash::new(f.base.join("trash")))),
    );
    st.open_my_library(&mut |_| {}).unwrap();
    let preview = st
        .plan_move(&[game(&st, "Alpha").0], &f.id(&st, "C"))
        .unwrap();
    let _ = fs::remove_dir_all(&backups);
    let (base, volumes) = (f.base.clone(), f.resolver.clone());
    *during.act.lock().unwrap() = Some(Box::new(move || {
        volumes.unmount(&base.join("C"));
        fs::rename(base.join("C"), base.join("C-away")).unwrap();
        fs::create_dir_all(base.join("C/R")).unwrap();
        volumes.mount(&base.join("C"), "uuid:OTHER");
    }));
    let rec = Arc::new(Recorder::default());
    match st.apply_move(preview.plan_id, None, rec.clone()) {
        Err(e) => assert!(matches!(e, IpcError::DiskUnconfirmed { .. }), "{e:?}"),
        Ok(_) => assert!(after_the_look && rec.end().error.is_some()),
    }
    assert!(at(&f, "A", "Alpha") && !at(&f, "C", "Alpha"));
    swap_c_back(&f);
    alpha_in_c(&f, &st);
    assert!(at(&f, "C", "Alpha") && !at(&f, "A", "Alpha"));
}
