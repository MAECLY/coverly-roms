//! `coverly device sync`: what a copy to a device would write (devices spec
//! §8 and §13). It reads the device and lists it; it cannot copy yet.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::atomic::AtomicBool;

use clap::Args;
use coverly_core::cache::Cache;
use coverly_core::devices::gather::Again;
use coverly_core::devices::identity::{resolve_storage, StorageMatch};
use coverly_core::devices::plan::{plan_sync, DevicePlan, LeftOut, PlanQuery, PlannedGame, Warn};
use coverly_core::devices::DeviceError;
use coverly_core::library::LibraryDb;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::OsVolumeResolver;
use serde_json::json;

use crate::device::{ask, device, failure, locations, print_json, read_through, storage, Reading};
use crate::device_choice::games_text;
use crate::library::library_failure;
use crate::table::{human_bytes, one_line};
use crate::{print_stdout, table, Failure};

/// Reads the device, and lists each file that a copy would write on it and
/// the chosen games that would stay out, with the reason. Coverly cannot
/// copy to a device yet: nothing is written on it.
#[derive(Debug, Args)]
pub struct SyncArgs {
    /// The device id (see `coverly device list`).
    id: String,
    /// The card that is connected is this device (only for this command).
    #[arg(long, value_name = "DEVICE_ID")]
    same_as: Option<String>,
    /// The card that is connected is another one (only for this command).
    #[arg(long, conflicts_with = "same_as")]
    not_same: bool,
    /// Many games are gone, and that is right.
    #[arg(long)]
    accept_missing: bool,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

pub fn sync(db: &mut LibraryDb, cache: &Cache, args: &SyncArgs) -> Result<(), Failure> {
    let r = OsVolumeResolver;
    let target = device(db, &args.id)?;
    let reading = Reading {
        same_as: args.same_as.as_deref(),
        not_same: args.not_same,
        accept_missing: args.accept_missing,
        again: Again::Changed,
    };
    let (_, _, answers) = read_through(db, cache, &target, &reading)?;
    let id = &storage(&target)?.id;
    let card = match resolve_storage(db, &r, id, &answers).map_err(failure)? {
        StorageMatch::Sure { path, .. } => path,
        StorageMatch::Ask(q) => return Err(ask(db, DeviceError::NeedsAnswer(q))),
        StorageMatch::Offline => return Err(failure(DeviceError::NotConnected)),
    };
    let roots: HashMap<_, _> = (db.roots(&r).map_err(library_failure)?.into_iter())
        .filter_map(|root| Some((root.id, root.path?)))
        .collect();
    let (_, base) = locations(db, &target.id)?;
    let query = PlanQuery {
        systems: &SystemDb::builtin(),
        resolver: &r,
        roots: &roots,
        base: &base,
        cancel: &AtomicBool::new(false),
    };
    // As it was just read.
    let target = device(db, &args.id)?;
    let plan = plan_sync(db, &target, &card, &query).map_err(failure)?;
    if args.json {
        return print_json(&json!({
            "device": target.id,
            "games": plan.games,
            "left": plan.left,
            "never": plan.never,
            "space": plan.space,
            "written": false,
        }));
    }
    print_stdout(&text(&one_line(&target.nickname), &plan))
}

fn text(name: &str, plan: &DevicePlan) -> String {
    let mut out = String::new();
    if plan.games.is_empty() {
        let _ = writeln!(out, "Nothing would be copied to {name}.");
    } else {
        let mut lines = vec![["SYSTEM", "GAME", "WOULD WRITE", "SIZE"]
            .map(String::from)
            .to_vec()];
        for g in &plan.games {
            for f in &g.files {
                lines.push(vec![
                    g.system.clone(),
                    one_line(&g.title),
                    one_line(&f.to),
                    human_bytes(f.size),
                ]);
            }
        }
        let files = match lines.len() - 1 {
            1 => "1 file".into(),
            n => format!("{n} files"),
        };
        let _ = writeln!(
            out,
            "{}\n{} would be copied to {name}: {files}.",
            table::render(&lines),
            games_text(plan.games.len())
        );
        for g in &plan.games {
            out.push_str(&notes(g));
        }
        out.push_str(&space(plan));
    }
    if !plan.left.is_empty() {
        let _ = writeln!(out, "\nChosen, and would not be copied:");
        for l in &plan.left {
            let _ = writeln!(
                out,
                "  {} ({}): {}",
                one_line(&l.title),
                l.system,
                why(&l.why)
            );
        }
    }
    let never = [
        (plan.never.licences, "licences or keys"),
        (plan.never.bios, "BIOS files"),
        (plan.never.saves, "saved games"),
    ];
    let never: Vec<String> = (never.iter().filter(|(n, _)| *n > 0))
        .map(|(n, what)| format!("{what} ({n})"))
        .collect();
    if !never.is_empty() {
        let _ = writeln!(
            out,
            "\nThese never leave the library: {}.",
            never.join(", ")
        );
    }
    out.push_str("\nNothing was written on the device: Coverly cannot copy to it yet.\n");
    out
}

/// What there is to say of a game that goes.
fn notes(g: &PlannedGame) -> String {
    let title = one_line(&g.title);
    let mut out = String::new();
    if let Some(name) = &g.renamed {
        let _ = writeln!(
            out,
            "{title} would be called {} there: a card cannot keep its name.",
            one_line(name)
        );
    }
    for w in &g.warn {
        let _ = match w {
            Warn::ShowsNotKnown => writeln!(
                out,
                "{title}: whether the device shows this format is not known."
            ),
            Warn::NotOnAndroid { ext } => writeln!(
                out,
                "{title}: if the console has Android, it does not show .{} files.",
                one_line(ext)
            ),
        };
    }
    out
}

fn space(plan: &DevicePlan) -> String {
    let s = &plan.space;
    let about = if s.sure { "" } else { "about " };
    let takes = format!("They take {about}{}", human_bytes(s.adds));
    let covers = "The covers are not in the list yet.";
    match s.free {
        None => format!("{takes}; its free space is not known. {covers}\n"),
        Some(free) if s.short_by > 0 => format!(
            "{takes} and do not fit: {} free, {} short. {covers}\n",
            human_bytes(free),
            human_bytes(s.short_by)
        ),
        Some(free) => format!(
            "{takes} of the {} that are free. {covers}\n",
            human_bytes(free)
        ),
    }
}

/// Why a game stays out, and what can be done.
fn why(why: &LeftOut) -> String {
    match why {
        LeftOut::Hidden { ext } => {
            format!("the device does not show .{} files", one_line(ext))
        }
        LeftOut::NoFolder => "the device has no folder for this system".into(),
        LeftOut::AskFolder { proposed } => format!(
            "which folder of the device is this system is not known; it may be {0}: say it with \
             `coverly device set ID --folder SYSTEM={0}`",
            one_line(proposed)
        ),
        LeftOut::TooBig { file } => format!(
            "{} is of 4 GB or more, and this card (FAT32) cannot keep it",
            one_line(file)
        ),
        LeftOut::BadName { file } => format!("a card cannot keep the name {}", one_line(file)),
        LeftOut::NameTaken { path } => {
            format!("there is something else at {} already", one_line(path))
        }
        LeftOut::FolderFull => "its folder on the card (FAT32) has no room for more names".into(),
        LeftOut::NameInCopy { path } => {
            format!("another game of this copy already takes {}", one_line(path))
        }
        LeftOut::Incomplete { file: None } => "it seems incomplete in the library".into(),
        LeftOut::Incomplete { file: Some(file) } => format!(
            "a file it needs is not in the library's folder, or cannot be read: {}",
            one_line(file)
        ),
        LeftOut::Licence => "its archive has a licence or a BIOS inside".into(),
        LeftOut::NeedsExtracting => "it has to be extracted first".into(),
        LeftOut::Unreadable => "its archive cannot be read".into(),
        LeftOut::Offline { .. } => "its disk of the library is not connected".into(),
        LeftOut::Missing => "it is not in the library's folder any more; scan the library".into(),
        LeftOut::Held => "you removed it there; choose it again with `coverly device pick` to \
                          have it back"
            .into(),
        LeftOut::ToDecide => "what the device has is another version or format, or is not known \
                              to be the same; see `coverly device pick --keep-theirs` and `--both`"
            .into(),
    }
}
