//! `coverly device sync`: what a copy to a device would write (devices spec
//! §8 and §13), and with `--apply` the copy. Without it, it only lists.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use clap::Args;
use coverly_core::cache::Cache;
use coverly_core::devices::both::{
    self, keep_answers, plan_both, then_bring, Answer, BothPlan, BothQuery, Conflict, ThenBring,
};
use coverly_core::devices::bring::{BringQuery, NotBroughtGame};
use coverly_core::devices::gather::Again;
use coverly_core::devices::identity::{resolve_storage, Answers, StorageMatch};
use coverly_core::devices::plan::{
    plan_sync, ArtQuery, DevicePlan, LeftOut, NoPictures, PlanQuery, PlannedGame, Warn,
};
use coverly_core::devices::view::RowsQuery;
use coverly_core::devices::{Device, DeviceError};
use coverly_core::library::LibraryDb;
use coverly_core::profiles::Profile;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::OsVolumeResolver;
use serde_json::json;

use crate::device::{
    answer, ask, device, failure, find_games, locations, print_json, read_through, rows_now,
    storage, Reading,
};
use crate::device_choice::games_text;
use crate::device_copy::{connected, copy, pictures_text, resume, Writing};
use crate::device_import::{self, Bringing};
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
    /// Also bring to the library what is only on the device, and tell what
    /// both do not agree on. Nothing comes, and nothing changes, unless an
    /// answer says so.
    #[arg(long, conflicts_with = "resume")]
    both_ways: bool,
    /// What to do with each conflict of a kind, as only-device=bring. With
    /// --both-ways and no answer, the kinds and their answers are listed
    /// (repeatable).
    #[arg(
        long = "answer",
        value_name = "KIND=ANSWER",
        value_parser = kind_answer,
        requires = "both_ways"
    )]
    answers: Vec<(Conflict, Answer)>,
    /// What to do with one game, whatever is said of its kind: its path on the
    /// device, or its id there or in the library (repeatable).
    #[arg(
        long = "answer-game",
        value_name = "GAME=ANSWER",
        value_parser = game_answer,
        requires = "both_ways"
    )]
    game_answers: Vec<(String, Answer)>,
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

fn answer_named(text: &str) -> Result<Answer, String> {
    Answer::parse(text).ok_or_else(|| {
        let all: Vec<&str> = Answer::ALL.iter().map(|a| a.as_str()).collect();
        format!("the answer is one of {}", all.join(", "))
    })
}

fn kind_answer(text: &str) -> Result<(Conflict, Answer), String> {
    let (kind, answer) = text.split_once('=').ok_or("it is KIND=ANSWER")?;
    let kind = Conflict::parse(kind).ok_or_else(|| {
        let all: Vec<&str> = Conflict::ALL.iter().map(|c| c.as_str()).collect();
        format!("the kind is one of {}", all.join(", "))
    })?;
    Ok((kind, answer_named(answer)?))
}

/// The name of a game may have a `=`, and an answer has none.
fn game_answer(text: &str) -> Result<(String, Answer), String> {
    let (game, answer) = text.rsplit_once('=').ok_or("it is GAME=ANSWER")?;
    Ok((game.to_string(), answer_named(answer)?))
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
    if args.both_ways {
        let both = Both {
            target: &target,
            card: &card,
            dir,
            cache,
            args,
            layout: &layout,
        };
        let data = args.apply.then(|| data_dir(args)).transpose()?;
        return both_ways(db, &both, &query, &answers, data.as_deref());
    }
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

/// What a command in both directions is about.
struct Both<'a> {
    target: &'a Device,
    card: &'a Path,
    dir: &'a Path,
    cache: &'a Cache,
    args: &'a SyncArgs,
    layout: &'a Profile,
}

/// The games that were answered for one by one, by their ids as they are shown.
fn answered(
    db: &mut LibraryDb,
    both: &Both,
) -> Result<std::collections::HashMap<String, Answer>, Failure> {
    let args = both.args;
    if args.game_answers.is_empty() {
        return Ok(Default::default());
    }
    let every = RowsQuery {
        limit: usize::MAX,
        ..RowsQuery::default()
    };
    let rows = rows_now(db, both.cache, &both.target.id, &every)?.rows;
    let mut out = std::collections::HashMap::new();
    for (said, answer) in &args.game_answers {
        // One that is gone from the device is only in the library.
        let gone = (rows.iter().filter(|r| r.device.is_none()))
            .filter_map(|r| r.library.as_ref())
            .find(|l| l.id == *said);
        let ids = match gone {
            Some(l) => vec![l.id.clone()],
            None => find_games(&rows, std::slice::from_ref(said), &both.target.id)?,
        };
        for id in ids {
            if out
                .insert(id, *answer)
                .is_some_and(|before| before != *answer)
            {
                return Err(Failure::usage(format!(
                    "{} has two answers",
                    one_line(said)
                )));
            }
        }
    }
    Ok(out)
}

/// Both directions: the copy first, and then, if it got to its end, what comes.
/// `data`: with --apply.
fn both_ways(
    db: &mut LibraryDb,
    both: &Both,
    copy: &PlanQuery,
    card_is: &Answers,
    data: Option<&Path>,
) -> Result<(), Failure> {
    let (target, args) = (both.target, both.args);
    let mut said = both::Answers {
        of_game: answered(db, both)?,
        ..both::Answers::default()
    };
    for (kind, answer) in &args.answers {
        if (said.of_kind.insert(*kind, *answer)).is_some_and(|before| before != *answer) {
            return Err(Failure::usage(format!(
                "--answer {} is there twice",
                kind.as_str()
            )));
        }
    }
    let none = std::collections::HashSet::new();
    let bring = BringQuery {
        systems: copy.systems,
        resolver: copy.resolver,
        layout: both.layout,
        also_incomplete: &none,
        other_name: &none,
        cancel: copy.cancel,
    };
    let query = BothQuery { copy: *copy, bring };
    let plan = plan_both(db, target, both.card, &said, &query).map_err(|e| match e {
        DeviceError::NotOffered { game } => Failure::usage(format!(
            "that answer is not one of those of {}; without answers, this command lists them",
            one_line(&game)
        )),
        e => failure(e),
    })?;
    let name = one_line(&target.nickname);
    let mut left = cannot_come(&plan, &said);
    let Some(data) = data else {
        return match args.json {
            true => print_json(&json!({
                "device": target.id,
                "left": left,
                "copy": {
                    "games": plan.copy.games,
                    "pictures": plan.copy.pictures,
                    "left": plan.copy.left,
                    "space": plan.copy.space,
                },
                "bring": device_import::plan_json(&plan.bring),
                "conflicts": plan.conflicts,
                "other_covers": plan.other_covers,
                "written": false,
            })),
            false => print_stdout(&both_text(&name, &target.id, &plan, &left)),
        };
    };
    // All that can be told before, before anything is written on either side.
    crate::device_copy::fits(&plan.copy, args.large)?;
    device_import::fits(&plan.bring, args.large)?;
    keep_answers(db, &target.id, &plan, &copy.base.followed).map_err(failure)?;
    let now = plan_sync(db, target, both.card, copy).map_err(failure)?;
    if now.stamp != plan.copy.stamp {
        return Err(Failure {
            code: 1,
            message: "the device or the library changed meanwhile. Nothing was written; try again"
                .into(),
        });
    }
    let w = Writing {
        library_dir: both.dir,
        data_dir: data,
        cache: both.cache,
        answers: card_is.clone(),
        yes: args.yes_this_card,
        json: args.json,
    };
    let copied = match now.is_empty() {
        true => None,
        false => Some(crate::device_copy::copy_told(db, target, &now, &w)?),
    };
    let then = match &copied {
        Some(c) if !c.whole && !plan.bring.is_empty() => Ok((ThenBring::CopyStopped, None)),
        other => device(db, &target.id).and_then(|fresh| {
            let report = other.as_ref().map(|c| &c.report);
            let then = then_bring(db, &fresh, both.card, &plan, report, &query.bring);
            Ok((then.map_err(failure)?, Some(fresh)))
        }),
    };
    let asked = device_import::Asked {
        games: plan.answers.bring.clone(),
        also_incomplete: plan.answers.also_incomplete.clone(),
        other_name: plan.answers.other_name.clone(),
    };
    let b = Bringing {
        library_dir: both.dir,
        data_dir: data,
        cache: both.cache,
        answers: card_is,
    };
    let (mut then_said, mut told, mut end) = (None, None, Ok(()));
    match then {
        // What was copied is told all the same.
        Err(e) => end = Err(e),
        Ok((ThenBring::Nothing, _)) => {}
        Ok((ThenBring::CopyStopped, _)) => then_said = Some("the copy did not get to its end"),
        Ok((ThenBring::Changed, _)) => {
            then_said = Some("the device or the library changed meanwhile")
        }
        Ok((ThenBring::Go { plan: now }, fresh)) => {
            let fresh = fresh.as_ref().unwrap_or(target);
            match device_import::bring(db, fresh, &now, &asked, &b) {
                Ok(t) => told = Some(t),
                Err(e) => end = Err(e),
            }
        }
    }
    // What the import told is not told twice.
    let in_told = told.as_ref().map_or(&[][..], |t| &t.left);
    let planned = plan.bring.left.iter().filter(|_| told.is_none());
    let others: Vec<NotBroughtGame> = (planned.cloned().chain(left))
        .filter(|g| !in_told.iter().any(|t| t.id == g.id))
        .collect();
    left = others;
    if args.json {
        print_json(&json!({
            "device": target.id,
            "copy": copied.as_ref().map(|c| &c.json),
            "bring": told.as_ref().map(|t| &t.json),
            "left": left,
            "not_brought_because": then_said,
            "written": true,
        }))?;
    } else {
        let mut out = copied.as_ref().map_or_else(
            || format!("Nothing to copy to {name}.\n"),
            |c| c.text.clone(),
        );
        match (&told, then_said) {
            (Some(t), _) => out.push_str(&t.text),
            (None, Some(why)) => {
                let _ = writeln!(
                    out,
                    "Nothing was brought to the library: {why}. To bring it: coverly device \
                     import {}",
                    target.id
                );
            }
            (None, None) if end.is_ok() => out.push_str("Nothing to bring to the library.\n"),
            (None, None) => {}
        }
        let all: Vec<NotBroughtGame> = in_told.iter().chain(&left).cloned().collect();
        out.push_str(&device_import::left_text(&all));
        out.push_str(&apart(&target.id, &plan));
        print_stdout(&out)?;
    }
    // The first thing that went wrong is the one to look at.
    copied.map_or(Ok(()), |c| c.end)?;
    end?;
    told.map_or(Ok(()), |t| t.end)?;
    match then_said {
        Some(why) => Err(Failure {
            code: 1,
            message: format!("nothing was brought: {why}"),
        }),
        None => device_import::all_came(&left),
    }
}

/// The games that were to come with the others of their kind, and cannot.
fn cannot_come(plan: &BothPlan, said: &both::Answers) -> Vec<NotBroughtGame> {
    let asked = |s: &both::Shown| {
        let of_kind = said.of_kind.get(&s.conflict);
        matches!(of_kind, Some(Answer::Bring | Answer::BringOtherName))
            && !said.of_game.contains_key(&s.id)
            && s.answer == Answer::Leave
    };
    (plan.conflicts.iter())
        .filter(|s| asked(s))
        .filter_map(|s| {
            Some(NotBroughtGame {
                id: s.id.clone(),
                title: s.title.clone(),
                system: s.system.clone(),
                why: s.not_brought.clone()?,
            })
        })
        .collect()
}

fn kind_text(kind: Conflict) -> &'static str {
    match kind {
        Conflict::OnlyDevice => "only on the device",
        Conflict::WasInLibrary => "only on the device; the library had it",
        Conflict::Changed => "it changed on the device",
        Conflict::ChangedBoth => "it changed on both sides",
        Conflict::OtherVersion => "another version in the library",
        Conflict::OtherFormat => "another format in the library",
        Conflict::Incomplete => "it seems incomplete on the device",
        Conflict::GoneFromDevice => "it was removed on the device",
        Conflict::Unsure => "it may be the library's or not",
        Conflict::NameTaken => "only on the device, and the library has something with its name",
    }
}

fn both_text(name: &str, id: &str, plan: &BothPlan, left: &[NotBroughtGame]) -> String {
    let mut out = format!("To the device\n\n{}", copy_text(name, &plan.copy));
    let _ = write!(
        out,
        "\nTo the library\n\n{}",
        device_import::plan_text(&plan.bring, name)
    );
    let left: Vec<NotBroughtGame> = plan.bring.left.iter().chain(left).cloned().collect();
    out.push_str(&device_import::left_text(&left));
    if !plan.conflicts.is_empty() {
        let mut lines = vec![["KIND", "GAME", "ANSWER", "MAY BE"]
            .map(String::from)
            .to_vec()];
        for c in &plan.conflicts {
            let offers: Vec<&str> = c.offers.iter().map(|a| a.as_str()).collect();
            lines.push(vec![
                c.conflict.as_str().into(),
                format!("{} ({})", one_line(&c.title), c.system),
                c.answer.as_str().into(),
                offers.join(", "),
            ]);
        }
        let _ = writeln!(
            out,
            "\nWhat both do not agree on\n\n{}",
            table::render(&lines)
        );
        for kind in Conflict::ALL {
            if plan.conflicts.iter().any(|c| c.conflict == *kind) {
                let _ = writeln!(out, "  {}: {}", kind.as_str(), kind_text(*kind));
            }
        }
        out.push_str(
            "Say it with --answer KIND=ANSWER, or with --answer-game GAME=ANSWER. Without an \
             answer, each one stays as it is.\n",
        );
    }
    if plan.other_covers > 0 {
        let _ = writeln!(
            out,
            "{} with another cover on the device: it stays as it is.",
            games_text(plan.other_covers)
        );
    }
    out.push_str(&apart(id, plan));
    out.push_str("\nNothing was written; use --apply to do it.\n");
    out
}

/// The answers that have a command of their own, which is not run here.
fn apart(id: &str, plan: &BothPlan) -> String {
    let all = [
        (
            &plan.answers.change,
            "change",
            "To put the library's in its place",
        ),
        (
            &plan.answers.remove,
            "remove",
            "To remove them from the device",
        ),
    ];
    let mut out = String::new();
    for (games, command, what) in all {
        if !games.is_empty() {
            let games: Vec<String> = games.iter().map(|g| format!("--game {g}")).collect();
            let _ = writeln!(
                out,
                "\n{what}, which is not done here:\n  coverly device {command} {id} {}",
                games.join(" ")
            );
        }
    }
    for game in &plan.answers.pair {
        let _ = writeln!(
            out,
            "\nTo say which game it is, which is not done here:\n  coverly device pair {id} {game} \
             LIBRARY_GAME"
        );
    }
    out
}

fn text(name: &str, plan: &DevicePlan) -> String {
    let mut out = copy_text(name, plan);
    out.push_str("\nNothing was written on the device; use --apply to copy.\n");
    out
}

fn copy_text(name: &str, plan: &DevicePlan) -> String {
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
