//! A library and cards beside it, compared as the app does.
#![allow(dead_code)]

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use coverly_core::dedupe::source::{DatLookup, NoDats};
use coverly_core::devices::choice::{self, GameAnswer, Picked};
use coverly_core::devices::follow::Followed;
use coverly_core::devices::gather::{gather_evidence, Again, Passed};
use coverly_core::devices::identity::Answers;
use coverly_core::devices::kept::store_read;
use coverly_core::devices::pairs::{check_game, pair_games};
use coverly_core::devices::places::check_place;
use coverly_core::devices::read::{read_storage, ReadEnv};
use coverly_core::devices::store::NewDevice;
use coverly_core::devices::twins::read_twins;
use coverly_core::devices::view::{device_rows, DeviceRow, DeviceRows, RowsQuery};
use coverly_core::devices::{Device, DeviceError, Place, PlaceRole};
use coverly_core::library::{ForbiddenDirs, LibraryDb};
use coverly_core::systems::SystemDb;

use crate::devices_fx::{put, T};
use crate::library_fx::{self, fx, Fx};

/// A library and the cards beside it.
pub struct Pair {
    pub f: Fx,
    pub answers: Answers,
    pub systems: SystemDb,
    pub cancel: AtomicBool,
    pub offline: HashSet<String>,
    /// The frontend of the cards that are added, and the folder of its games.
    pub profile: String,
    pub roms: String,
}

impl Pair {
    /// A library with `files` (from its folder).
    pub fn new(files: &[(&str, &[u8])]) -> Pair {
        let mut f = fx();
        for (rel, body) in files {
            put(&f.card.join("R"), rel, body, T);
        }
        library_fx::rescan(&mut f, 1);
        Pair {
            f,
            answers: Answers::default(),
            systems: SystemDb::builtin(),
            cancel: AtomicBool::new(false),
            offline: HashSet::new(),
            profile: "batocera".into(),
            roms: "roms".into(),
        }
    }

    pub fn root(&self) -> PathBuf {
        self.f.card.join("R")
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.f.base.join(name)
    }

    /// The card `name`, with what its folder has, as a device.
    pub fn add(&mut self, name: &str) -> Device {
        let path = self.path(name);
        std::fs::create_dir_all(path.join(&self.roms)).unwrap();
        self.f.fake.mount(&path, &format!("uuid:{name}"));
        let new = NewDevice {
            place: check_place(&self.f.db, &self.f.fake, &ForbiddenDirs::default(), &path).unwrap(),
            nickname: name.into(),
            icon: String::new(),
            profile_id: self.profile.clone(),
            places: vec![Place {
                role: PlaceRole::Roms,
                emulator: String::new(),
                rel_path: self.roms.clone(),
                by_user: false,
            }],
            systems: Vec::new(),
            apart_ok: false,
            is_copy: false,
            card_want: coverly_core::devices::CardWant::Ask,
        };
        let device = self.f.db.add_device(&new, 1).unwrap();
        (self.answers).say(&self.f.fake, &path, &device.storages[0]);
        device
    }

    pub fn env(&self) -> ReadEnv<'_> {
        ReadEnv {
            resolver: &self.f.fake,
            systems: &self.systems,
            answers: &self.answers,
            cancel: &self.cancel,
        }
    }

    pub fn read(&mut self, d: &Device) {
        let id = &d.storages[0].id;
        let read = read_storage(&self.f.db, id, &self.env(), &mut |_| {}).unwrap();
        store_read(&mut self.f.db, &read, true, 2).unwrap();
    }

    pub fn gather(&mut self, d: &Device, again: Again) {
        let env = ReadEnv {
            resolver: &self.f.fake,
            systems: &self.systems,
            answers: &self.answers,
            cancel: &self.cancel,
        };
        let id = &d.storages[0].id;
        gather_evidence(
            &mut self.f.db,
            id,
            again,
            1,
            &env,
            &mut Passed::default(),
            &mut |_, _| {},
        )
        .unwrap();
        pair_games(&mut self.f.db, &d.id, &NoDats).unwrap();
    }

    /// Reads the loose files that an archive of the other side may hold.
    pub fn twins(&mut self, d: &Device) -> usize {
        let env = ReadEnv {
            resolver: &self.f.fake,
            systems: &self.systems,
            answers: &self.answers,
            cancel: &self.cancel,
        };
        let id = &d.storages[0].id;
        let mut passed = Passed::default();
        let read = read_twins(&mut self.f.db, id, &env, &mut passed, &mut |_, _| {}).unwrap();
        assert!(passed.unread.is_empty() && passed.unread_library.is_empty());
        pair_games(&mut self.f.db, &d.id, &NoDats).unwrap();
        read
    }

    /// The card `name` read, learned and compared.
    pub fn compared(&mut self, name: &str) -> Device {
        let d = self.add(name);
        self.read(&d);
        self.gather(&d, Again::Changed);
        d
    }

    pub fn check(&mut self, d: &Device, dats: &dyn DatLookup) {
        let id = self.rows(d).rows[0].device.clone().unwrap().id;
        let env = ReadEnv {
            resolver: &self.f.fake,
            systems: &self.systems,
            answers: &self.answers,
            cancel: &self.cancel,
        };
        let mut last = (0, 0);
        check_game(&mut self.f.db, &id, &env, dats, &mut |n, of| last = (n, of)).unwrap();
        assert!(last.0 > 0 && last.0 == last.1, "{last:?}");
    }

    pub fn page(&self, d: &Device, q: &RowsQuery) -> DeviceRows {
        device_rows(&self.f.db, &d.id, &self.offline, q).unwrap()
    }

    pub fn rows(&self, d: &Device) -> DeviceRows {
        self.page(d, &all())
    }

    pub fn only(&self, d: &Device) -> DeviceRow {
        let mut rows = self.rows(d).rows;
        assert_eq!(rows.len(), 1, "{rows:#?}");
        rows.remove(0)
    }
}

/// Chooses games on a device that follows no collection.
pub fn pick_games(
    db: &mut LibraryDb,
    device: &str,
    games: &[String],
    take: bool,
    answer: &GameAnswer,
) -> Result<Picked, DeviceError> {
    choice::pick_games(db, device, games, take, answer, &Followed::default())
}

/// Every row.
pub fn all() -> RowsQuery {
    RowsQuery {
        limit: 100,
        ..RowsQuery::default()
    }
}
