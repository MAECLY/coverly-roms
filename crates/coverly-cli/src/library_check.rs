//! `coverly library check` and the RetroAchievements and integrity blocks
//! of one game (tanda D spec §7.3). A check is read-only on the
//! locations: it reads the files, judges them against the DAT and keeps
//! the verdicts in the library. `--ra` also computes the RetroAchievements
//! hashes (it needs an account); `--offline` uses cached DATs and cached
//! RetroAchievements answers only.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use clap::Args;
use coverly_core::cache::{Cache, CACHE_FILE};
use coverly_core::identify::dat::{DatStore, DATABASE_BASE};
use coverly_core::identify::rahash::ra_console;
use coverly_core::library::achievements::{AchRow, RaState};
use coverly_core::library::check::{
    games_listed, ra_pass, run_check, CheckOptions, CheckScope, CheckSummary,
};
use coverly_core::library::integrity::{is_stale, IntegrityRow};
use coverly_core::library::LibraryDb;
use coverly_core::net::{Limiter, PoliteHttp, UreqHttp};
use coverly_core::paths::AppDirs;
use coverly_core::sources::retroachievements::{
    valid_ulid, RaAccount, RaClient, RaError, RA_MIN_INTERVAL,
};
use coverly_core::volumes::OsVolumeResolver;
use serde_json::{json, Value};

use crate::keys::{cli_store, ra_account, RA_KEY_ENV, RA_USER_ENV};
use crate::{print_stdout, Failure};

/// The RetroAchievements web API.
pub(crate) use coverly_core::net::hosts::RETROACHIEVEMENTS_API as RA_API;

#[derive(Debug, Args)]
pub(crate) struct CheckArgs {
    /// Only these games (repeat the flag).
    #[arg(long = "game", value_name = "GAME_ID", conflicts_with = "location")]
    games: Vec<String>,
    /// Only the games of this location.
    #[arg(long, value_name = "LOCATION_ID")]
    location: Option<String>,
    /// Skip the integrity check (with --ra: only the hashes).
    #[arg(long)]
    no_integrity: bool,
    /// Also compute the RetroAchievements hashes (needs an account).
    #[arg(long)]
    ra: bool,
    /// Cached DATs and RetroAchievements answers only: no request.
    #[arg(long)]
    offline: bool,
    /// Print JSON: the summary and every game's verdict.
    #[arg(long)]
    json: bool,
    /// The cache folder (default: the app's).
    #[arg(long, value_name = "DIR")]
    cache_dir: Option<PathBuf>,
    #[arg(long, hide = true)]
    database_url: Option<String>,
    #[arg(long, hide = true)]
    ra_url: Option<String>,
}

fn fail(message: impl Into<String>) -> Failure {
    Failure {
        code: 1,
        message: message.into(),
    }
}

pub(crate) fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The cache at `dir`, or the app's.
pub(crate) fn open_cache(dir: Option<&Path>) -> Result<Cache, Failure> {
    let dir = match dir {
        Some(d) => std::path::absolute(d)?,
        None => AppDirs::resolve(None, None)
            .map(|d| d.cache)
            .ok_or_else(|| fail("cannot find the app cache folder; pass --cache-dir"))?,
    };
    std::fs::create_dir_all(&dir)?;
    Cache::open(&dir.join(CACHE_FILE)).map_err(|e| fail(format!("cache: {e}")))
}

/// What a RetroAchievements error means for the exit code. The message
/// never holds the key.
pub(crate) fn ra_failure(e: RaError) -> Failure {
    match e {
        RaError::NoAccount => Failure {
            code: 2,
            message: format!(
                "no-ra-account: connect one with `coverly integrations set retroachievements-api-key` \
                 then `coverly integrations set retroachievements-user`, or set {RA_USER_ENV} and \
                 {RA_KEY_ENV}"
            ),
        },
        RaError::BadKey => fail("RetroAchievements refused the user or the key"),
        RaError::Offline => Failure {
            code: 5,
            message: "could not reach RetroAchievements; check the connection".into(),
        },
        RaError::RateLimited => Failure {
            code: 5,
            message: "RetroAchievements asked to slow down; try again later".into(),
        },
        RaError::Format => fail("RetroAchievements gave an answer coverly does not understand"),
        RaError::Net(m) => fail(format!("RetroAchievements: {m}")),
    }
}

/// An HTTP client that asks RetroAchievements at most once a second.
pub(crate) fn ra_http() -> PoliteHttp<UreqHttp> {
    let net = crate::settings::load_cli_settings().settings.net_config();
    PoliteHttp::with_limiter(UreqHttp::new(&net), Limiter::new(1, RA_MIN_INTERVAL), &net)
}

/// The account for this run (`ra_url` set: the environment only). A
/// user name from the environment becomes its ULID with one profile
/// request (needs `http` and the network), unless `offline`: then it stays
/// as it is, and only answers already cached are used.
pub(crate) fn account_for(
    ra_url: Option<&str>,
    http: &PoliteHttp<UreqHttp>,
    cache: &Cache,
    offline: bool,
) -> Result<RaAccount, Failure> {
    let store = cli_store();
    let account = ra_account(
        |n| std::env::var(n).ok(),
        store.as_deref(),
        ra_url.is_none(),
        &mut |m| eprintln!("note: {m}"),
    )
    .ok_or_else(|| ra_failure(RaError::NoAccount))?;
    if offline || valid_ulid(account.ulid.expose()) {
        return Ok(account);
    }
    let client = RaClient::new(http, cache, Some(&account)).with_base(ra_url.unwrap_or(RA_API));
    let profile = client.profile(account.ulid.expose()).map_err(ra_failure)?;
    Ok(RaAccount {
        ulid: coverly_core::credentials::Secret::new(profile.ulid),
        key: account.key,
    })
}

fn scope_of(args: &CheckArgs) -> CheckScope {
    match (&args.location, args.games.is_empty()) {
        (Some(l), _) => CheckScope::Location(l.clone()),
        (None, false) => CheckScope::Games(args.games.clone()),
        (None, true) => CheckScope::All,
    }
}

pub(crate) fn run(dir: &Path, args: &CheckArgs) -> Result<(), Failure> {
    let mut db = crate::library::open_db(dir)?;
    if args.no_integrity && !args.ra {
        return Err(Failure::usage(
            "nothing to do: --no-integrity without --ra checks nothing",
        ));
    }
    let scope = scope_of(args);
    let cache = open_cache(args.cache_dir.as_deref())?;
    let ra_http = ra_http();
    // Before reading any file: no account, nothing is read.
    let account = if args.ra {
        Some(account_for(
            args.ra_url.as_deref(),
            &ra_http,
            &cache,
            args.offline,
        )?)
    } else {
        None
    };
    let net = crate::settings::load_cli_settings().settings.net_config();
    let http = PoliteHttp::new(UreqHttp::new(&net), &net);
    let dats = DatStore::new(
        &http,
        &cache,
        args.database_url.as_deref().unwrap_or(DATABASE_BASE),
    );
    let now = now_unix();
    let listed = games_listed(&db, &scope).map_err(crate::library::library_failure)?;
    if let Some(account) = &account {
        if !args.offline {
            // The console lists first, so the hashes resolve as they come.
            let client = RaClient::new(&ra_http, &cache, Some(account))
                .with_base(args.ra_url.as_deref().unwrap_or(RA_API));
            let consoles: BTreeSet<u16> = listed
                .iter()
                .filter_map(|(_, _, sys)| ra_console(sys).map(|c| c.0))
                .collect();
            for c in consoles {
                client
                    .game_list(coverly_core::identify::rahash::RaConsole(c), now)
                    .map_err(ra_failure)?;
            }
        }
    }
    let opts = CheckOptions {
        integrity: !args.no_integrity,
        ra: args.ra,
        download_dats: !args.offline,
    };
    let quiet = args.json;
    let progress = |p: &coverly_core::library::check::CheckProgress| {
        if !quiet && p.total > 0 && p.done.is_multiple_of(100) {
            eprintln!("checked {} of {}", p.done, p.total);
        }
    };
    let cancel = AtomicBool::new(false);
    let summary = run_check(
        &mut db,
        &cache,
        Some(&dats),
        &OsVolumeResolver,
        &scope,
        &opts,
        &progress,
        &cancel,
    )
    .map_err(crate::library::library_failure)?;
    if args.ra {
        // Resolutions of games hashed before the lists were cached.
        let ids: Vec<String> = listed.iter().map(|(id, _, _)| id.clone()).collect();
        ra_pass(&mut db, &cache, &OsVolumeResolver, &ids, &cancel)
            .map_err(crate::library::library_failure)?;
    }
    if args.json {
        let games = listed
            .iter()
            .map(|(id, title, _)| game_json(&db, id, title))
            .collect::<Result<Vec<_>, _>>()?;
        let v = json!({ "summary": summary, "games": games });
        let text = serde_json::to_string_pretty(&v).map_err(|e| fail(e.to_string()))?;
        return print_stdout(&format!("{text}\n"));
    }
    print_stdout(&summary_text(&summary))
}

fn summary_text(s: &CheckSummary) -> String {
    let mut out = format!(
        "checked {} games: {} good, {} bad, {} unknown\n",
        s.checked, s.good, s.bad, s.unknown
    );
    if s.offline_skipped > 0 {
        let _ = writeln!(
            out,
            "{} games skipped: their location is not connected",
            s.offline_skipped
        );
    }
    if s.ra_hashed > 0 {
        let _ = writeln!(out, "{} RetroAchievements hashes computed", s.ra_hashed);
    }
    if s.bad > 0 {
        out.push_str("see a game with `coverly library game integrity --game ID`\n");
    }
    out
}

fn game_json(db: &LibraryDb, id: &str, title: &str) -> Result<Value, Failure> {
    Ok(json!({
        "id": id,
        "title": title,
        "integrity": integrity_json(db, id)?,
        "achievements": achievements_json(db, id)?,
    }))
}

// ---- one game's blocks ----

fn stored_integrity(db: &LibraryDb, game: &str) -> Result<Option<(IntegrityRow, bool)>, Failure> {
    let Some(row) = db
        .integrity(game)
        .map_err(crate::library::library_failure)?
    else {
        return Ok(None);
    };
    let lines = db
        .file_lines(game)
        .map_err(crate::library::library_failure)?;
    let stamps: Vec<(String, u64, i64, Option<i64>)> = lines
        .into_iter()
        .filter(|l| !l.4)
        .map(|(p, s, m, c, _)| (p, s, m, c))
        .collect();
    let stale = is_stale(&row, &stamps);
    Ok(Some((row, stale)))
}

pub(crate) fn integrity_json(db: &LibraryDb, game: &str) -> Result<Value, Failure> {
    Ok(match stored_integrity(db, game)? {
        None => Value::Null,
        Some((row, stale)) => json!({
            "status": row.verdict.status.as_str(),
            "reason": row.verdict.reason.as_str(),
            "dat": row.verdict.dat,
            "dat_game": row.verdict.dat_game,
            "checked_at": row.checked_at,
            "stale": stale,
            "files": row.verdict.detail,
        }),
    })
}

pub(crate) fn integrity_text(db: &LibraryDb, game: &str) -> Result<String, Failure> {
    let Some((row, stale)) = stored_integrity(db, game)? else {
        return Ok(
            "integrity: never checked (run `coverly library check --game ID`)\n".to_string(),
        );
    };
    let v = &row.verdict;
    let mut out = format!("integrity: {} ({})", v.status.as_str(), v.reason.as_str());
    if let Some(g) = &v.dat_game {
        let _ = write!(out, ", {g}");
    }
    if stale {
        out.push_str(", the files changed since: check again");
    }
    out.push('\n');
    for d in &v.detail {
        let state = serde_json::to_value(d.state)
            .ok()
            .and_then(|s| s.as_str().map(str::to_string))
            .unwrap_or_default();
        let _ = write!(out, "  {}: {state}", d.rel_path);
        if let (Some(have), Some(want)) = (&d.crc32, &d.expected_crc32) {
            let _ = write!(out, " (CRC {have}, the DAT says {want})");
        }
        out.push('\n');
    }
    Ok(out)
}

fn achievements_row(db: &LibraryDb, game: &str) -> Result<Option<AchRow>, Failure> {
    db.achievements(game)
        .map_err(crate::library::library_failure)
}

pub(crate) fn achievements_json(db: &LibraryDb, game: &str) -> Result<Value, Failure> {
    Ok(match achievements_row(db, game)? {
        None => Value::Null,
        Some(r) => json!({
            "state": r.state.map_or("not-hashed", |s| s.as_str()),
            "ra_game_id": r.ra_game_id,
            "ra_title": r.ra_title,
            "total": r.total,
            "points_total": r.points_total,
            "earned": r.earned,
            "earned_hardcore": r.earned_hardcore,
            "points_earned": r.points_earned,
            "last_unlock": r.last_unlock_title.as_ref().map(|t| json!({
                "title": t,
                "at": r.last_unlock_at,
            })),
            "compatible": r.compatible,
            "resolved_at": r.resolved_at,
            "progress_at": r.progress_at,
        }),
    })
}

pub(crate) fn achievements_text(db: &LibraryDb, game: &str) -> Result<String, Failure> {
    let Some(r) = achievements_row(db, game)? else {
        return Ok("achievements: not checked yet\n".to_string());
    };
    let state = r.state.unwrap_or(RaState::NotHashed);
    let mut out = match state {
        RaState::HasAchievements => {
            let total = r.total.unwrap_or(0);
            let mut s = format!("achievements: {total}");
            if let Some(t) = &r.ra_title {
                let _ = write!(s, " ({t})");
            }
            if let Some(e) = r.earned {
                let _ = write!(
                    s,
                    ", {e} of {total} earned, {} of {} points",
                    r.points_earned.unwrap_or(0),
                    r.points_total.unwrap_or(0)
                );
            }
            s
        }
        RaState::NoAchievements => "achievements: none for this game".to_string(),
        RaState::UnsupportedVersion => {
            let mut s = "achievements: this version is not supported".to_string();
            if !r.compatible.is_empty() {
                let _ = write!(s, "; supported: {}", r.compatible.join(", "));
            }
            s
        }
        RaState::NotHashed => "achievements: not checked yet".to_string(),
        RaState::Unsupported => "achievements: this file cannot be checked".to_string(),
        RaState::UnknownSystem => "achievements: RetroAchievements has no such system".to_string(),
    };
    out.push('\n');
    if let (Some(t), Some(at)) = (&r.last_unlock_title, r.last_unlock_at) {
        let _ = writeln!(out, "  last earned: {t} (unix {at})");
    }
    Ok(out)
}
