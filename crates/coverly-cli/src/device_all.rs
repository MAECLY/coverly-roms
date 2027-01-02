//! `coverly device all`: the games of the library and of every device in one
//! table, as they were last read (devices spec §9.3). It needs no card.

use std::collections::HashMap;
use std::fmt::Write as _;

use clap::Args;
use coverly_core::cache::Cache;
use coverly_core::dedupe::source::CacheDats;
use coverly_core::devices::overview::{overview, Cell, Column, Only, Overview, OverviewQuery};
use coverly_core::devices::pairs::pair_games;
use coverly_core::library::LibraryDb;
use coverly_core::systems::SystemDb;
use coverly_core::utc_date;
use serde_json::json;

use crate::device::{device, failure, print_json, system_id};
use crate::table::{self, one_line};
use crate::{print_stdout, Failure};

#[derive(Debug, Args)]
pub(crate) struct AllArgs {
    /// Only the games of this system.
    #[arg(long, value_name = "SYSTEM")]
    system: Option<String>,
    /// Only the games with this in their title.
    #[arg(long, value_name = "TEXT")]
    search: Option<String>,
    /// Only the games that are on this device.
    #[arg(
        long = "in",
        value_name = "DEVICE",
        conflicts_with_all = ["nowhere", "only_on_devices", "different"]
    )]
    on: Option<String>,
    /// Only the games of the library that are on no device that was read.
    #[arg(long, conflicts_with_all = ["only_on_devices", "different"])]
    nowhere: bool,
    /// Only the games that the library does not have.
    #[arg(long, conflicts_with = "different")]
    only_on_devices: bool,
    /// Only the games that are not the same on every device.
    #[arg(long)]
    different: bool,
    /// Show this many games at most.
    #[arg(long, value_name = "N")]
    limit: Option<usize>,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

pub(crate) fn all(db: &mut LibraryDb, cache: &Cache, args: &AllArgs) -> Result<(), Failure> {
    let only = match &args.on {
        Some(id) => Only::In(device(db, id)?.id),
        None if args.nowhere => Only::Nowhere,
        None if args.only_on_devices => Only::OnlyOnDevices,
        None if args.different => Only::Different,
        None => Only::All,
    };
    let systems = SystemDb::builtin();
    let query = OverviewQuery {
        system: (args.system.as_ref())
            .map(|s| system_id(&systems, s))
            .transpose()?,
        text: args.search.clone().unwrap_or_default(),
        only,
    };
    let table = now(db, cache, &systems)?;
    let page = table.page(&query, 0, args.limit.unwrap_or(usize::MAX));
    if args.json {
        return print_json(&json!({
            "devices": table.devices,
            "rows": page.rows,
            "total": page.total,
            "not_known": not_known_json(&table),
        }));
    }
    if table.devices.is_empty() {
        return print_stdout("No devices yet. Add one with `coverly device add PATH`.\n");
    }
    let mut out = String::new();
    if page.total > 0 {
        let mut lines = vec![vec!["GAME".to_string(), "SYSTEM".into()]];
        lines[0].extend(table.devices.iter().map(head));
        for row in &page.rows {
            let mut line = vec![one_line(&row.title), row.system_id.clone()];
            line.extend(row.cells.iter().map(|c| match c {
                Cell::Blank => "-".to_string(),
                c => c.as_str().to_string(),
            }));
            lines.push(line);
        }
        out.push_str(&table::render(&lines));
    }
    out.push_str(&match (page.rows.len(), page.total) {
        (_, 0) => "No games to show.\n".to_string(),
        (shown, total) if shown < total => format!("{shown} of {}\n", games(total)),
        (_, total) => format!("{}\n", games(total)),
    });
    for d in &table.devices {
        if args.nowhere || matches!(&query.only, Only::In(id) if *id == d.id) {
            out.push_str(&not_known(d));
        }
        if args.only_on_devices && d.unsettled > 0 {
            let name = one_line(&d.nickname);
            let _ = writeln!(
                out,
                "The library may have {} of {name}.",
                games(d.unsettled)
            );
        }
        out.push_str(&links(d));
    }
    print_stdout(&out)
}

/// The table, with the devices compared again if the library changed.
fn now(db: &mut LibraryDb, cache: &Cache, systems: &SystemDb) -> Result<Overview, Failure> {
    let table = overview(db).map_err(failure)?;
    if table.outdated.is_empty() {
        return Ok(table);
    }
    for id in &table.outdated {
        pair_games(db, id, &CacheDats::new(cache, systems)).map_err(failure)?;
    }
    overview(db).map_err(failure)
}

fn head(c: &Column) -> String {
    let read = match c.last_read_at {
        Some(at) => utc_date(at),
        None => "never read".into(),
    };
    format!("{} ({read})", one_line(&c.nickname))
}

fn games(n: usize) -> String {
    match n {
        1 => "1 game".into(),
        n => format!("{n} games"),
    }
}

/// What a filter leaves out because nobody knows whether it is on `d`.
fn not_known(d: &Column) -> String {
    let name = one_line(&d.nickname);
    match (d.last_read_at, d.maybe.len()) {
        (None, _) => format!("{name} was never read.\n"),
        (_, 0) => String::new(),
        (_, n) => format!("{} may be on {name}.\n", games(n)),
    }
}

/// The same, of every device that has any.
fn not_known_json(table: &Overview) -> Vec<serde_json::Value> {
    (table.devices.iter())
        .filter(|d| !not_known(d).is_empty())
        .map(|d| {
            json!({
                "id": d.id,
                "nickname": d.nickname,
                "never_read": d.last_read_at.is_none(),
                "maybe": d.maybe.len(),
            })
        })
        .collect()
}

fn links(d: &Column) -> String {
    if d.skipped_links.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "Not read on {} because they are links (what is in them may show as not there):\n",
        one_line(&d.nickname)
    );
    for name in &d.skipped_links {
        let _ = writeln!(out, "  {}", one_line(name));
    }
    out
}

/// The devices of `table` that have the game, and the ones that may.
fn places<'t>(table: &'t Overview, game: &str) -> (Vec<&'t Column>, Vec<&'t Column>) {
    let of: HashMap<&str, Cell> = (table.rows.iter())
        .find(|l| l.game.as_deref() == Some(game))
        .map(|l| (table.devices.iter().zip(&l.cells)).map(|(d, c)| (&*d.id, *c)))
        .into_iter()
        .flatten()
        .collect();
    let with = |is: fn(Cell) -> bool| {
        (table.devices.iter())
            .filter(|d| of.get(&*d.id).is_some_and(|c| is(*c)))
            .collect()
    };
    (with(Cell::is_there), with(Cell::may_be_there))
}

pub(crate) fn places_json(db: &LibraryDb, game: &str) -> Result<serde_json::Value, Failure> {
    let table = overview(db).map_err(failure)?;
    let (on, maybe) = places(&table, game);
    let of = |list: Vec<&Column>| -> Vec<_> {
        (list.iter())
            .map(|d| json!({ "id": d.id, "nickname": d.nickname }))
            .collect()
    };
    Ok(json!({ "on": of(on), "maybe": of(maybe) }))
}

/// `On: …` and `Maybe on: …`, each one only if there is any.
pub(crate) fn places_text(db: &LibraryDb, game: &str) -> Result<String, Failure> {
    let table = overview(db).map_err(failure)?;
    let (on, maybe) = places(&table, game);
    let line = |what: &str, list: Vec<&Column>| {
        let names: Vec<String> = list.iter().map(|d| one_line(&d.nickname)).collect();
        match names.is_empty() {
            true => String::new(),
            false => format!("{what}: {}\n", names.join(", ")),
        }
    };
    Ok(line("On", on) + &line("Maybe on", maybe))
}
