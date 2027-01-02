//! `coverly device pick`, `missing` and `rules`: what goes on a device
//! (devices spec §6 and §13). They only change Coverly's database.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use clap::Args;
use coverly_core::cache::Cache;
use coverly_core::devices::choice::{
    is_in_library, load_rules, pick_games, prefer_ra, resolve, set_item, set_rule, set_system_goes,
    set_system_rule, take_all, ChoicePart, From, GameAnswer, Goes, Picked, Take,
};
use coverly_core::devices::draft::{on_device, ChoiceItem};
use coverly_core::devices::follow::{follow, followed_collections, Followed, FollowedCollection};
use coverly_core::devices::parts::{game_parts, Fit, Item};
use coverly_core::devices::space::Space;
use coverly_core::devices::view::{
    decide_games, outcome, pick_filter, Decide, Decision, DeviceRow, RowsQuery, Shown, Status,
    Tally, Todo, Will,
};
use coverly_core::devices::{ArtPlace, Device};
use coverly_core::library::collections::SystemKey;
use coverly_core::library::LibraryDb;
use coverly_core::systems::SystemDb;
use coverly_core::write::same_written;
use serde_json::json;

use crate::device::{device, failure, locations, print_json, rows_now, system_id};
use crate::library_collection::display_name;
use crate::table::{human_bytes, one_line};
use crate::{print_stdout, table, Failure};

/// The games are named one by one, or are the ones of a system or a search.
/// With --collection the device follows it: its games go, and the ones that
/// enter it later.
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
    /// Follow this collection of the library: a name (any case), its id or
    /// @favorites. What goes with its games is said with `coverly device
    /// rules`.
    #[arg(long, value_name = "COLLECTION", group = "which",
          conflicts_with_all = ["games", "system", "search", "updates", "dlc", "art", "items"])]
    collection: Option<String>,
    /// Stop taking them. What is on the device stays there.
    #[arg(long, conflicts_with_all = ["updates", "dlc", "art", "items"])]
    no: bool,
    /// Of the chosen ones where the device has another version: leave that
    /// one, and copy nothing.
    #[arg(long, conflicts_with_all = ["no", "both", "collection", "updates", "dlc", "art", "items"])]
    keep_theirs: bool,
    /// Of the chosen ones where the device has another version: have both,
    /// if their names are not the same.
    #[arg(long, conflicts_with_all = ["no", "collection", "updates", "dlc", "art", "items"])]
    both: bool,
    /// Which updates go with them.
    #[arg(long, value_name = "latest|all|none", value_parser = updates)]
    updates: Option<Take>,
    /// Whether their DLC goes.
    #[arg(long, value_name = "all|none", value_parser = all_or_none)]
    dlc: Option<Take>,
    /// Whether their cover goes.
    #[arg(long, value_name = "yes|no", value_parser = yes_or_no)]
    art: Option<Take>,
    /// One update, DLC or mod, by its path in the folder of the game
    /// (repeatable; with one --game). A mod goes only when it is said here:
    /// `coverly device rules ID --game GAME` lists them.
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
    /// Which games go: all of the library, or the ones that are chosen. With
    /// `--system`: `no`, so that only the ones that are chosen one by one do,
    /// or `inherit`.
    #[arg(long, value_name = "all|chosen|no|inherit",
          value_parser = ["all", "chosen", "no", "inherit"], conflicts_with = "game")]
    games: Option<String>,
    /// Of the games of this system only, by its id (`snes`, `ps2`…). A game
    /// with an answer of its own keeps it.
    #[arg(long, value_name = "SYSTEM", conflicts_with = "game")]
    system: Option<String>,
    /// Of this game of the library only, by its id.
    #[arg(long, value_name = "GAME")]
    game: Option<String>,
    /// Of a game with several versions, the one that is known to be compatible
    /// with RetroAchievements goes, unless you chose another by hand. It uses
    /// only what the library knows already.
    #[arg(long, value_name = "yes|no", value_parser = ["yes", "no"],
          conflicts_with_all = ["game", "system"])]
    prefer_ra: Option<String>,
    /// It goes (repeatable). One of updates, updates=all, dlc, demo, cheats,
    /// art, extras:manuals…; `updates` is only the latest.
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

/// What is said of cheats and extras is kept, and nothing uses it yet.
fn is_counted(part: &ChoicePart) -> bool {
    !matches!(part, ChoicePart::Cheats | ChoicePart::Extras(_))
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
        ChoicePart::Mods => false,
        _ => true,
    });
    known.ok_or_else(|| {
        Failure::usage(match text {
            "saves" => "saves cannot be chosen yet".into(),
            "mods" => {
                "mods are chosen one by one, with `coverly device pick ID --game GAME --item \
                       Mods/FILE=yes`"
                    .into()
            }
            _ => format!(
                "unknown part {}; one of updates, dlc, demo, cheats, art, extras:NAME, where NAME \
                 is {} or user:YOUR_FOLDER",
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
    query: &RowsQuery,
) -> Result<Vec<DeviceRow>, Failure> {
    let query = RowsQuery {
        limit: usize::MAX,
        ..query.clone()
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

/// What `--item` says, as the library names it.
#[derive(Default)]
struct Said {
    items: Vec<(String, bool)>,
    /// They are mods of a game that goes or is there already: as in its
    /// sheet, ticking one does not choose the game.
    only_mods: bool,
}

/// The items as the library names them.
fn items(db: &LibraryDb, id: &str, args: &PickArgs) -> Result<Said, Failure> {
    if args.items.is_empty() {
        return Ok(Said::default());
    }
    let [game] = &args.games[..] else {
        return Err(Failure::usage("--item goes with one --game"));
    };
    known_games(db, &args.games)?;
    let (offline, base) = locations(db, id)?;
    let on = on_device(db, id, &offline, &base, game).map_err(failure)?;
    let there: Vec<Item> = on.items.into_iter().map(|i| i.item).collect();
    let goes = on.goes.is_some_and(|g| g == Goes::AsIs || g.is_yes());
    let items = (args.items.iter())
        .map(|text| {
            let (path, answer) = (text.rsplit_once('='))
                .ok_or_else(|| Failure::usage("--item is PATH=yes or PATH=no"))?;
            let take =
                yes_or_no(answer).map_err(|_| Failure::usage("--item is PATH=yes or PATH=no"))?;
            let path = path.replace('\\', "/");
            let exact = there.iter().find(|i| i.rel == path);
            match exact.or_else(|| there.iter().find(|i| same_written(&i.rel, &path))) {
                Some(i) if i.part == ChoicePart::Mods && i.fit != Fit::Goes && take != Take::No => {
                    Err(Failure::usage(format!(
                        "{} stays in the library, as {}",
                        one_line(&i.rel),
                        why(i.fit.key())
                    )))
                }
                Some(item) => Ok((item.rel.clone(), take != Take::No)),
                None => {
                    let names: Vec<String> = there
                        .iter()
                        .map(|i| format!("\n  {}", one_line(&i.rel)))
                        .collect();
                    Err(Failure::usage(format!(
                        "that game has no update, DLC or mod {}{}{}",
                        one_line(&path),
                        if on.mods_away { AWAY } else { "" },
                        names.concat()
                    )))
                }
            }
        })
        .collect::<Result<Vec<(String, bool)>, Failure>>()?;
    let is_mod = |rel: &str| (there.iter()).any(|i| i.rel == rel && i.part == ChoicePart::Mods);
    Ok(Said {
        only_mods: goes && items.iter().all(|(rel, _)| is_mod(rel)),
        items,
    })
}

pub(crate) fn games_text(n: usize) -> String {
    match n {
        1 => "1 game".into(),
        n => format!("{n} games"),
    }
}

/// What is said of a game whose mods cannot be looked at.
const AWAY: &str = " (it has mods, in a location that is not connected)";

/// `1 update, 3 DLC and 1 mod`.
fn tally_text(t: Tally) -> String {
    let count = |n: usize, one: &str| match n {
        1 => format!("1 {one}"),
        n => format!("{n} {one}s"),
    };
    let mut all = Vec::new();
    if t.updates > 0 || (t.dlc, t.mods) == (0, 0) {
        all.push(count(t.updates, "update"));
    }
    if t.dlc > 0 {
        all.push(format!("{} DLC", t.dlc));
    }
    if t.mods > 0 {
        all.push(count(t.mods, "mod"));
    }
    match all.pop() {
        Some(last) if !all.is_empty() => format!("{} and {last}", all.join(", ")),
        last => last.unwrap_or_default(),
    }
}

/// Why something stays in the library.
fn why(key: &str) -> &'static str {
    match key {
        "installed-in-emulator" => "the emulator of the device installs it",
        "extract-first" => "it has to be extracted first",
        "not-supported" => "the emulator of the device does not use it",
        "no-emulator" => {
            "which emulator the device uses is not known; say it with `coverly device set \
             --emulator SYSTEM=EMULATOR`"
        }
        "in-archive" => "a patch goes only beside a game that is not in an archive",
        "not-on-discs" => "RetroArch applies no patch to a game on a disc",
        "other-there" => "there is another patch beside the game there; remove it first",
        "not-same" => "the game there is not the same as yours, or that is not known",
        "other-rom" => "it is for another version of the game",
        _ => "where the emulator of the device wants it is not known",
    }
}

/// What stays in the library, and why (spec V24).
fn stays_text<'a>(stays: impl IntoIterator<Item = (&'a &'static str, &'a Tally)>) -> String {
    let mut out = String::new();
    for (key, tally) in stays {
        let why = why(key);
        let _ = writeln!(
            out,
            "Stays in the library: {}, as {why}.",
            tally_text(*tally)
        );
    }
    out
}

fn known_system(system: Option<&str>) -> Result<Option<String>, Failure> {
    let systems = SystemDb::builtin();
    system.map(|s| system_id(&systems, s)).transpose()
}

pub fn pick(db: &mut LibraryDb, cache: &Cache, args: &PickArgs) -> Result<(), Failure> {
    let target = device(db, &args.id)?;
    if (args.search.as_ref()).is_some_and(|text| text.trim().is_empty()) {
        return Err(Failure::usage("--search needs a text"));
    }
    if let Some(collection) = &args.collection {
        return pick_collection(db, cache, args, &target, collection);
    }
    if args.keep_theirs || args.both {
        return decide(db, cache, args, &target);
    }
    let said = [
        (ChoicePart::Updates, args.updates),
        (ChoicePart::Dlc, args.dlc),
        (ChoicePart::Art, args.art),
    ];
    let Said { items, only_mods } = items(db, &target.id, args)?;
    let answer = GameAnswer {
        parts: (said.into_iter())
            .filter_map(|(part, take)| Some((part, take?)))
            .collect(),
        items,
        over_own: false,
    };
    if only_mods && answer.parts.is_empty() {
        for (item, take) in &answer.items {
            set_item(db, &target.id, &args.games[0], item, Some(*take)).map_err(failure)?;
        }
        let out = format!(
            "{} answered for {}.\n",
            match answer.items.len() {
                1 => "1 mod".into(),
                n => format!("{n} mods"),
            },
            one_line(&target.nickname)
        );
        return finish(db, cache, &target.id, args.json, Picked::default(), out);
    }
    let mut alone = 0;
    let picked = if args.games.is_empty() {
        let system = known_system(args.system.as_deref())?;
        let (offline, base) = locations(db, &target.id)?;
        let query = RowsQuery {
            system,
            text: args.search.clone().unwrap_or_default(),
            ..base
        };
        let stamp = rows_now(db, cache, &target.id, &query)?.stamp;
        let rows = library_rows(db, cache, &target.id, &query)?;
        alone = rows.iter().filter(|r| r.alone).count();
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
        let (_, base) = locations(db, &target.id)?;
        pick_games(db, &target.id, &games, !args.no, &answer, &base.followed)
    }
    .map_err(failure)?;
    let name = one_line(&target.nickname);
    let mut out = match (picked.games, args.no) {
        (0, true) if picked.freed + picked.refused > 0 => String::new(),
        (0, true) => "None of them was chosen, so nothing changed.\n".to_string(),
        (0, false) => "No game of the library matches, so nothing changed.\n".to_string(),
        (n, false) => format!("{} chosen for {name}.\n", games_text(n)),
        (n, true) => format!("{} no longer chosen for {name}.\n", games_text(n)),
    };
    if picked.freed > 0 {
        let _ = writeln!(
            out,
            "{} you removed there: no longer listed as such, and not taken.",
            games_text(picked.freed)
        );
    }
    if picked.refused > 0 {
        let _ = writeln!(
            out,
            "{} did not go because of their system: now they will not go if their system does \
             either.",
            games_text(picked.refused)
        );
    }
    say_kept(&mut out, &picked);
    if alone > 0 {
        let _ = writeln!(
            out,
            "{} without its game: not taken with the others. Choose it with --game.",
            match alone {
                1 => "1 update or DLC is".into(),
                n => format!("{n} updates or DLC are"),
            }
        );
    }
    finish(db, cache, &target.id, args.json, picked, out)
}

/// What to do where the device has another version.
fn decide(
    db: &mut LibraryDb,
    cache: &Cache,
    args: &PickArgs,
    target: &Device,
) -> Result<(), Failure> {
    let decision = match args.both {
        true => Decision::Both,
        false => Decision::KeepTheirs,
    };
    known_games(db, &args.games)?;
    let system = known_system(args.system.as_deref())?;
    // Compared again, if the library changed.
    rows_now(db, cache, &target.id, &RowsQuery::default())?;
    let (offline, base) = locations(db, &target.id)?;
    let query = RowsQuery {
        system,
        text: args.search.clone().unwrap_or_default(),
        todo: Some(Todo::ToDecide),
        ..base.clone()
    };
    let decided = if args.games.is_empty() {
        let stamp = rows_now(db, cache, &target.id, &query)?.stamp;
        let shown = Shown {
            query: &query,
            stamp: &stamp,
            except: &[],
        };
        decide_games(db, &target.id, &offline, Decide::Filter(shown), decision)
    } else {
        let of = Decide::Games(&args.games, &base);
        decide_games(db, &target.id, &offline, of, decision)
    }
    .map_err(failure)?;
    let name = one_line(&target.nickname);
    let mut out = match (decided.done, args.both) {
        (0, _) => "Nothing changed.\n".to_string(),
        (n, false) => format!("{}: {name} keeps the one it has.\n", games_text(n)),
        (n, true) => format!("{}: {name} will have both.\n", games_text(n)),
    };
    if decided.left > 0 {
        let _ = writeln!(
            out,
            "It cannot be so for {}: they do not wait for a decision, both have the same name, \
             they may be the same game (see `coverly device compare --check`), or the one of the \
             library seems incomplete.",
            games_text(decided.left)
        );
    }
    let picked = Picked {
        games: decided.done,
        ..Picked::default()
    };
    finish(db, cache, &target.id, args.json, picked, out)
}

/// The collection by its name; Favorites has none of its own.
fn name_of(c: &FollowedCollection) -> String {
    match c.system_key {
        Some(_) => "Favorites".into(),
        None => one_line(&c.name),
    }
}

/// The device follows one more collection, or one less.
fn pick_collection(
    db: &mut LibraryDb,
    cache: &Cache,
    args: &PickArgs,
    target: &Device,
    collection: &str,
) -> Result<(), Failure> {
    let c = db.collection_by_name(collection).map_err(|_| {
        Failure::usage(format!(
            "no collection {}; see `coverly library collection list`",
            one_line(collection)
        ))
    })?;
    if c.system_key == Some(SystemKey::Hidden) {
        return Err(Failure::usage("the hidden games are not a list to take"));
    }
    let before = followed_collections(db, &target.id).map_err(failure)?;
    let mut ids: Vec<String> = before.into_iter().map(|c| c.id).collect();
    let followed = ids.contains(&c.id);
    ids.retain(|id| *id != c.id);
    if !args.no {
        ids.push(c.id.clone());
    }
    follow(db, &target.id, &ids).map_err(failure)?;
    let (_, now) = locations(db, &target.id)?;
    let device = one_line(&target.nickname);
    let name = one_line(&display_name(&c));
    let mut out = match (args.no, followed) {
        (true, false) => format!("{device} did not follow {name}, so nothing changed.\n"),
        (true, true) => {
            format!("{device} no longer follows {name}. What is on the device stays there.\n")
        }
        (false, _) => {
            let games = (now.followed.collections().iter())
                .find(|f| f.id == c.id)
                .map_or(0, |f| f.games);
            format!(
                "{device} follows {name} ({}). Its games go, also the ones that enter it later, \
                 but not the ones you said no to.\n",
                games_text(games)
            )
        }
    };
    out.push_str(&unknown_text(&now.followed));
    finish(db, cache, &target.id, args.json, Picked::default(), out)
}

/// The collections with games whose disk is away.
fn unknown_text(followed: &Followed) -> String {
    (followed.collections().iter().filter(|c| c.unknown > 0))
        .map(|c| {
            format!(
                "Whether {} has {} is not known: their disk is not connected or could not be read.\n",
                name_of(c),
                games_text(c.unknown)
            )
        })
        .collect()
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
    mut picked: Picked,
    mut out: String,
) -> Result<(), Failure> {
    let query = RowsQuery::default();
    let view = rows_now(db, cache, id, &query)?;
    told(db, id, &mut picked)?;
    if json {
        return print_json(&json!({
            "device": id,
            "collections": view.followed,
            "games": picked.games,
            "freed": picked.freed,
            "kept_own": picked.kept_own,
            "to_copy": view.to_copy,
            "to_update": view.to_update,
            "to_decide": view.to_decide,
            "held": view.held,
            "picked": {
                "to_copy": picked.to_copy,
                "to_update": picked.to_update,
                "waiting": picked.waiting,
                "stays": picked.stays,
                "all_updates": picked.all_updates,
            },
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
            "{} not compared yet, so this may change. See `coverly device compare`.",
            match n {
                1 => "1 game is".into(),
                n => format!("{n} games are"),
            }
        );
    }
    if view.to_decide > 0 {
        let _ = writeln!(
            out,
            "Waiting for a decision, so not in these figures: {}. What the device has is \
             another version or format, or is not known to be the same. Say it with \
             `coverly device pick --keep-theirs` or `--both`.",
            games_text(view.to_decide)
        );
    }
    if view.held > 0 {
        let _ = writeln!(
            out,
            "You removed {} on the device: not copied again unless you choose them \
             with `coverly device pick --game`.",
            games_text(view.held)
        );
    }
    out.push_str(&stays_text(&picked.stays));
    if picked.all_updates > 0 {
        let _ = writeln!(
            out,
            "All the updates of {} go: which one is the newest is not known.",
            games_text(picked.all_updates)
        );
    }
    out.push_str(&space_text(&view.space));
    out.push_str("Nothing was written on the device.\n");
    print_stdout(&out)
}

fn told(db: &LibraryDb, id: &str, picked: &mut Picked) -> Result<(), Failure> {
    let (offline, base) = locations(db, id)?;
    outcome(db, id, &offline, &base, picked).map_err(failure)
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
    let there: Vec<DeviceRow> = (library_rows(db, cache, &target.id, &RowsQuery::default())?)
        .into_iter()
        .filter(|r| r.device.is_some())
        .filter(|r| {
            let id = r.library.as_ref().map(|l| &l.id);
            args.games.is_empty() || id.is_some_and(|id| args.games.contains(id))
        })
        .collect();
    if !take.is_empty() {
        // What lacks something else too stays without it.
        let mut by_rest: BTreeMap<Vec<ChoicePart>, Vec<String>> = BTreeMap::new();
        // What was chosen already stays as it was chosen.
        for r in there.iter().filter(|r| r.goes == Goes::AsIs) {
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
            let none = Followed::default();
            let picked =
                pick_games(db, &target.id, &games, true, &answer, &none).map_err(failure)?;
            all.games += picked.games;
            all.kept_own += picked.kept_own;
            all.ids.extend(picked.ids);
        }
        let mut now = all.clone();
        told(db, &target.id, &mut now)?;
        let mut out = match now.to_update {
            0 if all.games > 0 => String::new(),
            0 => "No game that is not chosen yet lacks that, so nothing changed.\n".to_string(),
            n => format!(
                "What {} lacked is chosen for {}.\n",
                games_text(n),
                one_line(&target.nickname)
            ),
        };
        say_kept(&mut out, &all);
        return finish(db, cache, &target.id, args.json, all, out);
    }
    let refused = there.iter().filter(|r| r.goes == Goes::Refused).count();
    let rows: Vec<&DeviceRow> = there.iter().filter(|r| !r.missing.is_empty()).collect();
    if args.json {
        let games: Vec<_> = (rows.iter())
            .filter_map(|r| {
                let l = r.library.as_ref()?;
                Some(json!({
                    "id": l.id,
                    "title": l.title,
                    "system_id": r.system_id,
                    "missing": r.missing,
                    "stays": r.stays,
                    "goes": r.goes,
                    "will": r.will,
                }))
            })
            .collect();
        return print_json(&json!({
            "device": target.id, "games": games, "refused": refused,
        }));
    }
    let mut stays: BTreeMap<&'static str, Tally> = BTreeMap::new();
    for i in there.iter().flat_map(|r| &r.stays) {
        let t = stays.entry(i.fit.key()).or_default();
        match i.part {
            ChoicePart::Updates => t.updates += 1,
            ChoicePart::Mods => t.mods += 1,
            _ => t.dlc += 1,
        }
    }
    let mut after = stays_text(&stays);
    if refused > 0 {
        let _ = writeln!(
            after,
            "You said no to {} that {} there: what it lacks is not shown.",
            games_text(refused),
            if refused == 1 { "is" } else { "are" }
        );
    }
    if rows.is_empty() {
        return print_stdout(&format!(
            "{} lacks an update or a DLC of the library that could go.\n{after}",
            if after.is_empty() {
                "No game that is there"
            } else {
                "No other game that is there"
            }
        ));
    }
    let mut lines = vec![["GAME", "SYSTEM", "TITLE", "LACKS", "STATE"]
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
            match r.will {
                Will::Complete => "already chosen",
                Will::Decide => "chosen, waits for a decision",
                _ => "not chosen",
            }
            .into(),
        ]);
    }
    print_stdout(&format!(
        "{}\n{}. Choose it with --take updates,dlc, for all or with --game.\n{after}",
        table::render(&lines),
        games_text(rows.len())
    ))
}

pub fn rules(db: &mut LibraryDb, cache: &Cache, args: &RulesArgs) -> Result<(), Failure> {
    let target = device(db, &args.id)?;
    if let Some(game) = &args.game {
        known_games(db, std::slice::from_ref(game))?;
    }
    let said_system = known_system(args.system.as_deref())?;
    match (args.games.as_deref(), &said_system) {
        (Some("all" | "chosen"), Some(_)) => {
            return Err(Failure::usage("with --system, --games is no or inherit"));
        }
        (Some("no" | "inherit"), None) => {
            return Err(Failure::usage("--games no and inherit need --system"));
        }
        _ => {}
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
    match (&args.games, &said_system) {
        (Some(games), Some(system)) => {
            set_system_goes(db, &target.id, system, games != "no").map_err(failure)?;
        }
        (Some(games), None) => take_all(db, &target.id, games == "all").map_err(failure)?,
        _ => {}
    }
    if let Some(on) = &args.prefer_ra {
        prefer_ra(db, &target.id, on == "yes").map_err(failure)?;
    }
    let game = args.game.as_deref();
    for (part, take) in &changes {
        match &said_system {
            Some(system) => set_system_rule(db, &target.id, system, part, *take),
            None => set_rule(db, &target.id, game, part, *take),
        }
        .map_err(failure)?;
        // A single item is part of what is forgotten.
        if let (Some(game), None) = (game, take) {
            forget_items(db, &target.id, game, part)?;
        }
    }
    let changed = args.games.is_some() || args.prefer_ra.is_some() || !changes.is_empty();
    show_rules(
        db,
        cache,
        args,
        said_system.as_deref(),
        &target.id,
        changed,
        &changes,
    )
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

pub(crate) fn take_text(take: Take, part: &ChoicePart) -> &'static str {
    match (take, part) {
        (Take::No, _) => "no",
        (Take::Latest, _) => "the latest",
        (Take::All, ChoicePart::Updates | ChoicePart::Dlc) => "all",
        (Take::All, _) => "yes",
    }
}

fn show_rules(
    db: &mut LibraryDb,
    cache: &Cache,
    args: &RulesArgs,
    of_system: Option<&str>,
    id: &str,
    changed: bool,
    changes: &[(ChoicePart, Option<Take>)],
) -> Result<(), Failure> {
    let followed = locations(db, id)?.1.followed;
    let row = match &args.game {
        None => None,
        Some(game) => (library_rows(db, cache, id, &RowsQuery::default())?.into_iter())
            .find(|r| r.library.as_ref().is_some_and(|l| l.id == *game)),
    };
    let rules = load_rules(db, id).map_err(failure)?;
    let (system, game) = match (&row, &args.game) {
        (Some(r), Some(game)) => (&*r.system_id, &**game),
        (None, Some(game)) => ("", &**game),
        // No system and no game are named "": what is over them says.
        _ => (of_system.unwrap_or_default(), ""),
    };
    let mut parts = vec![
        ChoicePart::Updates,
        ChoicePart::Dlc,
        ChoicePart::Demo,
        ChoicePart::Cheats,
        ChoicePart::Art,
    ];
    parts.extend(rules.extras(system, game));
    let said: Vec<_> = (parts.into_iter())
        .map(|p| {
            let r = resolve(&rules, system, game, &p);
            (p, r)
        })
        .collect();
    let items: Vec<(&str, bool)> = rules.items_of(game).collect();
    let (mods, mods_away) = match &args.game {
        Some(game) => {
            let (offline, base) = locations(db, id)?;
            let on = on_device(db, id, &offline, &base, game).map_err(failure)?;
            let mods = on
                .items
                .into_iter()
                .filter(|i| i.item.part == ChoicePart::Mods);
            (mods.collect(), on.mods_away)
        }
        None => (Vec::new(), false),
    };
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
            "system": of_system,
            "goes": match of_system {
                Some(system) => json!(!rules.system_says_no(system)),
                None => json!(row.as_ref().map(|r| r.goes)),
            },
            "systems": rules.systems(),
            "all_games": rules.take_all,
            "prefer_ra": rules.prefer_ra,
            "collections": followed,
            "parts": parts,
            "items": items,
            "mods": mods,
            "mods_away": mods_away,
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
            let by = (followed.collections().iter()).find(|c| Some(&c.id) == r.collection.as_ref());
            let goes = match by {
                Some(c) => format!("goes, by the collection {}", name_of(c)),
                None if r.goes.is_yes() => "goes".into(),
                None if r.goes == Goes::SystemNo => {
                    "does not go, because its system does not go".into()
                }
                None => "does not go".into(),
            };
            let _ = writeln!(out, "{title} {goes}.\n");
        }
        None if args.game.is_some() => {}
        None if of_system.is_some() => {
            let _ = match rules.system_says_no(system) {
                true => writeln!(
                    out,
                    "The games of {system} do not go, but for the ones that are chosen one by \
                     one.\n"
                ),
                false => writeln!(out, "The games of {system} go as the device says.\n"),
            };
        }
        None => {
            let which = match rules.take_all {
                true => "Every game of the library goes",
                false if !followed.collections().is_empty() => {
                    "Only the games that are chosen go, and the ones of the collections it follows"
                }
                false => "Only the games that are chosen go",
            };
            let _ = writeln!(
                out,
                "{which}. {} with an answer of their own.",
                games_text(rules.exceptions().len())
            );
            if rules.prefer_ra {
                out.push_str(
                    "Of several versions of a game, the one compatible with RetroAchievements \
                     goes.\n",
                );
            }
            let own: Vec<&str> = rules.systems().into_iter().collect();
            if !own.is_empty() {
                let of = match own.len() {
                    1 => "1 system with an answer of its own".into(),
                    n => format!("{n} systems with an answer of their own"),
                };
                let _ = writeln!(out, "{of}: {}.", own.join(", "));
            }
            for c in followed.collections() {
                let _ = writeln!(out, "Follows {} ({}).", name_of(c), games_text(c.games));
            }
            out.push_str(&unknown_text(&followed));
            out.push('\n');
        }
    }
    let mut lines = vec![["PART", "GOES", "SAID BY"].map(String::from).to_vec()];
    for (p, r) in &said {
        let goes = take_text(r.take, p);
        let from = match r.from {
            From::Normal => "Coverly",
            From::Device => "the device",
            From::System => "the system",
            From::Game => "the game",
        };
        lines.push(vec![one_line(&p.key()), goes.into(), from.into()]);
    }
    out.push_str(&table::render(&lines));
    let is_listed = |rel: &str| mods.iter().any(|m: &ChoiceItem| m.item.rel == rel);
    for (rel, take) in items.iter().filter(|(rel, _)| !is_listed(rel)) {
        let _ = writeln!(
            out,
            "{}: {}, said of it alone",
            one_line(rel),
            if *take { "yes" } else { "no" }
        );
    }
    if !mods.is_empty() {
        out.push_str("\nIts mods, that go only one by one:\n");
    }
    for m in &mods {
        let (rel, fit) = (one_line(&m.item.rel), m.item.fit);
        let _ = match (fit, m.item.on_device) {
            (_, Some(true)) => writeln!(out, "{rel}: on the device"),
            (Fit::Goes, _) => writeln!(out, "{rel}: {}", if m.take { "yes" } else { "no" }),
            _ => writeln!(out, "{rel}: stays in the library, as {}", why(fit.key())),
        };
    }
    if mods
        .iter()
        .any(|m| m.item.fit == Fit::Goes && !m.item.rel.ends_with(".msu"))
    {
        out.push_str(
            "With a patch beside a game, the emulator applies it by itself: the original no \
             longer starts there.\n",
        );
    }
    if mods_away {
        out.push_str("\nIt has mods, in a location that is not connected.\n");
    }
    if changes.iter().any(|(p, t)| !is_counted(p) && t.is_some()) {
        out.push_str(
            "\nWhat you say of cheats and extras is kept, but Coverly does not count or \
             copy them yet.\n",
        );
    }
    if changed {
        out.push_str("\nChanged in Coverly. Nothing was written on the device.\n");
    }
    print_stdout(&out)
}
