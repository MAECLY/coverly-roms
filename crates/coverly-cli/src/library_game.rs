//! `coverly library game`: one game's sheet (tanda B spec §7.5). `show`
//! prints every field with where it came from, `edit` sets or reverts the
//! person's own value, `ids` the external ids, and `refresh` gathers from
//! local data (`--offline`) or the sources. Edits on a location whose drive
//! is not connected are refused (exit 2, `location-offline`). Tanda C adds
//! `tag`, `state` and `variants`, and `show` prints a game's tags, variant
//! labels and player state with their sources.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use coverly_core::art::{resolve_art, ArtState};
use coverly_core::cache::{Cache, CACHE_FILE};
use coverly_core::credentials::DevCredentials;
use coverly_core::identify::dat::DATABASE_BASE;
use coverly_core::identify::hash::{hash_rom, HashOutcome};
use coverly_core::identify::names::parse_name;
use coverly_core::identify::title_ids::{read_title_ids, TitleIds};
use coverly_core::library::art_origins::{origin_of_file, ArtOrigin, FileOrigin};
use coverly_core::library::{LibraryDb, RootState, RootStatus};
use coverly_core::matching::region_codes;
use coverly_core::metadata::gametdb_store::{GametdbLists, GametdbStore, GAMETDB_FILE};
use coverly_core::metadata::gather::{
    add_cartridge_serial, gather_offline, gather_online, store_gathered, GameKeys, GatherEnv,
};
use coverly_core::metadata::igdb::IgdbSource;
use coverly_core::metadata::sheet::{sheet_data, SheetData};
use coverly_core::metadata::wikidata::{WikidataConfig, WikidataSource};
use coverly_core::metadata::x360db::X360dbSource;
use coverly_core::metadata::{
    validate, FieldId, FieldValue, GameIdKind, GameRow, PartialDate, ResolvePrefs,
};
use coverly_core::net::hosts::GAMETDB_BASE;
use coverly_core::net::hosts::X360DB_BASE;
use coverly_core::net::{PoliteHttp, UreqHttp};
use coverly_core::paths::AppDirs;
use coverly_core::profiles::{Media, Profile};
use coverly_core::scan::{scan_systems, ScanOptions};
use coverly_core::sources::embedded::console_on_disk;
use coverly_core::sources::screenscraper::{ScreenScraperSource, SsConfig};
use coverly_core::systems::SystemDb;
use coverly_core::volumes::OsVolumeResolver;

use coverly_core::library::play::time::{local_offset_secs, parse_date, parse_play_time};
use coverly_core::library::play::{player_fields, validate_play, PlayField, PlayStatus, PlayValue};
use coverly_core::library::variants::Variant;

use crate::keys::{cli_store, resolve_keys, KeyPlan};
use crate::library_play::{offset_of, play_failure, player_text, source_label, tag_failure};
use crate::{print_stdout, Failure};

#[derive(Debug, Subcommand)]
pub(crate) enum GameCommand {
    /// Print a game's sheet: each field with its source, the external ids
    /// and the images the library keeps.
    Show(SheetArgs),
    /// Set a field to your own value, clear it, or go back to the sources.
    Edit(EditArgs),
    /// Set or revert external ids (ScreenScraper, SteamGridDB, IGDB,
    /// Wikidata, Steam, RetroAchievements, Store).
    Ids(IdsArgs),
    /// Gather the sheet again: local data only with --offline, else the
    /// sources that are on.
    Refresh(RefreshArgs),
    /// Add or remove free tags (new names make new tags).
    Tag(TagArgs),
    /// Your player state: status, rating, notes, play time, last played.
    State(StateArgs),
    /// Correct the variant labels (beta, demo, prototype, translation,
    /// hack, unlicensed, not-game), or go back to the sources.
    Variants(VariantsArgs),
    /// The game's RetroAchievements: what the library knows, or ask again
    /// with --refresh (needs an account and the game's location).
    Achievements(AchievementsArgs),
    /// The game's last integrity check against the DAT (no file is read;
    /// `coverly library check --game ID` checks again).
    Integrity(ShowArgs),
}

#[derive(Debug, Args)]
pub(crate) struct AchievementsArgs {
    #[command(flatten)]
    select: GameSelect,
    /// Ask RetroAchievements again: the hash when missing, the game, your
    /// progress.
    #[arg(long)]
    refresh: bool,
    /// Print JSON.
    #[arg(long)]
    json: bool,
    /// The cache folder (default: the app's).
    #[arg(long, value_name = "DIR")]
    cache_dir: Option<PathBuf>,
    #[arg(long, hide = true)]
    ra_url: Option<String>,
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
pub(crate) struct SheetArgs {
    #[command(flatten)]
    show: ShowArgs,
    /// The cache folder (default: the app's).
    #[arg(long, value_name = "DIR")]
    cache_dir: Option<PathBuf>,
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
pub(crate) struct TagArgs {
    #[command(flatten)]
    select: GameSelect,
    /// A tag name to add (repeatable); a new name makes a new tag.
    #[arg(long = "add", value_name = "NAME")]
    add: Vec<String>,
    /// A tag name to remove (repeatable).
    #[arg(long = "remove", value_name = "NAME")]
    remove: Vec<String>,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
pub(crate) struct StateArgs {
    #[command(flatten)]
    select: GameSelect,
    /// not-played, played or completed.
    #[arg(long, value_name = "STATUS")]
    status: Option<String>,
    /// 1 to 5 stars.
    #[arg(long, value_name = "1-5")]
    rating: Option<i64>,
    /// Your notes (up to 4 000 characters).
    #[arg(long, value_name = "TEXT")]
    notes: Option<String>,
    /// Time played, as H:MM.
    #[arg(long, value_name = "H:MM")]
    play_time: Option<String>,
    /// The day you last played, as YYYY-MM-DD (local midnight).
    #[arg(long, value_name = "YYYY-MM-DD")]
    last_played: Option<String>,
    /// How many times you played.
    #[arg(long, value_name = "N")]
    play_count: Option<i64>,
    /// The UTC offset of --last-played (default: this computer's).
    #[arg(long, value_name = "±HH:MM", allow_hyphen_values = true)]
    utc_offset: Option<String>,
    /// Empty a field by choice (repeatable): status, rating, notes,
    /// play-time, last-played, play-count.
    #[arg(long = "clear", value_name = "FIELD")]
    clear: Vec<String>,
    /// Go back to the imported value of a field (repeatable).
    #[arg(long = "revert", value_name = "FIELD")]
    revert: Vec<String>,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
#[group(id = "variant_change", required = false, multiple = false, args = ["set", "none", "revert"])]
pub(crate) struct VariantsArgs {
    #[command(flatten)]
    select: GameSelect,
    /// The whole list, comma separated (beta,demo,prototype,translation,
    /// hack,unlicensed,not-game).
    #[arg(long, value_name = "KEY,…")]
    set: Option<String>,
    /// No variant labels, by choice.
    #[arg(long)]
    none: bool,
    /// Back to the sources' labels.
    #[arg(long)]
    revert: bool,
    /// Print JSON.
    #[arg(long)]
    json: bool,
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
        GameCommand::Tag(a) => tag(dir, a),
        GameCommand::State(a) => state(dir, a),
        GameCommand::Variants(a) => variants(dir, a),
        GameCommand::Achievements(a) => achievements(dir, a),
        GameCommand::Integrity(a) => integrity(dir, a),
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
        "steamgriddb" => "SteamGridDB",
        "wikidata" => "Wikidata",
        "x360db" => "x360db",
        "embedded" => "the game itself",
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

/// The game's file in its location at `base`.
fn file_of(game: &GameRow, base: &Path) -> PathBuf {
    game.rel_path
        .split('/')
        .fold(base.to_path_buf(), |p, part| p.join(part))
}

/// What the game's own headers say; nothing for a game that is away. Reads
/// the game, writes nothing.
fn file_ids(game: &GameRow, root: &RootStatus) -> TitleIds {
    let systems = SystemDb::builtin();
    let (Some(base), Some(system)) = (root.path.as_deref(), systems.get(&game.system_id)) else {
        return TitleIds::default();
    };
    let path = file_of(game, base);
    match Cache::in_memory() {
        Ok(cache) => read_title_ids(&path, system, &cache),
        Err(_) => TitleIds::default(),
    }
}

fn ids_text(ids: &TitleIds) -> String {
    let mut parts: Vec<String> = ids.serials.iter().map(|s| format!("serial {s}")).collect();
    parts.extend(ids.title_id.iter().map(|t| format!("title id {t}")));
    parts.extend(ids.content_id.iter().map(|c| format!("content id {c}")));
    parts.extend(ids.disc_no.iter().map(|n| format!("disc {n}")));
    if ids.is_empty() {
        return String::new();
    }
    format!("in the file: {}\n", parts.join(", "))
}

/// What the file of a slot is today, next to what Coverly wrote there.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OriginState {
    /// The very image: the origin is its own.
    Current,
    /// Another image; the origin is of the last one Coverly wrote.
    Changed,
    /// No image is there any more.
    Missing,
    /// Not looked at: the location is away, or its layout has no such slot.
    Unknown,
}

impl OriginState {
    fn key(self) -> &'static str {
        match self {
            OriginState::Current => "current",
            OriginState::Changed => "changed",
            OriginState::Missing => "missing",
            OriginState::Unknown => "unknown",
        }
    }
}

/// The game's image of each slot in `slots`, as its folder has it now;
/// `None` when the location is away or cannot be read.
fn art_now(
    db: &LibraryDb,
    game: &GameRow,
    root: &RootStatus,
    slots: &[Media],
) -> Option<BTreeMap<Media, ArtState>> {
    let base = root.path.as_deref()?;
    let layout = super::library::layout_of(&db.library().ok()??).ok()?;
    let systems = SystemDb::builtin();
    let fitted = Profile {
        roms_root: String::new(),
        ..layout
    };
    let only = [game.system_id.clone()];
    let scan = scan_systems(base, &fitted, &systems, &ScanOptions::default(), &only);
    let path = file_of(game, base);
    resolve_art(&scan, &fitted, &systems, slots)
        .into_iter()
        .flat_map(|s| s.roms)
        .find(|r| r.rom.path == path)
        .map(|r| r.art)
}

/// Where the image of each slot came from: the row of the image in the
/// folder, else the last one Coverly wrote and why it is not that one.
fn origins_now(
    db: &LibraryDb,
    game: &GameRow,
    root: &RootStatus,
) -> Result<Vec<(ArtOrigin, OriginState)>, Failure> {
    let rows = db
        .art_origins(&game.id)
        .map_err(super::library::library_failure)?;
    // Newest first within a slot.
    let mut newest = rows.clone();
    newest.dedup_by_key(|o| o.slot);
    if newest.is_empty() {
        return Ok(Vec::new());
    }
    let slots: Vec<Media> = newest.iter().map(|o| o.slot).collect();
    let art = art_now(db, game, root, &slots).unwrap_or_default();
    Ok(newest
        .into_iter()
        .map(|last| match art.get(&last.slot) {
            Some(ArtState::Present { path }) => match origin_of_file(&rows, last.slot, path) {
                Some(FileOrigin::Known(o)) => (o, OriginState::Current),
                Some(FileOrigin::Changed) => (last, OriginState::Changed),
                None => (last, OriginState::Unknown),
            },
            Some(ArtState::Missing) => (last, OriginState::Missing),
            Some(ArtState::Unsupported) | None => (last, OriginState::Unknown),
        })
        .collect())
}

fn origins_text(rows: &[(ArtOrigin, OriginState)]) -> String {
    let mut out = String::new();
    for (o, state) in rows {
        let mut facts = vec![match &o.author {
            Some(a) => format!("from {}, by {a}", source_name(&o.source)),
            None => format!("from {}", source_name(&o.source)),
        }];
        facts.extend(o.language.clone());
        facts.push(o.format.clone());
        facts.push(format!("{}x{}", o.size.0, o.size.1));
        facts.push(format!("{} bytes", o.bytes));
        let facts = facts.join(", ");
        let what = match state {
            OriginState::Current => facts,
            OriginState::Changed => format!("changed since; the last one written was {facts}"),
            OriginState::Missing => format!("no longer there; the last one written was {facts}"),
            OriginState::Unknown => format!("not checked; the last one written was {facts}"),
        };
        let line = format!("image {}: {what}", o.slot.key());
        let _ = writeln!(out, "{}", crate::table::terminal_safe(&line));
    }
    out
}

fn show(dir: &Path, all: &SheetArgs) -> Result<(), Failure> {
    let args = &all.show;
    let (mut db, game, root) = open_game(dir, &args.select)?;
    let places = crate::device_all::places(&mut db, all.cache_dir.as_deref(), &game.id)?;
    let data = sheet_data(&db, &game.id, &[], &sheet_prefs(&game))
        .map_err(super::library::library_failure)?;
    let offset = local_offset_secs().unwrap_or(0);
    let ids = file_ids(&game, &root);
    let origins = origins_now(&db, &game, &root)?;
    if args.json {
        let mut v = sheet_json(&game, &root, &data);
        v["ids"] = serde_json::to_value(&ids).map_err(|e| fail(e.to_string()))?;
        v["art_origins"] = origins
            .iter()
            .map(|(o, state)| {
                serde_json::json!({
                    "slot": o.slot,
                    "state": state.key(),
                    "source": o.source,
                    "url": o.url,
                    "author": o.author,
                    "language": o.language,
                    "format": o.format,
                    "size": o.size,
                    "bytes": o.bytes,
                    "written_at": o.written_at,
                })
            })
            .collect();
        v["tags"] = tags_json(&db, &game.id)?;
        v["devices"] = places.json();
        v["variants"] = variants_json(&db, &game.id)?;
        v["player"] = player_json(&db, &game.id)?;
        v["achievements"] = crate::library_check::achievements_json(&db, &game.id)?;
        v["integrity"] = crate::library_check::integrity_json(&db, &game.id)?;
        let text = serde_json::to_string_pretty(&v).map_err(|e| fail(e.to_string()))?;
        return print_stdout(&format!("{text}\n"));
    }
    let mut out = render(&game, &root, &data);
    out.push_str(&ids_text(&ids));
    out.push_str(&origins_text(&origins));
    out.push_str(&tags_text(&db, &game.id)?);
    out.push_str(&places.text());
    out.push_str(&variants_text(&db, &game.id)?);
    out.push_str(&player_block(&db, &game.id, offset)?);
    out.push_str(&crate::library_check::achievements_text(&db, &game.id)?);
    out.push_str(&crate::library_check::integrity_text(&db, &game.id)?);
    print_stdout(&out)
}

// ---- achievements and integrity (tanda D) ----

fn achievements(dir: &Path, args: &AchievementsArgs) -> Result<(), Failure> {
    use crate::library_check as lc;
    let (mut db, game, root) = open_game(dir, &args.select)?;
    if args.refresh {
        let cache = lc::open_cache(args.cache_dir.as_deref())?;
        let http = lc::ra_http();
        let account = lc::account_for(args.ra_url.as_deref(), &http, &cache, false)?;
        let client =
            coverly_core::sources::retroachievements::RaClient::new(&http, &cache, Some(&account))
                .with_base(args.ra_url.as_deref().unwrap_or(lc::RA_API));
        let refreshed = coverly_core::library::check::refresh_achievements(
            &mut db,
            &cache,
            &client,
            &OsVolumeResolver,
            &game.id,
            lc::now_unix(),
        );
        match refreshed {
            Ok(_) => {}
            Err(coverly_core::library::check::RefreshError::LocationOffline(_)) => {
                require_online(&root)?;
            }
            Err(e @ coverly_core::library::check::RefreshError::Unreadable(_)) => {
                return Err(fail(e.to_string()))
            }
            Err(coverly_core::library::check::RefreshError::Ra(e)) => {
                return Err(lc::ra_failure(e))
            }
            Err(coverly_core::library::check::RefreshError::Db(e)) => {
                return Err(super::library::library_failure(e))
            }
            Err(coverly_core::library::check::RefreshError::UnknownGame(_)) => {
                return Err(fail("no such game in the library"))
            }
        }
    }
    if args.json {
        let v = serde_json::json!({
            "game_id": game.id,
            "title": game.title,
            "achievements": lc::achievements_json(&db, &game.id)?,
        });
        let text = serde_json::to_string_pretty(&v).map_err(|e| fail(e.to_string()))?;
        return print_stdout(&format!("{text}\n"));
    }
    let mut out = format!("{}  ({})\n", game.title, game.id);
    out.push_str(&lc::achievements_text(&db, &game.id)?);
    print_stdout(&out)
}

fn integrity(dir: &Path, args: &ShowArgs) -> Result<(), Failure> {
    use crate::library_check as lc;
    let (db, game, _) = open_game(dir, &args.select)?;
    if args.json {
        let v = serde_json::json!({
            "game_id": game.id,
            "title": game.title,
            "integrity": lc::integrity_json(&db, &game.id)?,
        });
        let text = serde_json::to_string_pretty(&v).map_err(|e| fail(e.to_string()))?;
        return print_stdout(&format!("{text}\n"));
    }
    let mut out = format!("{}  ({})\n", game.title, game.id);
    out.push_str(&lc::integrity_text(&db, &game.id)?);
    print_stdout(&out)
}

// ---- tags, variants, player state (tanda C) ----

fn tags_json(db: &LibraryDb, game: &str) -> Result<serde_json::Value, Failure> {
    let tags = db.tags_of(game).map_err(tag_failure)?;
    Ok(serde_json::json!(tags
        .iter()
        .map(|t| serde_json::json!({ "id": t.id, "name": t.name }))
        .collect::<Vec<_>>()))
}

fn tags_text(db: &LibraryDb, game: &str) -> Result<String, Failure> {
    let tags = db.tags_of(game).map_err(tag_failure)?;
    if tags.is_empty() {
        return Ok("tags: (none)\n".into());
    }
    let names: Vec<&str> = tags.iter().map(|t| t.name.as_str()).collect();
    Ok(format!("tags: {}\n", names.join(", ")))
}

fn variants_json(db: &LibraryDb, game: &str) -> Result<serde_json::Value, Failure> {
    let (variants, source, rows) = db.game_variants(game).map_err(play_failure)?;
    Ok(serde_json::json!({
        "variants": variants,
        "source": source,
        "others": rows
            .into_iter()
            .filter(|(s, _)| *s != source)
            .map(|(s, v)| serde_json::json!({ "source": s, "variants": v }))
            .collect::<Vec<_>>(),
    }))
}

fn variants_text(db: &LibraryDb, game: &str) -> Result<String, Failure> {
    let (variants, source, _) = db.game_variants(game).map_err(play_failure)?;
    let list: Vec<&str> = variants.iter().map(|v| v.as_str()).collect();
    let list = if list.is_empty() {
        "(none)".to_string()
    } else {
        list.join(", ")
    };
    Ok(format!(
        "variants: {list}  [{}]\n",
        source_label(source.as_str())
    ))
}

fn player_json(db: &LibraryDb, game: &str) -> Result<serde_json::Value, Failure> {
    let rows = db.play_rows(game).map_err(play_failure)?;
    serde_json::to_value(player_fields(&rows)).map_err(|e| fail(e.to_string()))
}

fn player_block(db: &LibraryDb, game: &str, offset: i32) -> Result<String, Failure> {
    let rows = db.play_rows(game).map_err(play_failure)?;
    Ok(format!(
        "player:\n{}",
        player_text(&player_fields(&rows), offset)
    ))
}

fn tag(dir: &Path, args: &TagArgs) -> Result<(), Failure> {
    let (mut db, game, root) = open_game(dir, &args.select)?;
    let mut undo = 0;
    if !args.add.is_empty() || !args.remove.is_empty() {
        require_online(&root)?;
        let remove = args
            .remove
            .iter()
            .map(|n| crate::library_tag::by_name(&db, n).map(|t| t.id))
            .collect::<Result<Vec<_>, _>>()?;
        let (_, u) = db
            .tag_games(
                std::slice::from_ref(&game.id),
                &args.add,
                &remove,
                &OsVolumeResolver,
                now_unix(),
            )
            .map_err(tag_failure)?;
        undo = u;
    }
    if args.json {
        let v = serde_json::json!({
            "game_id": game.id,
            "tags": tags_json(&db, &game.id)?,
            "undo": undo,
        });
        let text = serde_json::to_string_pretty(&v).map_err(|e| fail(e.to_string()))?;
        return print_stdout(&format!("{text}\n"));
    }
    let mut out = tags_text(&db, &game.id)?;
    if undo > 0 {
        let _ = writeln!(out, "undo id {undo} (`coverly library tag undo {undo}`)");
    }
    print_stdout(&out)
}

fn play_field_arg(raw: &str) -> Result<PlayField, Failure> {
    PlayField::parse(&raw.replace('-', "_")).ok_or_else(|| {
        Failure::usage(format!(
            "bad-play-value: no field {raw} (status, rating, notes, play-time, last-played, play-count)"
        ))
    })
}

fn state(dir: &Path, args: &StateArgs) -> Result<(), Failure> {
    let bad = |what: &str| Failure::usage(format!("bad-play-value: {what}"));
    let offset = offset_of(args.utc_offset.as_deref())?;
    // Every value is checked before anything is written.
    let mut sets: Vec<(PlayField, PlayValue)> = Vec::new();
    if let Some(s) = &args.status {
        let st = PlayStatus::parse(s)
            .ok_or_else(|| bad("--status takes not-played, played or completed"))?;
        sets.push((PlayField::Status, PlayValue::Status(st)));
    }
    if let Some(n) = args.rating {
        sets.push((PlayField::Rating, PlayValue::Int(n)));
    }
    if let Some(t) = &args.notes {
        sets.push((PlayField::Notes, PlayValue::Text(t.clone())));
    }
    if let Some(t) = &args.play_time {
        let secs = parse_play_time(t).ok_or_else(|| bad("--play-time takes H:MM"))?;
        sets.push((PlayField::PlayTime, PlayValue::Int(secs as i64)));
    }
    if let Some(d) = &args.last_played {
        let day = parse_date(d).ok_or_else(|| bad("--last-played takes YYYY-MM-DD"))?;
        sets.push((PlayField::LastPlayed, PlayValue::Int(day.to_unix(offset))));
    }
    if let Some(n) = args.play_count {
        sets.push((PlayField::PlayCount, PlayValue::Int(n)));
    }
    for (field, value) in &sets {
        validate_play(*field, value.clone())
            .map_err(|_| bad(&format!("{} does not take that value", field.as_str())))?;
    }
    let clear = args
        .clear
        .iter()
        .map(|f| play_field_arg(f))
        .collect::<Result<Vec<_>, _>>()?;
    let revert = args
        .revert
        .iter()
        .map(|f| play_field_arg(f))
        .collect::<Result<Vec<_>, _>>()?;
    let (mut db, game, root) = open_game(dir, &args.select)?;
    if !sets.is_empty() || !clear.is_empty() || !revert.is_empty() {
        require_online(&root)?;
    }
    let now = now_unix();
    for (field, value) in sets {
        db.set_user_play(&game.id, field, Some(value), &OsVolumeResolver, now)
            .map_err(play_failure)?;
    }
    for field in clear {
        db.set_user_play(&game.id, field, None, &OsVolumeResolver, now)
            .map_err(play_failure)?;
    }
    for field in revert {
        db.revert_user_play(&game.id, field, &OsVolumeResolver)
            .map_err(play_failure)?;
    }
    if args.json {
        let v = serde_json::json!({
            "game_id": game.id,
            "player": player_json(&db, &game.id)?,
        });
        let text = serde_json::to_string_pretty(&v).map_err(|e| fail(e.to_string()))?;
        return print_stdout(&format!("{text}\n"));
    }
    print_stdout(&player_block(&db, &game.id, offset)?)
}

fn variants(dir: &Path, args: &VariantsArgs) -> Result<(), Failure> {
    let list = match &args.set {
        Some(raw) => Some(
            raw.split(',')
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .map(|k| {
                    Variant::parse(k).ok_or_else(|| {
                        Failure::usage(format!(
                            "bad-variant: no variant {k} (beta, demo, prototype, translation, hack, unlicensed, not-game)"
                        ))
                    })
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        None if args.none => Some(Vec::new()),
        None => None,
    };
    let (mut db, game, root) = open_game(dir, &args.select)?;
    if let Some(mut list) = list {
        require_online(&root)?;
        list.sort();
        list.dedup();
        db.set_user_variants(&game.id, &list, &OsVolumeResolver, now_unix())
            .map_err(play_failure)?;
    } else if args.revert {
        require_online(&root)?;
        db.revert_user_variants(&game.id, &OsVolumeResolver)
            .map_err(play_failure)?;
    }
    if args.json {
        let text = serde_json::to_string_pretty(&variants_json(&db, &game.id)?)
            .map_err(|e| fail(e.to_string()))?;
        return print_stdout(&format!("{text}\n"));
    }
    print_stdout(&variants_text(&db, &game.id)?)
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
    let data = sheet_data(&db, &game.id, &[], &sheet_prefs(&game))
        .map_err(super::library::library_failure)?;
    print_stdout(&render(&game, &root, &data))
}

fn ids(dir: &Path, args: &IdsArgs) -> Result<(), Failure> {
    let (mut db, game, root) = open_game(dir, &args.select)?;
    if args.set.is_empty() && args.revert.is_empty() {
        let data = sheet_data(&db, &game.id, &[], &sheet_prefs(&game))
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
    let data = sheet_data(&db, &game.id, &[], &sheet_prefs(&game))
        .map_err(super::library::library_failure)?;
    print_stdout(&render(&game, &root, &data))
}

/// What the person prefers for `game`: the region order of the settings.
fn sheet_prefs(game: &GameRow) -> ResolvePrefs {
    let name = game.rel_path.rsplit('/').next().unwrap_or(&game.rel_path);
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let order = crate::settings::load_cli_settings()
        .settings
        .fill_settings()
        .regions;
    ResolvePrefs {
        regions: region_codes(&order, &parse_name(stem, false).regions),
        ..ResolvePrefs::default()
    }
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
        region_order: sheet_prefs(game).regions,
        ..GameKeys::default()
    };
    let Some(base) = root.path.as_deref() else {
        return keys;
    };
    let path = file_of(game, base);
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
        keys.content_id = console.content_id;
        keys.title_kind = console.kind;
    }
    keys
}

/// GameTDB's own lists when the setting is on. `create`: also when none
/// has been downloaded yet.
fn gametdb_store(cache_dir: &Path, create: bool) -> Option<GametdbStore> {
    let cli = crate::settings::load_cli_settings();
    if !cli.settings.sources.metadata.gametdb || !(create || cache_dir.join(GAMETDB_FILE).exists())
    {
        return None;
    }
    match GametdbStore::open(cache_dir, GAMETDB_BASE) {
        Ok(s) => Some(s),
        Err(e) => {
            eprintln!("note: {e}");
            None
        }
    }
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
    add_cartridge_serial(&mut keys, &systems, &cache, None);
    let now = now_unix();
    let gathered = if args.offline {
        gather_offline(
            &keys,
            &systems,
            &cache,
            None,
            gametdb_store(&cache_dir, false).as_ref(),
            now,
        )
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
        let gametdb = gametdb_store(&cache_dir, true);
        let wikidata = cli.settings.sources.metadata.wikidata.then(|| {
            let cfg = WikidataConfig {
                ui_lang: crate::catalog::ui_locale(settings).into(),
                ..WikidataConfig::default()
            };
            WikidataSource::new(&http, &cache, cfg)
        });
        let x360db = settings
            .sources
            .metadata
            .x360db
            .then(|| X360dbSource::new(&http, &cache, X360DB_BASE));
        let env = GatherEnv {
            http: &http,
            cache: &cache,
            systems: &systems,
            catalog: None,
            database_base: DATABASE_BASE,
            screenscraper: screenscraper.as_ref(),
            igdb: igdb.as_ref(),
            gametdb: gametdb
                .as_ref()
                .map(|store| GametdbLists { store, http: &http }),
            wikidata: wikidata.as_ref(),
            x360db: x360db.as_ref(),
            offline: false,
        };
        gather_online(&keys, &env, now)
    };
    store_gathered(&mut db, &game.id, &gathered, now, !args.offline)
        .map_err(super::library::library_failure)?;
    let data = sheet_data(&db, &game.id, &gathered.live, &sheet_prefs(&game))
        .map_err(super::library::library_failure)?;
    print_stdout(&render(&game, &root, &data))
}
