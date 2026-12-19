//! `coverly library game`: one game's sheet (tanda B spec §7.5). `show`
//! prints every field with where it came from, `edit` sets or reverts the
//! person's own value, `ids` the external ids, and `refresh` gathers from
//! local data (`--offline`) or the sources. Edits on a location whose drive
//! is not connected are refused (exit 2, `location-offline`).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use coverly_core::cache::{Cache, CACHE_FILE};
use coverly_core::credentials::DevCredentials;
use coverly_core::identify::dat::DATABASE_BASE;
use coverly_core::identify::hash::{hash_rom, HashOutcome};
use coverly_core::identify::names::parse_name;
use coverly_core::library::{LibraryDb, RootState, RootStatus};
use coverly_core::metadata::gather::{
    gather_offline, gather_online, store_gathered, GameKeys, GatherEnv,
};
use coverly_core::metadata::igdb::IgdbSource;
use coverly_core::metadata::sheet::{sheet_data, SheetData};
use coverly_core::metadata::{
    validate, FieldId, FieldValue, GameIdKind, GameRow, PartialDate, ResolvePrefs,
};
use coverly_core::net::{PoliteHttp, UreqHttp};
use coverly_core::paths::AppDirs;
use coverly_core::sources::embedded::console_on_disk;
use coverly_core::sources::screenscraper::{ScreenScraperSource, SsConfig};
use coverly_core::systems::SystemDb;
use coverly_core::volumes::OsVolumeResolver;

use crate::keys::{cli_store, resolve_keys, KeyPlan};
use crate::{print_stdout, Failure};

#[derive(Debug, Subcommand)]
pub(crate) enum GameCommand {
    /// Print a game's sheet: each field with its source, the external ids
    /// and the images the library keeps.
    Show(ShowArgs),
    /// Set a field to your own value, clear it, or go back to the sources.
    Edit(EditArgs),
    /// Set or revert external ids (ScreenScraper, SteamGridDB, IGDB,
    /// Wikidata, Steam, RetroAchievements, Store).
    Ids(IdsArgs),
    /// Gather the sheet again: local data only with --offline, else the
    /// sources that are on.
    Refresh(RefreshArgs),
}

/// Which game: its id, or its location and path.
#[derive(Debug, Args)]
#[group(required = true, multiple = true)]
pub(crate) struct GameSelect {
    /// The game id (see `coverly library game show --location … --path …`).
    #[arg(long, value_name = "GAME_ID", conflicts_with_all = ["location", "path"])]
    game: Option<String>,
    /// The location id (see `coverly library list`), with --path.
    #[arg(long, value_name = "LOCATION_ID", requires = "path")]
    location: Option<String>,
    /// The game's primary file relative to its location, with --location.
    #[arg(long, value_name = "REL_PATH", requires = "location")]
    path: Option<String>,
}

#[derive(Debug, Args)]
pub(crate) struct ShowArgs {
    #[command(flatten)]
    select: GameSelect,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
#[group(id = "change", required = true, multiple = false, args = ["value", "json_value", "clear", "revert"])]
pub(crate) struct EditArgs {
    #[command(flatten)]
    select: GameSelect,
    /// The field: title, sort-title, description, developer, publisher,
    /// release-date, genres, players, rating, age-rating, series, region,
    /// language.
    #[arg(long)]
    field: String,
    /// A language (description), region (release-date) or organisation
    /// (age-rating).
    #[arg(long, default_value = "")]
    qualifier: String,
    /// The value as text: lists split on commas, dates as YYYY[-MM[-DD]],
    /// players as N or N-M, a rating 0–100.
    #[arg(long)]
    value: Option<String>,
    /// The value as JSON (`{"kind":"list","items":["…"]}`).
    #[arg(long)]
    json_value: Option<String>,
    /// Empty by choice (the sources' value is hidden).
    #[arg(long)]
    clear: bool,
    /// Back to the sources' value.
    #[arg(long)]
    revert: bool,
}

#[derive(Debug, Args)]
pub(crate) struct IdsArgs {
    #[command(flatten)]
    select: GameSelect,
    /// KIND=VALUE (repeatable); an empty VALUE means «no id» (not for
    /// steamgriddb: revert it instead).
    #[arg(long = "set", value_name = "KIND=VALUE")]
    set: Vec<String>,
    /// Back to the sources' id of KIND (repeatable).
    #[arg(long = "revert", value_name = "KIND")]
    revert: Vec<String>,
}

#[derive(Debug, Args)]
pub(crate) struct RefreshArgs {
    #[command(flatten)]
    select: GameSelect,
    /// Local data only: no request.
    #[arg(long)]
    offline: bool,
    /// The cache folder (default: the app's).
    #[arg(long, value_name = "DIR")]
    cache_dir: Option<PathBuf>,
}

fn fail(message: impl Into<String>) -> Failure {
    Failure {
        code: 1,
        message: message.into(),
    }
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

pub(crate) fn run(dir: &Path, cmd: &GameCommand) -> Result<(), Failure> {
    match cmd {
        GameCommand::Show(a) => show(dir, a),
        GameCommand::Edit(a) => edit(dir, a),
        GameCommand::Ids(a) => ids(dir, a),
        GameCommand::Refresh(a) => refresh(dir, a),
    }
}

/// The library, the game and its location's state now.
fn open_game(dir: &Path, select: &GameSelect) -> Result<(LibraryDb, GameRow, RootStatus), Failure> {
    let mut db = super::library::open_db(dir)?;
    let roots = db
        .refresh_roots(&OsVolumeResolver)
        .map_err(super::library::library_failure)?;
    let game = match (&select.game, &select.location, &select.path) {
        (Some(id), _, _) => db.game(id),
        (None, Some(location), Some(path)) => db.game_by_location_path(location, path),
        _ => return Err(Failure::usage("give --game, or --location with --path")),
    }
    .map_err(super::library::library_failure)?
    .ok_or_else(|| fail("no such game in the library"))?;
    let root = roots
        .into_iter()
        .find(|r| r.id == game.root_id)
        .ok_or_else(|| fail("the game's location is not in the library"))?;
    Ok((db, game, root))
}

/// Refused unless the game's location is connected (exit 2).
fn require_online(root: &RootStatus) -> Result<(), Failure> {
    if root.state == RootState::Online {
        return Ok(());
    }
    let label = root
        .label
        .clone()
        .unwrap_or_else(|| root.last_path.display().to_string());
    Err(Failure {
        code: 2,
        message: format!("location-offline: {label} is not connected; connect it and try again"),
    })
}

fn source_name(id: &str) -> &'static str {
    match id {
        "gametdb" => "GameTDB",
        "libretro" => "libretro",
        "nointro" => "No-Intro",
        "titledb" => "titledb",
        "screenscraper" => "ScreenScraper",
        "igdb" => "IGDB",
        "scan" => "file name",
        "user" => "edited",
        _ => "source",
    }
}

fn value_text(v: &FieldValue) -> String {
    match v {
        FieldValue::Text { text } => text.clone(),
        FieldValue::List { items } => items.join(", "),
        FieldValue::Date { date } => date.to_string(),
        FieldValue::Players { min, max } if min == max => min.to_string(),
        FieldValue::Players { min, max } => format!("{min}-{max}"),
        FieldValue::Score { score } => format!("{score}/100"),
        FieldValue::Series { name, number } => match number {
            Some(n) => format!("{name} #{n}"),
            None => name.clone(),
        },
    }
}

fn render(game: &GameRow, root: &RootStatus, data: &SheetData) -> String {
    let mut out = format!("{}  ({})\n", game.title, game.id);
    let _ = writeln!(
        out,
        "location: {} ({})",
        root.label.clone().unwrap_or_else(|| root.id.clone()),
        if root.state == RootState::Online {
            "connected"
        } else {
            "not connected: read-only"
        }
    );
    for f in &data.fields {
        let Some(origin) = f.origin else { continue };
        let name = if f.qualifier.is_empty() {
            f.field.as_str().to_string()
        } else {
            format!("{} ({})", f.field.as_str(), f.qualifier)
        };
        let value = f
            .value
            .as_ref()
            .map_or_else(|| "(empty)".to_string(), value_text);
        let _ = writeln!(out, "{name}: {value}  [{}]", source_name(origin.as_str()));
    }
    let ids: Vec<String> = data
        .ext_ids
        .iter()
        .filter_map(|e| {
            let v = e.value.as_deref()?;
            let mark = if e.edited { " (edited)" } else { "" };
            Some(format!("{}={v}{mark}", e.kind.as_str()))
        })
        .collect();
    if !ids.is_empty() {
        let _ = writeln!(out, "ids: {}", ids.join(" "));
    }
    for k in &data.kept_art {
        let kept = if k.stored { "kept" } else { "not kept" };
        let _ = writeln!(out, "art {}: {} ({kept})", k.slot.key(), k.source);
    }
    out
}

fn sheet_json(game: &GameRow, root: &RootStatus, data: &SheetData) -> serde_json::Value {
    let online = root.state == RootState::Online;
    let mut v = serde_json::json!({
        "game_id": game.id,
        "title": game.title,
        "editable": online,
        "fields": data.fields,
        "ext_ids": data.ext_ids,
        "gathered_at": data.gathered_at,
        "refreshed_at": data.refreshed_at,
        "notes": data.notes,
        "kept_art": data.kept_art,
    });
    if !online {
        v["readonly_reason"] = serde_json::json!("offline");
    }
    v
}

fn show(dir: &Path, args: &ShowArgs) -> Result<(), Failure> {
    let (db, game, root) = open_game(dir, &args.select)?;
    let data = sheet_data(&db, &game.id, &[], &ResolvePrefs::default())
        .map_err(super::library::library_failure)?;
    if args.json {
        let text = serde_json::to_string_pretty(&sheet_json(&game, &root, &data))
            .map_err(|e| fail(e.to_string()))?;
        return print_stdout(&format!("{text}\n"));
    }
    print_stdout(&render(&game, &root, &data))
}

/// A value typed as text: the first reading the field accepts (text,
/// comma list, date, players, rating, series).
pub(crate) fn value_from_text(field: FieldId, q: &str, raw: &str) -> Option<FieldValue> {
    let mut tries = vec![
        FieldValue::Text {
            text: raw.to_string(),
        },
        FieldValue::List {
            items: raw.split(',').map(|s| s.trim().to_string()).collect(),
        },
    ];
    if let Some(date) = PartialDate::parse(raw.trim()) {
        tries.push(FieldValue::Date { date });
    }
    let players = match raw.trim().split_once('-') {
        Some((a, b)) => a.trim().parse().ok().zip(b.trim().parse().ok()),
        None => raw.trim().parse().ok().map(|n| (n, n)),
    };
    if let Some((min, max)) = players {
        tries.push(FieldValue::Players { min, max });
    }
    if let Ok(score) = raw.trim().parse() {
        tries.push(FieldValue::Score { score });
    }
    tries.push(FieldValue::Series {
        name: raw.to_string(),
        number: None,
    });
    tries.into_iter().find_map(|v| validate(field, q, v).ok())
}

fn edit(dir: &Path, args: &EditArgs) -> Result<(), Failure> {
    let field = FieldId::parse(&args.field)
        .ok_or_else(|| Failure::usage(format!("bad-field: no field {}", args.field)))?;
    let (mut db, game, root) = open_game(dir, &args.select)?;
    require_online(&root)?;
    let bad = || {
        Failure::usage(format!(
            "bad-field: {} does not take that value",
            args.field
        ))
    };
    let now = now_unix();
    if args.revert {
        db.revert_user_field(&game.id, field, &args.qualifier)
            .map_err(super::library::library_failure)?;
    } else {
        let value = if args.clear {
            None
        } else if let Some(raw) = &args.value {
            Some(value_from_text(field, &args.qualifier, raw).ok_or_else(bad)?)
        } else if let Some(json) = &args.json_value {
            let v: FieldValue = serde_json::from_str(json).map_err(|_| bad())?;
            Some(validate(field, &args.qualifier, v).map_err(|_| bad())?)
        } else {
            return Err(bad());
        };
        if value.is_none()
            && validate(
                field,
                &args.qualifier,
                FieldValue::Text { text: "x".into() },
            ) == Err(coverly_core::metadata::FieldError::BadQualifier)
        {
            return Err(bad());
        }
        db.set_user_field(&game.id, field, &args.qualifier, value, now)
            .map_err(super::library::library_failure)?;
    }
    let data = sheet_data(&db, &game.id, &[], &ResolvePrefs::default())
        .map_err(super::library::library_failure)?;
    print_stdout(&render(&game, &root, &data))
}

fn ids(dir: &Path, args: &IdsArgs) -> Result<(), Failure> {
    let (mut db, game, root) = open_game(dir, &args.select)?;
    if args.set.is_empty() && args.revert.is_empty() {
        let data = sheet_data(&db, &game.id, &[], &ResolvePrefs::default())
            .map_err(super::library::library_failure)?;
        return print_stdout(&render(&game, &root, &data));
    }
    require_online(&root)?;
    let kind = |raw: &str| {
        GameIdKind::parse(raw).ok_or_else(|| Failure::usage(format!("bad-ext-id: no kind {raw}")))
    };
    let now = now_unix();
    for pair in &args.set {
        let (k, v) = pair
            .split_once('=')
            .ok_or_else(|| Failure::usage("--set takes KIND=VALUE"))?;
        let k = kind(k)?;
        let value =
            match v.trim() {
                // SteamGridDB has no «do not guess»: use --revert instead.
                "" if k == GameIdKind::Steamgriddb => return Err(Failure::usage(
                    "bad-ext-id: steamgriddb takes an id; use --revert steamgriddb for automatic",
                )),
                "" => None,
                raw => Some(k.validate(raw).ok_or_else(|| {
                    Failure::usage(format!("bad-ext-id: {raw} is not a {} id", k.as_str()))
                })?),
            };
        db.set_user_ext_id(&game.id, k, value, now)
            .map_err(super::library::library_failure)?;
    }
    for raw in &args.revert {
        db.revert_user_ext_id(&game.id, kind(raw)?)
            .map_err(super::library::library_failure)?;
    }
    let data = sheet_data(&db, &game.id, &[], &ResolvePrefs::default())
        .map_err(super::library::library_failure)?;
    print_stdout(&render(&game, &root, &data))
}

/// The keys of a game from its file (header serial, CRC) and its row.
fn keys_of(game: &GameRow, root: &RootStatus, known: Vec<(GameIdKind, String)>) -> GameKeys {
    let file_name = game
        .rel_path
        .rsplit('/')
        .next()
        .unwrap_or(&game.rel_path)
        .to_string();
    let stem = file_name
        .rsplit_once('.')
        .map_or(file_name.as_str(), |(s, _)| s);
    let parsed = parse_name(stem, false);
    let mut keys = GameKeys {
        system_id: game.system_id.clone(),
        file_name: file_name.clone(),
        file_title: parsed.title,
        regions: parsed.regions,
        title_id: game.title_id.clone(),
        known_ids: known,
        ..GameKeys::default()
    };
    let Some(base) = root.path.as_deref() else {
        return keys;
    };
    let path = game
        .rel_path
        .split('/')
        .fold(base.to_path_buf(), |p, part| p.join(part));
    if !path.is_file() {
        return keys;
    }
    keys.size = std::fs::metadata(&path).map_or(0, |m| m.len());
    let systems = SystemDb::builtin();
    if let Some(system) = systems.get(&game.system_id) {
        let ext = file_name.rsplit_once('.').map_or("", |(_, e)| e);
        if let Ok(hash) = hash_rom(
            &path,
            ext,
            system.header,
            coverly_core::identify::IdentifyOptions::default().hash_max_bytes,
        ) {
            keys.crc32 = match &hash {
                HashOutcome::Content(h) => Some(
                    h.headerless
                        .as_ref()
                        .map_or(&h.full.crc32, |d| &d.crc32)
                        .clone(),
                ),
                HashOutcome::ZipEntry { crc32, .. } => Some(crc32.clone()),
                _ => None,
            };
            keys.hash = Some(hash);
        }
    }
    if let Some(console) = console_on_disk(&path) {
        keys.serials.extend(console.serial);
        if console.title_id.is_some() {
            keys.title_id = console.title_id;
        }
    }
    keys
}

fn refresh(dir: &Path, args: &RefreshArgs) -> Result<(), Failure> {
    let (mut db, game, root) = open_game(dir, &args.select)?;
    require_online(&root)?;
    let cache_dir = match &args.cache_dir {
        Some(d) => std::path::absolute(d)?,
        None => AppDirs::resolve(None, None)
            .map(|d| d.cache)
            .ok_or_else(|| fail("cannot find the app cache folder; pass --cache-dir"))?,
    };
    std::fs::create_dir_all(&cache_dir)?;
    let cache =
        Cache::open(&cache_dir.join(CACHE_FILE)).map_err(|e| fail(format!("cache: {e}")))?;
    let (known, blocked) = coverly_core::metadata::gather::known_ids(
        &db.ext_ids(&game.id)
            .map_err(super::library::library_failure)?,
    );
    let mut keys = keys_of(&game, &root, known);
    keys.blocked_ids = blocked;
    let systems = SystemDb::builtin();
    let now = now_unix();
    let gathered = if args.offline {
        gather_offline(&keys, &systems, &cache, None, now)
    } else {
        let cli = crate::settings::load_cli_settings();
        let net = coverly_core::net::NetConfig::default();
        let http = PoliteHttp::new(UreqHttp::new(&net), &net);
        let store = cli_store();
        let settings = &cli.settings;
        let dev = DevCredentials::from_build();
        let ss_on = settings.sources.metadata.screenscraper_text
            && settings
                .sources
                .order
                .iter()
                .any(|e| e.id == "screenscraper" && e.enabled)
            && dev.is_some();
        let plan = KeyPlan {
            steamgriddb: false,
            screenscraper: ss_on,
            igdb: settings.sources.metadata.igdb,
            default_endpoints: true,
        };
        let keys_found = resolve_keys(
            |name| std::env::var(name).ok(),
            store.as_deref(),
            plan,
            &mut |m| eprintln!("note: {m}"),
        );
        let screenscraper = match (dev, &keys_found.screenscraper_user) {
            (Some(dev), Some(_)) if ss_on => Some(ScreenScraperSource::new(
                &http,
                &cache,
                dev,
                keys_found.screenscraper_user.clone(),
                SsConfig::default(),
            )),
            _ => None,
        };
        let igdb = match (&keys_found.igdb, settings.sources.metadata.igdb) {
            (Some((id, secret)), true) => {
                Some(IgdbSource::new(&http, &cache, id.clone(), secret.clone()))
            }
            _ => None,
        };
        if igdb.is_none() {
            // Off or without keys: nothing of IGDB stays stored (B10).
            coverly_core::metadata::igdb::forget_cached(&cache);
        }
        let env = GatherEnv {
            http: &http,
            cache: &cache,
            systems: &systems,
            catalog: None,
            database_base: DATABASE_BASE,
            screenscraper: screenscraper.as_ref(),
            igdb: igdb.as_ref(),
            offline: false,
        };
        gather_online(&keys, &env, now)
    };
    store_gathered(&mut db, &game.id, &gathered, now, !args.offline)
        .map_err(super::library::library_failure)?;
    let data = sheet_data(&db, &game.id, &gathered.live, &ResolvePrefs::default())
        .map_err(super::library::library_failure)?;
    print_stdout(&render(&game, &root, &data))
}
