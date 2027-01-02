//! `coverly undo`: remove the files a fill job wrote and restore what it
//! replaced, or put back the files an organise job moved (and remove its
//! copies and the folders it created), or put back the copies a
//! duplicates job set aside or sent to the Trash, or remove from a card the
//! games that a job copied to it, or put back there the ones that it took
//! off.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use clap::Args;
use coverly_core::devices::identity::Answers;
use coverly_core::library::LibraryDb;
use coverly_core::paths::AppDirs;
use coverly_core::volumes::shown_path;
use coverly_core::write::trash::process_trash;
use coverly_core::write::{
    job_archive_steps, later_jobs, list_jobs, undo_jobs_until_error, ArchiveStep, JobKind,
    JobSummary, UndoReport, WriteError,
};

use crate::device_copy::Writing;
use crate::device_import::Undone;
use crate::{print_stdout, table, Failure};

#[derive(Debug, Args)]
pub struct UndoArgs {
    /// Undo this job instead of the last one (see --list).
    #[arg(long)]
    job: Option<String>,
    /// List recent jobs instead of undoing.
    #[arg(long, conflicts_with = "job")]
    list: bool,
    /// With --job: also undo the newer jobs that wrote under its folder or
    /// took files from it (newest first), instead of refusing.
    #[arg(long, requires = "job")]
    include_later: bool,
    /// Data folder (job journals and backups; default: the backup location
    /// setting, else the app data folder).
    #[arg(long, value_name = "DIR")]
    data_dir: Option<PathBuf>,
    /// The library database folder, told when an undone job was an
    /// import (default: the app's).
    #[arg(long, value_name = "DIR")]
    library_dir: Option<PathBuf>,
    /// With --job of a copy to a device: the card that is connected is that
    /// one, and may be written on (only for this command).
    #[arg(long, requires = "job")]
    yes_this_card: bool,
    /// With --job of a copy to a device, or of an import from one: the card
    /// that is connected is of this device, when Coverly cannot tell (only for
    /// this command).
    #[arg(long, value_name = "DEVICE_ID", requires = "job")]
    same_as: Option<String>,
    /// With --job of a copy to a device: undo what is there of it, although
    /// most of it is not.
    #[arg(long, requires = "job")]
    only_what_matches: bool,
}

fn fail(e: impl std::fmt::Display) -> Failure {
    Failure {
        code: 1,
        message: e.to_string(),
    }
}

pub fn run(args: &UndoArgs) -> Result<(), Failure> {
    let cli = crate::settings::load_cli_settings();
    let data = crate::settings::data_dir(args.data_dir.as_deref(), &cli.settings);
    let dirs = AppDirs::resolve(None, data.as_deref())
        .ok_or_else(|| fail("cannot find the app data folder; pass --data-dir"))?;
    if args.list {
        return print_stdout(&jobs_table(&list_jobs(&dirs.data).map_err(fail)?));
    }
    let jobs = list_jobs(&dirs.data).map_err(fail)?;
    if let Some(job) = &args.job {
        let of_device = |j: &&JobSummary| &j.job == job && j.kind == JobKind::Device;
        if let Some(j) = jobs.iter().find(of_device) {
            if j.undone {
                return Err(fail(WriteError::NothingToUndo));
            }
            return undo_copy_to_device(args, &dirs.data, job);
        }
        if !jobs.iter().any(|j| &j.job == job) && undo_kept(args, &dirs.data, job)? {
            return Ok(());
        }
        let is_import = |j: &&JobSummary| &j.job == job && j.kind == JobKind::Bring;
        if let Some(j) = jobs.iter().find(is_import) {
            if j.undone {
                return Err(fail(WriteError::NothingToUndo));
            }
            return undo_in_order(args, &dirs.data, job, 0);
        }
        if args.same_as.is_some() {
            return Err(Failure::usage(format!(
                "--same-as is only for a copy to a device, and {} is not one (see --list)",
                table::one_line(job)
            )));
        }
    }
    let ids = match &args.job {
        Some(id) => {
            // Undoing a job under newer ones that wrote below its folder
            // or moved its files on would orphan their work: refuse, or
            // undo them first with --include-later.
            let pending = jobs.iter().any(|j| &j.job == id && !j.undone);
            let later = if pending {
                later_jobs(&dirs.data, id).map_err(fail)?
            } else {
                Vec::new()
            };
            if !later.is_empty() && !args.include_later {
                let ids: Vec<&str> = later.iter().map(|j| j.job.as_str()).collect();
                return Err(fail(format!(
                    "newer jobs changed the same folder: {}; undo them first, or pass --include-later to undo them too",
                    ids.join(", ")
                )));
            }
            // One that came from a card is undone its own way, in its turn.
            if later.iter().any(|j| j.kind == JobKind::Bring) {
                return undo_in_order(args, &dirs.data, id, 0);
            }
            let mut ids: Vec<String> = later.into_iter().map(|j| j.job).collect();
            ids.push(id.clone());
            ids
        }
        None => {
            // The newest not undone. A copy to a device needs its card, so
            // it is only undone by its name; what an import kept was told.
            let undone = |j: &JobSummary| j.undone || j.settled || j.kind == JobKind::Device;
            let last = (jobs.iter()).find(|j| !undone(j));
            let last = last.ok_or_else(|| fail(WriteError::NothingToUndo))?;
            // Nor is it passed over, to undo an older one in silence.
            if last.kind == JobKind::Bring {
                return Err(fail(format!(
                    "the last job brought games from a device; undo it with `coverly undo --job \
                     {}`",
                    last.job
                )));
            }
            vec![last.job.clone()]
        }
    };
    undo_ids(args, &dirs.data, &jobs, &ids)
}

/// Undoes `id` after the newer ones over the same folders, the newest first
/// and each one its own way. It ends at the first one that waits. One that
/// kept games, and told them, is over.
fn undo_in_order(args: &UndoArgs, data: &Path, id: &str, depth: usize) -> Result<(), Failure> {
    let jobs = list_jobs(data).map_err(fail)?;
    let job = jobs.iter().find(|j| j.job == id && !j.undone);
    let job = job.ok_or_else(|| fail(WriteError::NothingToUndo))?;
    let refuse = |later: &[String]| {
        fail(format!(
            "newer jobs changed the same folder: {}; undo them first, or pass --include-later to \
             undo them too",
            later.join(", ")
        ))
    };
    let mut tries = 0;
    loop {
        let later: Vec<String> = match job.kind {
            JobKind::Bring => match undo_import(args, data, id)? {
                Undone::Yes => break,
                Undone::Later(later) => later,
            },
            _ => {
                let later = later_jobs(data, id).map_err(fail)?;
                if later.is_empty() {
                    undo_ids(args, data, &jobs, &[id.to_string()])?;
                    break;
                }
                later.into_iter().map(|j| j.job).collect()
            }
        };
        // They only get fewer.
        if !args.include_later || tries == 1 || depth > jobs.len() {
            return Err(refuse(&later));
        }
        tries += 1;
        for id in &later {
            // One may have gone with the others of its import.
            let now = list_jobs(data).map_err(fail)?;
            if now.iter().any(|j| &j.job == id && !j.undone) {
                undo_in_order(args, data, id, depth + 1)?;
            }
        }
    }
    let now = list_jobs(data).map_err(fail)?;
    let is_left = |j: &JobSummary| j.job == id && !j.undone && !j.settled;
    match depth > 0 && now.iter().any(is_left) {
        true => Err(fail(format!(
            "{id} could not be undone whole, so the older ones were not undone"
        ))),
        false => Ok(()),
    }
}

/// Undoes `ids` in that order. None of them is of a card.
fn undo_ids(
    args: &UndoArgs,
    data: &Path,
    jobs: &[JobSummary],
    ids: &[String],
) -> Result<(), Failure> {
    let trash = process_trash();
    // Every disk of every job, before any is undone.
    let library = args.library_dir.as_deref();
    let undoing = jobs.iter().filter(|j| ids.contains(&j.job));
    crate::library::check_places(library, data, undoing)?;
    let trashed = trashed_archives(data, ids);
    let (reports, stopped) = undo_jobs_until_error(data, ids, &*trash);
    if stopped.is_some() {
        for id in ids
            .iter()
            .filter(|id| !reports.iter().any(|r| r.job == **id))
        {
            crate::library::note_half_undone(library, data, id);
        }
    }
    for r in &reports {
        crate::library::note_undone(library, data, &r.job);
    }
    let kind_of = |job: &str| {
        jobs.iter()
            .find(|j| j.job == job)
            .map(|j| j.kind)
            .unwrap_or_default()
    };
    let text: String = reports
        .iter()
        .map(|r| match kind_of(&r.job) {
            JobKind::Organize => organize_text(r, &trashed, JobKind::Organize),
            JobKind::Dedupe => organize_text(r, &trashed, JobKind::Dedupe),
            JobKind::Extras => organize_text(r, &trashed, JobKind::Extras),
            JobKind::Fill => fill_text(r),
            JobKind::Structure => structure_text(r),
            JobKind::Covers => covers_text(r),
            // Its own undo tells it.
            JobKind::Device | JobKind::Bring => String::new(),
        })
        .collect();
    print_stdout(&text)?;
    stopped.map_or(Ok(()), |e| Err(fail(e)))
}

/// A job on a device is undone on its card, looking at both sides.
fn undo_copy_to_device(args: &UndoArgs, data: &Path, job: &str) -> Result<(), Failure> {
    on_device(args, data, |db, writing| {
        let same_as = args.same_as.as_deref();
        crate::device_copy::undo(db, job, args.only_what_matches, same_as, writing)
    })
}

/// A job that brought games from a card: what has no other copy stays.
fn undo_import(args: &UndoArgs, data: &Path, job: &str) -> Result<Undone, Failure> {
    on_device(args, data, |db, w| {
        // The answer is about the card of the job that was asked for.
        let same_as = (args.same_as.as_deref()).filter(|_| args.job.as_deref() == Some(job));
        crate::device_import::undo(db, job, same_as, w.library_dir, w.data_dir, w.cache)
    })
}

/// A job whose journal is lost: what this computer keeps of it goes back to
/// its card. `false`: it keeps nothing.
fn undo_kept(args: &UndoArgs, data: &Path, job: &str) -> Result<bool, Failure> {
    if !data.join("devices-kept").is_dir() {
        return Ok(false);
    }
    on_device(args, data, |db, writing| {
        let same_as = args.same_as.as_deref();
        let done = crate::device_remove::undo_kept(db, job, same_as, writing)?;
        Ok(done.is_some())
    })
}

fn on_device<T>(
    args: &UndoArgs,
    data: &Path,
    f: impl FnOnce(&mut LibraryDb, Writing) -> Result<T, Failure>,
) -> Result<T, Failure> {
    let dir = crate::library::library_dir(args.library_dir.as_deref())?;
    let mut db = crate::library::open_db(&dir)?;
    let writing = Writing {
        library_dir: &dir,
        data_dir: data,
        cache: &crate::library_check::open_cache(None)?,
        answers: Answers::default(),
        yes: args.yes_this_card,
        json: false,
    };
    f(&mut db, writing)
}

fn kind_name(kind: JobKind) -> &'static str {
    match kind {
        JobKind::Fill => "fill",
        JobKind::Organize => "organize",
        JobKind::Dedupe => "dedupe",
        JobKind::Extras => "extras",
        JobKind::Structure => "structure",
        JobKind::Covers => "covers",
        JobKind::Device => "device",
        JobKind::Bring => "bring",
    }
}

/// A structure job (library A.2 D40): the system folders it created.
fn structure_text(report: &UndoReport) -> String {
    let mut text = format!(
        "Undid structure job {}: {} folders removed",
        report.job,
        report.dirs_removed.len()
    );
    for p in &report.dirs_kept {
        let _ = write!(
            text,
            "\n  kept folder {}; it isn't empty",
            table::one_line(&p.display().to_string())
        );
    }
    text.push('\n');
    text
}

/// A covers job: the pictures back in their old folders. The folders made
/// again are in `restored` too, and are not counted.
fn covers_text(report: &UndoReport) -> String {
    let back = report.restored.iter().filter(|p| !p.is_dir()).count();
    let mut text = format!(
        "Undid covers job {}: moved back {}",
        report.job,
        crate::covers::pictures(back)
    );
    let kept = (report.skipped_modified.iter()).chain(&report.skipped_occupied);
    for p in kept {
        let p = table::one_line(&p.display().to_string());
        let _ = write!(text, "\n  kept {p}: it or its place changed since");
    }
    text.push('\n');
    text
}

fn fill_text(report: &UndoReport) -> String {
    let mut text = format!(
        "Undid job {}: removed {}, restored {}",
        report.job,
        report.removed.len(),
        report.restored.len()
    );
    if !report.skipped_modified.is_empty() {
        let _ = write!(
            text,
            ", kept {} file(s) changed since the job:",
            report.skipped_modified.len()
        );
        for p in &report.skipped_modified {
            let _ = write!(text, "\n  {}", table::one_line(&p.display().to_string()));
        }
    }
    text.push('\n');
    text
}

/// The archives the jobs `ids` sent (or were about to send) to the Trash,
/// read before the undo marks their journals undone. A journal that
/// cannot be read names none: the undo itself reports its error.
fn trashed_archives(data: &std::path::Path, ids: &[String]) -> BTreeSet<PathBuf> {
    ids.iter()
        .filter_map(|id| job_archive_steps(data, id).ok())
        .flatten()
        .filter(|r| !matches!(r.step, ArchiveStep::Kept))
        .map(|r| r.from)
        .collect()
}

/// `Undid organise job …: moved back 2, removed 0 copies, kept 0 changed
/// or open, 2 folders removed`, then the files left as they are, the folders the
/// job created and kept because they aren't empty, the archives
/// brought back from the Trash and the ones that could not be. A
/// duplicates job (`kind` dedupe) reads the same, with its own name and
/// its own words for the copies the Trash brought back or no longer holds;
/// an Extras job (`kind` extras) reads like a duplicates job with its own
/// name: what it sent to the Trash are the user's files, not archives
/// whose extracted files stay.
/// Every path prints on one line: a name holding a newline must not forge
/// a second line of the report.
fn organize_text(report: &UndoReport, trashed: &BTreeSet<PathBuf>, kind: JobKind) -> String {
    let trash_words = matches!(kind, JobKind::Dedupe | JobKind::Extras);
    let mut text = format!(
        "Undid {} job {}: moved back {}, removed {} copies, kept {} changed or open, {} folders removed",
        match kind {
            JobKind::Dedupe => "dedupe",
            JobKind::Extras => "extras",
            _ => "organise",
        },
        report.job,
        report.restored.len(),
        report.removed.len(),
        report.skipped_modified.len(),
        report.dirs_removed.len()
    );
    if !report.skipped_occupied.is_empty() {
        let _ = write!(
            text,
            ", left {} whose original place is taken",
            report.skipped_occupied.len()
        );
    }
    for p in report
        .skipped_modified
        .iter()
        .chain(&report.skipped_occupied)
    {
        let _ = write!(
            text,
            "\n  kept {}",
            table::one_line(&p.display().to_string())
        );
    }
    for p in &report.dirs_kept {
        let _ = write!(
            text,
            "\n  kept folder {}; it isn't empty",
            table::one_line(&p.display().to_string())
        );
    }
    if trash_words {
        for p in report.restored.iter().filter(|p| trashed.contains(*p)) {
            let _ = write!(
                text,
                "\n  back from the Trash: {}",
                table::one_line(&p.display().to_string())
            );
        }
        for p in &report.archive_lost {
            let _ = write!(
                text,
                "\n  not found in the Trash: {}",
                table::one_line(&p.display().to_string())
            );
        }
        text.push('\n');
        return text;
    }
    for p in report.restored.iter().filter(|p| trashed.contains(*p)) {
        let _ = write!(
            text,
            "\n  archive restored: {}",
            table::one_line(&p.display().to_string())
        );
    }
    for p in &report.archive_lost {
        let _ = write!(
            text,
            "\n  archive lost: {}; the archive couldn't be recovered from the Trash, the extracted files stay",
            table::one_line(&p.display().to_string())
        );
    }
    text.push('\n');
    text
}

fn jobs_table(jobs: &[JobSummary]) -> String {
    if jobs.is_empty() {
        return "No jobs.\n".into();
    }
    let mut rows = vec![vec![
        "JOB".to_string(),
        "KIND".into(),
        "CREATED".into(),
        "ROOT".into(),
        "FILES".into(),
        "STATE".into(),
    ]];
    for j in jobs {
        let state = if j.undone {
            "undone"
        } else if j.complete {
            "done"
        } else {
            "unfinished"
        };
        rows.push(vec![
            j.job.clone(),
            kind_name(j.kind).into(),
            j.created_at.clone(),
            match j.device.as_ref().filter(|_| j.kind == JobKind::Bring) {
                Some(tag) => format!(
                    "{} (brought from {})",
                    shown_path(&j.root),
                    table::one_line(&tag.nickname)
                ),
                None => shown_path(&j.root),
            },
            j.entries.to_string(),
            state.into(),
        ]);
    }
    table::render(&rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(restored: &[&str], lost: &[&str]) -> UndoReport {
        let paths = |v: &[&str]| v.iter().map(PathBuf::from).collect::<Vec<_>>();
        UndoReport {
            job: "20261113T000000Z-0000-0000".into(),
            removed: Vec::new(),
            restored: paths(restored),
            skipped_modified: Vec::new(),
            skipped_occupied: Vec::new(),
            dirs_removed: Vec::new(),
            dirs_kept: Vec::new(),
            archive_lost: paths(lost),
        }
    }

    #[test]
    fn an_extras_undo_speaks_of_files_back_from_the_trash_not_archives() {
        // Extras files sent to the Trash are the user's own files, not
        // archives whose extracted copies stay behind.
        let back = "/L/Game/Extras/Soundtrack/01 Opening.flac";
        let gone = "/L/Game/Extras/Soundtrack/02 Boss.flac";
        let r = report(&[back], &[gone]);
        let trashed = BTreeSet::from([PathBuf::from(back)]);
        let text = organize_text(&r, &trashed, JobKind::Extras);
        assert!(text.starts_with("Undid extras job "), "{text}");
        assert!(text.contains("\n  back from the Trash: "), "{text}");
        assert!(text.contains("\n  not found in the Trash: "), "{text}");
        assert!(!text.contains("archive"), "{text}");
    }
}
