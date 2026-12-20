//! `coverly library tag`: the library's free tags (tanda C spec §7.3):
//! list them with their game counts, rename, delete (asks first) and undo.
//! Tagging games is `coverly library game tag`.

use std::fmt::Write as _;
use std::path::Path;

use clap::{Args, Subcommand};
use coverly_core::library::tags::{Tag, TagError};
use coverly_core::library::LibraryDb;

use crate::library_play::tag_failure;
use crate::{print_stdout, Failure};

#[derive(Debug, Subcommand)]
pub(crate) enum TagCommand {
    /// Every tag with how many games have it.
    List(ListArgs),
    /// Rename a tag (its games keep it).
    Rename(RenameArgs),
    /// Delete a tag from every game (asks first; --yes without a
    /// terminal). Prints the undo id.
    Delete(DeleteArgs),
    /// Take back a tag change by the undo id it printed (the newest 50
    /// are kept).
    Undo(UndoArgs),
}

#[derive(Debug, Args)]
pub(crate) struct ListArgs {
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
pub(crate) struct RenameArgs {
    /// The tag's name now.
    #[arg(value_name = "NAME")]
    name: String,
    /// Its new name.
    #[arg(value_name = "NEW_NAME")]
    new_name: String,
}

#[derive(Debug, Args)]
pub(crate) struct DeleteArgs {
    #[arg(value_name = "NAME")]
    name: String,
    /// Delete without asking.
    #[arg(long)]
    yes: bool,
}

#[derive(Debug, Args)]
pub(crate) struct UndoArgs {
    #[arg(value_name = "UNDO_ID")]
    id: i64,
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

pub(crate) fn run(dir: &Path, cmd: &TagCommand) -> Result<(), Failure> {
    match cmd {
        TagCommand::List(a) => list(dir, a),
        TagCommand::Rename(a) => rename(dir, a),
        TagCommand::Delete(a) => delete(dir, a),
        TagCommand::Undo(a) => undo(dir, a),
    }
}

/// The tag named `name` (case and accents folded), or `unknown-tag`.
pub(crate) fn by_name(db: &LibraryDb, name: &str) -> Result<Tag, Failure> {
    db.tag_by_name(name)
        .map_err(tag_failure)?
        .ok_or_else(|| tag_failure(TagError::Unknown))
}

fn list(dir: &Path, args: &ListArgs) -> Result<(), Failure> {
    let db = super::library::open_db(dir)?;
    let tags = db.tags().map_err(tag_failure)?;
    let counts = db.tag_counts().map_err(tag_failure)?;
    if args.json {
        let v: Vec<serde_json::Value> = tags
            .iter()
            .map(|t| {
                serde_json::json!({
                    "id": t.id,
                    "name": t.name,
                    "games": counts.get(&t.id).copied().unwrap_or(0),
                })
            })
            .collect();
        let text = serde_json::to_string_pretty(&v).map_err(|e| Failure {
            code: 1,
            message: e.to_string(),
        })?;
        return print_stdout(&format!("{text}\n"));
    }
    if tags.is_empty() {
        return print_stdout("no tags yet; add one with `coverly library game tag --add NAME`\n");
    }
    let mut out = String::new();
    for t in &tags {
        let n = counts.get(&t.id).copied().unwrap_or(0);
        let games = if n == 1 { "game" } else { "games" };
        let _ = writeln!(out, "{}  ({n} {games})", t.name);
    }
    print_stdout(&out)
}

fn rename(dir: &Path, args: &RenameArgs) -> Result<(), Failure> {
    let mut db = super::library::open_db(dir)?;
    let tag = by_name(&db, &args.name)?;
    let undo = db
        .rename_tag(&tag.id, &args.new_name, now_unix())
        .map_err(tag_failure)?;
    let new = db.tag(&tag.id).map_err(tag_failure)?;
    print_stdout(&format!(
        "renamed {} to {}; undo id {undo} (`coverly library tag undo {undo}`)\n",
        tag.name, new.name
    ))
}

fn delete(dir: &Path, args: &DeleteArgs) -> Result<(), Failure> {
    use std::io::{BufRead as _, IsTerminal as _, Write as _};
    let mut db = super::library::open_db(dir)?;
    let tag = by_name(&db, &args.name)?;
    let stdin = std::io::stdin();
    if !args.yes && !stdin.is_terminal() {
        return Err(Failure::usage(
            "delete asks before deleting; pass --yes to delete without a terminal",
        ));
    }
    if !args.yes {
        let n = db
            .tag_counts()
            .map_err(tag_failure)?
            .get(&tag.id)
            .copied()
            .unwrap_or(0);
        eprint!(
            "Delete the tag {}? It comes off {n} games; the games stay. [y/N] ",
            tag.name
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
    let undo = db.delete_tag(&tag.id, now_unix()).map_err(tag_failure)?;
    print_stdout(&format!(
        "deleted {}; undo id {undo} (`coverly library tag undo {undo}`)\n",
        tag.name
    ))
}

fn undo(dir: &Path, args: &UndoArgs) -> Result<(), Failure> {
    let mut db = super::library::open_db(dir)?;
    let skipped = db.undo_tag(args.id).map_err(tag_failure)?;
    if skipped > 0 {
        return print_stdout(&format!(
            "undone; {skipped} games are no longer in the library and were left out\n"
        ));
    }
    print_stdout("undone\n")
}
