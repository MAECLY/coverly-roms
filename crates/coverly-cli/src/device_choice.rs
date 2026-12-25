//! `coverly device pick`, `missing` and `rules`: what goes on a device
//! (devices spec §6 and §13). They only change Coverly's database.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use clap::Args;
use coverly_core::cache::Cache;
use coverly_core::devices::choice::{
    is_in_library, load_rules, pick_games, resolve, set_item, set_rule, take_all, ChoicePart, From,
    GameAnswer, Picked, Take,
};
use coverly_core::devices::parts::{game_parts, Item};
use coverly_core::devices::space::Space;
use coverly_core::devices::view::{pick_filter, DeviceRow, RowsQuery, Shown, Status, Todo};
use coverly_core::devices::ArtPlace;
use coverly_core::library::LibraryDb;
use coverly_core::systems::SystemDb;
use serde_json::json;

use crate::device::{device, failure, locations, print_json, rows_now};
use crate::table::{human_bytes, one_line};
use crate::{print_stdout, table, Failure};

/// The games are named one by one, or are the ones of a system or a search.
#[derive(Debug, Args)]
#[command(group = clap::ArgGroup::new("which").required(true).multiple(true))]
pub struct PickArgs {
    /// The device id (see `coverly device list`).
    id: String,
    /// A game of the library, by its id (repeatable; see `coverly device
    /// compare --json`).
    #[arg(long = "game", value_name = "GAME", group = "which",
          conflicts_with_all = ["system", "search"])]
    games: Vec<String>,
    /// Every game of the library of this system.
    #[arg(long, value_name = "SYSTEM_ID", group = "which")]
    system: Option<String>,
    /// Every game of the library with this in its title.
    #[arg(long, value_name = "TEXT", group = "which")]
    search: Option<String>,
    /// Stop taking them. What is on the device stays there.
    #[arg(long, conflicts_with_all = ["updates", "dlc", "art", "items"])]
    no: bool,
    /// Which updates go with them.
    #[arg(long, value_name = "latest|all|none", value_parser = updates)]
    updates: Option<Take>,
    /// Whether their DLC goes.
    #[arg(long, value_name = "all|none", value_parser = all_or_none)]
    dlc: Option<Take>,
    /// Whether their cover goes.
    #[arg(long, value_name = "yes|no", value_parser = yes_or_no)]
    art: Option<Take>,
    /// One update or DLC, by its path in the folder of the game
    /// (repeatable; with one --game).
    #[arg(long = "item", value_name = "PATH=yes|no")]
    items: Vec<String>,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
pub struct MissingArgs {
    /// The device id (see `coverly device list`).
    id: String,
    /// Choose what is missing of these: updates, dlc. Of the other one,
    /// nothing goes with those games.
    #[arg(long, value_name = "PARTS", value_delimiter = ',')]
    take: Vec<String>,
    /// Only this game of the library, by its id (repeatable).
    #[arg(long = "game", value_name = "GAME")]
    games: Vec<String>,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

/// Without an option it shows what goes, and who said it.
#[derive(Debug, Args)]
pub struct RulesArgs {
    /// The device id (see `coverly device list`).
    id: String,
    /// Which games go: all of the library, or the ones that are chosen.
    #[arg(long, value_name = "all|chosen", value_parser = ["all", "chosen"],
          conflicts_with = "game")]
    games: Option<String>,
    /// Of this game of the library only, by its id.
    #[arg(long, value_name = "GAME")]
    game: Option<String>,
    /// It goes (repeatable). One of updates, updates=all, dlc, demo, mods,
    /// cheats, art, extras:manuals…; `updates` is only the latest.
    #[arg(long, value_name = "PART")]
    take: Vec<String>,
    /// It does not go (repeatable).
    #[arg(long, value_name = "PART")]
    skip: Vec<String>,
    /// Forget what was said of it: it is as the device says, and for the
    /// device, as is normal (repeatable).
    #[arg(long, value_name = "PART")]
    inherit: Vec<String>,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

fn updates(text: &str) -> Result<Take, String> {
    match text {
        "latest" => Ok(Take::Latest),
        other => all_or_none(other).map_err(|_| "one of latest, all, none".into()),
    }
}

fn all_or_none(text: &str) -> Result<Take, String> {
    match text {
        "all" => Ok(Take::All),
        "none" => Ok(Take::No),
        _ => Err("one of all, none".into()),
    }
}

fn yes_or_no(text: &str) -> Result<Take, String> {
    match text {
        "yes" => Ok(Take::All),
        "no" => Ok(Take::No),
        _ => Err("one of yes, no".into()),
    }
}

/// What is said of mods, cheats and extras is kept, and nothing uses it yet.
fn is_counted(part: &ChoicePart) -> bool {
    !matches!(
        part,
        ChoicePart::Mods | ChoicePart::Cheats | ChoicePart::Extras(_)
    )
}

/// The folders of extras that Coverly names; the user's own are `user:NAME`.
const EXTRAS: [&str; 7] = [
    "soundtrack",
    "manuals",
    "artwork",
    "videos",
    "themes",
    "guides",
    "root",
];

fn part(text: &str) -> Result<ChoicePart, Failure> {
    let known = ChoicePart::parse(text).filter(|p| match p {
        ChoicePart::Extras(name) => {
            EXTRAS.contains(&&**name) || name.strip_prefix("user:").is_some_and(|n| !n.is_empty())
        }
        _ => true,
    });
    known.ok_or_else(|| {
        Failure::usage(match text {
            "saves" => "saves cannot be chosen yet".into(),
            _ => format!(
                "unknown part {}; one of updates, dlc, demo, mods, cheats, art, extras:NAME, where \
                 NAME is {} or user:YOUR_FOLDER",
                one_line(text),
                EXTRAS.join(", ")
            ),
        })
    })
}

/// The rows of the library, whatever goes.
fn library_rows(
    db: &mut LibraryDb,
    cache: &Cache,
    id: &str,
    todo: Option<Todo>,
) -> Result<Vec<DeviceRow>, Failure> {
    let query = RowsQuery {
        todo,
        limit: usize::MAX,
        ..RowsQuery::default()
    };
    let rows = rows_now(db, cache, id, &query)?.rows;
    Ok(rows.into_iter().filter(|r| r.library.is_some()).collect())
}

/// They are games of the library, or nothing is done.
fn known_games(db: &LibraryDb, games: &[String]) -> Result<(), Failure> {
    for id in games {
        if !is_in_library(db, id).map_err(failure)? {
            return Err(Failure::usage(format!(
                "no game {} in the library; see `coverly device compare --json`",
                one_line(id)
            )));
        }
    }
    Ok(())
}

/// The items as the library names them.
fn items(db: &LibraryDb, id: &str, args: &PickArgs) -> Result<Vec<(String, bool)>, Failure> {
    if args.items.is_empty() {
        return Ok(Vec::new());
    }
    let [game] = &args.games[..] else {
        return Err(Failure::usage("--item goes with one --game"));
    };
    let device = device(db, id)?;
    let of_game = std::slice::from_ref(game);
    let mut parts = game_parts(db, &device, Some(of_game)).map_err(failure)?;
    let there: Vec<Item> = parts.remove(game).map(|p| p.items).unwrap_or_default();
    (args.items.iter())
        .map(|text| {
            let (path, answer) = (text.rsplit_once('='))
                .ok_or_else(|| Failure::usage("--item is PATH=yes or PATH=no"))?;
            let take =
                yes_or_no(answer).map_err(|_| Failure::usage("--item is PATH=yes or PATH=no"))?;
            let path = path.replace('\\', "/");
            match there.iter().find(|i| i.rel == path) {
                Some(item) => Ok((item.rel.clone(), take != Take::No)),
                None => {
                    let names: Vec<String> = there
                        .iter()
                        .map(|i| format!("\n  {}", one_line(&i.rel)))
                        .collect();
                    Err(Failure::usage(format!(
                        "that game has no update or DLC {}{}",
                        one_line(&path),
                        names.concat()
                    )))
                }
            }
        })
        .collect()
}

fn games_text(n: usize) -> String {
    match n {
        1 => "1 game".into(),
        n => format!("{n} games"),
    }
}

pub fn pick(db: &mut LibraryDb, cache: &Cache, args: &PickArgs) -> Result<(), Failure> {
    let target = device(db, &args.id)?;
    let said = [
        (ChoicePart::Updates, args.updates),
        (ChoicePart::Dlc, args.dlc),
        (ChoicePart::Art, args.art),
    ];
    let answer = GameAnswer {
        parts: (said.into_iter())
            .filter_map(|(part, take)| Some((part, take?)))
            .collect(),
        items: items(db, &target.id, args)?,
        over_own: false,
    };
    let picked = if args.games.is_empty() {
        if let Some(system) = &args.system {
            if SystemDb::builtin().get(system).is_none() {
                return Err(Failure::usage(format!(
                    "unknown system {}; see `coverly systems`",
                    one_line(system)
                )));
            }
        }
        let (offline, versions) = locations(db)?;
        let query = RowsQuery {
            system: args.system.clone(),
            text: args.search.clone().unwrap_or_default(),
            versions,
            ..RowsQuery::default()
        };
        let stamp = rows_now(db, cache, &target.id, &query)?.stamp;
        let shown = Shown {
            query: &query,
            stamp: &stamp,
            except: &[],
        };
        pick_filter(db, &target.id, &offline, shown, !args.no, &answer)
    } else {
        known_games(db, &args.games)?;
        let mut games = args.games.clone();
        games.sort();
        games.dedup();
        pick_games(db, &target.id, &games, !args.no, &answer)
    }
    .map_err(failure)?;
    let name = one_line(&target.nickname);
    let mut out = match (picked.games, args.no) {
        (0, _) => "No game of the library matches, so nothing changed.\n".to_string(),
        (n, false) => format!("{} chosen for {name}.\n", games_text(n)),
        (n, true) => format!("{} no longer chosen for {name}.\n", games_text(n)),
    };
    say_kept(&mut out, &picked);
    finish(db, cache, &target.id, args.json, &picked, out)
}

fn say_kept(out: &mut String, picked: &Picked) {
    if picked.kept_own > 0 {
        let _ = writeln!(
            out,
            "{} had an answer of its own, and keeps it.",
            games_text(picked.kept_own)
        );
    }
}

/// What was chosen, and the space that everything takes.
fn finish(
    db: &mut LibraryDb,
    cache: &Cache,
    id: &str,
    json: bool,
    picked: &Picked,
    mut out: String,
) -> Result<(), Failure> {
    let query = RowsQuery::default();
    let view = rows_now(db, cache, id, &query)?;
    if json {
        return print_json(&json!({
            "device": id,
            "games": picked.games,
            "kept_own": picked.kept_own,
            "to_copy": view.to_copy,
            "to_update": view.to_update,
            "space": view.space,
        }));
    }
    let _ = writeln!(
        out,
        "To copy: {}. To update: {}.",
        view.to_copy, view.to_update
    );
    let unchecked = (view.counts.iter()).find(|(s, _)| **s == Status::Unchecked);
    if let Some((_, n)) = unchecked.filter(|(_, n)| **n > 0) {
        let _ = writeln!(
            out,
            "Not compared yet, so not in these figures: {}. See `coverly device compare`.",
            games_text(*n)
        );
    }
    out.push_str(&space_text(&view.space));
    out.push_str("Nothing was written on the device.\n");
    print_stdout(&out)
}

fn space_text(s: &Space) -> String {
    if s.games == 0 {
        return String::new();
    }
    let about = if s.sure && s.art == 0 { "" } else { "about " };
    let mut out = format!("They take {about}{}", human_bytes(s.adds + s.art));
    match s.free {
        None => out.push_str("; its free space is not known.\n"),
        Some(free) if s.short_by > 0 => {
            let _ = writeln!(
                out,
                " and do not fit: {} free, {} short.",
                human_bytes(free),
                human_bytes(s.short_by)
            );
        }
        Some(free) => {
            let _ = writeln!(out, " of the {} that are free.", human_bytes(free));
        }
    }
    if s.art_place != Some(ArtPlace::Card) {
        out.push_str("The covers are not counted: this device does not keep them on the card, or ");
        out.push_str("where is not known yet.\n");
    }
    out
}

pub fn missing(db: &mut LibraryDb, cache: &Cache, args: &MissingArgs) -> Result<(), Failure> {
    let target = device(db, &args.id)?;
    let mut take = Vec::new();
    for text in &args.take {
        match part(text)? {
            p @ (ChoicePart::Updates | ChoicePart::Dlc) => take.push(p),
            ChoicePart::Art => {
                return Err(Failure::usage(
                    "the covers that a device lacks are not known yet; --take is updates, dlc",
                ))
            }
            _ => return Err(Failure::usage("--take is updates, dlc")),
        }
    }
    known_games(db, &args.games)?;
    let rows: Vec<DeviceRow> = (library_rows(db, cache, &target.id, Some(Todo::Lacking))?)
        .into_iter()
        .filter(|r| {
            let id = r.library.as_ref().map(|l| &l.id);
            args.games.is_empty() || id.is_some_and(|id| args.games.contains(id))
        })
        .collect();
    if !take.is_empty() {
        // What lacks something else too stays without it.
        let mut by_rest: BTreeMap<Vec<ChoicePart>, Vec<String>> = BTreeMap::new();
        for r in &rows {
            let lacks = |p: &ChoicePart| r.missing.iter().any(|i| i.part == *p);
            if !take.iter().any(lacks) {
                continue;
            }
            let rest = [ChoicePart::Updates, ChoicePart::Dlc].into_iter();
            let rest = rest.filter(|p| lacks(p) && !take.contains(p)).collect();
            let ids = r.library.iter().map(|l| l.id.clone());
            by_rest.entry(rest).or_default().extend(ids);
        }
        let mut all = Picked::default();
        for (rest, games) in by_rest {
            let answer = GameAnswer {
                parts: rest.into_iter().map(|p| (p, Take::No)).collect(),
                ..GameAnswer::default()
            };
            let picked = pick_games(db, &target.id, &games, true, &answer).map_err(failure)?;
            all.games += picked.games;
            all.kept_own += picked.kept_own;
        }
        let mut out = match all.games {
            0 => "No game lacks that, so nothing changed.\n".to_string(),
            n => format!(
                "What {} lacked is chosen for {}.\n",
                games_text(n),
                one_line(&target.nickname)
            ),
        };
        say_kept(&mut out, &all);
        return finish(db, cache, &target.id, args.json, &all, out);
    }
    if args.json {
        let games: Vec<_> = (rows.iter())
            .filter_map(|r| {
                let l = r.library.as_ref()?;
                Some(json!({
                    "id": l.id,
                    "title": l.title,
                    "system_id": r.system_id,
                    "missing": r.missing,
                }))
            })
            .collect();
        return print_json(&json!({ "device": target.id, "games": games }));
    }
    if rows.is_empty() {
        return print_stdout("No game that is there lacks an update or a DLC of the library.\n");
    }
    let mut lines = vec![["GAME", "SYSTEM", "TITLE", "LACKS"]
        .map(String::from)
        .to_vec()];
    for r in &rows {
        let Some(l) = &r.library else { continue };
        let lacks: Vec<String> = (r.missing.iter())
            .map(|i| format!("{} ({})", one_line(&i.rel), human_bytes(i.bytes)))
            .collect();
        lines.push(vec![
            l.id.clone(),
            r.system_id.clone(),
            one_line(&l.title),
            lacks.join(", "),
        ]);
    }
    print_stdout(&format!(
        "{}\n{}. Choose it with --take updates,dlc, for all or with --game.\n",
        table::render(&lines),
        games_text(rows.len())
    ))
}

pub fn rules(db: &mut LibraryDb, cache: &Cache, args: &RulesArgs) -> Result<(), Failure> {
    let target = device(db, &args.id)?;
    if let Some(game) = &args.game {
        known_games(db, std::slice::from_ref(game))?;
    }
    // Everything is understood before anything changes.
    let mut changes: Vec<(ChoicePart, Option<Take>)> = Vec::new();
    for text in &args.take {
        let (name, all) = match text.strip_suffix("=all") {
            Some(name) => (name, true),
            None => (&**text, false),
        };
        let part = part(name)?;
        let take = match &part {
            ChoicePart::Updates if !all => Take::Latest,
            _ => Take::All,
        };
        changes.push((part, Some(take)));
    }
    for text in &args.skip {
        changes.push((part(text)?, Some(Take::No)));
    }
    for text in &args.inherit {
        changes.push((part(text)?, None));
    }
    for (i, (p, _)) in changes.iter().enumerate() {
        if changes[..i].iter().any(|(other, _)| other == p) {
            return Err(Failure::usage(format!("{} is said twice", p.key())));
        }
    }
    if let Some(games) = &args.games {
        take_all(db, &target.id, games == "all").map_err(failure)?;
    }
    let game = args.game.as_deref();
    for (part, take) in &changes {
        set_rule(db, &target.id, game, part, *take).map_err(failure)?;
        // A single item is part of what is forgotten.
        if let (Some(game), None) = (game, take) {
            forget_items(db, &target.id, game, part)?;
        }
    }
    let changed = args.games.is_some() || !changes.is_empty();
    show_rules(db, cache, args, &target.id, changed, &changes)
}

fn forget_items(
    db: &mut LibraryDb,
    id: &str,
    game: &str,
    part: &ChoicePart,
) -> Result<(), Failure> {
    let device = device(db, id)?;
    let of_game = [game.to_string()];
    let parts = game_parts(db, &device, Some(&of_game)).map_err(failure)?;
    let items = parts.get(game).into_iter().flat_map(|p| &p.items);
    for item in items.filter(|i| i.part == *part) {
        set_item(db, id, game, &item.rel, None).map_err(failure)?;
    }
    Ok(())
}

fn show_rules(
    db: &mut LibraryDb,
    cache: &Cache,
    args: &RulesArgs,
    id: &str,
    changed: bool,
    changes: &[(ChoicePart, Option<Take>)],
) -> Result<(), Failure> {
    let row = match &args.game {
        None => None,
        Some(game) => (library_rows(db, cache, id, None)?.into_iter())
            .find(|r| r.library.as_ref().is_some_and(|l| l.id == *game)),
    };
    let rules = load_rules(db, id).map_err(failure)?;
    let (system, game) = match (&row, &args.game) {
        (Some(r), Some(game)) => (&*r.system_id, &**game),
        (None, Some(game)) => ("", &**game),
        // No system and no game are named "": what the device says.
        _ => ("", ""),
    };
    let mut parts = vec![
        ChoicePart::Updates,
        ChoicePart::Dlc,
        ChoicePart::Demo,
        ChoicePart::Mods,
        ChoicePart::Cheats,
        ChoicePart::Art,
    ];
    parts.extend(rules.extras(game));
    let said: Vec<_> = (parts.into_iter())
        .map(|p| {
            let r = resolve(&rules, system, game, &p);
            (p, r)
        })
        .collect();
    let items: Vec<(&str, bool)> = rules.items_of(game).collect();
    if args.json {
        let parts: Vec<_> = (said.iter())
            .map(|(p, r)| {
                json!({
                    "part": p, "take": r.take, "from": r.from, "counted": is_counted(p),
                })
            })
            .collect();
        let items: Vec<_> = (items.iter())
            .map(|(rel, take)| json!({ "rel": rel, "take": take }))
            .collect();
        return print_json(&json!({
            "device": id,
            "game": args.game,
            "goes": row.as_ref().map(|r| r.goes),
            "all_games": rules.take_all,
            "parts": parts,
            "items": items,
            "with_own_answer": rules.exceptions().len(),
        }));
    }
    let mut out = String::new();
    match &row {
        Some(r) => {
            let title = r
                .library
                .as_ref()
                .map_or(String::new(), |l| one_line(&l.title));
            let goes = if r.goes.is_yes() {
                "goes"
            } else {
                "does not go"
            };
            let _ = writeln!(out, "{title} {goes}.\n");
        }
        None if args.game.is_some() => {}
        None => {
            let which = match rules.take_all {
                true => "Every game of the library goes",
                false => "Only the games that are chosen go",
            };
            let _ = writeln!(
                out,
                "{which}. {} with an answer of their own.\n",
                games_text(rules.exceptions().len())
            );
        }
    }
    let mut lines = vec![["PART", "GOES", "SAID BY"].map(String::from).to_vec()];
    for (p, r) in &said {
        let goes = match (r.take, p) {
            (Take::No, _) => "no",
            (Take::Latest, _) => "the latest",
            (Take::All, ChoicePart::Updates | ChoicePart::Dlc) => "all",
            (Take::All, _) => "yes",
        };
        let from = match r.from {
            From::Normal => "Coverly",
            From::Device => "the device",
            From::System => "the system",
            From::Game => "the game",
        };
        lines.push(vec![one_line(&p.key()), goes.into(), from.into()]);
    }
    out.push_str(&table::render(&lines));
    for (rel, take) in &items {
        let _ = writeln!(
            out,
            "{}: {}, said of it alone",
            one_line(rel),
            if *take { "yes" } else { "no" }
        );
    }
    if changes.iter().any(|(p, t)| !is_counted(p) && t.is_some()) {
        out.push_str(
            "\nWhat you say of mods, cheats and extras is kept, but Coverly does not count or \
             copy them yet.\n",
        );
    }
    if changed {
        out.push_str("\nChanged in Coverly. Nothing was written on the device.\n");
    }
    print_stdout(&out)
}
