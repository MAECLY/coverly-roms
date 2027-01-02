//! `coverly`: command-line interface of Coverly ROMs.
//!
//! Exit codes: 0 ok (`organize` too when files stay in place), 1 I/O,
//! cache or job error (or no app folders), 2 bad usage (including an
//! unknown layout or system id), 3 library root or organise source not
//! found or not a folder, 4 no layout profile detected and none given
//! (never for `organize`), 5 paused: offline, rate limited, or the library
//! volume is full / read-only, 6 an update was refused (bad or missing
//! signature, or this build has no update key). `catalog switch update`
//! with the catalogue setting off is bad usage (2).
//!
//! `integrations` (spec D20): 1 also when a connection test says
//! `invalid`, `missing` or `unavailable`, or the keychain fails or is off;
//! 2 also for an unknown or planned integration id, a service without
//! credentials or test, a secret given as an argument, and `forget`
//! without a terminal or `--yes`; 5 also when a test says `offline` or
//! `rate-limited`.
//!
//! Defaults come from the app's settings file (read-only; see
//! [`settings::SETTINGS_ENV`]); flags override them.

mod audit;
mod catalog;
mod covers;
mod dedupe;
mod device;
mod device_all;
mod device_choice;
mod device_copy;
mod device_import;
mod device_remove;
mod device_sync;
mod device_template;
mod fill;
mod integrations;
mod keys;
mod library;
mod library_check;
mod library_collection;
mod library_export;
mod library_game;
mod library_play;
mod library_storage;
mod library_tag;
mod organize;
mod profile;
mod settings;
mod table;
mod undo;
mod update;

use std::io::{self, Write};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use coverly_core::profiles::custom::all_profiles;
use coverly_core::profiles::Media;
use coverly_core::systems::SystemDb;

#[derive(Debug, Parser)]
#[command(name = "coverly", version, about = "Audit and fill ROM cover art")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Report which ROMs of a library lack cover, screenshot or title art
    /// (read-only).
    Audit(audit::AuditArgs),
    /// Consoles and cards: add one and compare its games with the library.
    /// Nothing is written on them.
    Device(device::DeviceArgs),
    /// Manage the optional, downloaded name catalogues (the Switch one
    /// today: status, update, remove).
    Catalog(catalog::CatalogArgs),
    /// Show the pictures that are where the frontend does not look, and
    /// move them to the folder it reads (dry run unless --apply).
    Covers(covers::CoversArgs),
    /// Find the same game stored more than once inside one system, show
    /// which copy stays and set the others aside (dry run unless --apply).
    Dedupe(Box<dedupe::DedupeArgs>),
    /// Fill missing art from the enabled sources (dry run unless --apply).
    Fill(Box<fill::FillArgs>),
    /// Manage the accounts and keys of online services (values are never
    /// printed).
    Integrations(integrations::IntegrationsArgs),
    /// The library on this computer: its roots, what they hold, and
    /// imports into it (copies unless --move).
    Library(Box<library::LibraryArgs>),
    /// Sort a pile of loose ROMs into one folder per system (dry run
    /// unless --apply).
    Organize(Box<organize::OrganizeArgs>),
    /// List the built-in and custom layout profiles.
    Profiles,
    /// List the known systems and their folder aliases.
    Systems,
    /// Undo the last job (fill, organise, covers…), or the one given with --job.
    Undo(undo::UndoArgs),
    /// Check for a newer coverly, or install it (verified with minisign).
    Update(update::UpdateArgs),
}

/// A failure with its exit code and a message for stderr.
#[derive(Debug)]
pub struct Failure {
    /// Process exit code.
    pub code: u8,
    /// Printed as `error: <message>`.
    pub message: String,
}

impl Failure {
    /// Bad usage that clap could not catch (exit 2).
    pub fn usage(message: impl Into<String>) -> Failure {
        Failure {
            code: 2,
            message: message.into(),
        }
    }
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Failure {
        Failure {
            code: 1,
            message: e.to_string(),
        }
    }
}

fn main() -> ExitCode {
    debug_assert!(!coverly_core::VERSION.is_empty());
    // Silences panics caught inside archive decoders (S1); others still print.
    coverly_core::archive::guard::install_panic_hook();
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Audit(args) => audit::run(&args),
        Command::Catalog(args) => catalog::run(&args),
        Command::Covers(args) => covers::run(&args),
        Command::Dedupe(args) => dedupe::run(&args),
        Command::Device(args) => device::run(&args),
        Command::Fill(args) => fill::run(&args),
        Command::Integrations(args) => integrations::run(&args),
        Command::Library(args) => library::run(&args),
        Command::Organize(args) => organize::run(&args),
        Command::Undo(args) => undo::run(&args),
        Command::Update(args) => update::run(&args),
        Command::Profiles => print_stdout(&profiles_table()),
        Command::Systems => print_stdout(&systems_table()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("error: {}", table::terminal_safe(&failure.message));
            ExitCode::from(failure.code)
        }
    }
}

/// Writes `text` to stdout; a closed pipe (`coverly … | head`) is not an
/// error.
pub fn print_stdout(text: &str) -> Result<(), Failure> {
    let mut out = io::stdout().lock();
    let text = table::terminal_safe(text);
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(e) if e.kind() != io::ErrorKind::BrokenPipe => Err(e.into()),
        _ => Ok(()),
    }
}

/// The serialised name of a media, e.g. `cover`.
pub fn media_name(media: Media) -> &'static str {
    media.key()
}

fn profiles_table() -> String {
    let mut rows = vec![vec![
        "ID".to_string(),
        "NAME".to_string(),
        "ROMS-ROOT".to_string(),
        "MEDIA".to_string(),
        "KIND".to_string(),
    ]];
    for (p, builtin) in all_profiles(&settings::load_cli_settings().custom) {
        let media: Vec<&str> = Media::ALL
            .iter()
            .filter(|m| p.slot(**m).is_some())
            .map(|m| media_name(*m))
            .collect();
        let roms_root = if p.roms_root.is_empty() {
            ".".to_string()
        } else {
            p.roms_root.clone()
        };
        let kind = if builtin { "built-in" } else { "custom" };
        rows.push(vec![p.id, p.name, roms_root, media.join(","), kind.into()]);
    }
    table::render(&rows)
}

fn systems_table() -> String {
    let db = SystemDb::builtin();
    let mut rows = vec![vec![
        "ID".to_string(),
        "NAME".to_string(),
        "ALIASES".to_string(),
    ]];
    for s in db.all() {
        rows.push(vec![s.id.clone(), s.name.clone(), s.aliases.join(", ")]);
    }
    table::render(&rows)
}
