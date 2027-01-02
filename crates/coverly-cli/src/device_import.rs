//! `coverly device import`: games that are on a device and not in the library
//! (devices spec V36). Without `--apply` it only lists. Nothing is ever
//! written on the card, so no option lets it.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use clap::Args;
use coverly_core::cache::Cache;
use coverly_core::dedupe::source::CacheDats;
use coverly_core::devices::bring::{
    plan_bring, BringPlan, BringQuery, BroughtGame, NotBrought, NotBroughtGame, Stays,
};
use coverly_core::devices::bring_job::{
    bring_games, resume_bring, BringEnv, BringOrder, BringPaused, BringProgress, BringReport,
};
use coverly_core::devices::bring_undo::{undo_bring, BringUndo, StaysHere};
use coverly_core::devices::card_file::WriteEnv;
use coverly_core::devices::gather::Again;
use coverly_core::devices::identity::{resolve_storage, Answers, StorageMatch};
use coverly_core::devices::resume::storage_of;
use coverly_core::devices::view::RowsQuery;
use coverly_core::devices::{Device, DeviceError};
use coverly_core::library::LibraryDb;
use coverly_core::organize::large_transfer_threshold;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::{shown_path, OsVolumeResolver};
use coverly_core::write::{list_jobs, JobKind, JobSummary};
use serde_json::{json, Value};

use crate::device::{
    answer, ask, device, failure, find_games, print_json, read_through, rows_now, storage, Reading,
};
use crate::device_choice::games_text;
use crate::device_copy::answer_undo;
use crate::library::{forbidden, library_failure};
use crate::library_collection::layout_of;
use crate::settings::load_cli_settings;
use crate::table::{human_bytes, one_line};
use crate::{print_stdout, table, Failure};

/// Brings games from a device to the library. They are copied: nothing on
/// the device changes, and nothing of the library is replaced. Saves,
/// licences and BIOS files stay on the device. With no --apply, it only lists.
#[derive(Debug, Args)]
pub struct ImportArgs {
    /// The device id (see `coverly device list`).
    id: String,
    /// A game of the device, by its path on the card or by its id there
    /// (repeatable; see `coverly device compare --json`). Without it, all that
    /// is only on the device is listed.
    #[arg(long = "game", value_name = "GAME", conflicts_with = "all")]
    games: Vec<String>,
    /// All the games that are only on the device.
    #[arg(long)]
    all: bool,
    /// Also the ones that seem incomplete.
    #[arg(long)]
    also_incomplete: bool,
    /// Bring this game with the name of the device added to its own, if the
    /// library has something with its name (repeatable).
    #[arg(long = "other-name", value_name = "GAME")]
    other_names: Vec<String>,
    /// The card that is connected is this device (only for this command).
    #[arg(long, value_name = "DEVICE_ID")]
    same_as: Option<String>,
    /// The card that is connected is another one (only for this command).
    #[arg(long, conflicts_with = "same_as")]
    not_same: bool,
    /// Many games are gone, and that is right.
    #[arg(long)]
    accept_missing: bool,
    /// Bring them. Without it, only what would come is told.
    #[arg(long)]
    apply: bool,
    /// Bring also if it is a lot.
    #[arg(long, requires = "apply")]
    large: bool,
    /// Go on with this import, that stopped before its end (see
    /// `coverly undo --list`).
    #[arg(
        long,
        value_name = "JOB",
        requires = "apply",
        conflicts_with_all = ["games", "all", "also_incomplete", "other_names", "large"]
    )]
    resume: Option<String>,
    /// Data folder (job journals; default: the backup location setting, else
    /// the app data folder).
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

/// Where Coverly's own folders are, and which card is there.
pub(crate) struct Bringing<'a> {
    pub library_dir: &'a Path,
    pub data_dir: &'a Path,
    pub cache: &'a Cache,
    pub answers: &'a Answers,
}

/// What is asked for of the games that come.
#[derive(Default)]
pub(crate) struct Asked {
    pub games: Vec<String>,
    pub also_incomplete: HashSet<String>,
    pub other_name: HashSet<String>,
}

pub fn import(
    db: &mut LibraryDb,
    dir: &Path,
    cache: &Cache,
    args: &ImportArgs,
) -> Result<(), Failure> {
    let target = device(db, &args.id)?;
    let data = crate::settings::data_dir(args.data_dir.as_deref(), &load_cli_settings().settings)
        .ok_or_else(|| fail("cannot find the app data folder; pass --data-dir"))?;
    if let Some(job) = &args.resume {
        let same_as = args.same_as.as_deref();
        let answers = answer(db, storage(&target)?, same_as, args.not_same)?;
        let b = Bringing {
            library_dir: dir,
            data_dir: &data,
            cache,
            answers: &answers,
        };
        return resume(db, &target, job, &b, args.json);
    }
    let said = args.all || !args.games.is_empty() || !args.other_names.is_empty();
    if args.apply && !said {
        return Err(Failure::usage(
            "say which games come: --game for some of them, or --all for the ones that are only \
             on the device",
        ));
    }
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
    let every = RowsQuery {
        limit: usize::MAX,
        ..RowsQuery::default()
    };
    let rows = rows_now(db, cache, &target.id, &every)?.rows;
    let mut asked = Asked {
        games: find_games(&rows, &args.games, &target.id)?,
        ..Asked::default()
    };
    if args.games.is_empty() && (args.all || !said) {
        let only = rows.iter().filter(|r| r.library.is_none());
        let only = only.filter_map(|r| Some(r.device.as_ref()?.id.clone()));
        asked.games.extend(only);
    }
    for game in find_games(&rows, &args.other_names, &target.id)? {
        if !asked.games.contains(&game) {
            asked.games.push(game.clone());
        }
        asked.other_name.insert(game);
    }
    if args.also_incomplete {
        asked.also_incomplete = asked.games.iter().cloned().collect();
    }

    // As it was just read.
    let target = device(db, &args.id)?;
    let layout = layout(db)?;
    let query = BringQuery {
        systems: &SystemDb::builtin(),
        resolver: &OsVolumeResolver,
        layout: &layout,
        also_incomplete: &asked.also_incomplete,
        other_name: &asked.other_name,
        cancel: &AtomicBool::new(false),
    };
    let plan = plan_bring(db, &target, &card, &asked.games, &query).map_err(failure)?;
    let name = one_line(&target.nickname);
    if args.apply && !plan.is_empty() {
        fits(&plan, args.large)?;
        let b = Bringing {
            library_dir: dir,
            data_dir: &data,
            cache,
            answers: &answers,
        };
        let told = bring(db, &target, &plan, &asked, &b)?;
        return match args.json {
            true => told.print_json(&target.id),
            false => {
                print_stdout(&(told.text.clone() + &left_text(&told.left) + &stays(&plan, &name)))?;
                told.end
            }
        };
    }
    if args.json {
        let mut value = plan_json(&plan);
        value["device"] = json!(target.id);
        value["written"] = json!(false);
        print_json(&value)?;
    } else {
        let mut out = plan_text(&plan, &name);
        out.push_str(&left_text(&plan.left));
        out.push_str(&stays(&plan, &name));
        out.push_str(match plan.is_empty() {
            true => "\nNothing was written.\n",
            false => "\nNothing was written; use --apply to bring them.\n",
        });
        print_stdout(&out)?;
    }
    match args.apply {
        true => all_came(&plan.left),
        false => Ok(()),
    }
}

/// How a command ends whose games `left` did not come. The ones that the
/// library has already are no failure: they would be one every time.
pub(crate) fn all_came<'a>(
    left: impl IntoIterator<Item = &'a NotBroughtGame>,
) -> Result<(), Failure> {
    let has = |why: &NotBrought| {
        matches!(
            why,
            NotBrought::InLibrary { .. } | NotBrought::OtherFormat { .. }
        )
    };
    match left.into_iter().filter(|g| !has(&g.why)).count() {
        0 => Ok(()),
        n => Err(fail(format!("{} not brought", games_text(n)))),
    }
}

pub(crate) fn layout(db: &LibraryDb) -> Result<coverly_core::profiles::Profile, Failure> {
    let library = db.library().map_err(library_failure)?;
    Ok(layout_of(&library.ok_or_else(|| {
        Failure::usage("there is no library yet")
    })?))
}

/// That it is not too much to begin with, before anything is written.
pub(crate) fn fits(plan: &BringPlan, large: bool) -> Result<(), Failure> {
    for s in &plan.space {
        if let Some(free) = s.free.filter(|free| *free < s.needed) {
            return Err(fail(format!(
                "the games do not fit in the library: {} needed, {} free. Nothing was written; \
                 bring fewer with --game",
                human_bytes(s.needed),
                human_bytes(free)
            )));
        }
    }
    let bytes: u64 = plan.games().map(|g| g.bytes).sum();
    if bytes >= large_transfer_threshold() && !large {
        return Err(fail(format!(
            "this would bring {}. Nothing was written; if that is right, use --large",
            human_bytes(bytes)
        )));
    }
    Ok(())
}

/// The errors of an import, and what to do.
fn stopped(db: &LibraryDb, e: DeviceError) -> Failure {
    match e {
        DeviceError::NeedsAnswer(_) => ask(db, e),
        DeviceError::Busy { job } => fail(format!(
            "a job on this device, or its undo, stopped before its end: `coverly undo --list` \
             says which one {job} is. Go on with it with `coverly device import ID --apply \
             --resume {job}` if it brought games, or with `coverly device sync ID --apply \
             --resume {job}`; or undo it with `coverly undo --job {job}`"
        )),
        DeviceError::ListLost => fail(
            "the list of that import cannot be read, so it cannot go on; undo it with \
             `coverly undo --job JOB`",
        ),
        DeviceError::WasUndoing { job } => fail(format!(
            "that import was being undone, so it does not go on; finish undoing it with \
             `coverly undo --job {job}`"
        )),
        DeviceError::Ended { job } => fail(format!(
            "that import ended already: there is nothing to go on with. To undo it: `coverly \
             undo --job {job}`"
        )),
        DeviceError::ChoiceChanged => {
            fail("the device or the library changed meanwhile. Nothing was written; try again")
        }
        DeviceError::NoSpace { needed, free, .. } => fail(format!(
            "the games do not fit in the library: {} needed, {} free",
            human_bytes(needed),
            human_bytes(free)
        )),
        e => failure(e),
    }
}

fn with_env<T>(
    db: &mut LibraryDb,
    b: &Bringing,
    f: impl FnOnce(&mut LibraryDb, &BringEnv) -> Result<T, DeviceError>,
) -> Result<T, Failure> {
    let layout = layout(db)?;
    let systems = SystemDb::builtin();
    let shows = std::io::stderr().is_terminal();
    let last = std::cell::Cell::new(0);
    let progress = |p: &BringProgress| {
        if shows && last.replace(p.game) != p.game {
            eprintln!("{} of {}: {}", p.game, p.games, one_line(&p.title));
        }
    };
    let env = BringEnv {
        write: WriteEnv {
            resolver: &OsVolumeResolver,
            answers: b.answers,
            forbidden: &forbidden(b.library_dir),
        },
        library_dir: b.library_dir,
        data_dir: b.data_dir,
        systems: &systems,
        layout: &layout,
        scan: &load_cli_settings().settings.scan_options(),
        dats: &CacheDats::new(b.cache, &systems),
        cancel: &AtomicBool::new(false),
        progress: &progress,
    };
    f(db, &env).map_err(|e| stopped(db, e))
}

/// How an import ended, and what the command ends with.
pub(crate) struct Told {
    pub json: Value,
    pub text: String,
    /// The games that the plan left out already.
    pub left: Vec<NotBroughtGame>,
    pub end: Result<(), Failure>,
}

impl Told {
    fn print_json(mut self, device: &str) -> Result<(), Failure> {
        self.json["device"] = json!(device);
        self.json["written"] = json!(true);
        print_json(&self.json)?;
        self.end
    }
}

/// Brings `plan`, as it was shown.
pub(crate) fn bring(
    db: &mut LibraryDb,
    target: &Device,
    plan: &BringPlan,
    asked: &Asked,
    b: &Bringing,
) -> Result<Told, Failure> {
    let order = BringOrder {
        device: &target.id,
        games: &asked.games,
        also_incomplete: &asked.also_incomplete,
        other_name: &asked.other_name,
        stamp: &plan.stamp,
    };
    let report = with_env(db, b, |db, env| bring_games(db, &order, env))?;
    let names = (plan.games())
        .map(|g| (&*g.id, one_line(&g.title)))
        .collect();
    Ok(tell(target, &report, &names, &plan.left))
}

/// The jobs that brought games, by their ids.
fn import_of(data: &Path, job: &str) -> Result<JobSummary, Failure> {
    let jobs = list_jobs(data).map_err(|e| fail(e.to_string()))?;
    let found = jobs.into_iter().find(|j| j.job == job);
    match found {
        Some(j) if j.kind == JobKind::Bring => Ok(j),
        Some(j) if j.kind == JobKind::Device => Err(Failure::usage(format!(
            "{} copied games to the device: go on with it with `coverly device sync ID --apply \
             --resume {0}`",
            one_line(job)
        ))),
        _ => Err(Failure::usage(format!(
            "no import from a device {}; see `coverly undo --list`",
            one_line(job)
        ))),
    }
}

fn resume(
    db: &mut LibraryDb,
    target: &Device,
    job: &str,
    b: &Bringing,
    json: bool,
) -> Result<(), Failure> {
    let of = import_of(b.data_dir, job)?;
    if let Some(tag) = &of.device {
        let (own, _) = storage_of(db, tag).map_err(failure)?;
        if own.id != target.id {
            return Err(Failure::usage(format!(
                "that import is of another device, {}",
                one_line(&own.nickname)
            )));
        }
    }
    let report = with_env(db, b, |db, env| resume_bring(db, job, env))?;
    let told = tell(target, &report, &HashMap::new(), &[]);
    if json {
        return told.print_json(&target.id);
    }
    print_stdout(&told.text)?;
    told.end
}

fn tell(
    target: &Device,
    report: &BringReport,
    names: &HashMap<&str, String>,
    left: &[NotBroughtGame],
) -> Told {
    let name = one_line(&target.nickname);
    let jobs: Vec<&str> = (report.legs.iter())
        .filter_map(|l| l.job.as_deref())
        .collect();
    let mut text = format!(
        "Brought {} from {name} to the library.\n",
        games_text(report.games.len())
    );
    for l in &report.left {
        let _ = writeln!(
            text,
            "  not brought: {}: {}",
            one_line(&l.title),
            why(&l.why)
        );
    }
    for only in &report.only_copies {
        let _ = writeln!(
            text,
            "  {} did not come whole, and what came is nowhere else now, so it stays: {}",
            one_line(&only.title),
            listed(&only.files)
        );
    }
    if report.unread {
        text.push_str(
            "The library was not read afterwards; scan it with `coverly library scan`.\n",
        );
    }
    if let Some(job) = jobs.last() {
        let _ = writeln!(text, "To undo it: coverly undo --job {job}");
    }
    let end = match &report.paused {
        Some(p) => {
            let mut e = paused(p, &name);
            let on = jobs.last().map_or(String::new(), |job| {
                format!(
                    "; go on with `coverly device import {} --apply --resume {job}`",
                    target.id
                )
            });
            let _ = write!(e.message, ". {} left{on}", games_text(report.waiting));
            Err(e)
        }
        None => all_came(report.left.iter().chain(left)),
    };
    if report.not_begun > 0 {
        let _ = writeln!(
            text,
            "{} of another location did not begin. When this job ends, bring them again.",
            games_text(report.not_begun)
        );
    }
    let title = |id: &String| names.get(&**id).cloned();
    Told {
        json: json!({
            "jobs": jobs,
            "group": report.group,
            "brought": report.games.iter()
                .map(|id| json!({ "id": id, "title": title(id) })).collect::<Vec<_>>(),
            "left": report.left.iter().chain(left).collect::<Vec<_>>(),
            "only_copies": report.only_copies,
            "paused": report.paused,
            "waiting": report.waiting,
            "not_begun": report.not_begun,
            "unread": report.unread,
        }),
        text,
        left: left.to_vec(),
        end,
    }
}

fn paused(why: &BringPaused, name: &str) -> Failure {
    let text = match why {
        BringPaused::Card => {
            format!("{name} is not there any more, or another card is in its place")
        }
        BringPaused::Library { .. } => "the disk of the library is not connected".into(),
        BringPaused::Full { .. } => "the disk of the library is full".into(),
        BringPaused::Denied { .. } => "nothing can be written on the disk of the library".into(),
        BringPaused::ComputerFull => "the disk of this computer is full".into(),
        BringPaused::Stopped => "it was stopped".into(),
    };
    Failure {
        code: if *why == BringPaused::Card { 3 } else { 1 },
        message: format!("bringing stopped: {text}"),
    }
}

/// A few names of a list, and how many more.
fn listed(names: &[String]) -> String {
    let shown: Vec<String> = names.iter().take(5).map(|n| one_line(n)).collect();
    match names.len().saturating_sub(5) {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

/// The plan, without the folders and the dates of each file.
pub(crate) fn plan_json(plan: &BringPlan) -> Value {
    json!({
        "games": plan.games().collect::<Vec<_>>(),
        "left": plan.left,
        "stays": plan.stays,
        "space": plan.space,
    })
}

pub(crate) fn plan_text(plan: &BringPlan, name: &str) -> String {
    if plan.is_empty() {
        return format!("Nothing would be brought from {name}.\n");
    }
    let mut lines = vec![["SYSTEM", "GAME", "WOULD BE", "SIZE"]
        .map(String::from)
        .to_vec()];
    for g in plan.games() {
        lines.push(vec![
            g.system.clone(),
            one_line(&g.title),
            one_line(&g.to),
            human_bytes(g.bytes),
        ]);
    }
    let bytes: u64 = plan.games().map(|g| g.bytes).sum();
    let mut out = format!(
        "{}\n{} would be brought from {name}: {}.\n",
        table::render(&lines),
        games_text(plan.games().count()),
        human_bytes(bytes)
    );
    for g in plan.games() {
        out.push_str(&notes(g));
    }
    for s in &plan.space {
        if let Some(free) = s.free.filter(|free| *free < s.needed) {
            let _ = writeln!(
                out,
                "They do not fit: {} needed, {} free.",
                human_bytes(s.needed),
                human_bytes(free)
            );
        }
    }
    out
}

fn notes(g: &BroughtGame) -> String {
    let title = one_line(&g.title);
    let mut out = String::new();
    if g.other_name {
        let _ = writeln!(
            out,
            "{title}: its name is taken, so it would have another one."
        );
    }
    if g.incomplete {
        let _ = writeln!(
            out,
            "{title}: it seems incomplete, and would come as it is."
        );
    }
    if g.is_folder && g.stays.saves > 0 {
        let _ = writeln!(
            out,
            "{title}: {} with names of saves stay on the device. If they are part of the game, it \
             may need them.",
            files_text(g.stays.saves)
        );
    }
    out
}

fn files_text(n: usize) -> String {
    match n {
        1 => "1 file".into(),
        n => format!("{n} files"),
    }
}

/// What never comes.
fn stays(plan: &BringPlan, name: &str) -> String {
    let Stays {
        saves,
        licences,
        bios,
    } = plan.stays;
    let all = [
        (saves, "saved games"),
        (licences, "licences or keys"),
        (bios, "BIOS files"),
    ];
    let all: Vec<String> = (all.iter().filter(|(n, _)| *n > 0))
        .map(|(n, what)| format!("{what} ({n})"))
        .collect();
    match all.is_empty() {
        true => String::new(),
        false => format!("\nThese stay on {name}: {}.\n", all.join(", ")),
    }
}

pub(crate) fn left_text(left: &[NotBroughtGame]) -> String {
    let mut out = String::new();
    if !left.is_empty() {
        out.push_str("\nNot to be brought:\n");
    }
    for l in left {
        let _ = writeln!(
            out,
            "  {} ({}): {}",
            one_line(&l.title),
            l.system,
            why(&l.why)
        );
    }
    out
}

/// Why a game does not come, and what can be done.
fn why(why: &NotBrought) -> String {
    match why {
        NotBrought::InLibrary { path, .. } => {
            format!("the library has it: {}", one_line(path))
        }
        NotBrought::MayBeThere { file: Some(file) } => format!(
            "the library may have it, and {} was not read whole yet; see `coverly device compare \
             --check`",
            one_line(file)
        ),
        NotBrought::MayBeThere { file: None } => {
            "the library may have it; see `coverly device compare --check`".into()
        }
        NotBrought::OtherFormat { path, .. } => {
            format!("the library has it in another format: {}", one_line(path))
        }
        NotBrought::OddSheet => "its list of files names something that is not there".into(),
        NotBrought::Incomplete { file: None } => {
            "it seems incomplete; to bring it as it is, use --also-incomplete".into()
        }
        NotBrought::Incomplete { file: Some(file) } => format!(
            "a file it needs is not there: {}; to bring it as it is, use --also-incomplete",
            one_line(file)
        ),
        NotBrought::NameTaken { path } => format!(
            "the library has something at {} already; --other-name brings a game of one file, or \
             with a folder of its own, with another name",
            one_line(path)
        ),
        NotBrought::BadName { file } => {
            format!("the library's disk cannot keep the name {}", one_line(file))
        }
        NotBrought::TooBig { file } => format!(
            "{} is of 4 GB or more, and the library's disk (FAT32) cannot keep it",
            one_line(file)
        ),
        NotBrought::FolderFull => {
            "its folder in the library (FAT32) has no room for more names".into()
        }
        NotBrought::Licence => "it is a licence or a BIOS, or has one inside".into(),
        NotBrought::Unreadable => "it cannot be read".into(),
        NotBrought::Link => "it is a link, and links on a device are not followed".into(),
        NotBrought::Changed => "it changed since the device was read; try again".into(),
        NotBrought::NotThere => "it is not there any more".into(),
        NotBrought::NoLocation => "the library has no location".into(),
        NotBrought::LocationOffline { .. } => "its disk of the library is not connected".into(),
        NotBrought::LocationReadOnly { .. } => {
            "nothing can be written on its disk of the library".into()
        }
        NotBrought::OtherFiles { files } => format!(
            "its folder has {} that Coverly does not know, and it may need them; copy the folder \
             by hand",
            files_text(*files)
        ),
        NotBrought::NoFolder => {
            "the library has no folder for it, or its game has none of its own".into()
        }
        NotBrought::NoGame => {
            "it is an update or a DLC, and its game is not known for sure in the library".into()
        }
    }
}

/// How the undo of an import went.
pub(crate) enum Undone {
    Yes,
    /// Newer jobs are over the same folders, and go first.
    Later(Vec<String>),
}

/// Takes back from the library what `job` brought, if its bytes are still on
/// the card or somewhere else. Nothing changes on the card.
pub(crate) fn undo(
    db: &mut LibraryDb,
    job: &str,
    same_as: Option<&str>,
    library_dir: &Path,
    data_dir: &Path,
    cache: &Cache,
) -> Result<Undone, Failure> {
    let of = import_of(data_dir, job)?;
    let tag = of.device.as_ref();
    let name = tag.map_or(String::new(), |t| one_line(&t.nickname));
    // Without its device the card can only be away, and the undo says so.
    let answers = match tag.and_then(|t| storage_of(db, t).ok()) {
        Some((device, id)) => answer_undo(db, &device, &id, same_as)?,
        None => Answers::default(),
    };
    let b = Bringing {
        library_dir,
        data_dir,
        cache,
        answers: &answers,
    };
    let mut later = None;
    let undone = with_env(db, &b, |db, env| match undo_bring(db, job, env) {
        Err(DeviceError::LaterJobs { jobs }) => {
            later = Some(jobs);
            Ok(BringUndo::default())
        }
        other => other,
    })?;
    if let Some(jobs) = later {
        return Ok(Undone::Later(jobs));
    }
    print_stdout(&undo_text(job, &name, &undone))?;
    if !undone.waits.is_empty() {
        return Err(Failure {
            code: 3,
            message: format!(
                "{} not undone: connect {name}, or the other disk that has them, and undo again",
                games_text(undone.waits.len())
            ),
        });
    }
    Ok(Undone::Yes)
}

fn undo_text(job: &str, name: &str, undone: &BringUndo) -> String {
    let mut out = format!(
        "Undid import {job} from {name}: {} removed from the library\n",
        games_text(undone.gone.len())
    );
    for k in &undone.kept {
        let why = match k.why {
            StaysHere::OnlyCopy => "it is the only copy",
            StaysHere::Changed => "it changed since, or a program has it open",
            StaysHere::Unknown => "it did not come whole, and it is not known whose it is",
        };
        let _ = writeln!(
            out,
            "  kept {}: {why} ({})",
            one_line(&k.title),
            one_line(&shown_path(&k.path))
        );
    }
    for title in &undone.waits {
        let _ = writeln!(
            out,
            "  kept {}: its other copy cannot be looked at now",
            one_line(title)
        );
    }
    for path in &undone.not_there {
        let _ = writeln!(
            out,
            "  {} was not there any more",
            one_line(&shown_path(path))
        );
    }
    if undone.unread {
        out.push_str("The library was not read afterwards; scan it with `coverly library scan`.\n");
    }
    out
}
