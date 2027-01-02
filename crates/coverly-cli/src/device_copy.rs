//! Copies to a device from the command line, going on with one and undoing
//! it (devices spec §8 and §13). A card that does not prove which one it is
//! gets nothing until the command says that it is that one, each time.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use coverly_core::cache::Cache;
use coverly_core::dedupe::source::CacheDats;
use coverly_core::devices::card_file::WriteEnv;
use coverly_core::devices::copy::{copy_games, CopyEnv, CopyProgress, CopyReport, CopyWhy, Paused};
use coverly_core::devices::finish::{finish_job, FinishEnv, SecondLook};
use coverly_core::devices::identity::{resolve_storage, Answers, StorageMatch};
use coverly_core::devices::journal::{device_job, DeviceJob};
use coverly_core::devices::leave::{ask_to_write, Asked, WriteLeave, WriteProof};
use coverly_core::devices::plan::DevicePlan;
use coverly_core::devices::put_back::undo_removal;
use coverly_core::devices::read::ReadEnv;
use coverly_core::devices::resume::{looks_as_left, resume_copy, storage_of, LeftSays};
use coverly_core::devices::undo::{undo_copy, DeviceUndo};
use coverly_core::devices::{Device, DeviceError};
use coverly_core::library::LibraryDb;
use coverly_core::organize::large_transfer_threshold;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::OsVolumeResolver;
use coverly_core::write::{list_jobs, JobKind};
use serde_json::{json, Value};

use crate::device::{ask, failure, is_option, print_json, storage, try_answer, uncertain};
use crate::device_choice::games_text;
use crate::device_remove;
use crate::library::{forbidden, library_failure};
use crate::table::{human_bytes, one_line};
use crate::{print_stdout, Failure};

/// What a command that writes on a card was told, and where Coverly's own
/// folders are.
pub(crate) struct Writing<'a> {
    pub library_dir: &'a Path,
    pub data_dir: &'a Path,
    pub cache: &'a Cache,
    pub answers: Answers,
    /// `--yes-this-card`.
    pub yes: bool,
    pub json: bool,
}

/// A number of covers, and of other pictures.
pub(crate) fn pictures_text(covers: usize, others: usize) -> String {
    let some = |n: usize, one: &str, many: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {many}")),
    };
    let both = [
        some(covers, "cover", "covers"),
        some(others, "other picture", "other pictures"),
    ];
    both.into_iter().flatten().collect::<Vec<_>>().join(" and ")
}

/// A number of pictures of any kind.
fn count_pictures(n: usize) -> String {
    match n {
        1 => "1 picture".into(),
        n => format!("{n} pictures"),
    }
}

fn fail(message: impl Into<String>) -> Failure {
    Failure {
        code: 1,
        message: message.into(),
    }
}

fn was_undoing(job: &str) -> String {
    format!(
        "that job was being undone, so it does not go on; finish undoing it with \
         `coverly undo --job {job}`"
    )
}

/// The errors of a copy, and what to do.
fn stopped(db: &LibraryDb, e: DeviceError) -> Failure {
    match e {
        DeviceError::NeedsAnswer(_) => ask(db, e),
        DeviceError::Busy { job } => fail(format!(
            "a job on this device, or its undo, stopped before its end: go on with it with \
             `coverly device sync ID --apply --resume {job}`, or undo it with \
             `coverly undo --job {job}`"
        )),
        DeviceError::ListLost => fail(
            "the list of that job cannot be read, so it cannot go on; undo it with \
             `coverly undo --job JOB`, or consider it finished in the app",
        ),
        DeviceError::WasUndoing { job } => fail(was_undoing(&job)),
        DeviceError::NotDoneHere { there, of } => fail(format!(
            "this does not look like the card of that copy: {there} of its {of} files are there. \
             To undo only what is there, use `coverly undo` with --only-what-matches"
        )),
        e => failure(e),
    }
}

/// The locations of the library that are connected, by id.
pub(crate) fn connected(db: &LibraryDb) -> Result<HashMap<String, PathBuf>, Failure> {
    let roots = db.roots(&OsVolumeResolver).map_err(library_failure)?;
    Ok(roots
        .into_iter()
        .filter_map(|root| Some((root.id, root.path?)))
        .collect())
}

/// Lets a job write on the card that is there. Without the proof of the card
/// or the option, an error that shows the card.
pub(crate) fn leave(
    db: &mut LibraryDb,
    device: &Device,
    id: &str,
    w: &Writing,
    is_sure: impl FnOnce(&Asked) -> Result<bool, DeviceError>,
) -> Result<WriteLeave, Failure> {
    let env = WriteEnv {
        resolver: &OsVolumeResolver,
        answers: &w.answers,
        forbidden: &forbidden(w.library_dir),
    };
    let asked = ask_to_write(db, id, &env).map_err(|e| stopped(db, e))?;
    let sure = is_sure(&asked).map_err(|e| stopped(db, e))?;
    if !w.yes && !(sure && asked.proof() == WriteProof::Proven) {
        return Err(fail(which_card(&one_line(&device.nickname), &asked)));
    }
    asked.accept(db, &env, w.yes).map_err(|e| stopped(db, e))
}

fn which_card(name: &str, asked: &Asked) -> String {
    let face = asked.face();
    let mut out = format!(
        "nothing was written. This would write on the card at {}",
        one_line(&asked.path().display().to_string())
    );
    if let Some(total) = face.total {
        let _ = write!(out, ", of {}", human_bytes(total));
    }
    if let Some(free) = face.free {
        let _ = write!(out, " with {} free", human_bytes(free));
    }
    if !face.games.is_empty() {
        let games: Vec<String> = face.games.iter().map(|g| one_line(g)).collect();
        let _ = write!(out, ". It has {}", games.join(", "));
    }
    let _ = write!(
        out,
        ".\n  if it is {name}, use --yes-this-card (only for this command)"
    );
    out
}

pub(crate) fn with_env<T>(
    db: &mut LibraryDb,
    w: &Writing,
    f: impl FnOnce(&mut LibraryDb, &CopyEnv) -> Result<T, DeviceError>,
) -> Result<T, Failure> {
    let roots = connected(db)?;
    let shows = std::io::stderr().is_terminal();
    let last = std::cell::Cell::new(0);
    let progress = |p: CopyProgress| {
        if shows && last.replace(p.game) != p.game {
            eprintln!("{} of {}: {}", p.game, p.games, one_line(&p.title));
        }
    };
    let env = CopyEnv {
        write: WriteEnv {
            resolver: &OsVolumeResolver,
            answers: &w.answers,
            forbidden: &forbidden(w.library_dir),
        },
        library_dir: w.library_dir,
        data_dir: w.data_dir,
        roots: &roots,
        cancel: &AtomicBool::new(false),
        progress: &progress,
    };
    f(db, &env).map_err(|e| stopped(db, e))
}

/// Copies `plan` to `device`.
pub(crate) fn copy(
    db: &mut LibraryDb,
    device: &Device,
    plan: &DevicePlan,
    large: bool,
    w: &Writing,
) -> Result<(), Failure> {
    fits(plan, large)?;
    copy_told(db, device, plan, w)?.print(w)
}

/// That it is not too much to begin with, before anything is written.
pub(crate) fn fits(plan: &DevicePlan, large: bool) -> Result<(), Failure> {
    if plan.space.short_by > 0 {
        return Err(fail(format!(
            "the chosen games do not fit: {} short. Nothing was written; choose fewer with \
             `coverly device pick`",
            human_bytes(plan.space.short_by)
        )));
    }
    if plan.space.adds >= large_transfer_threshold() && !large {
        return Err(fail(format!(
            "this would copy {}. Nothing was written; if that is right, use --large",
            human_bytes(plan.space.adds)
        )));
    }
    Ok(())
}

/// How a copy ended, and what the command ends with.
pub(crate) struct Copied {
    pub json: Value,
    pub text: String,
    pub end: Result<(), Failure>,
    /// It got to its end, and the card keeps what is written on it.
    pub whole: bool,
    pub report: CopyReport,
}

impl Copied {
    fn print(self, w: &Writing) -> Result<(), Failure> {
        match w.json {
            true => print_json(&self.json)?,
            false => print_stdout(&self.text)?,
        }
        self.end
    }
}

/// Copies `plan`, that [`fits`], and prints nothing of how it ended.
pub(crate) fn copy_told(
    db: &mut LibraryDb,
    device: &Device,
    plan: &DevicePlan,
    w: &Writing,
) -> Result<Copied, Failure> {
    let id = storage(device)?.id.clone();
    let leave = leave(db, device, &id, w, |_| Ok(true))?;
    let report = with_env(db, w, |db, env| copy_games(db, leave, plan, env))?;
    tell_copy(db, device, &id, report, w)
}

fn job_of(w: &Writing, job: &str) -> Result<DeviceJob, Failure> {
    let jobs = list_jobs(w.data_dir).map_err(|e| fail(e.to_string()))?;
    if (jobs.iter()).any(|j| j.job == job && j.kind == JobKind::Bring) {
        return Err(Failure::usage(format!(
            "{} brought games from the device, and is no copy to it: go on with \
             `coverly device import ID --apply --resume {0}`",
            one_line(job)
        )));
    }
    if !(jobs.iter()).any(|j| j.job == job && j.kind == JobKind::Device) {
        return Err(Failure::usage(format!(
            "no copy to a device {}; see `coverly undo --list`",
            one_line(job)
        )));
    }
    device_job(w.data_dir, job).map_err(|e| fail(e.to_string()))
}

/// The card is the one of `job` without asking.
fn is_of(job: &DeviceJob, id: &str, asked: &Asked, only: bool) -> Result<bool, DeviceError> {
    let left = looks_as_left(asked.path(), job);
    match left.says() {
        LeftSays::NotDoneHere if !only => Err(DeviceError::NotDoneHere {
            there: left.there,
            of: left.of,
        }),
        says => Ok(says == LeftSays::Same && id == job.tag.storage),
    }
}

/// Goes on with `job`, that is of `device`.
pub(crate) fn resume(
    db: &mut LibraryDb,
    device: &Device,
    job: &str,
    w: &Writing,
) -> Result<(), Failure> {
    let read = job_of(w, job)?;
    let (of, id) = storage_of(db, &read.tag).map_err(failure)?;
    if of.id != device.id {
        return Err(Failure::usage(format!(
            "that copy is of another device, {}",
            one_line(&of.nickname)
        )));
    }
    if read.is_undoing() {
        return Err(fail(was_undoing(job)));
    }
    let leave = leave(db, device, &id, w, |a| is_of(&read, &id, a, false))?;
    if read.is_removal() {
        return device_remove::resume(db, device, &id, &read, leave, w);
    }
    let report = with_env(db, w, |db, env| resume_copy(db, leave, job, env))?;
    tell_copy(db, device, &id, report, w)?.print(w)
}

/// Takes back what `job` copied. `only`: what is there of it, on a card that
/// does not seem to be the one. `same_as`: the device whose card is there.
pub(crate) fn undo(
    db: &mut LibraryDb,
    job: &str,
    only: bool,
    same_as: Option<&str>,
    mut w: Writing,
) -> Result<(), Failure> {
    let read = job_of(&w, job)?;
    let (device, id) = storage_of(db, &read.tag).map_err(|e| match e {
        DeviceError::NotConnected => Failure {
            code: 3,
            message: format!(
                "{} is not in Coverly any more; add it again with `coverly device add` to undo \
                 this copy",
                one_line(&read.tag.nickname)
            ),
        },
        e => failure(e),
    })?;
    w.answers = answer_undo(db, &device, &id, same_as)?;
    let w = &w;
    let mut other = false;
    let leave = leave(db, &device, &id, w, |a| {
        let left = looks_as_left(a.path(), &read);
        // The answer is all that says that it is this card, and nothing on it
        // agrees: the undo would find nothing, and the job would be over.
        other = same_as.is_some() && left.of > 0 && left.there == 0;
        match other {
            true => Err(DeviceError::NotTheSame),
            false => is_of(&read, &id, a, only),
        }
    });
    if other {
        return Err(fail(format!(
            "nothing of that copy is on this card: it may be another card. Nothing was changed, \
             and the copy can still be undone on the card of {}",
            one_line(&device.nickname)
        )));
    }
    let leave = leave?;
    if read.is_removal() {
        let undone = with_env(db, w, |db, env| undo_removal(db, leave, job, only, env))?;
        finish(db, &id, &read, undone.paused.as_ref(), w);
        return device_remove::tell_undo(&one_line(&device.nickname), &undone);
    }
    let undone = with_env(db, w, |db, env| undo_copy(db, leave, job, only, env))?;
    let look = finish(db, &id, &read, undone.paused.as_ref(), w);
    let name = one_line(&device.nickname);
    print_stdout(&undo_text(&name, &read, &undone))?;
    warn(&name, look);
    match &undone.paused {
        None => Ok(()),
        Some(p) => Err(paused(p, &name, "undoing")),
    }
}

/// The answer to which card is there. An undo is only for the one of its
/// copy, so another one is not an answer.
pub(crate) fn answer_undo(
    db: &LibraryDb,
    device: &Device,
    id: &str,
    same_as: Option<&str>,
) -> Result<Answers, Failure> {
    let name = one_line(&device.nickname);
    if same_as.is_some_and(|said| said != device.id) {
        return Err(Failure::usage(format!(
            "that copy is of {name}: here --same-as can only be {}",
            device.id
        )));
    }
    let stored = db.device_storage(id).map_err(failure)?;
    let (answers, mut left) = try_answer(db, &stored, same_as, false)?;
    if left.is_none() {
        let found = resolve_storage(db, &OsVolumeResolver, id, &answers).map_err(failure)?;
        if let StorageMatch::Ask(q) = found {
            left = Some(q);
        }
    }
    let Some(q) = left else { return Ok(answers) };
    let mut out = uncertain(&q);
    if same_as.is_none() && is_option(device, &q) {
        let _ = write!(out, "\n  if it is {name}, use --same-as {}", device.id);
        out.push_str("\n  if it is another one, connect the card of that copy");
    } else {
        let _ = write!(out, "\n  connect the card of that copy, of {name}");
    }
    Err(fail(out))
}

/// The job as it ended, once what it touched was read again.
pub(crate) fn finish_quietly(
    db: &mut LibraryDb,
    id: &str,
    job: &str,
    paused: Option<&Paused>,
    w: &Writing,
) -> Result<DeviceJob, Failure> {
    let job = job_of(w, job)?;
    warn(
        &one_line(&job.tag.nickname),
        finish(db, id, &job, paused, w),
    );
    Ok(job)
}

/// Reads again what the job touched, as the app does.
fn finish(
    db: &mut LibraryDb,
    id: &str,
    job: &DeviceJob,
    paused: Option<&Paused>,
    w: &Writing,
) -> SecondLook {
    if paused == Some(&Paused::Card) {
        return SecondLook::None;
    }
    let Ok(roots) = connected(db) else {
        return SecondLook::None;
    };
    let systems = SystemDb::builtin();
    let seed = (SystemTime::now().duration_since(UNIX_EPOCH)).map_or(0, |d| d.as_nanos() as u64);
    let done = finish_job(
        db,
        id,
        job,
        &FinishEnv {
            read: ReadEnv {
                resolver: &OsVolumeResolver,
                systems: &systems,
                answers: &w.answers,
                cancel: &AtomicBool::new(false),
            },
            forbidden: &forbidden(w.library_dir),
            dats: &CacheDats::new(w.cache, &systems),
            seed,
            library_dir: w.library_dir,
            data_dir: w.data_dir,
            roots: &roots,
        },
    );
    match done {
        Ok(done) => {
            if let Some(e) = done.card_file {
                eprintln!("Coverly's file on the card was not updated: {e}");
            }
            done.look
        }
        Err(e) => {
            eprintln!("the device was not read afterwards: {e}");
            SecondLook::None
        }
    }
}

fn warn(name: &str, look: SecondLook) {
    if look == SecondLook::Bad {
        eprintln!(
            "{name} does not keep what is written on it: what was copied came back different. \
             The card may be failing, or be smaller than it says."
        );
    }
}

/// Of a job, the title of a game.
fn titles(job: &DeviceJob) -> HashMap<&str, String> {
    let titles = job.titles().into_iter();
    titles.map(|(game, t)| (game, one_line(t))).collect()
}

fn tell_copy(
    db: &mut LibraryDb,
    device: &Device,
    id: &str,
    report: CopyReport,
    w: &Writing,
) -> Result<Copied, Failure> {
    let job = job_of(w, &report.job)?;
    let look = finish(db, id, &job, report.paused.as_ref(), w);
    let (name, titles) = (one_line(&device.nickname), titles(&job));
    let title = |id: &String| titles.get(&**id).unwrap_or(id).clone();
    let json = json!({
            "device": device.id,
            "written": true,
            "job": report.job,
            "done": report.done,
            "failed": report.failed.iter()
                .map(|(game, why)| json!({ "game": game, "why": why })).collect::<Vec<_>>(),
            "gone": report.gone,
            "left": report.left,
            "pictures": report.pictures.len(),
            "pictures_failed": report.pictures_failed.iter()
                .map(|(game, why)| json!({ "game": game, "why": why })).collect::<Vec<_>>(),
            "pictures_left": report.pictures_left,
            "lists": report.lists,
            "lists_failed": report.lists_failed.iter()
                .map(|(system, why)| json!({ "system": system, "why": why })).collect::<Vec<_>>(),
            "paused": report.paused,
            "kept": look != SecondLook::Bad,
    });
    let (games, pictures) = (report.done.len(), report.pictures.len());
    let mut out = copied_line(games, pictures, &name, &report.job, look);
    for (game, why) in &report.failed {
        let _ = writeln!(out, "  not copied: {}: {}", title(game), not_copied(*why));
    }
    for (game, why) in &report.pictures_failed {
        let why = match why {
            CopyWhy::NameTaken => "there is another one there, and it stays",
            why => not_copied(*why),
        };
        let _ = writeln!(out, "  picture not copied: {}: {why}", title(game));
    }
    for (system, why) in &report.lists_failed {
        let why = match why {
            CopyWhy::BadList => "it cannot be read",
            CopyWhy::Changed => "something else is writing in it",
            CopyWhy::UnsavedList => {
                "the console was turned off without saving its changes; start it, shut it \
                     down from its menu, then undo this copy and do it again"
            }
            why => not_copied(*why),
        };
        let _ = writeln!(
            out,
            "  the list of games of {system} stays as it was, without the pictures: {why}"
        );
    }
    for game in &report.gone {
        let _ = writeln!(
            out,
            "  not on the device any more, and not copied again: {}",
            title(game)
        );
    }
    let _ = writeln!(out, "To undo it: coverly undo --job {}", report.job);
    warn(&name, look);
    let end = if let Some(p) = &report.paused {
        let mut e = paused(p, &name, "copying");
        let _ = write!(
            e.message,
            ". {} left; go on with `coverly device sync {} --apply --resume {}`",
            left_text(&report),
            device.id,
            report.job
        );
        Err(e)
    } else {
        match report.failed.len() {
            0 if look != SecondLook::Bad => Ok(()),
            0 => Err(fail("the card does not keep what is written on it")),
            n => Err(fail(format!("{} not copied", games_text(n)))),
        }
    };
    Ok(Copied {
        json,
        text: out,
        end,
        whole: report.paused.is_none() && look != SecondLook::Bad,
        report,
    })
}

/// What a copy that stopped has not copied.
fn left_text(report: &CopyReport) -> String {
    match (report.left, report.pictures_left) {
        (0, n) if n > 0 => count_pictures(n),
        (games, _) => games_text(games),
    }
}

/// A card that does not keep what is written has no games to be told of.
fn copied_line(games: usize, pictures: usize, name: &str, job: &str, look: SecondLook) -> String {
    let games = match (games, pictures) {
        (games, 0) => games_text(games),
        (0, n) => count_pictures(n),
        (games, n) => format!("{} and {}", games_text(games), count_pictures(n)),
    };
    match look {
        SecondLook::Bad => format!(
            "Wrote {games} to {name}, and it does not keep them well: do not delete them from \
             your library. Job {job}.\n"
        ),
        _ => format!("Copied {games} to {name}. Job {job}.\n"),
    }
}

pub(crate) fn not_copied(why: CopyWhy) -> &'static str {
    match why {
        CopyWhy::Missing => "it is not in the library's folder any more",
        CopyWhy::Changed => "its file in the library changed meanwhile",
        CopyWhy::Unreadable => "its file in the library cannot be read",
        CopyWhy::NameTaken => "something else took its name on the device",
        CopyWhy::BadName => "a card cannot keep its name",
        CopyWhy::TooBig => "it is too big for this card",
        CopyWhy::FolderFull => "its folder on the card has no room for more names",
        CopyWhy::ReadBack => "the card has something else than what was written",
        CopyWhy::BadList => "the list of games of the device cannot be read",
        CopyWhy::UnsavedList => "the console was turned off without saving its changes",
        CopyWhy::NoBackup => "the copy of it that was kept on this computer is not there",
    }
}

pub(crate) fn paused(why: &Paused, name: &str, doing: &str) -> Failure {
    let why_text = match why {
        Paused::Card => format!("{name} is not there any more, or another card is in its place"),
        Paused::CardFailed => format!("{name} gives errors or does not keep what is written"),
        Paused::Full => format!("{name} is full"),
        Paused::ReadOnly => format!(
            "nothing can be written on {name}: it is locked, its files are of another user, or the \
             system closed it because it is damaged; if it is damaged, check and repair it first"
        ),
        Paused::ComputerFull => "the disk of this computer is full".into(),
        Paused::Library { .. } => "a disk of the library is not connected".into(),
        Paused::Stopped => "it was stopped".into(),
    };
    Failure {
        code: if *why == Paused::Card { 3 } else { 1 },
        message: format!("{doing} stopped: {why_text}"),
    }
}

fn undo_text(name: &str, job: &DeviceJob, undone: &DeviceUndo) -> String {
    let titles = titles(job);
    let gone = match (undone.undone.len(), undone.pictures.len()) {
        (games, 0) => games_text(games),
        (0, n) => count_pictures(n),
        (games, n) => format!("{} and {}", games_text(games), count_pictures(n)),
    };
    let mut out = format!(
        "Undid device job {}: {gone} removed from {name}\n",
        undone.job
    );
    let kept = [
        (&undone.changed, "it changed on the device since"),
        (&undone.only_copy, "it is the only copy"),
        (
            &undone.waiting,
            "its disk of the library is not connected, so it cannot be compared",
        ),
        (
            &undone.in_use,
            "a program has a file of it open; close it and undo again",
        ),
        (
            &undone.partly,
            "some of its files were deleted and the others could not be; undo again",
        ),
    ];
    for (games, why) in kept {
        for game in games {
            let title = titles.get(&**game).unwrap_or(game);
            let _ = writeln!(out, "  kept {title}: {why}");
        }
    }
    for game in &undone.pictures_kept {
        let title = titles.get(&**game).unwrap_or(game);
        let _ = writeln!(
            out,
            "  kept the picture of {title}: it is another one by now"
        );
    }
    for (system, why) in &undone.lists_kept {
        let why = match why {
            CopyWhy::Changed => "the device wrote in it",
            CopyWhy::BadList => "it cannot be read",
            CopyWhy::UnsavedList => {
                "the console was turned off without saving its changes; start it, shut it down \
                 from its menu, and undo again"
            }
            why => not_copied(*why),
        };
        let _ = writeln!(
            out,
            "  the list of games of {system} keeps some line of what went: {why}"
        );
    }
    for game in &undone.gone {
        let title = titles.get(&**game).unwrap_or(game);
        let _ = writeln!(out, "  {title} was not there any more");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_that_the_system_closed_is_told_to_be_repaired() {
        let said = paused(&Paused::ReadOnly, "Uno", "copying").message;
        for part in [
            "locked",
            "another user",
            "damaged",
            "; if it is damaged, check and repair it first",
        ] {
            assert!(said.contains(part), "{said}");
        }
    }

    #[test]
    fn a_card_that_keeps_nothing_is_not_told_as_copied() {
        let bad = copied_line(12, 0, "Uno", "j1", SecondLook::Bad);
        assert!(!bad.contains("Copied"), "{bad}");
        assert!(bad.contains("do not delete them"), "{bad}");
        for look in [SecondLook::Good, SecondLook::None] {
            let good = copied_line(12, 0, "Uno", "j1", look);
            assert_eq!(good, "Copied 12 games to Uno. Job j1.\n");
        }
    }
}
