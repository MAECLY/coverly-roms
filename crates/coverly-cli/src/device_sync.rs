//! `coverly device sync`: what a copy to a device would write (devices spec
//! §8 and §13), and with `--apply` the copy. Without it, it only lists.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use clap::Args;
use coverly_core::cache::Cache;
use coverly_core::devices::gather::Again;
use coverly_core::devices::identity::{resolve_storage, StorageMatch};
use coverly_core::devices::plan::{
    plan_sync, ArtQuery, DevicePlan, LeftOut, NoPictures, PlanQuery, PlannedGame, Warn,
};
use coverly_core::devices::DeviceError;
use coverly_core::library::LibraryDb;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::OsVolumeResolver;
use serde_json::json;

use crate::device::{
    answer, ask, device, failure, locations, print_json, read_through, storage, Reading,
};
use crate::device_choice::games_text;
use crate::device_copy::{connected, copy, pictures_text, resume, Writing};
use crate::library::library_failure;
use crate::library_collection::layout_of;
use crate::settings::load_cli_settings;
use crate::table::{human_bytes, one_line};
use crate::{print_stdout, table, Failure};

/// Reads the device, and lists each file that a copy would write on it and
/// the chosen games that would stay out, with the reason. With --apply, it
/// copies them. It only adds: nothing on the device is replaced or deleted.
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
    /// Copy. Without it, only what would be copied is told.
    #[arg(long)]
    apply: bool,
    /// The card that is connected is this device, and may be written on
    /// (only for this command). Without it, a card that does not prove which
    /// one it is gets nothing.
    #[arg(long, requires = "apply")]
    yes_this_card: bool,
    /// Go on with this copy, that stopped before its end (see
    /// `coverly undo --list`).
    #[arg(long, value_name = "JOB", requires = "apply")]
    resume: Option<String>,
    /// Also the covers that lack the games that were on the device before
    /// Coverly, or whose cover was removed there.
    #[arg(long, conflicts_with = "resume")]
    missing_covers: bool,
    /// Copy also if it is a lot.
    #[arg(long, requires = "apply")]
    large: bool,
    /// Data folder (job journals; default: the backup location setting, else
    /// the app data folder).
    #[arg(long, value_name = "DIR")]
    data_dir: Option<PathBuf>,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

fn data_dir(args: &SyncArgs) -> Result<PathBuf, Failure> {
    let cli = load_cli_settings();
    crate::settings::data_dir(args.data_dir.as_deref(), &cli.settings).ok_or_else(|| Failure {
        code: 1,
        message: "cannot find the app data folder; pass --data-dir".into(),
    })
}

pub fn sync(db: &mut LibraryDb, dir: &Path, cache: &Cache, args: &SyncArgs) -> Result<(), Failure> {
    let r = OsVolumeResolver;
    let target = device(db, &args.id)?;
    let writing = |answers, data_dir| Writing {
        library_dir: dir,
        data_dir,
        cache,
        answers,
        yes: args.yes_this_card,
        json: args.json,
    };
    if let Some(job) = &args.resume {
        let answers = answer(
            db,
            storage(&target)?,
            args.same_as.as_deref(),
            args.not_same,
        )?;
        return resume(db, &target, job, &writing(answers, &data_dir(args)?));
    }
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
    let roots = connected(db)?;
    let (_, base) = locations(db, &target.id)?;
    let library = db.library().map_err(library_failure)?;
    let layout = layout_of(&library.ok_or_else(|| Failure::usage("there is no library yet"))?);
    let query = PlanQuery {
        systems: &SystemDb::builtin(),
        resolver: &r,
        roots: &roots,
        base: &base,
        art: Some(ArtQuery {
            library_dir: dir,
            layout: &layout,
            of_all: args.missing_covers,
        }),
        cancel: &AtomicBool::new(false),
    };
    // As it was just read.
    let target = device(db, &args.id)?;
    let plan = plan_sync(db, &target, &card, &query).map_err(failure)?;
    if args.apply && !plan.is_empty() {
        let done = copy(
            db,
            &target,
            &plan,
            args.large,
            &writing(answers, &data_dir(args)?),
        );
        if !args.json {
            print_stdout(&(pictures(&plan) + &left_out(&plan)))?;
        }
        return done;
    }
    if args.json {
        return print_json(&json!({
            "device": target.id,
            "games": plan.games,
            "pictures": plan.pictures,
            "art": plan.art,
            "lists": plan.lists,
            "bad_lists": plan.bad_lists,
            "unsaved_lists": plan.unsaved_lists,
            "console_unseen": plan.console_unseen,
            "by_ra": plan.by_ra,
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
    if plan.is_empty() {
        let _ = writeln!(out, "Nothing would be copied to {name}.");
    } else if plan.games.is_empty() {
        let _ = writeln!(out, "No games would be copied to {name}, only pictures.");
        out.push_str(&space(plan));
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
    out.push_str(&pictures(plan));
    out.push_str(&left_out(plan));
    out.push_str("\nNothing was written on the device; use --apply to copy.\n");
    out
}

/// What happens with the pictures of the games.
fn pictures(plan: &DevicePlan) -> String {
    let art = &plan.art;
    let why = match art.none {
        Some(NoPictures::Memory) => {
            Some("the device keeps them in its own memory, not on the card")
        }
        Some(NoPictures::Unknown) => Some("where the device looks for them is not known"),
        None => None,
    };
    if let Some(why) = why {
        return format!("\nThe pictures of the games are not copied: {why}.\n");
    }
    let mut out = String::new();
    if art.covers + art.others > 0 {
        let _ = writeln!(
            out,
            "\nPictures: {}.",
            pictures_text(art.covers, art.others)
        );
    }
    if !plan.lists.is_empty() {
        let _ = writeln!(
            out,
            "They are added to the device's own list of games (gamelist.xml) of {}. A copy \
             of it is kept on this computer first, and nothing that it says changes.",
            plan.lists.join(", ")
        );
    }
    if plan.console_unseen {
        let _ = writeln!(
            out,
            "\nOnly the games are on this card, so what the console has not saved yet cannot be \
             seen. Shut it down from its menu before you copy, or it may lose recent favourites \
             and play time."
        );
    }
    if !plan.unsaved_lists.is_empty() {
        let _ = writeln!(
            out,
            "\nThe console was turned off without saving its changes to the list of games of {}. \
             The list stays as it is, so that they are not lost, and those games go without \
             their pictures. To copy them too, start the console and shut it down from its menu \
             before you copy.",
            plan.unsaved_lists.join(", ")
        );
    }
    if !plan.bad_lists.is_empty() {
        let _ = writeln!(
            out,
            "\nThe list of games of {} on the device cannot be read. It stays as it is, and \
             their pictures are not copied: nobody would see them.",
            plan.bad_lists.join(", ")
        );
    }
    if art.taken > 0 {
        let _ = writeln!(
            out,
            "{} with a cover there already: it stays as it is.",
            games_text(art.taken)
        );
    }
    if art.without > 0 {
        let _ = writeln!(
            out,
            "{} without a cover in the library.",
            games_text(art.without)
        );
    }
    if art.offered > 0 {
        let _ = writeln!(
            out,
            "{} there already without a cover; to copy them too, use --missing-covers.",
            games_text(art.offered)
        );
    }
    out
}

/// The chosen games that stay out, and what never travels.
fn left_out(plan: &DevicePlan) -> String {
    let mut out = String::new();
    if !plan.by_ra.is_empty() {
        let _ = writeln!(
            out,
            "\nIn the version compatible with RetroAchievements, as you prefer:"
        );
        for g in &plan.by_ra {
            let _ = writeln!(
                out,
                "  {} ({}), instead of {}",
                one_line(&g.title),
                g.system,
                one_line(&g.instead_of)
            );
        }
    }
    if !plan.left.is_empty() {
        let _ = writeln!(out, "\nChosen, and not to be copied:");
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
            Warn::Extracted => writeln!(
                out,
                "{title}: it is taken out of its archive, that the device does not open."
            ),
        };
    }
    out
}

fn space(plan: &DevicePlan) -> String {
    let s = &plan.space;
    let about = if s.sure { "" } else { "about " };
    let takes = match (s.adds, s.art) {
        (adds, 0) => format!("They take {about}{}", human_bytes(adds)),
        (0, art) => format!("They take about {}", human_bytes(art)),
        (adds, art) => format!(
            "They take {about}{}, and about {} of pictures",
            human_bytes(adds),
            human_bytes(art)
        ),
    };
    match s.free {
        None => format!("{takes}; its free space is not known.\n"),
        Some(free) if s.short_by > 0 => format!(
            "{takes} and do not fit: {} free, {} short.\n",
            human_bytes(free),
            human_bytes(s.short_by)
        ),
        Some(free) => format!("{takes} of the {} that are free.\n", human_bytes(free)),
    }
}

/// Why a game stays out, and what can be done.
pub(crate) fn why(why: &LeftOut) -> String {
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
        LeftOut::Encrypted => "the device does not open its archive, and it has a password".into(),
        LeftOut::NotOneGame => {
            "the device does not open its archive, and there is more than one file inside".into()
        }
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
