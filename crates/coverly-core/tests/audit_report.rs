//! Audit reports on the realistic fixture: JSON and CSV snapshots.

mod common;

use std::path::Path;

use coverly_core::audit::{
    build_report, write_csv, write_csv_locations, AuditReport, LibraryAudit, LocationAudit,
};
use coverly_core::profiles::Media;
use coverly_core::scan::ScanOptions;
use coverly_core::systems::SystemDb;
use filetime::FileTime;
use serde_json::Value;
use walkdir_free::files;

use common::{profile, realistic_library, write};

/// 2023-11-14T22:13:20Z.
const FIXED_MTIME: i64 = 1_700_000_000;

/// The realistic fixture plus an orphan cover, every file dated
/// [`FIXED_MTIME`] so `modified` is stable.
fn fixture() -> tempfile::TempDir {
    let lib = realistic_library();
    write(lib.path(), "ROMS/SFC/Imgs/Old Game.png", "png");
    let time = FileTime::from_unix_time(FIXED_MTIME, 0);
    for file in files(lib.path()) {
        filetime::set_file_mtime(&file, time).unwrap();
    }
    lib
}

/// The audit with the CLI default media (`cover,screenshot,title`).
fn report(root: &Path) -> AuditReport {
    build_report(
        root,
        &profile("anbernic-stock"),
        &SystemDb::builtin(),
        &ScanOptions::default(),
        &Media::LEGACY,
    )
}

/// Rewrites every string of `value` so it does not depend on the temp
/// folder or the OS: the root becomes `<root>`, separators become `/`.
fn portable(value: &mut Value, root: &str) {
    match value {
        Value::String(s) => {
            let rest = s.strip_prefix(root).map(|rest| format!("<root>{rest}"));
            if let Some(rest) = rest {
                *s = rest;
            }
            *s = s.replace('\\', "/");
        }
        Value::Array(items) => items.iter_mut().for_each(|v| portable(v, root)),
        Value::Object(map) => map.values_mut().for_each(|v| portable(v, root)),
        _ => {}
    }
}

fn csv(report: &AuditReport, missing_only: bool) -> String {
    let mut out = Vec::new();
    write_csv(report, &mut out, missing_only).unwrap();
    String::from_utf8(out).unwrap().replace('\\', "/")
}

#[test]
fn report_json_snapshot() {
    let lib = fixture();
    let report = report(lib.path());
    let mut json = serde_json::to_value(&report).unwrap();
    portable(&mut json, &lib.path().to_string_lossy());
    insta::assert_json_snapshot!("report_json", json);
}

#[test]
fn report_totals() {
    let lib = fixture();
    let report = report(lib.path());
    let totals = &report.totals;
    assert_eq!(totals.systems_known, 3, "SFC, PS and MD");
    assert_eq!(totals.systems_unknown, 1, "APPS");
    assert_eq!(totals.roms, 4);
    assert_eq!(totals.missing.get(&Media::Cover), Some(&3));
    assert_eq!(totals.complete, 1, "only Zelda has every supported media");
    assert_eq!(totals.orphans, 1, "Old Game.png");
    assert_eq!(report.media, Media::LEGACY.to_vec());
}

#[test]
fn csv_snapshot() {
    let lib = fixture();
    insta::assert_snapshot!("report_csv", csv(&report(lib.path()), false));
}

#[test]
fn csv_missing_only_snapshot() {
    let lib = fixture();
    let text = csv(&report(lib.path()), true);
    assert!(text.contains("MARIO"));
    assert!(!text.contains("Zelda"));
    insta::assert_snapshot!("report_csv_missing_only", text);
}

#[test]
fn csv_quotes_fields_with_commas() {
    // `"` is not allowed in Windows file names; csv.rs unit-tests quotes.
    let lib = fixture();
    write(lib.path(), "ROMS/SFC/Tom, Jerry.sfc", "rom");
    let text = csv(&report(lib.path()), true);
    assert!(
        text.contains(",\"Tom, Jerry.sfc\",\"Tom, Jerry\","),
        "{text}"
    );
}

fn located(label: &str, report: AuditReport) -> LocationAudit {
    LocationAudit {
        id: format!("id-{label}"),
        label: label.into(),
        path: report.root.clone(),
        report,
    }
}

fn csv_of(parts: &[LocationAudit], missing_only: bool) -> String {
    let mut out = Vec::new();
    write_csv_locations(parts, &mut out, missing_only).unwrap();
    String::from_utf8(out).unwrap().replace('\\', "/")
}

#[test]
fn location_is_the_first_column() {
    let (a, b) = (fixture(), fixture());
    write(b.path(), "ROMS/SFC/Only B.sfc", "rom");
    let parts = [
        located("Mac", report(a.path())),
        located("SD", report(b.path())),
    ];
    let text = csv_of(&parts, false);
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].starts_with("location,system,folder,rel_path,"));
    assert_eq!(lines.iter().filter(|l| l.starts_with("Mac,")).count(), 4);
    assert_eq!(lines.iter().filter(|l| l.starts_with("SD,")).count(), 5);
    assert_eq!(lines.len(), 10, "one header");
    // Besides the column, each part is the audit of its folder.
    let own = csv(&parts[0].report, true);
    let mine: Vec<String> = csv_of(&parts[..1], true)
        .lines()
        .skip(1)
        .map(|l| l.strip_prefix("Mac,").unwrap().to_string())
        .collect();
    assert_eq!(mine, own.lines().skip(1).collect::<Vec<_>>());
}

#[test]
fn label_with_comma_or_leading_equals_is_escaped() {
    let lib = fixture();
    let text = csv_of(&[located("=1+1, SD", report(lib.path()))], false);
    assert!(text.contains("\n\"'=1+1, SD\","), "{text}");
}

#[test]
fn media_columns_are_the_union() {
    let (a, b) = (fixture(), fixture());
    let only = |root: &Path, media: &[Media]| {
        build_report(
            root,
            &profile("anbernic-stock"),
            &SystemDb::builtin(),
            &ScanOptions::default(),
            media,
        )
    };
    let text = csv_of(
        &[
            located("A", only(a.path(), &[Media::Cover])),
            located("B", only(b.path(), &[Media::Title, Media::Cover])),
        ],
        false,
    );
    let mut lines = text.lines();
    assert!(lines.next().unwrap().ends_with(",modified,cover,title"));
    assert!(lines
        .filter(|l| l.starts_with("A,"))
        .all(|l| l.ends_with(",unsupported")));
}

#[test]
fn a_library_audit_says_what_it_left_out() {
    let lib = fixture();
    let audit = LibraryAudit {
        locations: vec![located("Mac", report(lib.path()))],
        not_included: vec!["SD".into()],
    };
    let json = serde_json::to_value(&audit).unwrap();
    assert_eq!(json["not_included"][0], "SD");
    assert_eq!(json["locations"][0]["id"], "id-Mac");
    assert_eq!(json["locations"][0]["report"]["totals"]["roms"], 4);
}

/// Every file below a folder, without pulling `walkdir` into the tests.
mod walkdir_free {
    use std::fs;
    use std::path::{Path, PathBuf};

    pub fn files(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                out.extend(files(&path));
            } else {
                out.push(path);
            }
        }
        out
    }
}
