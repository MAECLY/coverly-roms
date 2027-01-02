//! `coverly library export FILE` and `coverly library import
//! FILE.coverly-library` (tanda D spec T19–T24). The export holds the
//! library database, unless `--no-art` the chosen images, and with
//! `--devices` the user's devices; never a game file, a console key or a credential. The import shows a preview
//! and writes nothing unless `--apply`; it only goes into a new or empty
//! library and sets the previous database file aside (never deleted).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use clap::Args;
use coverly_core::library::export::{
    apply_import, discard_preview, inspect, ExportError, ExportParts, ImportPreview, MatchState,
    EXPORT_EXT,
};
use coverly_core::volumes::OsVolumeResolver;
use serde_json::json;

use crate::{print_stdout, Failure};

#[derive(Debug, Args)]
pub(crate) struct ExportArgs {
    /// The file to write (`.coverly-library` is added when missing).
    file: PathBuf,
    /// Leave the chosen images out (smaller file).
    #[arg(long)]
    no_art: bool,
    /// Take your devices along: their names, their games and what you chose
    /// for them. No serial number nor path of this computer goes.
    #[arg(long)]
    devices: bool,
    /// Replace FILE when it exists.
    #[arg(long)]
    force: bool,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

fn fail(message: impl Into<String>) -> Failure {
    Failure {
        code: 1,
        message: message.into(),
    }
}

/// Exit 2 for what the user can fix by asking differently, 1 otherwise.
pub(crate) fn export_failure(e: ExportError) -> Failure {
    match e {
        ExportError::NotEmpty => Failure::usage(
            "library-not-empty: this library already has games; export it first, then import \
             into a new or empty library (--library-dir)",
        ),
        ExportError::Newer { found } => Failure::usage(format!(
            "library-newer: the copy comes from a newer Coverly (database version {found}); \
             update Coverly first"
        )),
        ExportError::Format(why) => fail(format!("import-format: {why}")),
        ExportError::WindowsName(_) => fail(crate::table::one_line(&format!("import-format: {e}"))),
        ExportError::Expired => fail("import-expired: inspect the file again"),
        ExportError::ForbiddenDir => Failure::usage(
            "forbidden-dir: a library copy never goes inside a location or Coverly's own folders",
        ),
        ExportError::TooLarge(what) => fail(format!(
            "export-too-large: {what} do not fit in one copy; export without the images (--no-art)"
        )),
        ExportError::Io(m) => fail(m),
        ExportError::Db(e) => crate::library::library_failure(e),
    }
}

/// `file` with the `.coverly-library` extension.
fn with_ext(file: &Path) -> PathBuf {
    if file.extension().and_then(|e| e.to_str()) == Some(EXPORT_EXT) {
        return file.to_path_buf();
    }
    let mut n = file.as_os_str().to_owned();
    n.push(format!(".{EXPORT_EXT}"));
    PathBuf::from(n)
}

/// Whether `path` is a library copy: a regular file named
/// `*.coverly-library` (a folder keeps meaning a folder import).
pub(crate) fn is_library_copy(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some(EXPORT_EXT)
        && std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

pub(crate) fn export(dir: &Path, args: &ExportArgs) -> Result<(), Failure> {
    let db = crate::library::open_db(dir)?;
    let dest = with_ext(&std::path::absolute(&args.file)?);
    if dest.symlink_metadata().is_ok() && !args.force {
        return Err(Failure::usage(format!(
            "{} exists; pass --force to replace it",
            dest.display()
        )));
    }
    let mut locations = Vec::new();
    for r in db
        .roots(&OsVolumeResolver)
        .map_err(crate::library::library_failure)?
    {
        if let Some(p) = r.path {
            locations.push(p);
        }
        locations.push(r.last_path);
    }
    let report = db
        .export_to(
            &dest,
            ExportParts {
                art: !args.no_art,
                devices: args.devices,
            },
            &crate::library::forbidden(dir),
            &locations,
            args.force,
        )
        .map_err(export_failure)?;
    if args.json {
        let text = serde_json::to_string_pretty(&report).map_err(|e| fail(e.to_string()))?;
        return print_stdout(&format!("{text}\n"));
    }
    let devices = (report.devices).map_or(String::new(), |n| format!(", {n} devices"));
    print_stdout(&format!(
        "exported {} games{devices} and {} images ({} bytes) to {}\n",
        report.games,
        report.art,
        report.bytes,
        report.path.display()
    ))
}

fn preview_text(p: &ImportPreview) -> String {
    let m = &p.manifest;
    let c = &p.counts;
    let mut out = format!(
        "«{}», exported by Coverly {} (unix {})\n",
        m.library.name, m.app_version, m.created_at
    );
    let _ = writeln!(
        out,
        "{} games, {} locations, {} collections, {} tags, {} images",
        c.games, c.locations, c.collections, c.tags, c.art
    );
    for l in &p.locations {
        let label = l
            .label
            .clone()
            .unwrap_or_else(|| l.last_path.display().to_string());
        let state = match &l.state {
            MatchState::Connected => "connected".to_string(),
            MatchState::Found { path } => format!("found at {}", path.display()),
            MatchState::Offline => "not connected: its games stay greyed out until you \
                                    update its path"
                .to_string(),
        };
        let _ = writeln!(out, "  {label} ({} games): {state}", l.games);
    }
    let _ = match p.devices.filter(|n| *n > 0) {
        Some(n) => writeln!(
            out,
            "{n} devices: when you connect each card, Coverly asks which one it is"
        ),
        None => writeln!(out, "your devices are not in this file: add them again"),
    };
    if p.devices_here > 0 {
        let _ = writeln!(
            out,
            "{} devices of the library that is here are set aside with it",
            p.devices_here
        );
    }
    if p.art_bad > 0 {
        let _ = writeln!(
            out,
            "{} images are damaged or not images, and will not be copied",
            p.art_bad
        );
    }
    out
}

fn preview_json(p: &ImportPreview) -> serde_json::Value {
    json!({
        "library": p.manifest.library,
        "created_at": p.manifest.created_at,
        "app_version": p.manifest.app_version,
        "counts": p.counts,
        "locations": p.locations,
        "devices": p.devices,
        "devices_here": p.devices_here,
        "art_bad": p.art_bad,
    })
}

/// `library import FILE.coverly-library [--apply] [--json]`.
pub(crate) fn import(dir: &Path, file: &Path, apply: bool, as_json: bool) -> Result<(), Failure> {
    let file = std::path::absolute(file)?;
    let existed = dir.exists();
    let now = crate::library_check::now_unix();
    let preview = match inspect(&file, dir, &OsVolumeResolver, now) {
        Ok(p) => p,
        Err(e) => {
            if !existed {
                let _ = std::fs::remove_dir(dir);
            }
            return Err(export_failure(e));
        }
    };
    if !apply {
        discard_preview(dir, &preview);
        if !existed {
            // Only removed when empty: nothing else was there.
            let _ = std::fs::remove_dir(dir);
        }
        if as_json {
            let mut v = preview_json(&preview);
            v["applied"] = json!(false);
            let text = serde_json::to_string_pretty(&v).map_err(|e| fail(e.to_string()))?;
            return print_stdout(&format!("{text}\n"));
        }
        let mut out = preview_text(&preview);
        out.push_str("dry run: nothing changed; run again with --apply to import\n");
        return print_stdout(&out);
    }
    let report = apply_import(
        dir,
        &preview,
        &OsVolumeResolver,
        &crate::library::forbidden(dir),
        now,
    )
    .map_err(export_failure)?;
    if as_json {
        let mut v = preview_json(&preview);
        v["applied"] = json!(true);
        v["report"] = serde_json::to_value(&report).map_err(|e| fail(e.to_string()))?;
        let text = serde_json::to_string_pretty(&v).map_err(|e| fail(e.to_string()))?;
        return print_stdout(&format!("{text}\n"));
    }
    let mut out = preview_text(&preview);
    let _ = writeln!(
        out,
        "imported: {} locations re-bound, {} not connected, {} images copied, {} skipped",
        report.rebound, report.offline, report.art_copied, report.art_skipped
    );
    if let Some(aside) = &report.aside {
        let _ = writeln!(
            out,
            "the previous library file was set aside at {}\nto go back, quit Coverly and put \
             that file back as library.sqlite3 in {}",
            aside.display(),
            dir.display()
        );
    }
    print_stdout(&out)
}
