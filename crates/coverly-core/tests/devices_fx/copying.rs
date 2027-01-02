//! A library, a card beside it, and copies to it as the app makes them.
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use coverly_core::consoles::testing::ps3_sfo;
use coverly_core::devices::card_file::{update_card_file, How, WriteEnv};
use coverly_core::devices::choice::take_all;
use coverly_core::devices::copy::{
    copy_games, set_copy_cut, set_copy_hook, Act, CopyEnv, CopyReport, Step,
};
use coverly_core::devices::journal::{device_job, DeviceJob};
use coverly_core::devices::leave::{ask_to_write, WriteLeave};
use coverly_core::devices::plan::{plan_sync, ArtQuery, DevicePlan, PlanQuery};
use coverly_core::devices::{CardWant, Device, DeviceError};
use coverly_core::library::ForbiddenDirs;
use coverly_core::profiles::builtin_profiles;
use coverly_core::volumes::{DiskSpace, MountedVolume, VolumeIdentity, VolumeResolver};

use crate::devices_fx::{noise, put, tree, Entry, T};
use crate::pair::{all, Pair};

pub type File<'a> = (&'a str, Vec<u8>);

pub struct Copying {
    pub p: Pair,
    pub d: Device,
    pub forbidden: ForbiddenDirs,
    /// The connected locations besides the one of the pair.
    pub more_roots: HashMap<String, PathBuf>,
    /// Also the pictures of the games of the first day.
    pub every_picture: bool,
}

impl Copying {
    /// A library with `own`, and a card with `there` that wants all of it.
    pub fn new(own: &[File], there: &[File]) -> Copying {
        Copying::on(own, there, |_| {})
    }

    /// The same, of a console with the frontend `profile`, whose games are in
    /// `roms`.
    pub fn of(profile: &str, roms: &str, own: &[File], there: &[File]) -> Copying {
        Copying::of_on((profile, roms), own, there, |_| {})
    }

    /// Both: a console with a frontend, on what `mount` puts there.
    pub fn of_on(
        (profile, roms): (&str, &str),
        own: &[File],
        there: &[File],
        mount: impl FnOnce(&Path),
    ) -> Copying {
        let files: Vec<(&str, &[u8])> = own.iter().map(|(r, b)| (*r, &**b)).collect();
        let mut p = Pair::new(&files);
        (p.profile, p.roms) = (profile.into(), roms.into());
        mount(&p.path("console"));
        Copying::with_pair(p, there)
    }

    /// With what `mount` puts at the folder of the card, before it is used.
    pub fn on(own: &[File], there: &[File], mount: impl FnOnce(&Path)) -> Copying {
        let files: Vec<(&str, &[u8])> = own.iter().map(|(r, b)| (*r, &**b)).collect();
        let p = Pair::new(&files);
        mount(&p.path("console"));
        Copying::with_pair(p, there)
    }

    fn with_pair(mut p: Pair, there: &[File]) -> Copying {
        for (rel, body) in there {
            put(&p.path("console"), rel, body, T);
        }
        let d = p.compared("console");
        take_all(&mut p.f.db, &d.id, true).unwrap();
        std::fs::create_dir_all(p.path("data")).unwrap();
        Copying {
            p,
            d,
            forbidden: ForbiddenDirs::default(),
            more_roots: HashMap::new(),
            every_picture: false,
        }
    }

    pub fn card(&self) -> PathBuf {
        self.p.path("console")
    }

    pub fn data(&self) -> PathBuf {
        self.p.path("data")
    }

    pub fn storage(&self) -> String {
        self.d.storages[0].id.clone()
    }

    pub fn roots(&self) -> HashMap<String, PathBuf> {
        let mut roots = self.more_roots.clone();
        roots.insert(self.p.f.root.clone(), self.p.root());
        roots
    }

    pub fn plan(&self) -> DevicePlan {
        let layout = (builtin_profiles().into_iter())
            .find(|p| p.id == "coverly-library")
            .unwrap();
        let q = PlanQuery {
            systems: &self.p.systems,
            resolver: &self.p.f.fake,
            roots: &self.roots(),
            base: &all(),
            art: Some(ArtQuery {
                library_dir: &self.p.path("db"),
                layout: &layout,
                of_all: self.every_picture,
            }),
            cancel: &self.p.cancel,
        };
        let device = self.p.f.db.device(&self.d.id).unwrap();
        plan_sync(&self.p.f.db, &device, &self.card(), &q).unwrap()
    }

    pub fn write_env(&self) -> WriteEnv<'_> {
        WriteEnv {
            resolver: &self.p.f.fake,
            answers: &self.p.answers,
            forbidden: &self.forbidden,
        }
    }

    pub fn try_leave(&mut self) -> Result<WriteLeave, DeviceError> {
        self.accepted(true)
    }

    /// Without asking: only a card that proves which one it is.
    pub fn proven_leave(&mut self) -> Result<WriteLeave, DeviceError> {
        self.accepted(false)
    }

    fn accepted(&mut self, yes: bool) -> Result<WriteLeave, DeviceError> {
        let env = WriteEnv {
            resolver: &self.p.f.fake,
            answers: &self.p.answers,
            forbidden: &self.forbidden,
        };
        let asked = ask_to_write(&self.p.f.db, &self.d.storages[0].id, &env)?;
        asked.accept(&mut self.p.f.db, &env, yes)
    }

    /// Writes Coverly's own file on the card.
    pub fn give_card_file(&mut self) {
        let storage = self.storage();
        (self.p.f.db.set_card_want(&storage, CardWant::On)).unwrap();
        // It has been read: it is known by itself from now on.
        let mut answers = self.p.answers.clone();
        (answers.settle(&self.p.f.db, &self.p.f.fake, &storage)).unwrap();
        self.p.answers = answers;
        let env = WriteEnv {
            resolver: &self.p.f.fake,
            answers: &self.p.answers,
            forbidden: &self.forbidden,
        };
        update_card_file(&mut self.p.f.db, &self.d.storages[0].id, How::Create, &env).unwrap();
    }

    pub fn leave(&mut self) -> WriteLeave {
        self.try_leave().unwrap()
    }

    /// Calls `f` with the database and what a job needs.
    pub fn with<R>(
        &mut self,
        f: impl FnOnce(&mut coverly_core::library::LibraryDb, &CopyEnv) -> R,
    ) -> R {
        let (roots, data) = (self.roots(), self.data());
        let library_dir = self.p.path("db");
        let env = CopyEnv {
            write: WriteEnv {
                resolver: &self.p.f.fake,
                answers: &self.p.answers,
                forbidden: &self.forbidden,
            },
            library_dir: &library_dir,
            data_dir: &data,
            roots: &roots,
            cancel: &self.p.cancel,
            progress: &|_| {},
        };
        f(&mut self.p.f.db, &env)
    }

    pub fn try_copy_of(&mut self, plan: &DevicePlan) -> Result<CopyReport, DeviceError> {
        let leave = self.try_leave()?;
        self.with(|db, env| copy_games(db, leave, plan, env))
    }

    pub fn copy(&mut self) -> CopyReport {
        let plan = self.plan();
        self.try_copy_of(&plan).unwrap()
    }

    /// Copies to a card that is full from the time `n` of a step, which fails
    /// then if `fails`.
    pub fn copy_until_full(&mut self, step: Step, n: usize, fails: bool) -> CopyReport {
        let (plan, leave) = (self.plan(), self.leave());
        let full = Arc::new(AtomicBool::new(false));
        let now = full.clone();
        let _w = once_at(step, n, move |_| {
            now.store(true, Ordering::Relaxed);
            match fails {
                true => Act::Fail(ErrorKind::StorageFull.into()),
                false => Act::Go,
            }
        });
        self.with(|db, env| {
            let resolver = &Filling {
                of: env.write.resolver,
                full,
            };
            let write = WriteEnv {
                resolver,
                ..env.write
            };
            copy_games(db, leave, &plan, &CopyEnv { write, ..*env }).unwrap()
        })
    }

    /// Copies until the time `n` of `step`, and is killed there. `false`: it
    /// got to its end.
    pub fn cut(&mut self, step: Step, n: usize) -> bool {
        let plan = self.plan();
        set_copy_cut(Some((step, n)));
        let done = self.try_copy_of(&plan);
        set_copy_cut(None);
        done.is_err()
    }

    /// The last job, as its journal says.
    pub fn job(&self) -> DeviceJob {
        device_job(&self.data(), &self.job_id()).unwrap()
    }

    pub fn job_id(&self) -> String {
        let mut jobs: Vec<String> = std::fs::read_dir(self.data().join("jobs"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter_map(|n| Some(n.strip_suffix(".jsonl")?.to_string()))
            .collect();
        jobs.sort();
        jobs.pop().unwrap()
    }

    /// The files of the card, and the folders, without their dates.
    pub fn there(&self) -> Vec<String> {
        tree(&self.card()).into_keys().skip(1).collect()
    }

    pub fn count(&self, sql: &str) -> i64 {
        (self.p.f.db.conn())
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }
}

/// A card that has no more room from some moment.
struct Filling<'a> {
    of: &'a dyn VolumeResolver,
    full: Arc<AtomicBool>,
}

impl VolumeResolver for Filling<'_> {
    fn mounted(&self) -> Vec<MountedVolume> {
        self.of.mounted()
    }

    fn identity(&self, path: &Path) -> Option<VolumeIdentity> {
        self.of.identity(path)
    }

    fn space(&self, path: &Path) -> Option<DiskSpace> {
        let free = match self.full.load(Ordering::Relaxed) {
            true => 1000,
            false => 1 << 30,
        };
        self.of.space(path).map(|s| DiskSpace { free, ..s })
    }
}

/// The files of a folder with their bytes and dates. The dates of the folders
/// change with what is in them.
pub fn files_of(root: &Path) -> BTreeMap<String, Entry> {
    (tree(root).into_iter())
        .filter(|(_, e)| !matches!(e, Entry::Dir(_)))
        .collect()
}

/// Changes a byte of the file at `path`, and not its size or its date.
pub fn spoil(path: &Path) {
    let mut bytes = std::fs::read(path).unwrap();
    bytes[0] ^= 1;
    let date = path.metadata().unwrap().modified().unwrap();
    std::fs::write(path, bytes).unwrap();
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(date).unwrap();
}

/// The bytes of every file of the card, and the folders.
pub fn bytes(c: &Copying) -> BTreeMap<String, Option<Vec<u8>>> {
    (tree(&c.card()).into_iter())
        .map(|(name, e)| match e {
            Entry::File { bytes, .. } => (name, Some(bytes)),
            _ => (name, None),
        })
        .collect()
}

/// Runs `f` each time a step of a copy happens, until the answer is dropped.
#[must_use]
pub struct Watching;

impl Drop for Watching {
    fn drop(&mut self) {
        set_copy_hook(None);
    }
}

pub fn at_each(f: impl FnMut(Step, &Path) -> Act + 'static) -> Watching {
    set_copy_hook(Some(Box::new(f)));
    Watching
}

/// Runs `f` at the time number `n` (from 0) of a step.
pub fn once_at(step: Step, n: usize, f: impl Fn(&Path) -> Act + 'static) -> Watching {
    let seen = Cell::new(0);
    at_each(move |s, path| {
        if s != step {
            return Act::Go;
        }
        seen.set(seen.get() + 1);
        match seen.get() == n + 1 {
            true => f(path),
            false => Act::Go,
        }
    })
}

/// What got a name on the card and is not on its disk with it: on a FAT of
/// Linux, a card pulled out then has it empty. Plain folders cannot show it.
#[derive(Clone, Default)]
pub struct Unsaved(Rc<RefCell<BTreeSet<PathBuf>>>);

impl Unsaved {
    /// Watches what is done next, until the time `n` of a step if there is a
    /// `cut`.
    pub fn watch(&self, cut: Option<(Step, usize)>) -> Watching {
        let (all, mut seen) = (self.0.clone(), 0);
        at_each(move |step, path| {
            match step {
                Step::Named => _ = all.borrow_mut().insert(path.to_path_buf()),
                Step::Saved => _ = all.borrow_mut().remove(path),
                _ => {}
            }
            let Some((at, n)) = cut.filter(|(at, _)| *at == step) else {
                return Act::Go;
            };
            seen += usize::from(at == step);
            match seen == n + 1 {
                true => Act::Kill,
                false => Act::Go,
            }
        })
    }

    /// The ones that are still there, on the card at `root`.
    pub fn left(&self, root: &Path) -> Vec<PathBuf> {
        let all = self.0.borrow();
        let there = all.iter().filter(|p| p.starts_with(root) && p.exists());
        there.cloned().collect()
    }
}

/// Whether a test can move the folder of the card at `step`, as if it was
/// pulled out. Windows moves no folder with an open file in it.
pub fn card_moves_at(step: Step) -> bool {
    !(cfg!(windows) && matches!(step, Step::Temp | Step::Part | Step::Written))
}

/// The same of a folder of the library, whose file is open until the copy was
/// read back.
pub fn library_moves_at(step: Step) -> bool {
    card_moves_at(step) && !(cfg!(windows) && matches!(step, Step::Flushed | Step::ReadBack))
}

/// The steps that happened, for as long as they are watched.
pub fn steps() -> (Watching, Rc<RefCell<Vec<Step>>>) {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let into = seen.clone();
    let watching = at_each(move |s, _| {
        into.borrow_mut().push(s);
        Act::Go
    });
    (watching, seen)
}

/// A picture of a size.
pub fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let shade = |x: u32, y: u32| image::Rgba([(x * 5) as u8, (y * 3) as u8, 90, 255]);
    let img = image::RgbaImage::from_fn(w, h, shade);
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

pub const CUE: &str = "FILE \"Disc (Track 1).bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\nFILE \"Disc (Track 2).bin\" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n";

/// A game of one file, one of several and one that is a folder.
pub fn each_kind() -> Vec<File<'static>> {
    let mut out = folder_game();
    out.extend([
        ("snes/A.sfc", noise(9000)),
        ("psx/Disc.cue", CUE.into()),
        ("psx/Disc (Track 1).bin", noise(4704)),
        ("psx/Disc (Track 2).bin", noise(2352)),
    ]);
    out
}

/// A folder game, with what tells it is one.
pub fn folder_game() -> Vec<File<'static>> {
    vec![
        ("ps3/Game.ps3/PS3_GAME/USRDIR/EBOOT.BIN", noise(900)),
        ("ps3/Game.ps3/PS3_DISC.SFB", b".SFB".to_vec()),
        (
            "ps3/Game.ps3/PS3_GAME/PARAM.SFO",
            ps3_sfo("BLES00001", "DG"),
        ),
    ]
}

/// `n` games of one file.
pub fn small(n: usize) -> Vec<(String, Vec<u8>)> {
    (0..n)
        .map(|i| (format!("snes/Game {i:03}.sfc"), noise(1000 + i)))
        .collect()
}

pub fn borrowed(files: &[(String, Vec<u8>)]) -> Vec<File<'_>> {
    files.iter().map(|(r, b)| (&**r, b.clone())).collect()
}
