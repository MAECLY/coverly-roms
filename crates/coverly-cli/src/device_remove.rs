//! `coverly device remove`, `change` and `kept`: games that leave a card, or
//! change for the library's version, and what the computer keeps of them
//! (devices spec V30, V33 and §13). Without `--apply` they only list.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use clap::Args;
use coverly_core::cache::Cache;
use coverly_core::devices::change::{
    change_games, plan_change, resume_change, ApartWhy, ChangePlan, ChangeQuery, ChangeReport,
    ChangeWhy, NotChanged, Order, PlannedChange,
};
use coverly_core::devices::copy::CopyWhy;
use coverly_core::devices::gather::Again;
use coverly_core::devices::identity::{resolve_storage, Answers, StorageMatch};
use coverly_core::devices::journal::DeviceJob;
use coverly_core::devices::keep::{empty_kept, list_kept, KeptJob};
use coverly_core::devices::leave::WriteLeave;
use coverly_core::devices::plan::{ArtQuery, PlanQuery};
use coverly_core::devices::put_back::{
    put_back_kept, resume_removal, BackWhy, NewWhy, RemovalUndo,
};
use coverly_core::devices::removal::{
    plan_removal, KeepWhy, NotOut, PlannedOut, RemovalPlan, RemovalQuery, StaysWhy, Sure,
};
use coverly_core::devices::remove::{remove_games_from, OutWhy, RemovalReport};
use coverly_core::devices::resume::storage_of;
use coverly_core::devices::view::{DeviceRow, RowsQuery, Status};
use coverly_core::devices::{Device, DeviceError};
use coverly_core::library::LibraryDb;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::OsVolumeResolver;
use coverly_core::write::same_written;
use serde_json::json;

use crate::device::{
    ask, device, failure, locations, print_json, read_through, rows_now, storage, Reading,
};
use crate::device_choice::games_text;
use crate::device_copy::{
    answer_undo, connected, finish_quietly, leave, not_copied, paused, with_env, Writing,
};
use crate::device_sync::why as left_out_why;
use crate::library::library_failure;
use crate::library_collection::layout_of;
use crate::settings::load_cli_settings;
use crate::table::{human_bytes, one_line};
use crate::{print_stdout, table, Failure};

/// Takes games off a device. What the library does not have for sure is
/// copied to this computer first, and nothing of it is deleted from the card
/// before that copy was read back. Saves, licences and BIOS files stay. With
/// no --apply, it only lists.
#[derive(Debug, Args)]
pub struct RemoveArgs {
    #[command(flatten)]
    on: OnCard,
    /// Of a game that is a folder with files that Coverly does not know, take
    /// only the ones that it knows. The others may be saves, and stay.
    #[arg(long)]
    only_known: bool,
}

/// Changes the version of games of a device for the one of the library. If
/// both fit, the old one stays until the new one is whole there. With no
/// --apply, it only lists.
#[derive(Debug, Args)]
pub struct ChangeArgs {
    #[command(flatten)]
    on: OnCard,
}

#[derive(Debug, Args)]
struct OnCard {
    /// The device id (see `coverly device list`).
    id: String,
    /// A game of the device, by its path on the card, by its id there or by
    /// the one of its game in the library (repeatable; see `coverly device
    /// compare --json`).
    #[arg(long = "game", value_name = "GAME", required = true)]
    games: Vec<String>,
    /// The card that is connected is this device (only for this command).
    #[arg(long, value_name = "DEVICE_ID")]
    same_as: Option<String>,
    /// The card that is connected is another one (only for this command).
    #[arg(long, conflicts_with = "same_as")]
    not_same: bool,
    /// Many games are gone, and that is right.
    #[arg(long)]
    accept_missing: bool,
    /// Do it. Without it, only what would be done is told.
    #[arg(long)]
    apply: bool,
    /// The card that is connected is this device, and may be written on
    /// (only for this command). Without it, a card that does not prove which
    /// one it is stays as it is.
    #[arg(long, requires = "apply")]
    yes_this_card: bool,
    /// Data folder (job journals and what is kept; default: the backup
    /// location setting, else the app data folder).
    #[arg(long, value_name = "DIR")]
    data_dir: Option<PathBuf>,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

/// The files of games that left a card, that this computer keeps: undoing
/// that job puts them back.
#[derive(Debug, Args)]
pub struct KeptArgs {
    /// Delete them for good, and their jobs cannot be undone whole. The ones
    /// that have no other copy stay.
    #[arg(long)]
    empty: bool,
    /// Only the ones of this job (repeatable).
    #[arg(long = "job", value_name = "JOB")]
    jobs: Vec<String>,
    /// Also the ones that no other copy is known of.
    #[arg(long, requires = "empty")]
    also_only_copies: bool,
    /// Delete. Without it, only what would be deleted is told.
    #[arg(long, requires = "empty")]
    apply: bool,
    /// Data folder (default: the backup location setting, else the app data
    /// folder).
    #[arg(long, value_name = "DIR")]
    data_dir: Option<PathBuf>,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

fn fail(message: impl Into<String>) -> Failure {
    Failure {
        code: 1,
        message: message.into(),
    }
}

fn data_dir(given: Option<&Path>) -> Result<PathBuf, Failure> {
    crate::settings::data_dir(given, &load_cli_settings().settings)
        .ok_or_else(|| fail("cannot find the app data folder; pass --data-dir"))
}

/// The device as it was just read, its card, and the games that were said.
struct Ready {
    target: Device,
    card: PathBuf,
    answers: Answers,
    games: Vec<String>,
    /// Why each of them would not change its version.
    not_another: HashMap<String, &'static str>,
    data: PathBuf,
}

/// What is known of a game whose version does not change.
fn not_another(row: &DeviceRow) -> &'static str {
    match row.status {
        _ if row.library.is_none() => "no game of the library is known to be it",
        Status::Same => "it is the same one as in the library",
        Status::OtherVersion | Status::OtherFormat => {
            "another copy of it there already changes for the one of the library"
        }
        Status::Incomplete => "it, or the one of the library, seems incomplete",
        _ if row.library_offline => {
            "it is not known to be another version, and its disk of the library is not connected"
        }
        _ if row.all_read => {
            "both were read whole, and nothing says that they are two versions of one game"
        }
        _ => {
            "it is not known to be another version of a game of the library; `coverly device \
             compare --check` reads both whole"
        }
    }
}

fn every_row() -> RowsQuery {
    RowsQuery {
        limit: usize::MAX,
        ..RowsQuery::default()
    }
}

fn ready(db: &mut LibraryDb, cache: &Cache, args: &OnCard) -> Result<Ready, Failure> {
    let target = device(db, &args.id)?;
    let data = data_dir(args.data_dir.as_deref())?;
    let reading = Reading {
        same_as: args.same_as.as_deref(),
        not_same: args.not_same,
        accept_missing: args.accept_missing,
        again: Again::Changed,
    };
    let (_, _, answers) = read_through(db, cache, &target, &reading)?;
    let id = &storage(&target)?.id;
    let found = resolve_storage(db, &OsVolumeResolver, id, &answers).map_err(failure)?;
    let card = match found {
        StorageMatch::Sure { path, .. } => path,
        StorageMatch::Ask(q) => return Err(ask(db, DeviceError::NeedsAnswer(q))),
        StorageMatch::Offline => return Err(failure(DeviceError::NotConnected)),
    };
    let rows = rows_now(db, cache, &target.id, &every_row())?.rows;
    let mut games: Vec<String> = Vec::new();
    let mut not_another_of = HashMap::new();
    for said in &args.games {
        let mut found = false;
        let mut of_path: Vec<&str> = Vec::new();
        for row in &rows {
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
            not_another_of.insert(there.id.clone(), not_another(row));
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
                "no game {} on the device; see `coverly device compare {} --json`",
                one_line(said),
                target.id
            )));
        }
    }
    Ok(Ready {
        target: device(db, &args.id)?,
        card,
        answers,
        games,
        not_another: not_another_of,
        data,
    })
}

fn writing<'a>(args: &OnCard, dir: &'a Path, cache: &'a Cache, r: &'a Ready) -> Writing<'a> {
    Writing {
        library_dir: dir,
        data_dir: &r.data,
        cache,
        answers: r.answers.clone(),
        yes: args.yes_this_card,
        json: args.json,
    }
}

pub fn remove(
    db: &mut LibraryDb,
    dir: &Path,
    cache: &Cache,
    args: &RemoveArgs,
) -> Result<(), Failure> {
    let r = ready(db, cache, &args.on)?;
    let query = RemovalQuery {
        systems: &SystemDb::builtin(),
        resolver: &OsVolumeResolver,
        roots: &connected(db)?,
        data_dir: &r.data,
        only_known: args.only_known,
        cancel: &AtomicBool::new(false),
    };
    let plan = plan_removal(db, &r.target, &r.card, &r.games, &query).map_err(failure)?;
    if args.on.apply && !plan.games.is_empty() {
        let w = writing(&args.on, dir, cache, &r);
        let id = storage(&r.target)?.id.clone();
        let leave = leave(db, &r.target, &id, &w, |_| Ok(true))?;
        let report = with_env(db, &w, |db, env| remove_games_from(db, leave, &plan, env))?;
        let left = Left {
            text: removal_left(&plan),
            games: plan.left.len(),
            json: json!(plan.left),
        };
        return tell_removal(db, &r.target, &id, &report, &left, &w);
    }
    if args.on.json {
        print_json(&json!({
            "device": r.target.id,
            "games": plan.games,
            "left": plan.left,
            "counts": plan.counts,
            "frees": plan.frees,
            "keeps": plan.keeps,
            "may_keep": plan.may_keep,
            "lists_stay": plan.lists_stay.iter()
                .map(|(system, why)| json!({ "system": system, "why": why })).collect::<Vec<_>>(),
            "written": false,
        }))?;
    } else {
        print_stdout(&removal_text(&one_line(&r.target.nickname), &plan))?;
    }
    match args.on.apply {
        true => Err(not_done(plan.left.len(), "removed")),
        false => Ok(()),
    }
}

pub fn change(
    db: &mut LibraryDb,
    dir: &Path,
    cache: &Cache,
    args: &ChangeArgs,
) -> Result<(), Failure> {
    let r = ready(db, cache, &args.on)?;
    let library = db.library().map_err(library_failure)?;
    let layout = layout_of(&library.ok_or_else(|| Failure::usage("there is no library yet"))?);
    let query = ChangeQuery {
        plan: PlanQuery {
            systems: &SystemDb::builtin(),
            resolver: &OsVolumeResolver,
            roots: &connected(db)?,
            base: &locations(db, &r.target.id)?.1,
            art: Some(ArtQuery {
                library_dir: dir,
                layout: &layout,
                of_all: false,
            }),
            cancel: &AtomicBool::new(false),
        },
        data_dir: &r.data,
    };
    let plan = plan_change(db, &r.target, &r.card, &r.games, &query).map_err(failure)?;
    if args.on.apply && !plan.changes.is_empty() {
        let w = writing(&args.on, dir, cache, &r);
        let id = storage(&r.target)?.id.clone();
        let leave = leave(db, &r.target, &id, &w, |_| Ok(true))?;
        let report = with_env(db, &w, |db, env| change_games(db, leave, &plan, env))?;
        let left = Left {
            text: change_left(&plan, &r.not_another),
            games: plan.left.len(),
            json: json!(plan.left),
        };
        return tell_change(db, &r.target, &id, &report, &left, &w);
    }
    if args.on.json {
        print_json(&json!({
            "device": r.target.id,
            "changes": plan.changes,
            "left": plan.left,
            "written": false,
        }))?;
    } else {
        print_stdout(&change_text(
            &one_line(&r.target.nickname),
            &plan,
            &r.not_another,
        ))?;
    }
    match args.on.apply {
        true => Err(not_done(plan.left.len(), "changed")),
        false => Ok(()),
    }
}

/// Goes on with a job that is not a copy.
pub(crate) fn resume(
    db: &mut LibraryDb,
    device: &Device,
    id: &str,
    read: &DeviceJob,
    leave: WriteLeave,
    w: &Writing,
) -> Result<(), Failure> {
    let job = &*read.job;
    if read.is_change() {
        let report = with_env(db, w, |db, env| resume_change(db, leave, job, env))?;
        return tell_change(db, device, id, &report, &Left::default(), w);
    }
    let report = with_env(db, w, |db, env| resume_removal(db, leave, job, env))?;
    tell_removal(db, device, id, &report, &Left::default(), w)
}

fn files_text(files: usize) -> String {
    match files {
        1 => "1 file".into(),
        n => format!("{n} files"),
    }
}

fn removal_text(name: &str, plan: &RemovalPlan) -> String {
    let mut out = String::new();
    if plan.games.is_empty() {
        let _ = writeln!(out, "Nothing would be removed from {name}.");
    } else {
        let mut lines = vec![["SYSTEM", "GAME", "WOULD DELETE", "SIZE", "ITS COPY"]
            .map(String::from)
            .to_vec()];
        for g in &plan.games {
            for f in g.files.iter().chain(&g.pictures) {
                lines.push(vec![
                    g.system.clone(),
                    one_line(&g.title),
                    one_line(&f.rel),
                    human_bytes(f.size),
                    sure_text(g.sure).into(),
                ]);
            }
        }
        let _ = writeln!(
            out,
            "{}\n{} would be removed from {name}: {}, {}.",
            table::render(&lines),
            games_text(plan.games.len()),
            files_text(lines.len() - 1),
            human_bytes(plan.frees)
        );
        if plan.counts.keep > 0 {
            let _ = writeln!(
                out,
                "{} not in the library for sure: {} would be copied to this computer first. See \
                 `coverly device kept`.",
                games_text(plan.counts.keep),
                human_bytes(plan.keeps)
            );
        }
        if plan.counts.compare > 0 {
            let _ = writeln!(
                out,
                "{} to compare whole with the library's before anything goes, and copied to \
                 this computer first if they are not the same: {} at most.",
                games_text(plan.counts.compare),
                human_bytes(plan.may_keep)
            );
        }
        for g in &plan.games {
            out.push_str(&stays_text(g));
        }
        for (system, why) in &plan.lists_stay {
            let _ = writeln!(
                out,
                "The list of games of {system} would still name them: {}.",
                list_why(*why)
            );
        }
    }
    out.push_str(&removal_left(plan));
    out.push_str("\nNothing was changed on the device");
    out.push_str(if plan.games.is_empty() {
        ".\n"
    } else {
        "; use --apply to remove.\n"
    });
    out
}

fn sure_text(sure: Sure) -> &'static str {
    match sure {
        Sure::Same => "the library has the same",
        Sure::Compare => "to compare first",
        Sure::Keep { why } => match why {
            KeepWhy::NotInLibrary => "kept here: not in the library",
            KeepWhy::Offline => "kept here: its disk is not connected",
            KeepWhy::Differs => "kept here: the library's is not the same",
            KeepWhy::Incomplete => "kept here: the library's seems incomplete",
            KeepWhy::NotApart => "kept here: the library's may be the same file",
        },
    }
}

/// The files beside a game that nobody touches.
fn stays_text(g: &PlannedOut) -> String {
    let mut out = String::new();
    for s in &g.stays {
        let why = match &s.why {
            StaysWhy::Save => "a save".into(),
            StaysWhy::Licence => "a licence or a key".into(),
            StaysWhy::Bios => "a BIOS".into(),
            StaysWhy::Shared { title } => format!("{} uses it too", one_line(title)),
            StaysWhy::Unknown => "Coverly does not know what it is".into(),
        };
        let _ = writeln!(out, "  stays on the device: {} ({why})", one_line(&s.rel));
    }
    out
}

fn removal_left(plan: &RemovalPlan) -> String {
    let left = plan.left.iter();
    let mut out = listed_left(left.map(|l| (&*l.title, &*l.system, not_out(&l.why))));
    let unknown = |why: &NotOut| matches!(why, NotOut::UnknownFiles { .. });
    if plan.left.iter().any(|l| unknown(&l.why)) {
        out.push_str(
            "To take only the files that Coverly knows, use --only-known.
",
        );
    }
    out
}

fn change_left(plan: &ChangePlan, not_another: &HashMap<String, &'static str>) -> String {
    let left = plan.left.iter().map(|l| {
        let not_another = not_another.get(&l.id).copied().unwrap_or_default();
        (&*l.title, &*l.system, not_changed(&l.why, not_another))
    });
    listed_left(left)
}

fn listed_left<'a>(left: impl Iterator<Item = (&'a str, &'a str, String)>) -> String {
    let mut out = String::new();
    for (title, system, why) in left {
        if out.is_empty() {
            out.push_str("\nThese stay as they are:\n");
        }
        let _ = writeln!(out, "  {} ({system}): {why}", one_line(title));
    }
    out
}

fn not_out(why: &NotOut) -> String {
    match why {
        NotOut::NotThere => "it is not on the device any more".into(),
        NotOut::UnknownFiles { count, names } => {
            let names: Vec<String> = names.iter().map(|n| one_line(n)).collect();
            format!(
                "its folder has {} that Coverly does not know, and may be a save: {}",
                files_text(*count),
                names.join(", ")
            )
        }
        NotOut::Nothing => "all its files are of another game too, or never go".into(),
        NotOut::Unreadable => "it is a link, or it cannot be read".into(),
        NotOut::MayBeLibrary => "its file may be the one of the library itself".into(),
        NotOut::NoRoomToKeep { bytes } => format!(
            "this computer has no room for the {} that have to be copied first",
            human_bytes(*bytes)
        ),
    }
}

fn not_changed(why: &NotChanged, not_another: &str) -> String {
    match why {
        NotChanged::NotAnother => not_another.into(),
        NotChanged::Out { why } => not_out(why),
        NotChanged::New { why } => left_out_why(why),
        NotChanged::NoRoom { needs, free } => format!(
            "the library's version needs {}, and there would be {} without the old one",
            human_bytes(*needs),
            human_bytes(*free)
        ),
    }
}

fn change_text(
    name: &str,
    plan: &ChangePlan,
    not_another: &HashMap<String, &'static str>,
) -> String {
    let mut out = String::new();
    if plan.changes.is_empty() {
        let _ = writeln!(out, "No game of {name} would change its version.");
    } else {
        let mut lines = vec![["SYSTEM", "NOW THERE", "WOULD BE", "SIZE", "THE OLD ONE"]
            .map(String::from)
            .to_vec()];
        for c in &plan.changes {
            let main = c.new.new_folder.as_ref();
            let main = main.or(c.new.files.last().map(|f| &f.to));
            lines.push(vec![
                c.out.system.clone(),
                one_line(&c.out.rel),
                main.map_or(String::new(), |to| one_line(to)),
                human_bytes(c.new.files.iter().map(|f| f.size).sum()),
                sure_text(c.out.sure).into(),
            ]);
        }
        let _ = writeln!(
            out,
            "{}\n{} of {name} would change for the library's.",
            table::render(&lines),
            games_text(plan.changes.len())
        );
        for c in &plan.changes {
            let title = one_line(&c.out.title);
            let _ = match c.order {
                Order::Both => writeln!(
                    out,
                    "{title}: the old one stays there until the new one is whole."
                ),
                Order::OldFirst { why } => writeln!(
                    out,
                    "{title}: {}. While it is copied, the game is not on the card. If the copy \
                     fails, the old one is put back.",
                    match why {
                        ApartWhy::NoRoom => "both do not fit at once",
                        ApartWhy::SameFolder => "both are a folder with the same name",
                    }
                ),
            };
            if c.other_format {
                let _ = writeln!(
                    out,
                    "{title}: it is another format, and the console may not find its save \
                     with it. The save stays there."
                );
            } else if may_lose_its_save(c) {
                let _ = writeln!(
                    out,
                    "{title}: the new one has another name, and the console may not find its \
                     save with it. The save stays there."
                );
            }
            out.push_str(&stays_text(&c.out));
        }
    }
    out.push_str(&change_left(plan, not_another));
    out.push_str("\nNothing was changed on the device");
    out.push_str(if plan.changes.is_empty() {
        ".\n"
    } else {
        "; use --apply to change.\n"
    });
    out
}

/// It has a save, and consoles name it after the file of the game.
fn may_lose_its_save(c: &PlannedChange) -> bool {
    let new = (c.new.new_folder.as_ref()).or(c.new.files.last().map(|f| &f.to));
    c.out.stays.iter().any(|s| s.why == StaysWhy::Save)
        && new.is_some_and(|to| save_name(to) != save_name(&c.out.rel))
}

/// The name of a file without its extension.
fn save_name(rel: &str) -> &str {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    match name.rsplit_once('.') {
        Some((stem, ext)) if (1..=5).contains(&ext.len()) && !ext.contains(' ') => stem,
        _ => name,
    }
}

/// Why a list of games stays as it was.
fn list_why(why: CopyWhy) -> &'static str {
    match why {
        CopyWhy::BadList => "it cannot be read",
        CopyWhy::Changed => "something else is writing in it",
        CopyWhy::UnsavedList => {
            "the console was turned off without saving its changes; start it, and shut it down \
             from its menu"
        }
        why => not_copied(why),
    }
}

fn out_why(why: OutWhy) -> &'static str {
    match why {
        OutWhy::Changed => "it changed on the device meanwhile",
        OutWhy::InUse => "a program has a file of it open",
        OutWhy::MayBeLibrary => "its file may be the one of the library itself",
        OutWhy::LibraryChanged => "the library's copy changed meanwhile",
        OutWhy::NoRoomToKeep => "this computer has no room for its copy",
        OutWhy::NotKept => "this computer could not keep its copy",
        OutWhy::CardRefused => "the card did not let it",
    }
}

fn change_why(why: ChangeWhy) -> &'static str {
    match why {
        ChangeWhy::Out { why } => out_why(why),
        ChangeWhy::Copy { why } => not_copied(why),
        ChangeWhy::NoRoom => "the new one does not fit any more",
    }
}

/// The games that the plan left out: they are asked for, and stay.
#[derive(Default)]
struct Left {
    text: String,
    games: usize,
    json: serde_json::Value,
}

fn not_done(games: usize, done: &str) -> Failure {
    fail(format!("{} not {done}", games_text(games)))
}

/// What both reports say of the lists of games and of how it ended.
struct Ending<'a> {
    job: &'a str,
    failed: usize,
    lists_failed: &'a [(String, CopyWhy)],
    paused: Option<&'a coverly_core::devices::copy::Paused>,
    left: usize,
    doing: &'static str,
    done: &'static str,
}

fn end(out: &mut String, device: &Device, e: &Ending, w: &Writing) -> Result<(), Failure> {
    for (system, why) in e.lists_failed {
        let _ = writeln!(
            out,
            "  the list of games of {system} stays as it was: {}",
            list_why(*why)
        );
    }
    let _ = writeln!(out, "To undo it: coverly undo --job {}", e.job);
    if !w.json {
        print_stdout(out)?;
    }
    if let Some(p) = e.paused {
        let mut failure = paused(p, &one_line(&device.nickname), e.doing);
        let _ = write!(
            failure.message,
            ". {} left; go on with `coverly device sync {} --apply --resume {}`, or undo it \
             with `coverly undo --job {}`",
            games_text(e.left),
            device.id,
            e.job,
            e.job
        );
        return Err(failure);
    }
    match e.failed {
        0 => Ok(()),
        n => Err(not_done(n, e.done)),
    }
}

fn stayed(out: &mut String, files: &[String]) {
    for rel in files {
        let _ = writeln!(
            out,
            "  could not be deleted, and is there: {}",
            one_line(rel)
        );
    }
}

fn tell_removal(
    db: &mut LibraryDb,
    device: &Device,
    id: &str,
    report: &RemovalReport,
    left: &Left,
    w: &Writing,
) -> Result<(), Failure> {
    let job = finish_quietly(db, id, &report.job, report.paused.as_ref(), w)?;
    let title_of: HashMap<&str, &str> = (job.planned_outs.iter())
        .map(|o| (&*o.id, &*o.title))
        .collect();
    if w.json {
        print_json(&json!({
            "device": device.id,
            "written": true,
            "job": report.job,
            "removed": report.removed,
            "failed": report.failed.iter()
                .map(|(game, why)| json!({ "game": game, "why": why })).collect::<Vec<_>>(),
            "left": report.left,
            "left_out": left.json,
            "lists": report.lists,
            "lists_failed": report.lists_failed.iter()
                .map(|(system, why)| json!({ "system": system, "why": why })).collect::<Vec<_>>(),
            "paused": report.paused,
        }))?;
    }
    let mut out = format!(
        "Removed {} from {}. Job {}.\n",
        games_text(report.removed.len()),
        one_line(&device.nickname),
        report.job
    );
    let kept = report.removed.iter().filter(|g| g.kept).count();
    if kept > 0 {
        let _ = writeln!(
            out,
            "This computer keeps a copy of {}: see `coverly device kept`.",
            games_text(kept)
        );
    }
    for g in &report.removed {
        stayed(&mut out, &g.stayed);
    }
    for (game, why) in &report.failed {
        let title = one_line(title_of.get(&**game).unwrap_or(&&**game));
        let _ = writeln!(out, "  not removed: {title}: {}", out_why(*why));
    }
    out.push_str(&left.text);
    let ending = Ending {
        job: &report.job,
        failed: report.failed.len() + left.games,
        lists_failed: &report.lists_failed,
        paused: report.paused.as_ref(),
        left: report.left,
        doing: "removing",
        done: "removed",
    };
    end(&mut out, device, &ending, w)
}

fn tell_change(
    db: &mut LibraryDb,
    device: &Device,
    id: &str,
    report: &ChangeReport,
    left: &Left,
    w: &Writing,
) -> Result<(), Failure> {
    let job = finish_quietly(db, id, &report.job, report.paused.as_ref(), w)?;
    let title_of: HashMap<&str, &str> = (job.planned_outs.iter())
        .map(|o| (&*o.id, &*o.title))
        .collect();
    if w.json {
        print_json(&json!({
            "device": device.id,
            "written": true,
            "job": report.job,
            "changed": report.changed,
            "failed": report.failed.iter()
                .map(|(game, why)| json!({ "game": game, "why": why })).collect::<Vec<_>>(),
            "pictures_failed": report.pictures_failed,
            "left": report.left,
            "left_out": left.json,
            "lists": report.lists,
            "lists_failed": report.lists_failed.iter()
                .map(|(system, why)| json!({ "system": system, "why": why })).collect::<Vec<_>>(),
            "paused": report.paused,
        }))?;
    }
    let mut out = format!(
        "Changed the version of {} on {}. Job {}.\n",
        games_text(report.changed.len()),
        one_line(&device.nickname),
        report.job
    );
    let kept = report.changed.iter().filter(|g| g.kept).count();
    if kept > 0 {
        let _ = writeln!(
            out,
            "This computer keeps a copy of the old one of {}: see `coverly device kept`.",
            games_text(kept)
        );
    }
    for g in &report.changed {
        stayed(&mut out, &g.stayed);
    }
    for (game, why) in &report.failed {
        let title = one_line(title_of.get(&**game).unwrap_or(&&**game));
        let _ = writeln!(
            out,
            "  not changed, and the old one is there: {title}: {}",
            change_why(*why)
        );
    }
    if report.pictures_failed > 0 {
        let _ = writeln!(out, "  pictures not copied: {}", report.pictures_failed);
    }
    out.push_str(&left.text);
    let ending = Ending {
        job: &report.job,
        failed: report.failed.len() + left.games,
        lists_failed: &report.lists_failed,
        paused: report.paused.as_ref(),
        left: report.left,
        doing: "changing",
        done: "changed",
    };
    end(&mut out, device, &ending, w)
}

/// What an undo put back.
pub(crate) fn tell_undo(name: &str, undone: &RemovalUndo) -> Result<(), Failure> {
    let mut out = format!(
        "Undid device job {}: {} back on {name}\n",
        undone.job,
        games_text(undone.back.len())
    );
    for s in &undone.stays {
        let _ = writeln!(
            out,
            "  not put back: {} ({}): {}",
            one_line(&s.title),
            s.system,
            back_why(&s.why)
        );
    }
    for (system, why) in &undone.lists_kept {
        let _ = writeln!(
            out,
            "  the list of games of {system} stays as it was: {}",
            list_why(*why)
        );
    }
    print_stdout(&out)?;
    if let Some(p) = &undone.paused {
        return Err(paused(p, name, "undoing"));
    }
    match undone.stays.len() {
        0 => Ok(()),
        n => Err(fail(format!(
            "{} not put back; that job can be undone again",
            games_text(n)
        ))),
    }
}

fn back_why(why: &BackWhy) -> &'static str {
    match why {
        BackWhy::NameTaken => "something else has its name on the card",
        BackWhy::Nowhere => "neither the library nor this computer has it any more",
        BackWhy::Away { .. } => "it may be on a disk of the library that is not connected",
        BackWhy::CardRefused => "the card did not let it",
        BackWhy::NewStays { why } => match why {
            NewWhy::Changed => "the new version changed on the device since, and it stays",
            NewWhy::OnlyCopy => "the new version there is its only copy, and it stays",
            NewWhy::Waiting => {
                "the library's disk is not connected, so the new version stays for now"
            }
            NewWhy::InUse => "a program has the new version open",
        },
    }
}

/// Puts back what `job` keeps when its journal is lost. `None`: nothing is
/// kept of it.
pub(crate) fn undo_kept(
    db: &mut LibraryDb,
    job: &str,
    same_as: Option<&str>,
    mut w: Writing,
) -> Result<Option<()>, Failure> {
    let kept = list_kept(w.data_dir, &connected(db)?).map_err(failure)?;
    let tag = kept.into_iter().find(|k| k.job == job).and_then(|k| k.tag);
    let Some(tag) = tag else { return Ok(None) };
    let (device, id) = storage_of(db, &tag).map_err(failure)?;
    w.answers = answer_undo(db, &device, &id, same_as)?;
    let leave = leave(db, &device, &id, &w, |_| Ok(true))?;
    let undone = with_env(db, &w, |db, env| put_back_kept(db, leave, job, env))?;
    tell_undo(&one_line(&device.nickname), &undone).map(Some)
}

pub fn kept(db: &LibraryDb, dir: &Path, args: &KeptArgs) -> Result<(), Failure> {
    let data = data_dir(args.data_dir.as_deref())?;
    let roots = connected(db)?;
    let mut all = list_kept(&data, &roots).map_err(failure)?;
    if let Some(job) = (args.jobs.iter()).find(|j| !all.iter().any(|k| k.job == **j)) {
        return Err(Failure::usage(format!(
            "nothing is kept of a job {}; see `coverly device kept`",
            one_line(job)
        )));
    }
    if !args.jobs.is_empty() {
        all.retain(|k| args.jobs.contains(&k.job));
    }
    if args.apply {
        // One that did not end needs them to go on or back.
        let jobs: Vec<String> = (all.iter().filter(|k| !k.paused))
            .map(|k| k.job.clone())
            .collect();
        let gone = empty_kept(dir, &data, &roots, &jobs, args.also_only_copies);
        let gone = gone.map_err(failure)?;
        if args.json {
            return print_json(&json!({ "deleted": gone }));
        }
        return print_stdout(&format!(
            "Deleted {}, {}.\n",
            files_text(gone.files),
            human_bytes(gone.bytes)
        ));
    }
    if args.json {
        return print_json(&json!({
            "jobs": all.iter().map(|k| json!({
                "job": k.job,
                "device": k.device,
                "name": k.tag.as_ref().map(|t| &t.nickname),
                "bytes": k.bytes(),
                "paused": k.paused,
                "unreadable": k.unreadable,
                "files": k.files.iter().map(|f| json!({
                    "title": f.title,
                    "system": f.system,
                    "place": f.place,
                    "size": f.size,
                    "only_copy": f.only_copy,
                })).collect::<Vec<_>>(),
                "lost": k.lost.len(),
                "unnamed": k.unnamed.len(),
            })).collect::<Vec<_>>(),
        }));
    }
    print_stdout(&kept_text(&all, args))
}

fn kept_text(all: &[KeptJob], args: &KeptArgs) -> String {
    if all.is_empty() {
        return "This computer keeps no files of games that left a card.\n".into();
    }
    let mut lines = vec![["JOB", "DEVICE", "GAME", "SIZE", "OTHER COPY"]
        .map(String::from)
        .to_vec()];
    for k in all {
        let name = k.tag.as_ref().map_or("?".into(), |t| one_line(&t.nickname));
        for f in &k.files {
            lines.push(vec![
                k.job.clone(),
                name.clone(),
                one_line(&f.title),
                human_bytes(f.size),
                if f.only_copy { "none known" } else { "yes" }.into(),
            ]);
        }
        for (file, size) in &k.unnamed {
            lines.push(vec![
                k.job.clone(),
                name.clone(),
                one_line(file),
                human_bytes(*size),
                "not known".into(),
            ]);
        }
    }
    let mut out = table::render(&lines);
    let bytes = all.iter().map(KeptJob::bytes).sum();
    let _ = writeln!(out, "\n{} in all.", human_bytes(bytes));
    let waits = all.iter().filter(|k| k.paused).count();
    if waits > 0 {
        let _ = writeln!(out, "The ones of a job that did not end cannot be deleted.");
    }
    let only = (all.iter().flat_map(|k| &k.files))
        .filter(|f| f.only_copy)
        .count();
    if !args.empty {
        out.push_str("To put them back, undo their job: coverly undo --job JOB\n");
        return out;
    }
    if only > 0 && !args.also_only_copies {
        let _ = writeln!(
            out,
            "{} with no other copy would stay; to delete them too, use --also-only-copies.",
            files_text(only)
        );
    }
    out.push_str("Nothing was deleted; use --apply to delete for good.\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_is_named_after_the_file_of_the_game() {
        assert_eq!(save_name("roms/gba/Racer (USA).gba"), "Racer (USA)");
        assert_eq!(
            save_name("roms/gba/Racer (USA) (Rev 1).zip"),
            "Racer (USA) (Rev 1)"
        );
        assert_eq!(save_name("roms/dos/Mr. Driller"), "Mr. Driller");
    }
}
