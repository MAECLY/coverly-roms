//! A library with several locations, each on its own fake volume, scanned
//! for real: shared by the tests that move games between them.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use coverly_core::art::choices::{ArtChoices, CHOICES_FILE};
use coverly_core::identify::overrides::{Overrides, OVERRIDES_FILE};
use coverly_core::library::import::{ImportCounts, ImportStatus};
use coverly_core::library::moves::{
    plan_move, settle_moved_games, MoveLeg, MovePreview, MoveRequest, Settled,
};
use coverly_core::library::snapshot;
use coverly_core::library::{ForbiddenDirs, LibraryDb, LibraryDbError};
use coverly_core::organize::{
    apply_organize, resume_organize, ApplyEnv, ApplyError, ImportTag, OrganizeReport,
};
use coverly_core::profiles::{builtin_profiles, Profile};
use coverly_core::scan::ScanOptions;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::CopyStage;
use std::sync::atomic::AtomicBool;
use tempfile::TempDir;

pub struct Fx {
    pub tmp: TempDir,
    pub base: PathBuf,
    pub db: LibraryDb,
    pub fake: FakeResolver,
    pub systems: SystemDb,
    pub layout: Profile,
}

pub fn layout() -> Profile {
    builtin_profiles()
        .into_iter()
        .find(|p| p.id == "coverly-library")
        .unwrap()
}

/// One location per name, in its own fake volume with plenty of room.
pub fn fx(disks: &[&str]) -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let mut db = LibraryDb::open(&base.join("db")).unwrap();
    std::fs::create_dir_all(base.join("data")).unwrap();
    let fake = FakeResolver::new([(base.as_path(), "uuid:DISK")]);
    let mut roots = Vec::new();
    for name in disks {
        let root = base.join(name).join("R");
        std::fs::create_dir_all(&root).unwrap();
        fake.mount(&base.join(name), &format!("uuid:{name}"));
        fake.set_space(&format!("uuid:{name}"), 1_000_000_000, 900_000_000);
        roots.push(root);
    }
    db.create_library(
        "Mi biblioteca",
        "coverly-library",
        &roots,
        &["coverly-library".to_string()],
        &ForbiddenDirs::default(),
        &fake,
    )
    .unwrap();
    Fx {
        tmp,
        base,
        db,
        fake,
        systems: SystemDb::builtin(),
        layout: layout(),
    }
}

impl Fx {
    pub fn root(&self, disk: &str) -> PathBuf {
        self.base.join(disk).join("R")
    }

    pub fn id(&self, disk: &str) -> String {
        let root = self.root(disk);
        self.db
            .roots(&self.fake)
            .unwrap()
            .into_iter()
            .find(|r| r.last_path == root)
            .unwrap()
            .id
    }

    pub fn put(&self, disk: &str, rel: &str, body: &[u8]) -> PathBuf {
        let path = self.root(disk).join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
        path
    }

    /// Reads the location again.
    pub fn rescan(&mut self, disk: &str, now: i64) {
        let scanned = snapshot::scan_root(
            &self.root(disk),
            &self.layout,
            &self.systems,
            &ScanOptions::default(),
        );
        let id = self.id(disk);
        snapshot::sync(&mut self.db, &id, &scanned, now).unwrap();
    }

    /// The id of the game at `rel` of `disk`.
    pub fn game(&self, disk: &str, rel: &str) -> String {
        let map = self.db.game_ids_by_path(&self.id(disk)).unwrap();
        map.get(rel)
            .unwrap_or_else(|| panic!("{rel} not in {:?}", map.keys()))
            .0
            .clone()
    }

    pub fn plan(&self, games: &[&str], to: &str) -> Result<MovePreview, LibraryDbError> {
        self.plan_exts(games, to, &[])
    }

    pub fn plan_exts(
        &self,
        games: &[&str],
        to: &str,
        exts: &[String],
    ) -> Result<MovePreview, LibraryDbError> {
        self.plan_in(&self.data(), games, to, exts)
    }

    /// Plans without a look at the jobs, as older versions did. They moved on
    /// a game that another move had left halfway, and what they left has to
    /// be followed too.
    pub fn plan_unaware(&self, game: &str, to: &str) -> Result<MovePreview, LibraryDbError> {
        self.plan_in(&self.base.join("no-jobs"), &[game], to, &[])
    }

    fn plan_in(
        &self,
        data: &Path,
        games: &[&str],
        to: &str,
        exts: &[String],
    ) -> Result<MovePreview, LibraryDbError> {
        plan_move(
            &self.db,
            &self.fake,
            &self.layout,
            &self.systems,
            exts,
            data,
            &MoveRequest {
                games: games.iter().map(|g| g.to_string()).collect(),
                to: self.id(to),
            },
        )
    }

    pub fn unplug(&self, disk: &str) {
        self.fake.unmount(&self.base.join(disk));
        std::fs::rename(self.base.join(disk), self.base.join(format!("{disk}-away"))).unwrap();
    }

    pub fn plug(&self, disk: &str) {
        std::fs::rename(self.base.join(format!("{disk}-away")), self.base.join(disk)).unwrap();
        self.fake
            .mount(&self.base.join(disk), &format!("uuid:{disk}"));
    }
}

/// Every rename is across disks, as between two real volumes.
pub fn across(stage: CopyStage, _: &Path) -> Option<std::io::Error> {
    (stage == CopyStage::Rename).then(|| std::io::Error::from(std::io::ErrorKind::CrossesDevices))
}

impl Fx {
    pub fn data(&self) -> PathBuf {
        self.base.join("data")
    }

    pub fn with_env<T>(&self, f: impl FnOnce(&ApplyEnv) -> T) -> T {
        let cancel = AtomicBool::new(false);
        let trash = FakeTrash::new(self.base.join("trash"));
        let data = self.data();
        f(&ApplyEnv {
            data_dir: &data,
            progress: &|_| {},
            cancel: &cancel,
            trash: &trash,
            tools: None,
            overrides_dir: None,
            tag: Default::default(),
            volume_lost: None,
        })
    }

    /// Applies a plan as it is.
    pub fn apply_plan(
        &self,
        plan: &coverly_core::organize::OrganizePlan,
    ) -> Result<OrganizeReport, ApplyError> {
        self.with_env(|e| apply_organize(plan, e))
    }

    pub fn undo_job(&self, job: &str) {
        let trash = FakeTrash::new(self.base.join("trash"));
        coverly_core::write::undo_job_with(&self.data(), job, &trash).unwrap();
    }

    /// Claims and applies a leg as the app does, without settling it:
    /// what a crash right after the job leaves.
    pub fn apply(&mut self, leg: &MoveLeg, now: i64) -> Result<OrganizeReport, ApplyError> {
        let library = self.db.library().unwrap().unwrap().id;
        let (row, _lease) = self.db.claim_move(leg, now).unwrap();
        let mut plan = leg.plan.clone();
        plan.import = Some(ImportTag {
            library_id: library,
            import_id: row.id.clone(),
        });
        let out = self.with_env(|e| apply_organize(&plan, e));
        self.record(&row.id, &out, now);
        out
    }

    fn record(&mut self, import: &str, out: &Result<OrganizeReport, ApplyError>, now: i64) {
        let status = match out {
            Ok(r) if r.paused.is_some() => ImportStatus::Paused,
            Ok(_) => ImportStatus::Done,
            Err(_) => ImportStatus::Failed,
        };
        if let Ok(Some(job)) = out.as_ref().map(|r| r.job.clone()) {
            self.db.set_import_job(import, &job).unwrap();
        }
        self.db
            .finish_import(import, status, &ImportCounts::default(), now)
            .unwrap();
    }

    pub fn resume(&mut self, now: i64) -> OrganizeReport {
        let row = self.db.recent_imports(1).unwrap().remove(0);
        let _lease = self.db.reclaim_import(&row.id).unwrap();
        let job = row.job_id.unwrap();
        let out = self.with_env(|e| resume_organize(&job, e));
        self.record(&row.id, &out, now);
        out.unwrap()
    }

    pub fn undo(&mut self, now: i64) {
        let row = self.db.recent_imports(1).unwrap().remove(0);
        let job = row.job_id.unwrap();
        let trash = FakeTrash::new(self.base.join("trash"));
        coverly_core::write::undo_job_with(&self.data(), &job, &trash).unwrap();
        assert!(self.db.mark_undone(&job, now).unwrap());
    }

    /// Follows the moves and saves the names, as the app does.
    pub fn settle(&mut self, now: i64) -> Settled {
        let out = self.settle_once(now);
        if out.to_save {
            self.settle_once(now);
        }
        out
    }

    fn settle_once(&mut self, now: i64) -> Settled {
        let data = self.data();
        let mut choices = ArtChoices::load_for_update(&data.join(CHOICES_FILE));
        let mut ids = Overrides::load_for_update(&data.join(OVERRIDES_FILE));
        let out = settle_moved_games(&mut self.db, &data, &self.fake, &mut choices, &mut ids, now)
            .unwrap();
        choices.save(&data.join(CHOICES_FILE)).unwrap();
        ids.save(&data.join(OVERRIDES_FILE)).unwrap();
        out
    }

    /// Where the library says game `id` is: `(disk root id, path, missing)`.
    pub fn row(&self, id: &str) -> (String, String, bool) {
        self.db
            .conn()
            .query_row(
                "SELECT root_id, rel_path, missing_since IS NOT NULL FROM games WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap()
    }

    /// Its files, `path` by role order.
    pub fn files(&self, id: &str) -> Vec<(String, String)> {
        let mut st = self
            .db
            .conn()
            .prepare(
                "SELECT root_id, rel_path FROM files WHERE game_id = ?1 AND missing_since IS NULL
                 ORDER BY rel_path",
            )
            .unwrap();
        let rows = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        rows.map(Result::unwrap).collect()
    }
}

/// Every file below `dir` with its bytes, sorted.
pub fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() && !p.is_symlink() {
                walk(&p, base, out);
            } else {
                let rel = p.strip_prefix(base).unwrap().to_string_lossy();
                let rel = rel.replace(std::path::MAIN_SEPARATOR, "/");
                out.push((rel, std::fs::read(&p).unwrap_or_default()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}
