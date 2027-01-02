//! `coverly device`: the user's consoles and cards, and what each one has
//! beside the library (devices spec §13). It writes only in
//! Coverly's own database and, when it is told to, its own file on a card.
//! The copies are in `device_copy`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::{Args, Subcommand};
use coverly_core::cache::Cache;
use coverly_core::dedupe::source::CacheDats;
use coverly_core::devices::bring::twins_to_read;
use coverly_core::devices::card_file::{
    delete_card_file, look_at_card_file, update_card_file, How, WriteEnv,
};
use coverly_core::devices::card_format::{index_bytes, CardId};
use coverly_core::devices::card_store::{CardFileError, Written};
use coverly_core::devices::compare::Proof;
use coverly_core::devices::detect::{device_profiles, places_for, probe, ProfileGuess};
use coverly_core::devices::follow::{evaluate, followed_collections, needs_art, Art, Followed};
use coverly_core::devices::gather::{gather_evidence, Again, Passed};
use coverly_core::devices::identity::{alike, note_clones, resolve_storage, Answers, StorageMatch};
use coverly_core::devices::journal::{paused_of, PausedJob};
use coverly_core::devices::kept::{confirm_answer, index_entries, store_read, Stored};
use coverly_core::devices::pairs::{check_files_with, pair_by_hand, pair_games};
use coverly_core::devices::places::{check_copy_place, check_place, looks_like_library};
use coverly_core::devices::read::{read_storage, DeviceRead, ReadEnv};
use coverly_core::devices::space::Versions;
use coverly_core::devices::store::{DevicePatch, NewDevice, SystemPatch};
use coverly_core::devices::twins::read_twins;
use coverly_core::devices::view::{
    device_of_game, device_rows, DeviceRow, DeviceRows, RowSide, RowsQuery, Status,
};
use coverly_core::devices::{
    AskWhy, CardWant, Device, DeviceError, DeviceStorage, NotAllowedWhy, PlaceRole, Question,
};
use coverly_core::library::collections::evaluate::disk_art;
use coverly_core::library::{LibraryDb, RootStatus};
use coverly_core::systems::SystemDb;
use coverly_core::translate::EmulatorId;
use coverly_core::utc_date;
use coverly_core::volumes::OsVolumeResolver;
use coverly_core::write::{same_written, JobKind};
use serde_json::json;

use crate::device_all::{self, AllArgs};
use crate::device_choice::{self, MissingArgs, PickArgs, RulesArgs};
use crate::device_import::{self, ImportArgs};
use crate::device_remove::{self, ChangeArgs, KeptArgs, RemoveArgs};
use crate::device_sync::{self, SyncArgs};
use crate::device_template::{self, TemplateCommand};
use crate::library::{forbidden, library_dir, library_failure, now_unix, open_db};
use crate::library_check::open_cache;
use crate::library_collection::layout_of;
use crate::settings::load_cli_settings;
use crate::table::{human_bytes, one_line};
use crate::{print_stdout, table, Failure};

/// Consoles and cards: what each one has, compared with the library. These
/// commands change Coverly's database. On the device, `sync --apply` adds
/// games and never replaces nor deletes any, `remove --apply` and `change
/// --apply` take off only the ones that are said, `import` writes nothing
/// there, and Coverly's own file is written with `card-file --apply` or
/// `compare --update-card-file`.
#[derive(Debug, Args)]
pub struct DeviceArgs {
    /// Folder of the library database (default: the app's).
    #[arg(long, global = true, value_name = "DIR")]
    library_dir: Option<PathBuf>,
    /// Cache folder, for the name catalogues (default: the app's).
    #[arg(long, global = true, value_name = "DIR")]
    cache_dir: Option<PathBuf>,
    #[command(subcommand)]
    command: DeviceCommand,
}

#[derive(Debug, Subcommand)]
enum DeviceCommand {
    /// The devices, connected or not, and when each was last read.
    List(ListArgs),
    /// The games of the library and of every device in one table, as they were
    /// last read. It needs no card.
    All(AllArgs),
    /// Add a card or a folder of a console, and count its games.
    Add(AddArgs),
    /// Correct the name, the frontend or the folders of a device.
    Set(SetArgs),
    /// Forget a device. None of its files is touched.
    Forget(ForgetArgs),
    /// Read a device and show its games beside the library's.
    Compare(CompareArgs),
    /// Show, write or delete the small file that Coverly can keep on a card.
    CardFile(CardFileArgs),
    /// Choose which games go on a device, and what goes with them. Nothing
    /// is copied.
    Pick(PickArgs),
    /// Show what a copy to a device would write, and copy it with --apply.
    Sync(SyncArgs),
    /// Bring to the library games that are on a device. Nothing on the device
    /// changes.
    Import(ImportArgs),
    /// Take games off a device. What the library does not have is copied to
    /// this computer first.
    Remove(RemoveArgs),
    /// Change the version of games of a device for the library's.
    Change(ChangeArgs),
    /// What this computer keeps of the games that left a card.
    Kept(KeptArgs),
    /// What the games of a device lack, and choose it for all or for some.
    Missing(MissingArgs),
    /// Show or change what goes with every game, or with one.
    Rules(RulesArgs),
    /// A few answers with a name, to start from: see them, copy them to a
    /// device, or keep the ones of a device.
    #[command(subcommand)]
    Template(TemplateCommand),
    /// Say that a game of the device is one of the library's.
    Pair(PairArgs),
    /// Say that a game of the device is not the library's one it is with.
    Split(SplitArgs),
}

#[derive(Debug, Args)]
struct ListArgs {
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct ForgetArgs {
    /// The device id (see `coverly device list`).
    id: String,
    /// The app data folder, with the journals (default: the app's).
    #[arg(long, value_name = "DIR")]
    data_dir: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct AddArgs {
    /// The card, or the folder of the device.
    path: PathBuf,
    /// Its name in Coverly (default: the one of its frontend).
    #[arg(long, value_name = "NAME")]
    name: Option<String>,
    /// Its frontend, when it cannot be told from its folders.
    #[arg(long, value_name = "ID")]
    profile: Option<String>,
    /// Its icon: `handheld`, or the id of a system.
    #[arg(long, value_name = "ID")]
    icon: Option<String>,
    /// The folder of a system, inside the games folder (repeatable).
    #[arg(long = "folder", value_name = "SYSTEM=NAME")]
    folders: Vec<String>,
    /// It is another card, although it has the games of one that Coverly
    /// knows.
    #[arg(long)]
    not_same: bool,
    /// It is a copy of a card that Coverly knows.
    #[arg(long)]
    is_copy: bool,
    /// It is not the library, although it looks like it.
    #[arg(long)]
    other_folder: bool,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct SetArgs {
    /// The device id (see `coverly device list`).
    id: String,
    /// Its name in Coverly.
    #[arg(long, value_name = "NAME")]
    name: Option<String>,
    /// Its icon: `handheld`, or the id of a system.
    #[arg(long, value_name = "ID")]
    icon: Option<String>,
    /// Its frontend.
    #[arg(long, value_name = "ID")]
    profile: Option<String>,
    /// The folder of a system, inside the games folder (repeatable; an
    /// empty name goes back to the one of the frontend).
    #[arg(long = "folder", value_name = "SYSTEM=NAME")]
    folders: Vec<String>,
    /// The emulator that opens a system, for its updates and DLC
    /// (repeatable; an empty name goes back to the one of the frontend).
    #[arg(long = "emulator", value_name = "SYSTEM=ID")]
    emulators: Vec<String>,
}

#[derive(Debug, Args)]
struct CompareArgs {
    /// The device id (see `coverly device list`).
    id: String,
    /// Only the games in this state.
    #[arg(long, value_name = "STATUS", value_parser = status)]
    status: Option<Status>,
    /// Only the games of this system.
    #[arg(long, value_name = "SYSTEM_ID")]
    system: Option<String>,
    /// Read whole, on both sides, the games shown that are in both, and the
    /// ones of the device that the library may have.
    #[arg(long, conflicts_with = "stored")]
    check: bool,
    /// Show the last read, without looking at the device.
    #[arg(long)]
    stored: bool,
    /// Read every file again, as the first time.
    #[arg(long, conflicts_with = "stored")]
    fresh: bool,
    /// The card that is connected is this device (only for this command).
    #[arg(long, value_name = "DEVICE_ID", conflicts_with = "stored")]
    same_as: Option<String>,
    /// The card that is connected is another one (only for this command).
    #[arg(long, conflicts_with_all = ["stored", "same_as"])]
    not_same: bool,
    /// Many games are gone, and that is right.
    #[arg(long, conflicts_with = "stored")]
    accept_missing: bool,
    /// Afterwards, update Coverly's own file on the card, if it is kept
    /// there.
    #[arg(long, conflicts_with = "stored")]
    update_card_file: bool,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

/// Coverly's own file on a card: the list of its games, so that the card is
/// known and not read whole each time. It is the folder `.coverly`, of 4 MB
/// at most, and nothing else on the card is touched. With no option, what
/// there is.
#[derive(Debug, Args)]
struct CardFileArgs {
    /// The device id (see `coverly device list`).
    id: String,
    /// Read the device, and keep a file on it from now on.
    #[arg(long, group = "action")]
    create: bool,
    /// Read the device, and update the file.
    #[arg(long, group = "action")]
    update: bool,
    /// Delete the file, and do not keep one.
    #[arg(long, group = "action")]
    delete: bool,
    /// Do not keep a file on this card; the one there stays.
    #[arg(long, group = "action")]
    off: bool,
    /// Write on the card. Without it, only what would be done is told.
    #[arg(long, requires = "action")]
    apply: bool,
    /// The card that is connected is this device. With --apply, from now on.
    #[arg(long, value_name = "DEVICE_ID")]
    same_as: Option<String>,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct PairArgs {
    /// The device id (see `coverly device list`).
    id: String,
    /// The game of the device (see `coverly device compare --json`).
    game: String,
    /// The game of the library.
    library_game: String,
}

#[derive(Debug, Args)]
struct SplitArgs {
    /// The device id (see `coverly device list`).
    id: String,
    /// The game of the device (see `coverly device compare --json`).
    game: String,
}

fn status(text: &str) -> Result<Status, String> {
    Status::parse(text).ok_or_else(|| {
        let all: Vec<&str> = Status::ALL.iter().map(|s| s.as_str()).collect();
        format!("one of {}", all.join(", "))
    })
}

fn fail(message: impl Into<String>) -> Failure {
    Failure {
        code: 1,
        message: message.into(),
    }
}

pub fn run(args: &DeviceArgs) -> Result<(), Failure> {
    let dir = library_dir(args.library_dir.as_deref())?;
    let mut db = open_db(&dir)?;
    let cache = || open_cache(args.cache_dir.as_deref());
    match &args.command {
        DeviceCommand::List(a) => list(&db, a),
        DeviceCommand::All(a) => device_all::all(&mut db, &cache()?, a),
        DeviceCommand::Add(a) => add(&mut db, &dir, a),
        DeviceCommand::Set(a) => set(&mut db, a),
        DeviceCommand::Forget(a) => forget(&mut db, args, a),
        DeviceCommand::Compare(a) => compare(&mut db, &dir, &cache()?, a),
        DeviceCommand::CardFile(a) => card_file(&mut db, &dir, &cache()?, a),
        DeviceCommand::Pick(a) => device_choice::pick(&mut db, &cache()?, a),
        DeviceCommand::Sync(a) => device_sync::sync(&mut db, &dir, &cache()?, a),
        DeviceCommand::Import(a) => device_import::import(&mut db, &dir, &cache()?, a),
        DeviceCommand::Remove(a) => device_remove::remove(&mut db, &dir, &cache()?, a),
        DeviceCommand::Change(a) => device_remove::change(&mut db, &dir, &cache()?, a),
        DeviceCommand::Kept(a) => device_remove::kept(&db, &dir, a),
        DeviceCommand::Missing(a) => device_choice::missing(&mut db, &cache()?, a),
        DeviceCommand::Rules(a) => device_choice::rules(&mut db, &cache()?, a),
        DeviceCommand::Template(a) => device_template::run(&db, a),
        DeviceCommand::Pair(a) => pair(&mut db, &cache()?, &a.id, &a.game, Some(&a.library_game)),
        DeviceCommand::Split(a) => pair(&mut db, &cache()?, &a.id, &a.game, None),
    }
}

/// Exit codes: 2 for a wrong command, 3 for a device that is not there.
pub(crate) fn failure(e: DeviceError) -> Failure {
    let code = match &e {
        DeviceError::Db(_) => {
            let DeviceError::Db(e) = e else {
                unreachable!()
            };
            return library_failure(e);
        }
        DeviceError::NotConnected => 3,
        DeviceError::BadName
        | DeviceError::NameTaken
        | DeviceError::NoTemplate
        | DeviceError::BadProfile
        | DeviceError::BadFolder(_)
        | DeviceError::NotOffered { .. }
        | DeviceError::BadChoice => 2,
        _ => 1,
    };
    let message = match &e {
        DeviceError::Incomplete { folders, links } => {
            let why = match links.is_empty() {
                true => String::new(),
                false => format!("; links on a device are not followed: {}", some(links)),
            };
            format!(
                "the device could not be read whole, so nothing was changed: {}{why}",
                some(folders)
            )
        }
        DeviceError::BadFolder(name) => {
            format!("a folder must be inside the device: {}", one_line(name))
        }
        DeviceError::BadProfile => format!("unknown frontend; {}", profile_list(None)),
        DeviceError::NotAllowed(why) => match why {
            NotAllowedWhy::NotAFolder => "that is not a folder".into(),
            NotAllowedWhy::SystemRoot => "that is the disk of the system".into(),
            NotAllowedWhy::Home => "that is, or holds, your home folder".into(),
            NotAllowedWhy::AppDir => "that folder is Coverly's own".into(),
            NotAllowedWhy::Boot => "that is the partition the console starts from".into(),
            NotAllowedWhy::OtherDevice { device_id } => format!(
                "that folder is the device {device_id} already. If this card is a copy of that \
                 one, add it with --is-copy"
            ),
        },
        _ => e.to_string(),
    };
    Failure { code, message }
}

/// A few names of a list, and how many more.
fn some(names: &[String]) -> String {
    let shown: Vec<String> = names.iter().take(5).map(|n| in_place(n)).collect();
    match names.len().saturating_sub(5) {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

/// A folder from the storage; the storage itself is `.`.
fn in_place(rel: &str) -> String {
    match rel {
        "" => ".".into(),
        rel => one_line(rel),
    }
}

/// The frontends to choose from, or only `ids`.
fn profile_list(ids: Option<&[String]>) -> String {
    let all = device_profiles();
    let shown = (all.iter())
        .filter(|p| ids.is_none_or(|ids| ids.contains(&p.profile.id)))
        .map(|p| format!("  {}  {}", p.profile.id, p.profile.name));
    format!(
        "choose one with --profile:\n{}",
        shown.collect::<Vec<_>>().join("\n")
    )
}

pub(crate) fn device(db: &LibraryDb, id: &str) -> Result<Device, Failure> {
    db.device(id).map_err(|e| match e {
        DeviceError::NotFound => Failure::usage(format!(
            "no device {}; see `coverly device list`",
            one_line(id)
        )),
        e => failure(e),
    })
}

pub(crate) fn storage(device: &Device) -> Result<&DeviceStorage, Failure> {
    (device.storages.first()).ok_or_else(|| failure(DeviceError::NotFound))
}

/// The id of a system as the library has it: it may be written in capitals.
pub(crate) fn system_id(systems: &SystemDb, text: &str) -> Result<String, Failure> {
    match systems.get(text) {
        Some(known) => Ok(known.id.clone()),
        None => Err(Failure::usage(format!(
            "unknown system {}; see `coverly systems`",
            one_line(text)
        ))),
    }
}

fn folders(given: &[String], systems: &SystemDb) -> Result<Vec<SystemPatch>, Failure> {
    (given.iter())
        .map(|text| {
            let (system, name) = (text.split_once('='))
                .ok_or_else(|| Failure::usage("--folder is SYSTEM=NAME, as psx=PS1"))?;
            Ok(SystemPatch {
                system_id: system_id(systems, system)?,
                folder: (!name.is_empty()).then(|| name.to_string()),
                ..SystemPatch::default()
            })
        })
        .collect()
}

fn list(db: &LibraryDb, args: &ListArgs) -> Result<(), Failure> {
    let answers = Answers::default();
    let mut rows = vec![["ID", "NAME", "FRONTEND", "STATE", "LAST READ", "FREE"]
        .map(String::from)
        .to_vec()];
    let mut out = Vec::new();
    for device in db.devices().map_err(failure)? {
        let storage = storage(&device)?;
        let (state, path) =
            match resolve_storage(db, &OsVolumeResolver, &storage.id, &answers).map_err(failure)? {
                StorageMatch::Sure { path, .. } => ("connected", Some(path)),
                StorageMatch::Ask(q) => ("needs-answer", Some(q.path)),
                StorageMatch::Offline => ("offline", None),
            };
        rows.push(vec![
            device.id.clone(),
            one_line(&device.nickname),
            device.profile_id.clone(),
            state.into(),
            storage.last_read_at.map_or("never".into(), utc_date),
            storage.disk_free.map_or(String::new(), human_bytes),
        ]);
        out.push(json!({
            "id": device.id,
            "nickname": device.nickname,
            "icon": device.icon,
            "profile_id": device.profile_id,
            "state": state,
            "path": path,
            "last_read_at": storage.last_read_at,
            "free": storage.disk_free,
            "total": storage.disk_total,
        }));
    }
    if args.json {
        return print_json(&json!({ "devices": out }));
    }
    if out.is_empty() {
        return print_stdout("No devices yet. Add one with `coverly device add PATH`.\n");
    }
    print_stdout(&table::render(&rows))
}

pub(crate) fn print_json(value: &serde_json::Value) -> Result<(), Failure> {
    print_stdout(&format!("{value:#}\n"))
}

fn add(db: &mut LibraryDb, dir: &Path, args: &AddArgs) -> Result<(), Failure> {
    let r = OsVolumeResolver;
    let systems = SystemDb::builtin();
    let patches = folders(&args.folders, &systems)?;
    let path = std::path::absolute(&args.path)?;
    let check = if args.is_copy {
        check_copy_place
    } else {
        check_place
    };
    let place = check(db, &r, &forbidden(dir), &path).map_err(failure)?;
    let probe = probe(&place.real, place.identity.label.as_deref())?;
    let profile_id = match (&args.profile, &probe.guess) {
        (Some(id), _) => match device_profiles().iter().any(|p| p.profile.id == *id) {
            true => id.clone(),
            false => return Err(failure(DeviceError::BadProfile)),
        },
        (None, ProfileGuess::Sure { profile_id, .. }) => profile_id.clone(),
        (None, ProfileGuess::Several(all)) => {
            let ids: Vec<String> = all.iter().map(|(id, _)| id.clone()).collect();
            return Err(Failure::usage(format!(
                "it may be of several frontends; {}",
                profile_list(Some(&ids))
            )));
        }
        (None, ProfileGuess::Unknown) => {
            return Err(Failure::usage(format!(
                "its frontend cannot be told from its folders; {}",
                profile_list(None)
            )))
        }
    };
    let places = places_for(&place.real, &profile_id)?;
    let roms = (places.iter().find(|p| p.role == PlaceRole::Roms))
        .map_or(String::new(), |p| p.rel_path.clone());
    if !args.other_folder
        && looks_like_library(db, &r, &place.real, &roms)
            .map_err(failure)?
            .is_some()
    {
        return Err(fail(
            "that folder looks like your library by another route. If it is another folder, add \
             it with --other-folder",
        ));
    }
    if !args.not_same && !args.is_copy {
        if let Some(known) = alike(db, &place.real).map_err(failure)?.first() {
            let known = device(db, known)?;
            return Err(fail(format!(
                "it has the games of {name} ({id}). If it is that card, use `coverly device \
                 compare {id} --same-as {id}`; if it is another one, add it with --not-same",
                name = one_line(&known.nickname),
                id = known.id
            )));
        }
    }
    let name = (device_profiles().into_iter())
        .find(|p| p.profile.id == profile_id)
        .map_or(String::new(), |p| p.profile.name);
    let new = NewDevice {
        nickname: args.name.clone().unwrap_or(name),
        icon: args.icon.clone().unwrap_or_default(),
        profile_id,
        places,
        systems: patches,
        apart_ok: args.other_folder,
        is_copy: args.is_copy,
        card_want: CardWant::Ask,
        place,
    };
    let added = db.add_device(&new, now_unix()).map_err(failure)?;
    let mut answers = Answers::default();
    answers.say(&r, &new.place.real, storage(&added)?);
    let read = read(db, &added, &systems, &mut answers, true).map_err(|e| Failure {
        code: e.code,
        message: format!("{} was added, but: {}", added.id, e.message),
    })?;
    let found: HashSet<&str> = read.games.iter().map(|g| &*g.game.system_id).collect();
    if args.json {
        return print_json(&json!({
            "device": added,
            "boot": probe.boot,
            "games": read.games.len(),
            "systems": found.len(),
            "unknown_folders": read.unknown_folders,
            "skipped_links": read.skipped_links,
        }));
    }
    let mut out = format!(
        "Added {} ({}). Nothing was written on it.\n{} games of {} systems.\n",
        one_line(&added.nickname),
        added.id,
        read.games.len(),
        found.len()
    );
    if probe.boot {
        out.push_str(
            "It looks like the partition the console starts from: the games may be in another \
             one.\n",
        );
    }
    out.push_str(&unknown(&read));
    out.push_str(&skipped(&read.skipped_links));
    let _ = writeln!(
        out,
        "Coverly can keep a small file on it so that it is not read whole each time: coverly \
         device card-file {} --create --apply",
        added.id
    );
    print_stdout(&out)
}

/// The folders to point at with `--folder`.
fn unknown(read: &DeviceRead) -> String {
    if read.unknown_folders.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "Folders whose system is not known (say it with `coverly device set ID --folder \
         SYSTEM=NAME`):\n",
    );
    for name in &read.unknown_folders {
        let _ = writeln!(out, "  {}", one_line(name));
    }
    out
}

/// The links that were not followed.
fn skipped(links: &[String]) -> String {
    if links.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "Not read because they are links (what is in them may show as only in the library):\n",
    );
    for name in links {
        let _ = writeln!(out, "  {}", one_line(name));
    }
    out
}

/// The files whose content could not be learned.
fn unread(passed: &Passed) -> String {
    let mut out = String::new();
    for (files, whose) in [
        (&passed.unread, "the device"),
        (&passed.unread_library, "the library"),
    ] {
        if !files.is_empty() {
            let _ = writeln!(out, "Files of {whose} that could not be read:");
        }
        for name in files {
            let _ = writeln!(out, "  {}", one_line(name));
        }
    }
    out
}

fn set(db: &mut LibraryDb, args: &SetArgs) -> Result<(), Failure> {
    device(db, &args.id)?;
    let known = SystemDb::builtin();
    let mut systems = folders(&args.folders, &known)?;
    // What was said of the same system before stays.
    let before = db.device_systems(&args.id).map_err(failure)?;
    let said = |id: &str| before.iter().find(|s| s.system_id == id);
    for s in &mut systems {
        if let Some(b) = said(&s.system_id) {
            (s.accepted, s.emulator) = (b.accepted, b.emulator.clone());
        }
    }
    for text in &args.emulators {
        let (system, name) = (text.split_once('='))
            .ok_or_else(|| Failure::usage("--emulator is SYSTEM=ID, as switch=ryujinx"))?;
        let all: Vec<&str> = (EmulatorId::ALL.iter())
            .filter(|e| e.systems().contains(&system))
            .map(|e| e.id())
            .collect();
        if !name.is_empty() && !all.contains(&name) {
            return Err(Failure::usage(match all.is_empty() {
                true => format!("no emulator is known for {}", one_line(system)),
                false => format!("the emulator of {system} is one of {}", all.join(", ")),
            }));
        }
        let at = systems.iter().position(|s| s.system_id == system);
        let at = at.unwrap_or_else(|| {
            systems.push(said(system).cloned().unwrap_or_else(|| SystemPatch {
                system_id: system.into(),
                ..SystemPatch::default()
            }));
            systems.len() - 1
        });
        systems[at].emulator = (!name.is_empty()).then(|| name.to_string());
    }
    let patch = DevicePatch {
        nickname: args.name.clone(),
        icon: args.icon.clone(),
        profile_id: args.profile.clone(),
        systems,
        ..DevicePatch::default()
    };
    let device = db.update_device(&args.id, &patch).map_err(failure)?;
    print_stdout(&format!(
        "Changed {} in Coverly. Nothing was written on it.\n",
        one_line(&device.nickname)
    ))
}

/// ` --option DIR` for a command to copy, if the folder was given.
fn given(option: &str, dir: Option<&Path>) -> String {
    dir.map_or(String::new(), |d| {
        format!(" {option} {}", quoted(&d.to_string_lossy(), cfg!(windows)))
    })
}

/// A path as one word of the shell.
fn quoted(path: &str, windows: bool) -> String {
    let plain = |c: char| c.is_alphanumeric() || "/\\:._-+@%".contains(c);
    if !path.is_empty() && path.chars().all(|c| plain(c) && (windows || c != '\\')) {
        return path.to_string();
    }
    match windows {
        // cmd does not know single quotes, but PowerShell would expand these.
        true if path.contains(['$', '`']) => {
            format!("'{}'", path.trim_end_matches('\\').replace('\'', "''"))
        }
        // A `\` before the quote would take it as part of the path.
        true => format!("\"{}\"", path.trim_end_matches('\\')),
        false => format!("'{}'", path.replace('\'', r"'\''")),
    }
}

/// Refused while a job of any of its cards is halfway: its journal is of a
/// card that nothing would know any more (spec V44).
fn forget(db: &mut LibraryDb, all: &DeviceArgs, args: &ForgetArgs) -> Result<(), Failure> {
    let device = device(db, &args.id)?;
    let data = device_remove::data_dir(args.data_dir.as_deref())?;
    for storage in &device.storages {
        let paused = paused_of(&data, &storage.id).map_err(|e| failure(e.into()))?;
        let Some(PausedJob { job, kind, undoing }) = paused else {
            continue;
        };
        let name = one_line(&device.nickname);
        // The same folders, or the command would not find that job.
        let dirs = given("--library-dir", all.library_dir.as_deref())
            + &given("--data-dir", args.data_dir.as_deref());
        if undoing {
            return Err(fail(format!(
                "the undo of a job of {name} is not finished: finish it with \
                 `coverly undo --job {job}{dirs}`"
            )));
        }
        let how = match kind {
            JobKind::Bring => "import",
            _ => "sync",
        };
        return Err(fail(format!(
            "a job of {name} is not finished: go on with it with \
             `coverly device {how} {} --apply --resume {job}{dirs}`, or undo it with \
             `coverly undo --job {job}{dirs}`",
            device.id,
        )));
    }
    db.forget_device(&device.id).map_err(failure)?;
    print_stdout(&format!(
        "Forgot {}. None of its files was touched.\n",
        one_line(&device.nickname)
    ))
}

/// Reads a device and keeps the read.
fn read(
    db: &mut LibraryDb,
    device: &Device,
    systems: &SystemDb,
    answers: &mut Answers,
    accept_missing: bool,
) -> Result<DeviceRead, Failure> {
    let r = OsVolumeResolver;
    let id = &storage(device)?.id;
    let env = ReadEnv {
        resolver: &r,
        systems,
        answers,
        cancel: &AtomicBool::new(false),
    };
    let read = read_storage(db, id, &env, &mut |_| {}).map_err(|e| ask(db, e))?;
    match store_read(db, &read, accept_missing, now_unix()).map_err(failure)? {
        Stored::Done { .. } => {}
        Stored::ManyMissing { missing, before } => {
            return Err(fail(format!(
                "{missing} of its {before} games are not there any more, so nothing was changed. \
                 If that is right, use --accept-missing"
            )))
        }
    }
    answers.settle(db, &r, id).map_err(failure)?;
    Ok(read)
}

/// What the user can answer when a card cannot be told.
pub(crate) fn ask(db: &LibraryDb, e: DeviceError) -> Failure {
    let DeviceError::NeedsAnswer(q) = e else {
        return failure(e);
    };
    let devices = db.devices().unwrap_or_default();
    let mut out = uncertain(&q);
    for d in devices.iter().filter(|d| is_option(d, &q)) {
        let _ = write!(
            out,
            "\n  if it is {}, use --same-as {}",
            one_line(&d.nickname),
            d.id
        );
    }
    out.push_str("\n  if it is another one, use --not-same");
    fail(out)
}

/// What is not known of the card that is there.
pub(crate) fn uncertain(q: &Question) -> String {
    format!(
        "it is not certain which card is at {}: {}.",
        one_line(&q.path.display().to_string()),
        why(q)
    )
}

pub(crate) fn is_option(d: &Device, q: &Question) -> bool {
    d.storages.iter().any(|s| q.options.contains(&s.id))
}

fn why(q: &Question) -> String {
    match q.why {
        AskWhy::Alike => "several have the same games".into(),
        AskWhy::OtherCard => "it has the games of a known one, but it is another card".into(),
        AskWhy::ChangedALot { found, sample } => {
            format!("only {found} of {sample} known files are there")
        }
        AskWhy::IdAndContentDisagree => "its id is of one and its games of another".into(),
        AskWhy::SharedId => "two cards have its id".into(),
        AskWhy::Empty => "there is nothing to compare it by".into(),
        AskWhy::MaybeCopy => "it has Coverly's file of a known one, but it is another card".into(),
        AskWhy::OlderCopy => "Coverly's file on it is older than the last one seen".into(),
        AskWhy::OtherBranch => "it looks like a copy used on another computer".into(),
        AskWhy::Imported => {
            "its device came in a library copy, and nobody has said here which card it is".into()
        }
    }
}

/// Answers the question of the connected card, as the command says.
pub(crate) fn answer(
    db: &LibraryDb,
    target: &DeviceStorage,
    same_as: Option<&str>,
    not_same: bool,
) -> Result<Answers, Failure> {
    match try_answer(db, target, same_as, not_same)? {
        (answers, None) => Ok(answers),
        (_, Some(q)) => Err(ask(db, DeviceError::NeedsAnswer(q))),
    }
}

/// [`answer`], or the question that `same_as` does not answer.
pub(crate) fn try_answer(
    db: &LibraryDb,
    target: &DeviceStorage,
    same_as: Option<&str>,
    not_same: bool,
) -> Result<(Answers, Option<Question>), Failure> {
    let r = OsVolumeResolver;
    let mut answers = Answers::default();
    if same_as.is_none() && !not_same {
        return Ok((answers, None));
    }
    // One question for each card it may be.
    for _ in 0..32 {
        let StorageMatch::Ask(q) =
            resolve_storage(db, &r, &target.id, &answers).map_err(failure)?
        else {
            break;
        };
        match same_as {
            Some(id) => {
                let said = device(db, id)?;
                if !is_option(&said, &q) {
                    return Ok((answers, Some(q)));
                }
                answers.say(&r, &q.path, storage(&said)?);
            }
            None => answers.deny(&r, &q.path, target),
        }
    }
    Ok((answers, None))
}

/// How a device is read.
pub(crate) struct Reading<'a> {
    pub same_as: Option<&'a str>,
    pub not_same: bool,
    pub accept_missing: bool,
    pub again: Again,
}

/// Reads a device whole, as «Comparar ahora».
pub(crate) fn read_through(
    db: &mut LibraryDb,
    cache: &Cache,
    target: &Device,
    how: &Reading,
) -> Result<(DeviceRead, Passed, Answers), Failure> {
    let r = OsVolumeResolver;
    let systems = SystemDb::builtin();
    let id = &storage(target)?.id;
    note_clones(db, &r).map_err(failure)?;
    let mut answers = answer(db, storage(target)?, how.same_as, how.not_same)?;
    let read = read(db, target, &systems, &mut answers, how.accept_missing)?;
    let dats = CacheDats::new(cache, &systems);
    let env = ReadEnv {
        resolver: &r,
        systems: &systems,
        answers: &answers,
        cancel: &AtomicBool::new(false),
    };
    let seed = (SystemTime::now().duration_since(UNIX_EPOCH)).map_or(0, |d| d.as_nanos() as u64);
    let mut passed = Passed::default();
    gather_evidence(db, id, how.again, seed, &env, &mut passed, &mut |_, _| {}).map_err(failure)?;
    pair_games(db, &target.id, &dats).map_err(failure)?;
    if read_twins(db, id, &env, &mut passed, &mut |_, _| {}).map_err(failure)? > 0 {
        pair_games(db, &target.id, &dats).map_err(failure)?;
    }
    Ok((read, passed, answers))
}

/// `--same-as` of a command that writes on the card is for good.
fn confirm(db: &mut LibraryDb, id: &str, answers: &mut Answers) -> Result<(), Failure> {
    let r = OsVolumeResolver;
    let found = resolve_storage(db, &r, id, answers).map_err(failure)?;
    if let StorageMatch::Sure { path, .. } = found {
        confirm_answer(db, id, Some((&r, &path))).map_err(failure)?;
        answers.confirm(&r, &path, &db.device_storage(id).map_err(failure)?);
        answers.settle(db, &r, id).map_err(failure)?;
    }
    Ok(())
}

fn not_written(e: CardFileError, id: &str) -> Failure {
    let more = match e {
        CardFileError::Off | CardFileError::Gone => {
            format!("; `coverly device card-file {id} --create --apply` puts one")
        }
        CardFileError::Unconfirmed => {
            format!("; if it is, `coverly device card-file {id} --update --same-as {id} --apply`")
        }
        CardFileError::ReadOnly => "; if the disk is damaged, check and repair it first".into(),
        _ => String::new(),
    };
    Failure {
        code: if e == CardFileError::Left { 3 } else { 1 },
        message: format!("Coverly's file on the card was not changed: {e}{more}"),
    }
}

fn card_file(
    db: &mut LibraryDb,
    dir: &Path,
    cache: &Cache,
    args: &CardFileArgs,
) -> Result<(), Failure> {
    let r = OsVolumeResolver;
    let target = device(db, &args.id)?;
    let id = storage(&target)?.id.clone();
    let name = one_line(&target.nickname);
    let set = |db: &mut LibraryDb, want| db.set_card_want(&id, want).map_err(failure);
    let mut said = String::new();
    if args.create || args.update {
        let reading = Reading {
            same_as: args.same_as.as_deref(),
            not_same: false,
            accept_missing: false,
            again: Again::Changed,
        };
        let (_, _, mut answers) = read_through(db, cache, &target, &reading)?;
        if args.apply {
            if args.same_as.is_some() {
                confirm(db, &id, &mut answers)?;
            }
            let how = if args.create {
                set(db, CardWant::On)?;
                How::Create
            } else {
                How::Update
            };
            let env = WriteEnv {
                resolver: &r,
                answers: &answers,
                forbidden: &forbidden(dir),
            };
            let written = update_card_file(db, &id, how, &env);
            said = match written.map_err(|e| not_written(e, &target.id))? {
                Written::Same => format!("The file on {name} was up to date.\n"),
                Written::New { bytes, .. } => format!(
                    "Wrote .coverly on {name}: {}. Nothing else on it was touched.\n",
                    human_bytes(bytes)
                ),
            };
        } else {
            let entries = index_entries(db, &id).map_err(failure)?;
            let (bytes, _, _) = index_bytes(&CardId::random(), None, &entries);
            said = format!(
                "It would write on {name} the folder .coverly, with card.coverly and one of \
                 index-a.coverly and index-b.coverly: {}. Nothing was written; use --apply.\n",
                human_bytes(bytes.len() as u64)
            );
        }
    } else if args.delete {
        let mut answers = answer(db, storage(&target)?, args.same_as.as_deref(), false)?;
        if args.apply {
            if args.same_as.is_some() {
                confirm(db, &id, &mut answers)?;
            }
            let env = WriteEnv {
                resolver: &r,
                answers: &answers,
                forbidden: &forbidden(dir),
            };
            let empty = delete_card_file(db, &id, &env).map_err(|e| not_written(e, &target.id))?;
            said = format!("Deleted Coverly's file from {name}.\n");
            if !empty {
                said.push_str("The folder .coverly has something else, and stays.\n");
            }
        } else {
            match resolve_storage(db, &r, &id, &answers).map_err(failure)? {
                StorageMatch::Sure { .. } => {}
                StorageMatch::Ask(q) => return Err(ask(db, DeviceError::NeedsAnswer(q))),
                StorageMatch::Offline => return Err(failure(DeviceError::NotConnected)),
            }
            said = format!(
                "It would delete the folder .coverly from {name}. Nothing was deleted; use \
                 --apply.\n"
            );
        }
    } else if args.off {
        set(db, CardWant::Off)?;
        said = format!("Coverly will not write its file on {name}. The one there stays.\n");
    }
    let stored = db.device_storage(&id).map_err(failure)?;
    let answers = answer(db, &stored, args.same_as.as_deref(), false)?;
    let look = match resolve_storage(db, &r, &id, &answers).map_err(failure)? {
        StorageMatch::Sure { path, .. } => Some(look_at_card_file(&path, &stored)),
        _ => None,
    };
    if args.json {
        return print_json(&json!({
            "device": target.id,
            "want": stored.card_want,
            "state": look.map(|l| l.state),
            "card_id": stored.card_id,
            "written_at": look.and_then(|l| l.written_at),
            "bytes": look.map(|l| l.bytes),
            "applied": args.off || args.apply,
        }));
    }
    if said.is_empty() {
        let state = look.map_or(json!("not connected"), |l| json!(l.state));
        said = format!(
            "{name}\n  kept on the card: {}\n  now: {}",
            stored.card_want.as_str(),
            state.as_str().unwrap_or_default()
        );
        if let Some((at, bytes)) = look.and_then(|l| Some((l.written_at?, l.bytes))) {
            let _ = write!(said, ", {} of {}", human_bytes(bytes), utc_date(at));
        }
        said.push('\n');
    }
    print_stdout(&said)
}

fn compare(
    db: &mut LibraryDb,
    dir: &Path,
    cache: &Cache,
    args: &CompareArgs,
) -> Result<(), Failure> {
    let r = OsVolumeResolver;
    let systems = SystemDb::builtin();
    let target = device(db, &args.id)?;
    let id = storage(&target)?.id.clone();
    let system = (args.system.as_deref())
        .map(|s| system_id(&systems, s))
        .transpose()?;
    let query = RowsQuery {
        status: args.status,
        system,
        limit: usize::MAX,
        ..RowsQuery::default()
    };
    let mut unknown_folders = Vec::new();
    let (mut unread_files, mut unread_library) = (BTreeSet::new(), BTreeSet::new());
    let mut note = String::new();
    let mut written = Ok(());
    if !args.stored {
        let reading = Reading {
            same_as: args.same_as.as_deref(),
            not_same: args.not_same,
            accept_missing: args.accept_missing,
            again: match args.fresh {
                true => Again::All,
                false => Again::Changed,
            },
        };
        let (read, passed, mut answers) = read_through(db, cache, &target, &reading)?;
        note = unknown(&read);
        unknown_folders = read.unknown_folders;
        note.push_str(&unread(&passed));
        unread_files = passed.unread;
        unread_library = passed.unread_library;
        if args.check {
            let env = ReadEnv {
                resolver: &r,
                systems: &systems,
                answers: &answers,
                cancel: &AtomicBool::new(false),
            };
            // And the ones with no pair that the library may have.
            let now = device(db, &args.id)?;
            let mut twins = twins_to_read(db, &now).map_err(failure)?;
            let both: Vec<(RowSide, Vec<String>)> = (rows(db, &target.id, &query)?.rows)
                .into_iter()
                .filter_map(|r| {
                    let (paired, game) = (r.library.is_some(), r.device?);
                    let twin = twins.remove(&game.id);
                    (paired || twin.is_some()).then(|| (game, twin.unwrap_or_default()))
                })
                .collect();
            for (i, (game, also)) in both.iter().enumerate() {
                eprintln!(
                    "checking {}/{} {}",
                    i + 1,
                    both.len(),
                    one_line(&game.title)
                );
                check_files_with(db, &game.id, also, &env, &mut |_, _| {}).map_err(failure)?;
            }
            let dats = CacheDats::new(cache, &systems);
            pair_games(db, &target.id, &dats).map_err(failure)?;
        }
        if args.update_card_file {
            if args.same_as.is_some() {
                confirm(db, &id, &mut answers)?;
            }
            let env = WriteEnv {
                resolver: &r,
                answers: &answers,
                forbidden: &forbidden(dir),
            };
            written = update_card_file(db, &id, How::Update, &env).map(|_| ());
        }
    }
    let view = rows_now(db, cache, &target.id, &query)?;
    let seen = db.device_storage(&id).map_err(failure)?;
    let read_at = seen.last_read_at;
    note.push_str(&skipped(&seen.skipped_links));
    // The table is shown all the same.
    let written = written.map_err(|e| not_written(e, &target.id));
    if args.json {
        print_json(&json!({
            "device": target.id,
            "read_at": read_at,
            "rows": view.rows,
            "total": view.total,
            "counts": view.counts,
            "systems": view.systems,
            "to_copy": view.to_copy,
            "to_update": view.to_update,
            "to_decide": view.to_decide,
            "held": view.held,
            "lacking": view.lacking,
            "space": view.space,
            "unknown_folders": unknown_folders,
            "skipped_links": seen.skipped_links,
            "unread_files": unread_files,
            "unread_library": unread_library,
        }))?;
        return written;
    }
    let when = match (args.stored, read_at) {
        (true, Some(at)) => format!(", as it was read on {}", utc_date(at)),
        (true, None) => ", which was never read".into(),
        _ => String::new(),
    };
    print_stdout(&format!(
        "{}{when}\n\n{}{note}",
        one_line(&target.nickname),
        text(&view)
    ))?;
    written
}

/// What the disks of the library have, looked at once.
static ART: OnceLock<Art> = OnceLock::new();

/// What the followed collections of a device hold now.
fn followed(db: &LibraryDb, id: &str, roots: &[RootStatus]) -> Result<Followed, Failure> {
    let collections = followed_collections(db, id).map_err(failure)?;
    let needed = needs_art(&collections) && ART.get().is_none();
    if let (true, Some(library)) = (needed, db.library().map_err(library_failure)?) {
        let layout = layout_of(&library);
        let art = disk_art(db, roots, &layout, &SystemDb::builtin())
            .map_err(crate::library_collection::failure)?;
        let _ = ART.set(art);
    }
    evaluate(db, &collections, ART.get()).map_err(failure)
}

/// The locations that are not connected, and a query of every row with what
/// is not in the database: the versions the user chose in the app, and what
/// the followed collections hold.
pub(crate) fn locations(db: &LibraryDb, id: &str) -> Result<(HashSet<String>, RowsQuery), Failure> {
    let roots = db.roots(&OsVolumeResolver).map_err(library_failure)?;
    let folders = (roots.iter()).map(|r| (&*r.id, r.path.as_deref().unwrap_or(&r.last_path)));
    let versions = Versions::of(&load_cli_settings().settings, folders);
    let query = RowsQuery {
        versions,
        followed: followed(db, id, &roots)?,
        ..RowsQuery::default()
    };
    let offline = roots.into_iter().filter(|r| r.path.is_none());
    Ok((offline.map(|r| r.id).collect(), query))
}

fn rows(db: &LibraryDb, id: &str, query: &RowsQuery) -> Result<DeviceRows, Failure> {
    let (offline, base) = locations(db, id)?;
    let query = RowsQuery {
        versions: base.versions,
        followed: base.followed,
        ..query.clone()
    };
    device_rows(db, id, &offline, &query).map_err(failure)
}

/// The games of the device that were said, each one once: by its path on the
/// card, by its id there or by the one of its game in the library.
pub(crate) fn find_games(
    rows: &[DeviceRow],
    said: &[String],
    device: &str,
) -> Result<Vec<String>, Failure> {
    let mut games: Vec<String> = Vec::new();
    for said in said {
        let mut found = false;
        let mut of_path: Vec<&str> = Vec::new();
        for row in rows {
            let Some(there) = &row.device else { continue };
            let of_library = row.library.as_ref().is_some_and(|l| l.id == *said);
            let is_path = same_written(&there.rel_path, said);
            if there.id != *said && !is_path && !of_library {
                continue;
            }
            found = true;
            if is_path && !of_path.contains(&&*there.id) {
                of_path.push(&there.id);
            }
            if !games.contains(&there.id) {
                games.push(there.id.clone());
            }
        }
        // A Linux card can have both, and they are seen as one.
        if of_path.len() > 1 {
            return Err(Failure::usage(format!(
                "{} games of the device have the path {}, with its accents written in another \
                 way; say which one by its id: {}",
                of_path.len(),
                one_line(said),
                of_path.join(", ")
            )));
        }
        if !found {
            return Err(Failure::usage(format!(
                "no game {} on the device; see `coverly device compare {device} --json`",
                one_line(said)
            )));
        }
    }
    Ok(games)
}

/// The same, compared again if the library changed since the last time.
pub(crate) fn rows_now(
    db: &mut LibraryDb,
    cache: &Cache,
    id: &str,
    query: &RowsQuery,
) -> Result<DeviceRows, Failure> {
    let view = rows(db, id, query)?;
    if !view.outdated {
        return Ok(view);
    }
    let dats = SystemDb::builtin();
    pair_games(db, id, &CacheDats::new(cache, &dats)).map_err(failure)?;
    rows(db, id, query)
}

fn text(view: &DeviceRows) -> String {
    let names: HashMap<Status, String> = (view.counts.iter())
        .map(|(s, n)| (*s, format!("{n} {}", s.as_str())))
        .collect();
    let counts: Vec<&str> = (Status::ALL.iter())
        .filter_map(|s| names.get(s).map(String::as_str))
        .collect();
    if view.rows.is_empty() {
        return format!("No games to show ({}).\n", counts.join(", "));
    }
    let mut lines = vec![["STATUS", "SYSTEM", "LIBRARY", "DEVICE", "HOW"]
        .map(String::from)
        .to_vec()];
    for r in &view.rows {
        let side = |s: &Option<RowSide>| match s {
            Some(s) => format!("{} ({})", one_line(&s.title), human_bytes(s.bytes)),
            None => "-".into(),
        };
        lines.push(vec![
            r.status.as_str().into(),
            r.system_id.clone(),
            side(&r.library),
            side(&r.device),
            how(r),
        ]);
    }
    format!("{}\n{}\n", table::render(&lines), counts.join(", "))
}

/// How the state of a row is known, and what else there is to say of it.
fn how(r: &DeviceRow) -> String {
    let mut out: Vec<String> = Vec::new();
    match r.proof {
        Some(Proof::Full) if r.whole => out.push("every byte read".into()),
        Some(Proof::Full) => out.push("every byte read, an equal copy".into()),
        Some(Proof::Declared) => out.push("the file itself says so".into()),
        Some(Proof::Title) => out.push("same title and version".into()),
        Some(Proof::Prefix) => out.push("same size and start".into()),
        None => {}
    }
    if r.from_card && r.proof.is_some() {
        out.push("as the card's own file says".into());
    }
    let files = [(&r.unread_library, "library"), (&r.unread_device, "device")];
    for (file, side) in files {
        let Some(file) = file else { continue };
        let theirs = match side {
            "library" => r.library.is_none(),
            _ => r.device.is_none(),
        };
        let file = one_line(file);
        out.push(match theirs {
            true => format!("may be {file} of the {side}, not fully read yet"),
            false => format!("{file} of the {side} is not fully read yet"),
        });
    }
    let cut = |s: &Option<RowSide>| s.as_ref().is_some_and(|s| s.incomplete);
    if cut(&r.library) {
        out.push("seems cut in the library".into());
    }
    if cut(&r.device) {
        out.push("seems cut on the device".into());
    }
    if r.status == Status::Changed {
        out.push(match r.changed_both {
            true => "Coverly copied it, and both changed since".into(),
            false => "Coverly copied it, and it changed there since".into(),
        });
    }
    if r.was_in_library {
        out.push("it was in the library, and is not any more".into());
    }
    if r.odd_sheet {
        out.push("its disc list names files that are not in its folder".into());
    }
    if r.by_user {
        out.push("you said so".into());
    }
    if r.library_offline {
        out.push("the library's disk is not connected".into());
    }
    if !r.also_on.is_empty() {
        let names: Vec<String> = r.also_on.iter().map(|n| one_line(n)).collect();
        out.push(format!("also on {}", names.join(", ")));
    }
    out.join("; ")
}

fn pair(
    db: &mut LibraryDb,
    cache: &Cache,
    id: &str,
    game: &str,
    library: Option<&str>,
) -> Result<(), Failure> {
    device(db, id)?;
    let no_game = || Failure::usage("no such game; see `coverly device compare --json`");
    match device_of_game(db, game) {
        Ok(of) if of == id => {}
        Ok(_) | Err(DeviceError::NotFound) => return Err(no_game()),
        Err(e) => return Err(failure(e)),
    }
    pair_by_hand(db, game, library).map_err(|e| match e {
        DeviceError::NotFound => no_game(),
        e => failure(e),
    })?;
    let systems = SystemDb::builtin();
    pair_games(db, id, &CacheDats::new(cache, &systems)).map_err(failure)?;
    print_stdout(match library {
        Some(_) => "They are the same game from now on. No file was touched.\n",
        None => "It is a game of its own from now on. No file was touched.\n",
    })
}

#[cfg(test)]
mod tests {
    use super::quoted;

    /// What the shell gives back is the path, whatever it has.
    #[test]
    fn a_path_is_one_word_of_its_shell() {
        for (windows, path, word) in [
            (false, "/a/my_data-1", "/a/my_data-1"),
            (false, "/a/my data", "'/a/my data'"),
            (false, "/a/it's $x", r"'/a/it'\''s $x'"),
            (false, r"/a\b", r"'/a\b'"),
            (true, r"C:\data\x", r"C:\data\x"),
            (true, r"C:\it's my data\", "\"C:\\it's my data\""),
            // In double quotes PowerShell would put its variables there.
            (true, r"C:\my $cash", r"'C:\my $cash'"),
            (true, r"C:\it's `n", r"'C:\it''s `n'"),
        ] {
            assert_eq!(quoted(path, windows), word);
        }
    }
}
