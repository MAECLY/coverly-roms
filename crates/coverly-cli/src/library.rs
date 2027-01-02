//! `coverly library`: the one library that lives on this computer
//! (library spec §7.3). `create`, `list`, `status`, `location`
//! (`list`, `add`, `remove`, `update-path`), `scan`, `game`, `collection`
//! and `import` (a dry
//! run unless `--apply`; copies unless `--move`). A location is what
//! tanda A called a root: `add-root` and `--root` stay as aliases.
//! The database is the app's (`<platform data dir>/library`), so both see
//! the same library; `--library-dir` points elsewhere (tests).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use clap::{Args, Subcommand, ValueEnum};
use coverly_core::art::choices::{ArtChoices, CHOICES_FILE};
use coverly_core::cache::{Cache, CACHE_FILE};
use coverly_core::dedupe::DedupePlan;
use coverly_core::devices::bring_job::not_yet;
use coverly_core::identify::dat::{DatStore, DATABASE_BASE};
use coverly_core::identify::overrides::{Overrides, OVERRIDES_FILE};
use coverly_core::library::import::{
    self, check_source, ImportCounts, ImportMode, ImportRow, ImportStatus,
};
use coverly_core::library::job_disks::{
    check_job_disks, check_keepers, check_kept_disks, confirm_claimed, job_disks,
};
use coverly_core::library::moves::{check_place, settle_moved_games, Settled};
use coverly_core::library::snapshot::{self, SyncOutcome};
use coverly_core::library::{
    location_names, ForbiddenDirs, Library, LibraryDb, LibraryDbError, RootState, RootStatus,
};
use coverly_core::net::{PoliteHttp, UreqHttp};
use coverly_core::organize::{
    apply_organize, plan_organize, ApplyEnv, ImportTag, OrganizeEnv, OrganizeOptions,
    OrganizeReport, OsMetaProbe, TransferMode,
};
use coverly_core::paths::AppDirs;
use coverly_core::profiles::custom::all_profiles;
use coverly_core::profiles::{games_folder, Profile, LIBRARY_PROFILE_ID};
use coverly_core::scan::{NotYet, ScanOptions};
use coverly_core::settings::OrganizeDedupeMode;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::OsVolumeResolver;
use coverly_core::write::trash::process_trash;
use coverly_core::write::{list_jobs, HeldDisks, JobSummary};

/// Seconds since the Unix epoch.
pub(crate) fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

use crate::organize::{apply_failure, organize_failure, render_report, render_table};
use crate::{print_stdout, table, Failure};

#[derive(Debug, Args)]
pub struct LibraryArgs {
    #[command(subcommand)]
    command: LibraryCommand,
    /// The library database folder (default: the app's,
    /// `<data folder>/library`).
    #[arg(long, value_name = "DIR", global = true)]
    library_dir: Option<PathBuf>,
}

#[derive(Debug, Subcommand)]
enum LibraryCommand {
    /// Create the library with one or more locations (nothing is written
    /// into them).
    Create(CreateArgs),
    /// List the locations with their state (online, offline, missing,
    /// ambiguous).
    List,
    /// The library, its locations and the last imports.
    Status(StatusArgs),
    /// Manage the library's locations: list, add, remove, update-path.
    #[command(subcommand, alias = "locations")]
    Location(LocationCommand),
    /// Add a location (alias of `location add`).
    #[command(hide = true)]
    AddRoot(AddRootArgs),
    /// Scan the online locations and save what they hold (read-only on
    /// disk).
    Scan(ScanArgs),
    /// Move games to another location with everything that is theirs (dry
    /// run unless --apply): copied, verified, and only then removed from
    /// where they were. Undo with `coverly undo --job JOB_ID`.
    Move(crate::library_storage::MoveArgs),
    /// What each location, system or game takes, connected or not.
    Storage(crate::library_storage::StorageArgs),
    /// Old updates and demos of games that are here (dry run unless
    /// --apply): set aside in the location, or sent to the Trash with
    /// --trash. Undo with `coverly undo --job JOB_ID`.
    Reclaim(crate::library_storage::ReclaimArgs),
    /// Import a folder or a device into the library: copies unless --move
    /// (dry run unless --apply). Undo with `coverly undo --job JOB_ID`.
    /// A `.coverly-library` file instead imports a library copy into a new
    /// or empty library (a preview unless --apply).
    Import(Box<ImportArgs>),
    /// Write the library (its database and, unless --no-art, the chosen
    /// images) to a `.coverly-library` file. No game file, console key or
    /// credential goes in.
    Export(crate::library_export::ExportArgs),
    /// One game's sheet: show, edit, ids and refresh.
    #[command(subcommand)]
    Game(crate::library_game::GameCommand),
    /// Collections: list, show, create, add, remove, rename, delete,
    /// export and import (smart ones included).
    #[command(subcommand, alias = "collections")]
    Collection(crate::library_collection::CollectionCommand),
    /// Free tags: list, rename, delete and undo (tag games with `game
    /// tag`).
    #[command(subcommand, alias = "tags")]
    Tag(crate::library_tag::TagCommand),
    /// Play data from RetroArch or ES-DE: import (dry run unless --apply)
    /// and undo.
    #[command(subcommand)]
    Play(crate::library_play::PlayCommand),
    /// Check the games against the DATs (read-only on the locations) and,
    /// with --ra, look up their RetroAchievements.
    Check(crate::library_check::CheckArgs),
}

#[derive(Debug, Subcommand)]
enum LocationCommand {
    /// List the locations with their state (same as `coverly library list`).
    List,
    /// Add a location: a folder that holds system folders, often on an
    /// external drive. One location per disk: another folder of the same
    /// disk is imported into it. A folder holding an offline location's
    /// games is refused: update that location's path instead.
    Add(AddRootArgs),
    /// Make a location the main one: new games go there when no rule says
    /// otherwise.
    Main(crate::library_storage::LocationIdArgs),
    /// Where the new games of each system go: list, set, remove.
    #[command(subcommand)]
    Rule(crate::library_storage::RuleCommand),
    /// Read a location again and list what is missing or changed (exit
    /// code 1 when anything is).
    Verify(crate::library_storage::VerifyArgs),
    /// Remove a location from the library (its files are not touched).
    Remove(RemoveLocationArgs),
    /// A location whose drive cannot be found by its identity now lives
    /// at DIR: relocates the whole location in one step. Refused while the
    /// location is connected, and for a folder without most of its games.
    UpdatePath(UpdatePathArgs),
}

#[derive(Debug, Args)]
struct RemoveLocationArgs {
    /// The location id (see `coverly library list`).
    id: String,
    /// Also when it has games: their tags, status, collections and
    /// achievements are forgotten (a backup of the database is made).
    #[arg(long)]
    forget_games: bool,
}

#[derive(Debug, Args)]
struct UpdatePathArgs {
    /// The location id (see `coverly library list`).
    id: String,
    /// Where its files are now.
    dir: PathBuf,
}

#[derive(Debug, Args)]
struct CreateArgs {
    /// The library's name.
    #[arg(long)]
    name: String,
    /// A location: the folder that holds the system folders. Repeatable;
    /// the first is the main location (the default import target).
    #[arg(long = "location", alias = "root", value_name = "DIR", required = true)]
    roots: Vec<PathBuf>,
    /// The master layout: `coverly-library`, or a custom profile with game
    /// folders.
    #[arg(long, value_name = "PROFILE_ID", default_value = LIBRARY_PROFILE_ID)]
    layout: String,
}

#[derive(Debug, Args)]
struct StatusArgs {
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct AddRootArgs {
    /// The folder to add.
    dir: PathBuf,
}

#[derive(Debug, Args)]
struct ScanArgs {
    /// Only this location (see `coverly library list`).
    #[arg(long = "location", alias = "root", value_name = "LOCATION_ID")]
    root: Option<String>,
    /// Data folder (where a move an interruption left halfway is read;
    /// default: the backup location setting, else the app data folder).
    #[arg(long, value_name = "DIR")]
    data_dir: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum DuplicatesArg {
    SetAside,
    Report,
    Off,
}

#[derive(Debug, Args)]
struct ImportArgs {
    /// The folder or device to import from, or a `.coverly-library` file.
    source: PathBuf,
    /// The location to import into (default: the main location).
    #[arg(long = "location", alias = "root", value_name = "LOCATION_ID")]
    root: Option<String>,
    /// Only the systems whose rule names the given location (what an
    /// import without --location left for it).
    #[arg(long, requires = "root")]
    ruled_only: bool,
    /// Move the files instead of copying them (undoable).
    #[arg(long = "move")]
    move_: bool,
    /// Copy or move the files (default: show the plan only).
    #[arg(long)]
    apply: bool,
    /// Games already in the library: only report them (always when
    /// copying), set them aside in the source (needs --move), or not look.
    #[arg(long, value_enum, value_name = "MODE")]
    duplicates: Option<DuplicatesArg>,
    /// Cached catalogues only: no download, no online lookup.
    #[arg(long)]
    offline: bool,
    /// Data folder (job journals for `coverly undo`; default: the backup
    /// location setting, else the app data folder).
    #[arg(long, value_name = "DIR")]
    data_dir: Option<PathBuf>,
    /// Cache folder (catalogues, identification memo).
    #[arg(long, value_name = "DIR")]
    cache_dir: Option<PathBuf>,
    #[arg(long, hide = true)]
    database_url: Option<String>,
    /// Print JSON (a library copy only).
    #[arg(long)]
    json: bool,
}

fn fail(e: impl std::fmt::Display) -> Failure {
    Failure {
        code: 1,
        message: e.to_string(),
    }
}

/// Exit codes: 2 for a refusal the user can fix by asking differently, 3
/// for a root that is not there, 1 for the database itself.
pub(crate) fn library_failure(e: LibraryDbError) -> Failure {
    let code = match &e {
        LibraryDbError::Exists
        | LibraryDbError::BadName
        | LibraryDbError::RootInvalid(_)
        | LibraryDbError::RootHasGames
        | LibraryDbError::RootMismatch
        | LibraryDbError::UnknownProfile(_)
        | LibraryDbError::SourceInsideLibrary
        | LibraryDbError::LibraryInsideSource
        | LibraryDbError::LocationOnline { .. }
        | LibraryDbError::LocationReadOnly { .. }
        | LibraryDbError::LocationMatches { .. }
        | LibraryDbError::DiskHasLocation { .. }
        | LibraryDbError::LocationBusy { .. } => 2,
        LibraryDbError::RootMissing
        | LibraryDbError::RootAmbiguous
        | LibraryDbError::LocationMoved { .. }
        | LibraryDbError::DiskUnconfirmed { .. }
        | LibraryDbError::LocationOffline { .. } => 3,
        _ => 1,
    };
    let message = match &e {
        LibraryDbError::Exists => "a library already exists (one per computer)".to_string(),
        LibraryDbError::SourceInsideLibrary => {
            "that folder is already part of the library".to_string()
        }
        LibraryDbError::LibraryInsideSource => {
            "the library is inside that folder; pick one that does not contain it".to_string()
        }
        LibraryDbError::LocationOffline { label } => {
            format!("{} is not connected", table::one_line(label))
        }
        LibraryDbError::LocationMoved { label, path } => format!(
            "{} is connected at {}, not where the job used it; connect it there and try again",
            table::one_line(label),
            table::one_line(&path.display().to_string())
        ),
        LibraryDbError::DiskUnconfirmed { path } => format!(
            "nothing says that the disk at {} is the one this job used, so nothing was changed; \
             connect that disk there and try again. If it is that one, move the games back with \
             `coverly library move`",
            table::one_line(&path.display().to_string())
        ),
        LibraryDbError::LocationReadOnly { label } => {
            format!("{label} cannot be written to; no game was moved")
        }
        LibraryDbError::LocationMatches { id, label } => format!(
            "that folder holds the games of location {label} ({id}); update its path with \
             `coverly library location update-path {id} <DIR>` instead of adding it"
        ),
        LibraryDbError::DiskHasLocation { label, path, .. } => format!(
            "Coverly keeps one location per disk, and {} already has one at {}",
            table::one_line(label),
            table::one_line(&path.display().to_string())
        ),
        LibraryDbError::RootMismatch => {
            "that folder does not hold most of the location's games".to_string()
        }
        LibraryDbError::Corrupt { newest_backup } => match newest_backup {
            Some(b) => format!(
                "the library database cannot be read; nothing was changed. The newest backup is {}",
                b.name
            ),
            None => "the library database cannot be read; nothing was changed".to_string(),
        },
        _ => e.to_string(),
    };
    Failure { code, message }
}

/// The library folder: the flag, else `<platform data dir>/library` (D1:
/// never the backup location setting).
pub(crate) fn library_dir(flag: Option<&Path>) -> Result<PathBuf, Failure> {
    match flag {
        Some(p) => Ok(std::path::absolute(p)?),
        None => AppDirs::resolve(None, None)
            .map(|d| d.data.join("library"))
            .ok_or_else(|| fail("cannot find the app data folder; pass --library-dir")),
    }
}

/// The library database, refused when there is no library yet.
pub(crate) fn open_db(dir: &Path) -> Result<LibraryDb, Failure> {
    let db = open_existing(dir)?;
    require_library(&db)?;
    Ok(db)
}

pub(crate) fn open_existing(dir: &Path) -> Result<LibraryDb, Failure> {
    LibraryDb::open_existing(dir)
        .map_err(library_failure)?
        .ok_or_else(|| fail("no library yet; create one with `coverly library create`"))
}

pub(crate) fn require_library(db: &LibraryDb) -> Result<Library, Failure> {
    db.library()
        .map_err(library_failure)?
        .ok_or_else(|| fail("no library yet; create one with `coverly library create`"))
}

/// Folders a root may not be or hold (D10): home, the app's cache and
/// data folders, the job data folder and the library folder itself.
pub(crate) fn forbidden(dir: &Path) -> ForbiddenDirs {
    let cli = crate::settings::load_cli_settings();
    let mut app = vec![dir.to_path_buf()];
    if let Some(d) = AppDirs::resolve(None, None) {
        app.push(d.cache);
        app.push(d.data);
    }
    if let Some(backups) = &cli.settings.safety.backup_dir {
        app.push(backups.clone());
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    ForbiddenDirs { home, app }
}

/// `coverly-library` and the custom profiles with game folders (D9).
fn known_layouts(profiles: &[(Profile, bool)]) -> Vec<String> {
    profiles
        .iter()
        .filter(|(p, builtin)| p.id == LIBRARY_PROFILE_ID || (!builtin && p.game_folders))
        .map(|(p, _)| p.id.clone())
        .collect()
}

pub fn run(args: &LibraryArgs) -> Result<(), Failure> {
    let dir = library_dir(args.library_dir.as_deref())?;
    match &args.command {
        LibraryCommand::Create(a) => create(&dir, a),
        LibraryCommand::List => list(&dir),
        LibraryCommand::Status(a) => status(&dir, a),
        LibraryCommand::AddRoot(a) => add_root(&dir, a),
        LibraryCommand::Location(LocationCommand::List) => list(&dir),
        LibraryCommand::Location(LocationCommand::Add(a)) => add_root(&dir, a),
        LibraryCommand::Location(LocationCommand::Main(a)) => {
            crate::library_storage::set_main(&dir, a)
        }
        LibraryCommand::Location(LocationCommand::Rule(c)) => crate::library_storage::rule(&dir, c),
        LibraryCommand::Location(LocationCommand::Verify(a)) => {
            crate::library_storage::verify(&dir, a)
        }
        LibraryCommand::Location(LocationCommand::Remove(a)) => remove_location(&dir, a),
        LibraryCommand::Location(LocationCommand::UpdatePath(a)) => update_path(&dir, a),
        LibraryCommand::Scan(a) => scan(&dir, a),
        LibraryCommand::Move(a) => crate::library_storage::move_games(&dir, a),
        LibraryCommand::Storage(a) => crate::library_storage::storage(&dir, a),
        LibraryCommand::Reclaim(a) => crate::library_storage::reclaim(&dir, a),
        LibraryCommand::Import(a) => import_dispatch(&dir, a),
        LibraryCommand::Export(a) => crate::library_export::export(&dir, a),
        LibraryCommand::Game(c) => crate::library_game::run(&dir, c),
        LibraryCommand::Collection(c) => crate::library_collection::run(&dir, c),
        LibraryCommand::Tag(c) => crate::library_tag::run(&dir, c),
        LibraryCommand::Play(c) => crate::library_play::run(&dir, c),
        LibraryCommand::Check(a) => crate::library_check::run(&dir, a),
    }
}

fn create(dir: &Path, args: &CreateArgs) -> Result<(), Failure> {
    let cli = crate::settings::load_cli_settings();
    let profiles = all_profiles(&cli.custom);
    let roots: Vec<PathBuf> = args
        .roots
        .iter()
        .map(|r| {
            Ok(location_folder(
                &profiles,
                &args.layout,
                &std::path::absolute(r)?,
            ))
        })
        .collect::<Result<_, std::io::Error>>()?;
    // Checked before the database file exists, so a refused create leaves
    // nothing behind.
    if let Some(existing) = LibraryDb::open_existing(dir).map_err(library_failure)? {
        if existing.library().map_err(library_failure)?.is_some() {
            return Err(library_failure(LibraryDbError::Exists));
        }
    }
    let mut db = LibraryDb::open(dir).map_err(library_failure)?;
    let library = db
        .create_library(
            &args.name,
            &args.layout,
            &roots,
            &known_layouts(&profiles),
            &forbidden(dir),
            &OsVolumeResolver,
        )
        .map_err(library_failure)?;
    let roots = db.roots(&OsVolumeResolver).map_err(library_failure)?;
    let mut text = format!("Created «{}» ({})\n", library.name, library.layout);
    text.push_str(&roots_table(&roots));
    print_stdout(&text)
}

pub(crate) fn state_name(state: RootState) -> &'static str {
    match state {
        RootState::Online => "online",
        RootState::Offline => "offline",
        RootState::Missing => "missing",
        RootState::Ambiguous => "ambiguous",
    }
}

pub(crate) fn roots_table(roots: &[RootStatus]) -> String {
    let mut rows = vec![vec![
        "ID".to_string(),
        "STATE".to_string(),
        "VOLUME".to_string(),
        "PATH".to_string(),
        "GAMES".to_string(),
        "".to_string(),
    ]];
    for r in roots {
        let path = match (&r.path, r.state) {
            (Some(p), _) => p.display().to_string(),
            (None, RootState::Ambiguous) => r
                .candidates
                .iter()
                .map(|c| c.display().to_string())
                .collect::<Vec<_>>()
                .join(" | "),
            (None, _) => r.last_path.display().to_string(),
        };
        rows.push(vec![
            r.id.clone(),
            state_name(r.state).to_string(),
            r.label.clone().unwrap_or_default(),
            table::one_line(&path),
            r.games.to_string(),
            if r.main { "main".into() } else { String::new() },
        ]);
    }
    table::render(&rows)
}

fn list(dir: &Path) -> Result<(), Failure> {
    let mut db = open_existing(dir)?;
    require_library(&db)?;
    let roots = db
        .refresh_roots(&OsVolumeResolver)
        .map_err(library_failure)?;
    print_stdout(&roots_table(&roots))
}

fn import_json(row: &ImportRow) -> serde_json::Value {
    serde_json::json!({
        "id": row.id,
        "mode": row.mode,
        "status": row.status,
        "job": row.job_id,
        "root": row.root_id,
        "source": row.source_path,
        "counts": row.counts,
        "started_at": row.started_at,
        "finished_at": row.finished_at,
        "undone_at": row.undone_at,
    })
}

fn status(dir: &Path, args: &StatusArgs) -> Result<(), Failure> {
    let mut db = open_existing(dir)?;
    let library = require_library(&db)?;
    let roots = db
        .refresh_roots(&OsVolumeResolver)
        .map_err(library_failure)?;
    let imports = db.recent_imports(10).map_err(library_failure)?;
    if args.json {
        let v = serde_json::json!({
            "library": { "id": library.id, "name": library.name, "layout": library.layout },
            "roots": roots.iter().map(|r| serde_json::json!({
                "id": r.id,
                "state": r.state,
                "path": r.path.as_ref().unwrap_or(&r.last_path),
                "label": r.label,
                "main": r.main,
                "games": r.games,
                "bytes": r.bytes,
                "last_scan_at": r.last_scan_at,
                "candidates": r.candidates,
            })).collect::<Vec<_>>(),
            "imports": imports.iter().map(import_json).collect::<Vec<_>>(),
        });
        let mut s = serde_json::to_string_pretty(&v).map_err(fail)?;
        s.push('\n');
        return print_stdout(&s);
    }
    let games: u64 = roots.iter().map(|r| r.games).sum();
    let mut text = format!(
        "«{}» ({}): {games} games in {} root(s)\n",
        library.name,
        library.layout,
        roots.len()
    );
    text.push_str(&roots_table(&roots));
    if !imports.is_empty() {
        text.push_str("\nLast imports\n");
        for i in &imports {
            let _ = writeln!(
                text,
                "  {} {} {} from {}{}",
                i.started_at,
                i.mode.as_str(),
                i.status.as_str(),
                table::one_line(&i.source_path.display().to_string()),
                i.job_id
                    .as_deref()
                    .map(|j| format!(" (job {j})"))
                    .unwrap_or_default()
            );
        }
    }
    print_stdout(&text)
}

/// The folder a location given as `path` is: the one that holds the
/// systems, also when it is the folder around it (library spec D8).
fn location_folder(profiles: &[(Profile, bool)], layout: &str, path: &Path) -> PathBuf {
    profiles.iter().find(|(p, _)| p.id == layout).map_or_else(
        || path.to_path_buf(),
        |(p, _)| games_folder(p, path, &SystemDb::builtin()),
    )
}

fn add_root(dir: &Path, args: &AddRootArgs) -> Result<(), Failure> {
    let mut db = open_existing(dir)?;
    let library = require_library(&db)?;
    let profiles = all_profiles(&crate::settings::load_cli_settings().custom);
    let path = location_folder(&profiles, &library.layout, &std::path::absolute(&args.dir)?);
    let root = db
        .add_location(&path, &forbidden(dir), &OsVolumeResolver)
        .map_err(|e| {
            let import = match &e {
                LibraryDbError::DiskHasLocation { id, .. } => Some(format!(
                    "; import the folder into it with `coverly library import \"{}\" --location {id}`",
                    table::one_line(&path.display().to_string())
                )),
                _ => None,
            };
            let mut failure = library_failure(e);
            failure.message.push_str(import.as_deref().unwrap_or_default());
            failure
        })?;
    print_stdout(&roots_table(&[root]))
}

fn remove_location(dir: &Path, args: &RemoveLocationArgs) -> Result<(), Failure> {
    let mut db = open_existing(dir)?;
    require_library(&db)?;
    let before = db.roots(&OsVolumeResolver).map_err(library_failure)?;
    let root = location_in(&before, &args.id)?;
    let name = table::one_line(&location_name(&before, &args.id)?);
    let removed = db
        .remove_location(&args.id, args.forget_games)
        .map_err(|e| match e {
            LibraryDbError::RootHasGames => Failure::usage(format!(
                "{name} has {} in the library; pass --forget-games to forget them with their tags, \
                 status, collections and achievements (no file is deleted)",
                games_text(root.games)
            )),
            e => library_failure(e),
        })?;
    let mut text = format!("Removed {name} from the library; its files are still there\n");
    if let Some(backup) = &removed.backup {
        let _ = writeln!(
            text,
            "Forgot {} (backup of the database: {backup})",
            games_text(removed.games)
        );
    }
    let roots = db.roots(&OsVolumeResolver).map_err(library_failure)?;
    text.push_str(&roots_table(&roots));
    print_stdout(&text)
}

/// The name of the location `id` of `roots`, or a usage error.
pub(crate) fn location_name(roots: &[RootStatus], id: &str) -> Result<String, Failure> {
    let known = roots.iter().zip(location_names(roots));
    known
        .filter(|(r, _)| r.id == id)
        .map(|(_, name)| name)
        .next()
        .ok_or_else(|| Failure::usage("no such location (see `coverly library list`)"))
}

/// A connected location.
pub(crate) struct OnlineLocation {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) path: PathBuf,
}

/// The library as `dedupe --library` and `audit --library` read it.
pub(crate) struct WholeLibrary {
    db: LibraryDb,
    pub(crate) library: Library,
    pub(crate) layout: Profile,
    /// The connected ones, main first.
    pub(crate) online: Vec<OnlineLocation>,
    /// The names of the others.
    pub(crate) away: Vec<String>,
}

pub(crate) fn whole_library(flag: Option<&Path>) -> Result<WholeLibrary, Failure> {
    let dir = library_dir(flag)?;
    let mut db = open_existing(&dir)?;
    let library = require_library(&db)?;
    let layout = layout_of(&library)?;
    let (mut online, mut away) = (Vec::new(), Vec::new());
    let roots = db
        .refresh_roots(&OsVolumeResolver)
        .map_err(library_failure)?;
    for (root, name) in roots.iter().zip(location_names(&roots)) {
        match (root.state, root.path.clone()) {
            (RootState::Online, Some(path)) => online.push(OnlineLocation {
                id: root.id.clone(),
                name,
                path,
            }),
            _ => away.push(name),
        }
    }
    if online.is_empty() {
        return Err(Failure {
            code: 3,
            message: "no location of the library is connected".into(),
        });
    }
    for label in &away {
        eprintln!(
            "note: {} is not connected: not included",
            table::one_line(label)
        );
    }
    Ok(WholeLibrary {
        db,
        library,
        layout,
        online,
        away,
    })
}

impl WholeLibrary {
    /// Location `id` is still the disk at `path` the plan looked in, and no
    /// import, or its undo, works in the library.
    pub(crate) fn check_place(&self, id: &str, path: &Path) -> Result<(), Failure> {
        self.db.no_import_runs().map_err(library_failure)?;
        coverly_core::library::moves::check_place(&self.db, &OsVolumeResolver, id, path)
            .map_err(library_failure)
    }

    /// The copies of `plan` that stay, on other disks, for those that leave
    /// `part` are still there.
    pub(crate) fn check_keepers(
        &self,
        plan: &DedupePlan,
        part: &DedupePlan,
    ) -> Result<(), Failure> {
        check_keepers(&self.db, &OsVolumeResolver, plan, part).map_err(library_failure)
    }

    /// Reads the location `id` again after a job set `aside` files of it,
    /// which are not missing.
    pub(crate) fn rescan(
        &mut self,
        id: &str,
        aside: &[String],
        data_dir: &Path,
    ) -> Result<(), Failure> {
        let root = self
            .db
            .resolve_root(id, &OsVolumeResolver)
            .map_err(library_failure)?;
        sync_root(
            &mut self.db,
            &root,
            &self.layout,
            &SystemDb::builtin(),
            Some(data_dir),
        )?;
        self.db
            .forget_set_aside(id, aside)
            .map_err(library_failure)?;
        Ok(())
    }
}

pub(crate) fn games_text(n: u64) -> String {
    format!("{n} game{}", if n == 1 { "" } else { "s" })
}

/// The location `id` of `roots`, or a usage error.
pub(crate) fn location_in<'a>(
    roots: &'a [RootStatus],
    id: &str,
) -> Result<&'a RootStatus, Failure> {
    roots
        .iter()
        .find(|r| r.id == id)
        .ok_or_else(|| Failure::usage("no such location (see `coverly library list`)"))
}

fn update_path(dir: &Path, args: &UpdatePathArgs) -> Result<(), Failure> {
    let mut db = open_existing(dir)?;
    require_library(&db)?;
    let path = std::path::absolute(&args.dir)?;
    let root = db
        .update_location_path(&args.id, &path, &forbidden(dir), &OsVolumeResolver)
        .map_err(library_failure)?;
    print_stdout(&roots_table(&[root]))
}

/// Scans an online root and saves its snapshot; `None` when skipped. What an
/// import from a device, whose journal is in `data_dir`, did not finish to
/// bring is not seen.
pub(crate) fn sync_root(
    db: &mut LibraryDb,
    root: &RootStatus,
    layout: &Profile,
    systems: &SystemDb,
    data_dir: Option<&Path>,
) -> Result<SyncOutcome, Failure> {
    let Some(path) = &root.path else {
        return Ok(SyncOutcome::Skipped);
    };
    let opts = ScanOptions {
        not_yet: data_dir.map_or_else(NotYet::default, |data| not_yet(data, &root.id, path)),
        ..ScanOptions::default()
    };
    let scanned = snapshot::scan_root(path, layout, systems, &opts);
    // Re-checked after the scan: a drive unplugged mid-scan marks nothing
    // missing (library A.2 D36).
    snapshot::sync_checked(db, root, &scanned, &OsVolumeResolver, now_unix())
        .map_err(library_failure)
}

pub(crate) fn layout_of(library: &Library) -> Result<Profile, Failure> {
    let cli = crate::settings::load_cli_settings();
    all_profiles(&cli.custom)
        .into_iter()
        .map(|(p, _)| p)
        .find(|p| p.id == library.layout)
        .ok_or_else(|| {
            Failure::usage(format!(
                "the library's layout `{}` is not installed",
                library.layout
            ))
        })
}

fn scan(dir: &Path, args: &ScanArgs) -> Result<(), Failure> {
    let mut db = open_existing(dir)?;
    let library = require_library(&db)?;
    let layout = layout_of(&library)?;
    let systems = SystemDb::builtin();
    let roots = db
        .refresh_roots(&OsVolumeResolver)
        .map_err(library_failure)?;
    // Before any scan: a moved game a scan finds first would look new.
    let cli = crate::settings::load_cli_settings();
    let data = crate::settings::data_dir(args.data_dir.as_deref(), &cli.settings);
    if let Some(data) = &data {
        let waiting = settle(&mut db, dir, data)?.waiting;
        if waiting > 0 {
            eprintln!(
                "note: {} of an unfinished move; connect both locations to finish it",
                games_text(waiting as u64)
            );
        }
    }
    let mut text = String::new();
    let mut found = false;
    for root in roots
        .iter()
        .filter(|r| args.root.as_deref().is_none_or(|id| id == r.id))
    {
        found = true;
        let shown = root.path.as_ref().unwrap_or(&root.last_path);
        let line = match sync_root(&mut db, root, &layout, &systems, data.as_deref())? {
            SyncOutcome::Synced {
                inserted,
                updated,
                missing,
                ..
            } => format!(
                "{}: {} games ({inserted} new, {updated} seen, {missing} gone)",
                shown.display(),
                inserted + updated
            ),
            SyncOutcome::Skipped => format!(
                "{}: not scanned ({})",
                shown.display(),
                state_name(root.state)
            ),
        };
        let _ = writeln!(text, "{}", table::one_line(&line));
    }
    if !found {
        return Err(Failure::usage(
            "no such root (see `coverly library status`)",
        ));
    }
    print_stdout(&text)
}

/// A `.coverly-library` file is a library copy; anything else keeps
/// meaning a folder or device import (tanda D T24).
fn import_dispatch(dir: &Path, args: &ImportArgs) -> Result<(), Failure> {
    if crate::library_export::is_library_copy(&args.source) {
        let folder_only = [
            (args.move_, "--move"),
            (args.root.is_some(), "--location"),
            (args.duplicates.is_some(), "--duplicates"),
            (args.offline, "--offline"),
        ];
        if let Some((_, flag)) = folder_only.iter().find(|(on, _)| *on) {
            return Err(Failure::usage(format!(
                "{flag} is for a folder import; a library copy takes only --apply and --json"
            )));
        }
        return crate::library_export::import(dir, &args.source, args.apply, args.json);
    }
    if args.json {
        return Err(Failure::usage(
            "--json is for a library copy (a .coverly-library file)",
        ));
    }
    import_cmd(dir, args)
}

fn import_cmd(dir: &Path, args: &ImportArgs) -> Result<(), Failure> {
    crate::profile::check_folder(&args.source, "source")?;
    let source = std::path::absolute(&args.source)?;
    let mode = if args.move_ {
        ImportMode::Move
    } else {
        ImportMode::Copy
    };
    if args.duplicates == Some(DuplicatesArg::SetAside) && mode == ImportMode::Copy {
        return Err(Failure::usage(
            "--duplicates set-aside writes into the source: it needs --move",
        ));
    }
    let mut db = open_existing(dir)?;
    let library = require_library(&db)?;
    let roots = db
        .refresh_roots(&OsVolumeResolver)
        .map_err(library_failure)?;
    let root = match &args.root {
        Some(id) => roots.iter().find(|r| &r.id == id),
        None => roots.iter().find(|r| r.main),
    }
    .ok_or_else(|| Failure::usage("no such root (see `coverly library status`)"))?
    .clone();
    let root_path = match (root.state, &root.path) {
        (RootState::Online, Some(p)) => p.clone(),
        (RootState::Ambiguous, _) => return Err(library_failure(LibraryDbError::RootAmbiguous)),
        _ => {
            return Err(Failure {
                code: 3,
                message: format!("the root {} is not connected", root.last_path.display()),
            })
        }
    };
    let every_root: Vec<PathBuf> = roots
        .iter()
        .map(|r| r.path.clone().unwrap_or_else(|| r.last_path.clone()))
        .collect();
    check_source(&source, &every_root).map_err(library_failure)?;

    let cli = crate::settings::load_cli_settings();
    let s = &cli.settings;
    let mut base = OrganizeOptions::from_settings(s, None);
    if let Some(d) = args.duplicates {
        base.duplicates = match d {
            DuplicatesArg::SetAside => OrganizeDedupeMode::SetAside,
            DuplicatesArg::Report => OrganizeDedupeMode::Report,
            DuplicatesArg::Off => OrganizeDedupeMode::Off,
        };
    }
    base.offline = args.offline;
    let mut opts = import::preset(base, &library, &root_path, mode);
    // A location picked by hand takes everything (storage spec S25).
    if args.root.is_none() || args.ruled_only {
        opts.rules =
            Some(import::rules_for(&db, &root.id, args.ruled_only).map_err(library_failure)?);
    }

    let data = crate::settings::data_dir(args.data_dir.as_deref(), s);
    let dirs = AppDirs::resolve(args.cache_dir.as_deref(), data.as_deref()).ok_or_else(|| {
        fail("cannot find the app cache/data folders; pass --cache-dir and --data-dir")
    })?;
    std::fs::create_dir_all(&dirs.cache).map_err(fail)?;
    let cache = Cache::open(&dirs.cache.join(CACHE_FILE)).map_err(fail)?;
    let net = s.net_config();
    let http = PoliteHttp::new(UreqHttp::new(&net), &net);
    let store = DatStore::new(
        &http,
        &cache,
        args.database_url
            .clone()
            .unwrap_or_else(|| DATABASE_BASE.into()),
    );
    let dats = (!opts.offline && opts.download_dats).then_some(&store);
    let profiles: Vec<Profile> = all_profiles(&cli.custom)
        .into_iter()
        .map(|(p, _)| p)
        .collect();
    let systems = SystemDb::builtin();
    let env = OrganizeEnv {
        db: &systems,
        profiles: &profiles,
        cache: &cache,
        dats,
        probe: &OsMetaProbe,
        online: None,
        titles: None,
        now: SystemTime::now(),
    };
    let cancel = AtomicBool::new(false);
    // The disks the plan is made for.
    let disks = job_disks(&OsVolumeResolver, &root_path, Some(&source));
    let mut plan =
        plan_organize(&source, &opts, &env, &|_| {}, &cancel).map_err(organize_failure)?;
    let mut text = format!(
        "Import into «{}» ({}), {}\n",
        library.name,
        root_path.display(),
        match mode {
            ImportMode::Copy => "copy: the source stays as it is",
            ImportMode::Move => "move: files leave the source",
        }
    );
    text.push_str(&render_table(&plan, &systems, &opts, !args.apply));
    for leg in coverly_core::organize::rule_legs(&plan) {
        let names: Vec<&str> = leg
            .systems
            .iter()
            .map(|s| systems.get(s).map_or(s.as_str(), |s| s.name.as_str()))
            .collect();
        let _ = writeln!(
            text,
            "{} left for another location ({}): coverly library import \"{}\" --location {} --ruled-only{}{}",
            leg.items,
            names.join(", "),
            table::one_line(&source.display().to_string()),
            leg.root_id,
            if args.move_ { " --move" } else { "" },
            if args.apply { " --apply" } else { "" },
        );
    }
    if !args.apply {
        return print_stdout(&text);
    }

    let now = now_unix();
    let source_volume = coverly_core::volumes::volume_identity(&source).map(|v| v.id);
    std::fs::create_dir_all(&dirs.data).map_err(fail)?;
    // An import a crash left `applying` would refuse this one forever;
    // a live one (the app's, another CLI's) holds its lease and stays.
    let resumable =
        |import: &str, job: Option<&str>| import::resumable_job(&dirs.data, import, job);
    db.settle_interrupted(&resumable).map_err(library_failure)?;
    settle(&mut db, dir, &dirs.data)?;
    let held = HeldDisks::of(&plan.target_root, &plan.source_root);
    // Another disk may be there since the plan was made.
    check_place(&db, &OsVolumeResolver, &root.id, &root_path).map_err(library_failure)?;
    // Held until the import is recorded below (§9).
    let (row, _lease) = db
        .claim_import(&root.id, &source, source_volume.as_deref(), mode, now)
        .map_err(library_failure)?;
    plan.import = Some(ImportTag {
        library_id: library.id.clone(),
        import_id: row.id.clone(),
    });
    confirm_claimed(&mut db, &OsVolumeResolver, &row.id, disks.as_ref(), &plan)
        .map_err(library_failure)?;
    let trash = process_trash();
    let apply_env = ApplyEnv {
        volume_lost: None,
        tag: coverly_core::write::JournalTag {
            group: None,
            location: Some(coverly_core::write::LocationTag {
                library_id: library.id.clone(),
                root_id: root.id.clone(),
            }),
            // The ones just confirmed, not whatever is there now. A copy
            // leaves its source alone: that disk may go.
            disks: disks.map(|d| coverly_core::write::JobDisks {
                source: d.source.filter(|_| plan.mode == TransferMode::Move),
                ..d
            }),
            held: Some(held),
        },
        overrides_dir: None,
        data_dir: &dirs.data,
        progress: &|_| {},
        cancel: &cancel,
        trash: &*trash,
        tools: None,
    };
    let report = match apply_organize(&plan, &apply_env) {
        Ok(report) => report,
        Err(e) => {
            let _ = db.finish_import(
                &row.id,
                ImportStatus::Failed,
                &ImportCounts::default(),
                now_unix(),
            );
            return Err(apply_failure(e, Some(&plan.target_root)));
        }
    };
    if let Some(job) = &report.job {
        db.set_import_job(&row.id, job).map_err(library_failure)?;
    }
    let status = import_status(&report);
    let counts = ImportCounts::from_report(&report, plan.counts.in_library);
    db.finish_import(&row.id, status, &counts, now_unix())
        .map_err(library_failure)?;
    // The root changed: its snapshot follows (read-only on disk).
    let layout = layout_of(&library)?;
    if let Ok(fresh) = db.resolve_root(&root.id, &OsVolumeResolver) {
        sync_root(&mut db, &fresh, &layout, &systems, Some(&dirs.data))?;
    }
    text.push_str(&render_report(&plan, &report));
    if let Some(job) = &report.job {
        let _ = writeln!(
            text,
            "Import job {job} ({}); undo with `coverly undo --job {job}`",
            status.as_str()
        );
    }
    print_stdout(&text)?;
    if report.paused.is_some() {
        return Err(Failure {
            code: 5,
            message: "paused: the import stopped before the end; undo it with `coverly undo`"
                .into(),
        });
    }
    Ok(())
}

/// Makes the library follow the files of every move that ran, was
/// interrupted, resumed or undone (storage spec S17): run before a scan
/// and after a run. The user's own ids and art choices, which are kept
/// beside the library folder, follow too.
pub(crate) fn settle(db: &mut LibraryDb, dir: &Path, data_dir: &Path) -> Result<Settled, Failure> {
    let app = dir.parent().unwrap_or(dir);
    let (choices_at, ids_at) = (app.join(CHOICES_FILE), app.join(OVERRIDES_FILE));
    let mut choices = ArtChoices::load_for_update(&choices_at);
    let mut ids = Overrides::load_for_update(&ids_at);
    let before = (choices.clone(), ids.clone());
    let mut follow = |choices: &mut ArtChoices, ids: &mut Overrides| {
        settle_moved_games(db, data_dir, &OsVolumeResolver, choices, ids, now_unix())
            .map_err(library_failure)
    };
    let settled = follow(&mut choices, &mut ids)?;
    // Also when only the paths were left to follow (a crash in between).
    if choices != before.0 {
        choices.save(&choices_at).map_err(fail)?;
    }
    if ids != before.1 {
        ids.save(&ids_at).map_err(fail)?;
    }
    if settled.to_save {
        follow(&mut choices, &mut ids)?;
    }
    Ok(settled)
}

/// How an apply ended, for the imports table.
pub(crate) fn import_status(report: &OrganizeReport) -> ImportStatus {
    if report.paused.is_some() {
        ImportStatus::Paused
    } else if report.failed > 0 && report.copied + report.moved == 0 {
        ImportStatus::Failed
    } else {
        ImportStatus::Done
    }
}

/// A resumed import, back to `applying` under its lease until
/// [`ResumedImport::finish`] records how it ended.
pub(crate) struct ResumedImport {
    db: LibraryDb,
    dir: PathBuf,
    library: Library,
    import_id: String,
    root_id: String,
    _lease: coverly_core::library::import::ImportLease,
}

/// The import an organise `--resume` continues (its plan carries `tag`),
/// reclaimed in the library database; `None` when there is no library,
/// another library's tag or an unknown import (the job resumes without
/// being recorded). Another import applying is refused.
pub(crate) fn resumed_import(
    flag: Option<&Path>,
    tag: &ImportTag,
) -> Result<Option<ResumedImport>, Failure> {
    let Ok(dir) = library_dir(flag) else {
        return Ok(None);
    };
    let Ok(Some(mut db)) = LibraryDb::open_existing(&dir) else {
        return Ok(None);
    };
    let Ok(Some(library)) = db.library() else {
        return Ok(None);
    };
    if library.id != tag.library_id {
        return Ok(None);
    }
    let Ok(row) = db.import(&tag.import_id) else {
        return Ok(None);
    };
    let Some(root_id) = row.root_id.clone() else {
        return Ok(None);
    };
    let lease = match db.reclaim_import(&row.id) {
        Ok(lease) => lease,
        Err(LibraryDbError::ImportRunning) => {
            return Err(Failure {
                code: 2,
                message: "another import of the library is running".into(),
            })
        }
        Err(e) => {
            eprintln!("note: the library will not record this resume: {e}");
            return Ok(None);
        }
    };
    Ok(Some(ResumedImport {
        db,
        dir,
        library,
        import_id: row.id,
        root_id,
        _lease: lease,
    }))
}

impl ResumedImport {
    /// Records the resume's outcome and syncs the location's snapshot
    /// (best effort: a problem is a note, never a failed resume).
    pub(crate) fn finish(
        mut self,
        outcome: &Result<OrganizeReport, coverly_core::organize::ApplyError>,
        in_library: usize,
        data_dir: &Path,
    ) {
        let result = (|| -> Result<(), Failure> {
            let (status, counts) = match outcome {
                Ok(report) => {
                    if let Some(job) = &report.job {
                        self.db
                            .set_import_job(&self.import_id, job)
                            .map_err(library_failure)?;
                    }
                    (
                        import_status(report),
                        ImportCounts::from_report(report, in_library),
                    )
                }
                Err(_) => (ImportStatus::Failed, ImportCounts::default()),
            };
            self.db
                .finish_import(&self.import_id, status, &counts, now_unix())
                .map_err(library_failure)?;
            // A move's games follow their files before the scan sees them.
            settle(&mut self.db, &self.dir, data_dir)?;
            let layout = layout_of(&self.library)?;
            if let Ok(fresh) = self.db.resolve_root(&self.root_id, &OsVolumeResolver) {
                sync_root(
                    &mut self.db,
                    &fresh,
                    &layout,
                    &SystemDb::builtin(),
                    Some(data_dir),
                )?;
            }
            Ok(())
        })();
        if let Err(e) = result {
            eprintln!(
                "note: the library could not record the import: {}",
                e.message
            );
        }
    }
}

/// Refuses to resume or undo `jobs` unless every disk they wrote in or
/// took from is the one connected at the folder their journals name
/// (storage spec S20), whether or not the library still has the location: another disk mounted there would get the files. Jobs of no
/// library are not checked.
pub(crate) fn check_places<'j>(
    flag: Option<&Path>,
    data_dir: &Path,
    jobs: impl IntoIterator<Item = &'j JobSummary>,
) -> Result<(), Failure> {
    let of_library = |j: &&JobSummary| {
        j.location.is_some()
            || j.disks.is_some()
            || matches!(
                coverly_core::write::job_import(data_dir, &j.job),
                Ok(Some(_))
            )
    };
    let jobs: Vec<&JobSummary> = jobs.into_iter().filter(of_library).collect();
    if jobs.is_empty() {
        return Ok(());
    }
    // With no library at hand, the disks the journals name decide.
    let db = match library_dir(flag) {
        Ok(dir) => LibraryDb::open_existing(&dir).map_err(library_failure)?,
        Err(_) => None,
    };
    for job in jobs {
        check_job_disks(db.as_ref(), &OsVolumeResolver, job).map_err(library_failure)?;
    }
    Ok(())
}

/// [`check_places`] for the job a `--resume` names.
pub(crate) fn check_resumed_places(
    flag: Option<&Path>,
    data_dir: &Path,
    job: &str,
) -> Result<(), Failure> {
    let jobs = list_jobs(data_dir).map_err(fail)?;
    check_places(flag, data_dir, jobs.iter().filter(|j| j.job == job))
}

/// [`check_resumed_places`] for a duplicates job, with the disks of the
/// copies that stay too.
pub(crate) fn check_resumed_dedupe(
    flag: Option<&Path>,
    data_dir: &Path,
    job: &str,
    plan: &DedupePlan,
) -> Result<(), Failure> {
    check_resumed_places(flag, data_dir, job)?;
    let jobs = list_jobs(data_dir).map_err(fail)?;
    match jobs.iter().find(|j| j.job == job) {
        Some(job) => check_kept_disks(&OsVolumeResolver, job, plan).map_err(library_failure),
        None => Ok(()),
    }
}

/// After an undo that stopped at `job`: when it is a move, the library
/// looks again for its games, which may be half back.
pub(crate) fn note_half_undone(flag: Option<&Path>, data_dir: &Path, job: &str) {
    let Ok(dir) = library_dir(flag) else {
        return;
    };
    let Ok(Some(mut db)) = LibraryDb::open_existing(&dir) else {
        return;
    };
    let noted = db
        .unsettle_move(job)
        .map_err(library_failure)
        .and_then(|()| settle(&mut db, &dir, data_dir));
    if let Err(e) = noted {
        eprintln!("note: the library could not record the undo: {}", e.message);
    }
}

/// After `coverly undo` of an import's job: marks the import undone when
/// the library database can be reached (best effort; a later scan resyncs
/// the snapshot either way).
pub(crate) fn note_undone(flag: Option<&Path>, data_dir: &Path, job: &str) {
    let Ok(Some(_)) = coverly_core::write::job_import(data_dir, job) else {
        return;
    };
    let Ok(dir) = library_dir(flag) else {
        return;
    };
    match LibraryDb::open_existing(&dir) {
        Ok(Some(mut db)) => {
            if let Err(e) = db.mark_undone(job, now_unix()) {
                eprintln!("note: the library could not record the undo: {e}");
            }
            if let Err(e) = settle(&mut db, &dir, data_dir) {
                eprintln!("note: the library could not record the undo: {}", e.message);
            }
        }
        Ok(None) => {}
        Err(e) => eprintln!("note: the library could not record the undo: {e}"),
    }
}
