//! `coverly device template`: a few answers with a name, to start from
//! (devices spec V26 and §13). They only change Coverly's database.

use std::fmt::Write as _;

use clap::{Args, Subcommand};
use coverly_core::devices::choice::{ChoicePart, Take};
use coverly_core::devices::template::{
    apply, delete, save, template, templates, Exceptions, Template,
};
use coverly_core::library::LibraryDb;
use serde_json::json;

use crate::device::{device, failure, print_json};
use crate::device_choice::{games_text, take_text};
use crate::table::one_line;
use crate::{print_stdout, table, Failure};

#[derive(Debug, Subcommand)]
pub enum TemplateCommand {
    /// Coverly's templates and yours, and what each one says.
    List(ListArgs),
    /// Copy what a template says to a device, at once. The games you
    /// chose are the same.
    Apply(ApplyArgs),
    /// Keep what a device says now of its updates, DLC, pictures and demos.
    Save(SaveArgs),
    /// Forget one of your templates. No device changes.
    Delete(DeleteArgs),
}

#[derive(Debug, Args)]
pub struct ListArgs {
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
pub struct ApplyArgs {
    /// The device id (see `coverly device list`).
    id: String,
    /// The template: `minimal`, `small-card`, `full`, or the name of yours.
    #[arg(value_name = "TEMPLATE")]
    template: String,
    /// Take away also what systems, games and single files answer of those
    /// parts by themselves.
    #[arg(long)]
    drop_exceptions: bool,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
pub struct SaveArgs {
    /// The device id (see `coverly device list`).
    id: String,
    /// The name of the new template.
    name: String,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
pub struct DeleteArgs {
    /// Its name, or its id.
    #[arg(value_name = "TEMPLATE")]
    template: String,
}

pub fn run(db: &LibraryDb, command: &TemplateCommand) -> Result<(), Failure> {
    match command {
        TemplateCommand::List(a) => list(db, a),
        TemplateCommand::Apply(a) => apply_it(db, a),
        TemplateCommand::Save(a) => save_it(db, a),
        TemplateCommand::Delete(a) => {
            let found = find(db, &a.template)?;
            if found.built_in {
                return Err(Failure::usage(format!(
                    "{} is one of Coverly's, and stays",
                    found.id
                )));
            }
            let name = delete(db, &found.id).map_err(failure)?;
            print_stdout(&format!(
                "Deleted the template {}. No device changed.\n",
                one_line(&name)
            ))
        }
    }
}

fn find(db: &LibraryDb, which: &str) -> Result<Template, Failure> {
    template(db, which).map_err(failure)?.ok_or_else(|| {
        Failure::usage(format!(
            "no template {}; see `coverly device template list`",
            one_line(which)
        ))
    })
}

/// What is written to apply it.
fn called(t: &Template) -> String {
    one_line(if t.built_in { &t.id } else { &t.name })
}

fn list(db: &LibraryDb, args: &ListArgs) -> Result<(), Failure> {
    let all = templates(db).map_err(failure)?;
    if args.json {
        return print_json(&json!({ "templates": all }));
    }
    let mut lines = vec![["NAME", "UPDATES", "DLC", "PICTURES", "DEMOS", "WHOSE"]
        .map(String::from)
        .to_vec()];
    for t in &all {
        let says = |part: ChoicePart| {
            let said = t.parts.iter().find(|(p, _)| *p == part);
            said.map_or("as it is", |(p, take)| take_text(*take, p))
                .to_string()
        };
        lines.push(vec![
            called(t),
            says(ChoicePart::Updates),
            says(ChoicePart::Dlc),
            says(ChoicePart::Art),
            says(ChoicePart::Demo),
            if t.built_in { "Coverly's" } else { "yours" }.into(),
        ]);
    }
    print_stdout(&table::render(&lines))
}

/// `1 system and 2 games`; empty when nobody does.
fn who(e: &Exceptions) -> String {
    let systems = match e.systems.len() {
        1 => "1 system".into(),
        n => format!("{n} systems"),
    };
    match (e.systems.len(), e.games) {
        (0, 0) => String::new(),
        (0, n) => games_text(n),
        (_, 0) => systems,
        (_, n) => format!("{systems} and {}", games_text(n)),
    }
}

fn part_name(part: &ChoicePart) -> String {
    match part {
        ChoicePart::Updates => "Updates".into(),
        ChoicePart::Dlc => "DLC".into(),
        ChoicePart::Art => "Pictures".into(),
        ChoicePart::Demo => "Demos".into(),
        other => other.key(),
    }
}

fn apply_it(db: &LibraryDb, args: &ApplyArgs) -> Result<(), Failure> {
    let target = device(db, &args.id)?;
    let found = find(db, &args.template)?;
    let done = apply(db, &target.id, &found.id, args.drop_exceptions).map_err(failure)?;
    if args.json {
        return print_json(&json!({
            "device": target.id,
            "template": done.template,
            "changes": done.changes,
            "exceptions": done.exceptions,
            "exceptions_dropped": args.drop_exceptions,
        }));
    }
    let name = one_line(&target.nickname);
    let mut out = match done.changes.len() {
        0 => format!("{name} already says what {} does.\n", called(&found)),
        _ => format!("{name} says now what {} does:\n", called(&found)),
    };
    for c in &done.changes {
        let text = |take: Take| take_text(take, &c.part);
        let _ = writeln!(
            out,
            "  {}: {}, before {}",
            part_name(&c.part),
            text(c.after),
            text(c.before)
        );
    }
    let who = who(&done.exceptions);
    if !who.is_empty() {
        let _ = match args.drop_exceptions {
            true => writeln!(out, "Taken away: the answers of {who} on those parts."),
            false => writeln!(
                out,
                "Kept: the answers of {who} on those parts; --drop-exceptions takes them away."
            ),
        };
    }
    out.push_str("The games you chose are the same.");
    // A demo is a game of its own, so with them other games go.
    match (done.changes.iter()).find(|c| c.part == ChoicePart::Demo) {
        Some(c) if c.after == Take::No => out.push_str(" Demos no longer go with their game."),
        Some(_) => out.push_str(" Demos go now with their game."),
        None => {}
    }
    out.push_str("\nChanged in Coverly: nothing was written on the device.\n");
    print_stdout(&out)
}

fn save_it(db: &LibraryDb, args: &SaveArgs) -> Result<(), Failure> {
    let target = device(db, &args.id)?;
    let new = save(db, &target.id, &args.name).map_err(failure)?;
    if args.json {
        return print_json(&json!({ "template": new }));
    }
    let parts: Vec<String> = (new.parts.iter())
        .map(|(p, take)| format!("{}: {}", part_name(p), take_text(*take, p)))
        .collect();
    print_stdout(&format!(
        "Saved the template {}. {}.\n",
        one_line(&new.name),
        parts.join(", ")
    ))
}
