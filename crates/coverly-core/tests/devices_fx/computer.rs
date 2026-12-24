//! One computer of the user, with a library of its own and the card in it.
//! Several may have the same card, one after the other.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, PoisonError};

use coverly_core::consoles::{start_open_log, take_open_log};
use coverly_core::dedupe::source::NoDats;
use coverly_core::devices::card_file::{delete_card_file, update_card_file, How, WriteEnv};
use coverly_core::devices::card_store::{CardFileError, Written};
use coverly_core::devices::evidence::FileEvidence;
use coverly_core::devices::gather::{gather_evidence, Again, Passed};
use coverly_core::devices::identity::{resolve_storage, Answers, StorageMatch};
use coverly_core::devices::kept::store_read;
use coverly_core::devices::pairs::pair_games;
use coverly_core::devices::places::check_copy_place;
use coverly_core::devices::read::{read_storage, ReadEnv};
use coverly_core::devices::store::NewDevice;
use coverly_core::devices::view::{device_rows, RowsQuery, Status};
use coverly_core::devices::{CardWant, DeviceError, DeviceStorage, Place, PlaceRole};
use coverly_core::library::ForbiddenDirs;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::VolumeResolver;

use crate::library_fx::{fx, Fx};

/// The open log is one for all the tests.
static LOG: Mutex<()> = Mutex::new(());

pub struct Computer {
    pub f: Fx,
    pub path: PathBuf,
    pub device: String,
    pub storage: String,
    pub answers: Answers,
    pub systems: SystemDb,
    pub cancel: AtomicBool,
    seed: u64,
}

pub const VOLUME: &str = "uuid:CONSOLE";

impl Computer {
    /// The card at `path` as a device of a new library, not read yet.
    pub fn with(path: &Path) -> Computer {
        let f = fx();
        f.fake.mount(path, VOLUME);
        let mut c = Computer {
            f,
            path: path.to_path_buf(),
            device: String::new(),
            storage: String::new(),
            answers: Answers::default(),
            systems: SystemDb::builtin(),
            cancel: AtomicBool::new(false),
            seed: 0,
        };
        (c.device, c.storage) = c.add(path, "Consola-77", false);
        c
    }

    pub fn add(&mut self, path: &Path, nickname: &str, is_copy: bool) -> (String, String) {
        std::fs::create_dir_all(path.join("roms")).unwrap();
        let none = ForbiddenDirs::default();
        let new = NewDevice {
            place: check_copy_place(&self.f.db, &self.f.fake, &none, path).unwrap(),
            nickname: nickname.into(),
            icon: String::new(),
            profile_id: "batocera".into(),
            places: vec![Place {
                role: PlaceRole::Roms,
                emulator: String::new(),
                rel_path: "roms".into(),
                by_user: false,
            }],
            systems: Vec::new(),
            apart_ok: false,
            is_copy,
            card_want: CardWant::On,
        };
        let device = self.f.db.add_device(&new, 1).unwrap();
        (self.answers).say(&self.f.fake, path, &device.storages[0]);
        (device.id, device.storages[0].id.clone())
    }

    pub fn stored(&self) -> DeviceStorage {
        self.f.db.device_storage(&self.storage).unwrap()
    }

    pub fn find(&self) -> StorageMatch {
        resolve_storage(&self.f.db, &self.f.fake, &self.storage, &self.answers).unwrap()
    }

    pub fn try_read(&mut self, again: Again, seed: u64) -> Result<(), DeviceError> {
        let env = ReadEnv {
            resolver: &self.f.fake,
            systems: &self.systems,
            answers: &self.answers,
            cancel: &self.cancel,
        };
        let read = read_storage(&self.f.db, &self.storage, &env, &mut |_| {})?;
        store_read(&mut self.f.db, &read, true, 2)?;
        let mut answers = self.answers.clone();
        answers.settle(&self.f.db, &self.f.fake, &self.storage)?;
        self.answers = answers;
        let env = ReadEnv {
            resolver: &self.f.fake,
            systems: &self.systems,
            answers: &self.answers,
            cancel: &self.cancel,
        };
        gather_evidence(
            &mut self.f.db,
            &self.storage,
            again,
            seed,
            &env,
            &mut Passed::default(),
            &mut |_, _| {},
        )?;
        pair_games(&mut self.f.db, &self.device, &NoDats)?;
        Ok(())
    }

    /// Connects the card and compares it; the files of it that were opened.
    pub fn compare(&mut self) -> Vec<String> {
        self.seed += 1;
        let seed = self.seed;
        let path = self.path.clone();
        opened(&path, || self.try_read(Again::Changed, seed).unwrap())
    }

    pub fn update(&mut self, how: How) -> Result<Written, CardFileError> {
        let env = WriteEnv {
            resolver: &self.f.fake,
            answers: &self.answers,
            forbidden: &ForbiddenDirs::default(),
        };
        update_card_file(&mut self.f.db, &self.storage, how, &env)
    }

    pub fn delete_file(&mut self) -> Result<bool, CardFileError> {
        let env = WriteEnv {
            resolver: &self.f.fake,
            answers: &self.answers,
            forbidden: &ForbiddenDirs::default(),
        };
        delete_card_file(&mut self.f.db, &self.storage, &env)
    }

    /// The card leaves, and what was said of it goes too.
    pub fn unplug(&mut self) {
        self.f.fake.unmount(&self.path);
        self.answers.keep_mounted(&self.f.fake.mounted());
    }

    /// Title and state of each game of the card.
    pub fn statuses(&self) -> Vec<(String, Status)> {
        let q = RowsQuery {
            limit: 10_000,
            ..RowsQuery::default()
        };
        let rows = device_rows(&self.f.db, &self.device, &Default::default(), &q).unwrap();
        (rows.rows.iter())
            .filter_map(|r| Some((r.device.as_ref()?.title.clone(), r.status)))
            .collect()
    }

    /// What is known of the file at `rel`, and whether the card told it.
    pub fn known(&self, rel: &str) -> Option<(FileEvidence, bool)> {
        let (json, from): (Option<String>, String) = (self.f.db.conn())
            .query_row(
                "SELECT evidence_json, evidence_from FROM device_files WHERE rel_path = ?1",
                [rel],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        json.map(|j| (serde_json::from_str(&j).unwrap(), from == "card"))
    }

    pub fn count(&self, sql: &str) -> i64 {
        self.f.db.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }
}

/// The files below `root` that `f` opens, by their paths from it.
pub fn opened(root: &Path, f: impl FnOnce()) -> Vec<String> {
    let _alone = LOG.lock().unwrap_or_else(PoisonError::into_inner);
    start_open_log();
    f();
    (take_open_log().into_iter())
        .filter_map(|p| {
            let rel = p.strip_prefix(root).ok()?;
            Some(rel.to_string_lossy().replace('\\', "/"))
        })
        .collect()
}

/// Of them, the ones of games.
pub fn games_in(opened: &[String]) -> usize {
    (opened.iter())
        .filter(|p| !p.starts_with(".coverly"))
        .count()
}
