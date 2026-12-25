//! `coverly library collection` (tanda 3.3 spec §7.3): list, show,
//! create, add, remove, rename, delete, export and import the library's
//! collections, smart ones included. Membership is by stable game id; a
//! change to a game whose drive is not connected is refused (exit 2,
//! `location-offline`). `import` is a preview unless `--apply`. Every
//! change prints an undo id that `undo` takes back.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand, ValueEnum};
use coverly_core::library::collections::evaluate::{disk_art, members_of, EvalCtx, Membership};
use coverly_core::library::collections::exchange::{
    export_files, read_import, ExportFormat, ExportTarget, ImportFormat, MatchMethod, MatchedItem,
};
use coverly_core::library::collections::{
    ArtFacts, Collection, CollectionError, CollectionKind, CollectionPatch, GameFacts,
    NewCollection, Rule, SystemKey,
};
use coverly_core::library::{location_label, ForbiddenDirs, Library, LibraryDb, RootStatus};
use coverly_core::metadata::ResolvePrefs;
use coverly_core::paths::AppDirs;
use coverly_core::profiles::custom::all_profiles;
use coverly_core::profiles::{builtin_profiles, Profile};
use coverly_core::systems::SystemDb;
use coverly_core::volumes::{OsVolumeResolver, VolumeResolver};

use crate::{print_stdout, Failure};

#[derive(Debug, Subcommand)]
pub(crate) enum CollectionCommand {
    /// The collections with how many games each holds (hidden games left
    /// out unless --include-hidden).
    List(ListArgs),
    /// The games of one collection, in its order.
    Show(ShowArgs),
    /// A new manual collection, or a smart one with --rule/--rule-file.
    Create(CreateArgs),
    /// Add games to a manual collection (or @favorites, @hidden).
    Add(MembersArgs),
    /// Take games out of a manual collection (or @favorites, @hidden).
    Remove(MembersArgs),
    /// Rename a collection.
    Rename(RenameArgs),
    /// Delete a collection (its games stay in the library). Asks first;
    /// --yes without a terminal.
    Delete(DeleteArgs),
    /// Take back a change by the undo id it printed (the newest 50 are
    /// kept).
    Undo(UndoArgs),
    /// Write collections as Coverly JSON, an ES-DE custom collection or a
    /// RetroArch playlist.
    Export(ExportArgs),
    /// Read a collections file and match its games (a preview unless
    /// --apply).
    Import(ImportArgs),
}

#[derive(Debug, Args)]
pub(crate) struct ListArgs {
    /// Print JSON.
    #[arg(long)]
    json: bool,
    /// Count hidden games too.
    #[arg(long)]
    include_hidden: bool,
}

#[derive(Debug, Args)]
pub(crate) struct ShowArgs {
    /// A collection name (any case), its id, @favorites or @hidden.
    collection: String,
    /// Print JSON.
    #[arg(long)]
    json: bool,
    /// List hidden games too.
    #[arg(long)]
    include_hidden: bool,
}

#[derive(Debug, Args)]
pub(crate) struct CreateArgs {
    /// The collection's name (1–64 characters).
    name: String,
    /// A smart collection's rule as JSON (`{"v":1,"all":[…]}`).
    #[arg(long, conflicts_with = "rule_file")]
    rule: Option<String>,
    /// A smart collection's rule from a file.
    #[arg(long, value_name = "FILE")]
    rule_file: Option<PathBuf>,
    /// folder, star, heart, gamepad-2, trophy, clock, bookmark or flag.
    #[arg(long)]
    icon: Option<String>,
    /// chart-1 … chart-5.
    #[arg(long)]
    color: Option<String>,
}

/// Which games: ids, or one location with paths inside it.
#[derive(Debug, Args)]
#[group(required = true, multiple = true)]
pub(crate) struct GamesSelect {
    /// A game id (repeatable).
    #[arg(long = "game", value_name = "GAME_ID", conflicts_with_all = ["location", "path"])]
    game: Vec<String>,
    /// The location id (see `coverly library list`), with --path.
    #[arg(long, value_name = "LOCATION_ID", requires = "path")]
    location: Option<String>,
    /// A game's primary file relative to the location (repeatable).
    #[arg(long = "path", value_name = "REL_PATH", requires = "location")]
    path: Vec<String>,
}

#[derive(Debug, Args)]
pub(crate) struct MembersArgs {
    /// A collection name (any case), its id, @favorites or @hidden.
    collection: String,
    #[command(flatten)]
    select: GamesSelect,
}

#[derive(Debug, Args)]
pub(crate) struct RenameArgs {
    collection: String,
    new_name: String,
}

#[derive(Debug, Args)]
pub(crate) struct DeleteArgs {
    collection: String,
    /// Do not ask (needed without a terminal).
    #[arg(long)]
    yes: bool,
}

#[derive(Debug, Args)]
pub(crate) struct UndoArgs {
    /// The undo id a change printed.
    id: i64,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ExportFormatArg {
    Json,
    Esde,
    Retroarch,
}

#[derive(Debug, Args)]
pub(crate) struct ExportArgs {
    /// One or more collections.
    #[arg(required = true)]
    collections: Vec<String>,
    #[arg(long, value_enum)]
    format: ExportFormatArg,
    /// The file to write, or a folder for several ES-DE or RetroArch files.
    #[arg(long, value_name = "PATH")]
    out: PathBuf,
    /// The ROM folder on the device, in place of %ROMPATH% (ES-DE) or of
    /// the location (RetroArch).
    #[arg(long, value_name = "PREFIX")]
    rom_path: Option<String>,
    /// Replace files that are already there. Without it they are kept and
    /// the export is written as «name (2).ext».
    #[arg(long)]
    force: bool,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ImportFormatArg {
    Json,
    Esde,
    Retroarch,
    RetroarchFavorites,
    EsdeFavorites,
}

#[derive(Debug, Args)]
pub(crate) struct ImportArgs {
    file: PathBuf,
    #[arg(long, value_enum)]
    format: ImportFormatArg,
    /// Add to this manual collection instead of creating one.
    #[arg(long, value_name = "COLLECTION")]
    into: Option<String>,
    /// Also apply games matched only by name (they start unticked in the app).
    #[arg(long)]
    include_name_matches: bool,
    /// Write the changes (without it nothing is written).
    #[arg(long)]
    apply: bool,
    /// Print the preview as JSON.
    #[arg(long)]
    json: bool,
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Exit 2 for the refusals a person fixes by asking differently.
pub(crate) fn failure(e: CollectionError) -> Failure {
    let code = match &e {
        CollectionError::Db(_) => 1,
        _ => 2,
    };
    let message = match &e {
        CollectionError::LocationOffline(label) => format!(
            "location-offline: {label} is not connected; connect it to change its games' collections"
        ),
        CollectionError::Exists => "collection-exists: a collection with that name already exists".into(),
        CollectionError::SystemCollection => {
            "system-collection: Favorites and Hidden cannot be renamed, deleted or given rules".into()
        }
        CollectionError::UnknownCollection => "unknown-collection: no such collection".into(),
        other => format!("{}: {other}", other.code()),
    };
    Failure { code, message }
}

fn no_library() -> Failure {
    Failure {
        code: 2,
        message: "no-library: no library yet; create one with `coverly library create`".into(),
    }
}

fn open(dir: &Path) -> Result<(LibraryDb, Library), Failure> {
    let db = LibraryDb::open_existing(dir)
        .map_err(crate::library::library_failure)?
        .ok_or_else(no_library)?;
    let lib = db
        .library()
        .map_err(crate::library::library_failure)?
        .ok_or_else(no_library)?;
    Ok((db, lib))
}

fn collection(db: &LibraryDb, name: &str) -> Result<Collection, Failure> {
    db.collection_by_name(name).map_err(failure)
}

/// A collection's name as the CLI prints it.
pub(crate) fn display_name(c: &Collection) -> String {
    match c.system_key {
        Some(SystemKey::Favorites) => "Favorites".into(),
        Some(SystemKey::Hidden) => "Hidden".into(),
        None => c.name.clone(),
    }
}

pub(crate) fn layout_of(lib: &Library) -> Profile {
    let cli = crate::settings::load_cli_settings();
    all_profiles(&cli.custom)
        .into_iter()
        .map(|(p, _)| p)
        .find(|p| p.id == lib.layout)
        .or_else(|| {
            builtin_profiles()
                .into_iter()
                .find(|p| p.id == "coverly-library")
        })
        .expect("the library layout is built in")
}

/// Everything evaluation needs, read once.
struct Eval {
    roots: Vec<RootStatus>,
    facts: BTreeMap<String, GameFacts>,
    art: HashMap<String, ArtFacts>,
}

impl Eval {
    fn load(db: &LibraryDb, lib: &Library, colls: &[&Collection]) -> Result<Eval, Failure> {
        let roots = db
            .roots(&OsVolumeResolver)
            .map_err(crate::library::library_failure)?;
        let rules: Vec<Rule> = colls
            .iter()
            .filter_map(|c| c.rule_json.as_deref())
            .filter_map(|r| Rule::parse(r).ok())
            .collect();
        let facts = if rules.iter().any(Rule::uses_facts) {
            db.game_facts(&ResolvePrefs::default())
                .map_err(crate::library::library_failure)?
        } else {
            BTreeMap::new()
        };
        let art = if rules.iter().any(Rule::uses_art) {
            disk_art(db, &roots, &layout_of(lib), &SystemDb::builtin()).map_err(failure)?
        } else {
            HashMap::new()
        };
        Ok(Eval { roots, facts, art })
    }

    fn members(
        &self,
        db: &LibraryDb,
        c: &Collection,
        include_hidden: bool,
    ) -> Result<Membership, Failure> {
        let lookup = |g: &str| self.art.get(g).cloned();
        let ctx = EvalCtx {
            roots: &self.roots,
            facts: &self.facts,
            art: &lookup,
            include_hidden,
        };
        members_of(db, c, &ctx).map_err(failure)
    }
}

pub(crate) fn run(dir: &Path, cmd: &CollectionCommand) -> Result<(), Failure> {
    match cmd {
        CollectionCommand::List(a) => list(dir, a),
        CollectionCommand::Show(a) => show(dir, a),
        CollectionCommand::Create(a) => create(dir, a),
        CollectionCommand::Add(a) => members(dir, a, true),
        CollectionCommand::Remove(a) => members(dir, a, false),
        CollectionCommand::Rename(a) => rename(dir, a),
        CollectionCommand::Delete(a) => delete(dir, a),
        CollectionCommand::Undo(a) => undo(dir, a),
        CollectionCommand::Export(a) => export(dir, a),
        CollectionCommand::Import(a) => import(dir, a),
    }
}

fn kind_text(c: &Collection) -> &'static str {
    match c.kind {
        CollectionKind::Manual => "manual",
        CollectionKind::Smart => "smart",
        CollectionKind::System => "system",
    }
}

fn list(dir: &Path, args: &ListArgs) -> Result<(), Failure> {
    let (db, lib) = open(dir)?;
    let all = db.collections().map_err(failure)?;
    let refs: Vec<&Collection> = all.iter().collect();
    let eval = Eval::load(&db, &lib, &refs)?;
    let mut rows = Vec::new();
    for c in &all {
        let m = eval.members(&db, c, args.include_hidden)?;
        rows.push((c, m));
    }
    if args.json {
        let v: Vec<serde_json::Value> = rows
            .iter()
            .map(|(c, m)| {
                serde_json::json!({
                    "id": c.id,
                    "name": c.name,
                    "kind": c.kind,
                    "system_key": c.system_key,
                    "icon": c.icon,
                    "color": c.color,
                    "pinned": c.pinned,
                    "sort": c.sort,
                    "rule": c.rule_json.as_deref().and_then(|r| serde_json::from_str::<serde_json::Value>(r).ok()),
                    "games": m.members.len(),
                    "unknown": m.unknown.len(),
                })
            })
            .collect();
        let text = serde_json::to_string_pretty(&v).map_err(|e| Failure {
            code: 1,
            message: e.to_string(),
        })?;
        return print_stdout(&format!("{text}\n"));
    }
    let mut out = String::new();
    for (c, m) in &rows {
        let mut line = format!(
            "{}  {}  {}",
            display_name(c),
            kind_text(c),
            games_text(m.members.len())
        );
        if !m.unknown.is_empty() {
            let _ = write!(
                line,
                "  (art: {} unknown, drive not connected)",
                m.unknown.len()
            );
        }
        if c.pinned {
            line.push_str("  pinned");
        }
        let _ = writeln!(out, "{line}  [{}]", c.id);
    }
    print_stdout(&out)
}

fn show(dir: &Path, args: &ShowArgs) -> Result<(), Failure> {
    let (db, lib) = open(dir)?;
    let c = collection(&db, &args.collection)?;
    let eval = Eval::load(&db, &lib, &[&c])?;
    let m = eval.members(&db, &c, args.include_hidden)?;
    let games = db.game_listings().map_err(failure)?;
    let by_id: HashMap<&str, _> = games.iter().map(|g| (g.id.as_str(), g)).collect();
    let label = |root_id: &str| {
        eval.roots
            .iter()
            .find(|r| r.id == root_id)
            .map(location_label)
            .unwrap_or_else(|| root_id.to_string())
    };
    if args.json {
        let list: Vec<serde_json::Value> = m
            .members
            .iter()
            .filter_map(|id| by_id.get(id.as_str()))
            .map(|g| {
                serde_json::json!({
                    "game_id": g.id,
                    "title": g.title,
                    "system": g.system_id,
                    "location": g.root_id,
                    "path": g.rel_path,
                })
            })
            .collect();
        let v = serde_json::json!({
            "id": c.id,
            "name": c.name,
            "kind": c.kind,
            "system_key": c.system_key,
            "sort": c.sort,
            "games": list,
            "unknown": m.unknown,
        });
        let text = serde_json::to_string_pretty(&v).map_err(|e| Failure {
            code: 1,
            message: e.to_string(),
        })?;
        return print_stdout(&format!("{text}\n"));
    }
    let mut out = format!(
        "{}  ({}, {})  [{}]\n",
        display_name(&c),
        kind_text(&c),
        games_text(m.members.len()),
        c.id
    );
    for id in &m.members {
        if let Some(g) = by_id.get(id.as_str()) {
            let _ = writeln!(
                out,
                "{}  {}  {}  {}",
                g.title,
                g.system_id,
                label(&g.root_id),
                g.id
            );
        }
    }
    if !m.unknown.is_empty() {
        let _ = writeln!(
            out,
            "{} more games could not be checked: their drive is not connected",
            m.unknown.len()
        );
    }
    print_stdout(&out)
}

fn create(dir: &Path, args: &CreateArgs) -> Result<(), Failure> {
    let (mut db, _) = open(dir)?;
    let rule = match (&args.rule, &args.rule_file) {
        (Some(r), _) => Some(r.clone()),
        (None, Some(f)) => Some(std::fs::read_to_string(f).map_err(|e| Failure {
            code: 2,
            message: format!("cannot read {}: {e}", f.display()),
        })?),
        _ => None,
    };
    let kind = if rule.is_some() {
        CollectionKind::Smart
    } else {
        CollectionKind::Manual
    };
    let (c, _) = db
        .create_collection(
            NewCollection {
                name: args.name.clone(),
                kind: Some(kind),
                rule_json: rule,
                icon: args.icon.clone(),
                color: args.color.clone(),
                games: Vec::new(),
            },
            now_unix(),
        )
        .map_err(failure)?;
    print_stdout(&format!(
        "created {} ({}, {})\n",
        c.name,
        kind_text(&c),
        c.id
    ))
}

/// The game ids a selector names; unknown ones refused.
fn select_ids(db: &LibraryDb, s: &GamesSelect) -> Result<Vec<String>, Failure> {
    if !s.game.is_empty() {
        return Ok(s.game.clone());
    }
    let Some(location) = &s.location else {
        return Err(Failure::usage("give --game, or --location with --path"));
    };
    let map = db.game_ids_by_path(location).map_err(failure)?;
    s.path
        .iter()
        .map(|p| {
            map.get(p.trim_start_matches("./"))
                .map(|(id, _)| id.clone())
                .ok_or_else(|| Failure {
                    code: 2,
                    message: format!("unknown-game: no game at {p} in location {location}"),
                })
        })
        .collect()
}

fn members(dir: &Path, args: &MembersArgs, add: bool) -> Result<(), Failure> {
    let (mut db, _) = open(dir)?;
    let c = collection(&db, &args.collection)?;
    let ids = select_ids(&db, &args.select)?;
    db.check_games_online(&ids, &OsVolumeResolver)
        .map_err(failure)?;
    let now = now_unix();
    let undo = if add {
        db.add_members(&c.id, &ids, now)
    } else {
        db.remove_members(&c.id, &ids, now)
    }
    .map_err(failure)?;
    let verb = if add { "added" } else { "removed" };
    let prep = if add { "to" } else { "from" };
    print_stdout(&format!(
        "{verb} {} {prep} {}; undo id {undo} (`coverly library collection undo {undo}`)\n",
        games_text(ids.len()),
        display_name(&c)
    ))
}

/// «1 game», «3 games».
fn games_text(n: usize) -> String {
    if n == 1 {
        "1 game".to_owned()
    } else {
        format!("{n} games")
    }
}

fn rename(dir: &Path, args: &RenameArgs) -> Result<(), Failure> {
    let (mut db, _) = open(dir)?;
    let c = collection(&db, &args.collection)?;
    let (c, _) = db
        .update_collection(
            &c.id,
            CollectionPatch {
                name: Some(args.new_name.clone()),
                ..CollectionPatch::default()
            },
            now_unix(),
        )
        .map_err(failure)?;
    print_stdout(&format!("renamed to {}\n", c.name))
}

fn delete(dir: &Path, args: &DeleteArgs) -> Result<(), Failure> {
    use std::io::{BufRead as _, IsTerminal as _, Write as _};
    let (mut db, _) = open(dir)?;
    let c = collection(&db, &args.collection)?;
    if c.kind == CollectionKind::System {
        return Err(failure(CollectionError::SystemCollection));
    }
    let stdin = std::io::stdin();
    if !args.yes && !stdin.is_terminal() {
        return Err(Failure::usage(
            "delete asks before deleting; pass --yes to delete without a terminal",
        ));
    }
    if !args.yes {
        eprint!(
            "Delete the collection {}? Its games stay in the library. [y/N] ",
            display_name(&c)
        );
        let _ = std::io::stderr().flush();
        let mut answer = String::new();
        stdin.lock().read_line(&mut answer).map_err(|e| Failure {
            code: 1,
            message: e.to_string(),
        })?;
        if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            return print_stdout("nothing was deleted\n");
        }
    }
    let undo = db.delete_collection(&c.id, now_unix()).map_err(failure)?;
    print_stdout(&format!(
        "deleted {}; undo id {undo} (`coverly library collection undo {undo}`)\n",
        display_name(&c)
    ))
}

fn undo(dir: &Path, args: &UndoArgs) -> Result<(), Failure> {
    let (mut db, _) = open(dir)?;
    let touched = db.undo_collection(args.id).map_err(failure)?;
    let name = touched
        .as_deref()
        .and_then(|id| db.collection(id).ok())
        .map(|c| display_name(&c));
    match name {
        Some(n) => print_stdout(&format!("undone: {n} is back as it was\n")),
        None => print_stdout("undone\n"),
    }
}

/// Folders an export may not write into: every location (now and last
/// seen) and the app's folders.
fn export_forbidden(dir: &Path, roots: &[RootStatus]) -> (ForbiddenDirs, Vec<PathBuf>) {
    let mut app = vec![dir.to_path_buf()];
    if let Some(d) = AppDirs::resolve(None, None) {
        app.push(d.cache);
        app.push(d.data);
    }
    let mut locations: Vec<PathBuf> = Vec::new();
    for r in roots {
        if let Some(p) = &r.path {
            locations.push(p.clone());
        }
        locations.push(r.last_path.clone());
    }
    (ForbiddenDirs { home: None, app }, locations)
}

fn esde_profile() -> Profile {
    builtin_profiles()
        .into_iter()
        .find(|p| p.id == "esde")
        .expect("esde is built in")
}

fn export(dir: &Path, args: &ExportArgs) -> Result<(), Failure> {
    let (db, lib) = open(dir)?;
    let colls: Vec<Collection> = args
        .collections
        .iter()
        .map(|n| collection(&db, n))
        .collect::<Result<_, _>>()?;
    let refs: Vec<&Collection> = colls.iter().collect();
    let eval = Eval::load(&db, &lib, &refs)?;
    let systems = SystemDb::builtin();
    let (forbidden, locations) = export_forbidden(dir, &eval.roots);
    let mut items = Vec::new();
    for c in &colls {
        // Hidden is a view filter, not a membership change: an export (the
        // JSON one is the backup) keeps hidden members.
        let m = eval.members(&db, c, true)?;
        let games = db
            .export_games(&m.members, &eval.roots, &systems)
            .map_err(failure)?;
        items.push((c.clone(), display_name(c), games));
    }
    if colls.len() > 1 && !args.out.is_dir() && !matches!(args.format, ExportFormatArg::Json) {
        return Err(Failure::usage(
            "several collections need --out to be a folder",
        ));
    }
    let cli = crate::settings::load_cli_settings();
    let overrides = cli
        .settings
        .organize
        .folder_names
        .get("esde")
        .cloned()
        .unwrap_or_default();
    let esde = esde_profile();
    let tag_names = db.tag_name_map().map_err(failure)?;
    let report = export_files(
        &items,
        &ExportTarget {
            format: match args.format {
                ExportFormatArg::Json => ExportFormat::Json,
                ExportFormatArg::Esde => ExportFormat::Esde,
                ExportFormatArg::Retroarch => ExportFormat::Retroarch,
            },
            dest: &args.out,
            rom_path: args.rom_path.as_deref(),
            library: (&lib.id, &lib.name),
            tag_names: &tag_names,
            esde_overrides: &overrides,
            esde: &esde,
            systems: &systems,
            forbidden: &forbidden,
            locations: &locations,
            now: now_unix(),
            overwrite: args.force,
        },
    )
    .map_err(failure)?;
    let mut out = String::new();
    for w in &report.files {
        let _ = writeln!(out, "wrote {}", w.display());
    }
    if report.renamed > 0 {
        let _ = writeln!(
            out,
            "{} already there and kept; the export took a numbered name (--force replaces)",
            if report.renamed == 1 {
                "1 file was".to_string()
            } else {
                format!("{} files were", report.renamed)
            }
        );
    }
    let _ = writeln!(out, "{} exported", games_text(report.games));
    if report.skipped_offline > 0 {
        let _ = writeln!(
            out,
            "{} left out because their drive is not connected",
            report.skipped_offline
        );
    }
    if report.skipped_no_folder > 0 {
        let _ = writeln!(
            out,
            "{} left out because ES-DE has no folder for their system",
            report.skipped_no_folder
        );
    }
    if report.skipped_bad_path > 0 {
        let _ = writeln!(
            out,
            "{} left out because their path has a control character such as a line break",
            report.skipped_bad_path
        );
    }
    print_stdout(&out)
}

fn import_format(f: ImportFormatArg) -> ImportFormat {
    match f {
        ImportFormatArg::Json => ImportFormat::Json,
        ImportFormatArg::Esde => ImportFormat::Esde,
        ImportFormatArg::Retroarch => ImportFormat::Retroarch,
        ImportFormatArg::RetroarchFavorites => ImportFormat::RetroarchFavorites,
        ImportFormatArg::EsdeFavorites => ImportFormat::EsdeFavorites,
    }
}

fn method_text(m: Option<MatchMethod>) -> &'static str {
    match m {
        Some(MatchMethod::Id) => "by id",
        Some(MatchMethod::Hash) => "by content",
        Some(MatchMethod::Path) => "by path",
        Some(MatchMethod::Name) => "by name: check it",
        None => "not found",
    }
}

fn import(dir: &Path, args: &ImportArgs) -> Result<(), Failure> {
    let (mut db, _) = open(dir)?;
    let systems = SystemDb::builtin();
    let lists = read_import(
        &args.file,
        import_format(args.format),
        &systems,
        &esde_profile(),
    )
    .map_err(failure)?;
    let roots = db
        .roots(&OsVolumeResolver)
        .map_err(crate::library::library_failure)?;
    let into = match &args.into {
        Some(n) => {
            let c = collection(&db, n)?;
            if !c.has_members() {
                return Err(failure(CollectionError::NotManual));
            }
            Some(c)
        }
        None => None,
    };
    struct Planned {
        target: String,
        final_name: Option<String>,
        matched: Vec<MatchedItem>,
        kind: CollectionKind,
        rule_json: Option<String>,
        tag_names: std::collections::BTreeMap<String, String>,
        system_key: Option<SystemKey>,
        skipped: usize,
    }
    let mut plans: Vec<Planned> = Vec::new();
    let mut taken: Vec<String> = Vec::new();
    for list in &lists {
        let matched = db
            .match_items(&list.items, &roots, &systems)
            .map_err(failure)?;
        let (target, final_name) = match (&into, list.system_key) {
            (Some(c), _) => (display_name(c), None),
            (None, Some(SystemKey::Favorites)) => ("Favorites".to_string(), None),
            (None, Some(SystemKey::Hidden)) => ("Hidden".to_string(), None),
            (None, None) => {
                let mut name = db.free_name(&list.name).map_err(failure)?;
                // Two lists of one file with the same name.
                let mut n = 2;
                while taken
                    .iter()
                    .any(|t| t.to_lowercase() == name.to_lowercase())
                {
                    name = format!("{} ({n})", list.name);
                    n += 1;
                }
                taken.push(name.clone());
                (name.clone(), Some(name))
            }
        };
        plans.push(Planned {
            target,
            final_name,
            matched,
            kind: list.kind,
            rule_json: list.rule_json.clone(),
            tag_names: list.tag_names.clone(),
            system_key: list.system_key,
            skipped: list.skipped,
        });
    }
    let applies = |m: &MatchedItem| -> bool {
        m.game_id.is_some()
            && (m.ticked || (args.include_name_matches && m.method == Some(MatchMethod::Name)))
    };
    if args.json && !args.apply {
        let v: Vec<serde_json::Value> = plans
            .iter()
            .zip(&lists)
            .map(|(p, l)| {
                serde_json::json!({
                    "name": l.name,
                    "target": p.target,
                    "final_name": p.final_name,
                    "renamed": p.final_name.as_deref().is_some_and(|f| f != l.name),
                    "skipped": p.skipped,
                    "items": p.matched.iter().map(|m| serde_json::json!({
                        "label": m.item.label,
                        "path": m.item.path,
                        "game_id": m.game_id,
                        "method": m.method,
                        "ticked": m.ticked,
                        "title": m.title,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        let text = serde_json::to_string_pretty(&v).map_err(|e| Failure {
            code: 1,
            message: e.to_string(),
        })?;
        return print_stdout(&format!("{text}\n"));
    }
    let mut out = String::new();
    for (p, l) in plans.iter().zip(&lists) {
        let found = p.matched.iter().filter(|m| m.game_id.is_some()).count();
        let _ = writeln!(
            out,
            "{} → {}: {found} found, {} not found",
            if l.name.is_empty() {
                "favorites"
            } else {
                l.name.as_str()
            },
            p.target,
            p.matched.len() - found
        );
        if let Some(f) = &p.final_name {
            if f != &l.name {
                let _ = writeln!(out, "  will be imported as «{f}» because that name exists");
            }
        }
        for m in &p.matched {
            let mark = if applies(m) { "+" } else { " " };
            let title = m.title.clone().unwrap_or_else(|| m.item.label.clone());
            let _ = writeln!(out, "  {mark} {title}  ({})", method_text(m.method));
        }
        if p.skipped > 0 {
            let _ = writeln!(out, "  {} entries could not be read", p.skipped);
        }
    }
    if !args.apply {
        out.push_str("dry run: nothing was written; add --apply to import\n");
        return print_stdout(&out);
    }
    let now = now_unix();
    let online = |db: &LibraryDb, ids: &[String]| -> (Vec<String>, usize) {
        let mut keep = Vec::new();
        let mut off = 0;
        for id in ids {
            match db.check_games_online(
                std::slice::from_ref(id),
                &OsVolumeResolver as &dyn VolumeResolver,
            ) {
                Ok(()) => keep.push(id.clone()),
                Err(_) => off += 1,
            }
        }
        (keep, off)
    };
    for p in &plans {
        let ids: Vec<String> = p
            .matched
            .iter()
            .filter(|m| applies(m))
            .filter_map(|m| m.game_id.clone())
            .collect();
        let (ids, off) = online(&db, &ids);
        let target_id = match (&into, p.system_key) {
            (Some(c), _) => c.id.clone(),
            (None, Some(k)) => db.system_collection(k).map_err(failure)?.id,
            (None, None) => {
                let smart = p.kind == CollectionKind::Smart && p.rule_json.is_some();
                let rule_json = match (&p.rule_json, smart) {
                    (Some(r), true) => Some(
                        db.localize_rule_tags(r, &p.tag_names, now)
                            .map_err(failure)?,
                    ),
                    _ => None,
                };
                let (c, _) = db
                    .create_collection(
                        NewCollection {
                            name: p.final_name.clone().unwrap_or_default(),
                            kind: Some(if smart {
                                CollectionKind::Smart
                            } else {
                                CollectionKind::Manual
                            }),
                            rule_json,
                            ..NewCollection::default()
                        },
                        now,
                    )
                    .map_err(failure)?;
                c.id
            }
        };
        let c = db.collection(&target_id).map_err(failure)?;
        if c.has_members() && !ids.is_empty() {
            db.add_members(&target_id, &ids, now).map_err(failure)?;
        }
        if c.has_members() {
            let _ = writeln!(
                out,
                "imported {} into {}",
                games_text(ids.len()),
                display_name(&c)
            );
        } else {
            // A smart list brings its rule; its games follow the rule.
            let _ = writeln!(out, "imported the rule of {}", display_name(&c));
        }
        if off > 0 {
            let _ = writeln!(out, "  {off} left out because their drive is not connected");
        }
    }
    print_stdout(&out)
}
