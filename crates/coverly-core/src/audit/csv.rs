//! CSV output of an [`AuditReport`] (RFC 4180 quoting, `\n` line ends).

use std::io::{self, Write};

use crate::art::ArtState;
use crate::csv_util::{media_name, write_row};
use crate::profiles::Media;

use super::{AuditReport, LocationAudit};

/// Writes one row per ROM of `report` to `w`, or only the ROMs missing at
/// least one audited media when `missing_only` is set.
///
/// Columns: `system,folder,rel_path,stem,size,modified`, then one column
/// per audited media (named as the media, e.g. `cover`) holding
/// `present`, `missing` or `unsupported`. `system` is empty for unknown
/// folders (which have no ROMs, so never appear).
pub fn write_csv<W: Write>(report: &AuditReport, mut w: W, missing_only: bool) -> io::Result<()> {
    write_row(&mut w, &header(&report.media))?;
    for row in rows(report, &report.media, missing_only) {
        write_row(&mut w, &row)?;
    }
    w.flush()
}

/// [`write_csv`] for several locations in one file: a `location` column
/// with each one's name comes first, and the media columns are those any
/// of them was audited for.
pub fn write_csv_locations<W: Write>(
    parts: &[LocationAudit],
    mut w: W,
    missing_only: bool,
) -> io::Result<()> {
    let mut media: Vec<Media> = Vec::new();
    for m in parts.iter().flat_map(|p| &p.report.media) {
        if !media.contains(m) {
            media.push(*m);
        }
    }
    let mut first = vec!["location".to_string()];
    first.extend(header(&media));
    write_row(&mut w, &first)?;
    for part in parts {
        for row in rows(&part.report, &media, missing_only) {
            let mut named = vec![part.label.clone()];
            named.extend(row);
            write_row(&mut w, &named)?;
        }
    }
    w.flush()
}

fn header(media: &[Media]) -> Vec<String> {
    ["system", "folder", "rel_path", "stem", "size", "modified"]
        .iter()
        .map(|s| s.to_string())
        .chain(media.iter().map(|m| media_name(*m)))
        .collect()
}

fn rows<'a>(
    report: &'a AuditReport,
    media: &'a [Media],
    missing_only: bool,
) -> impl Iterator<Item = Vec<String>> + 'a {
    report
        .systems
        .iter()
        .flat_map(|system| system.entries.iter().map(move |entry| (system, entry)))
        .filter(move |(_, entry)| !missing_only || entry.is_missing_any())
        .map(move |(system, entry)| {
            let mut row = vec![
                system.system_id.clone().unwrap_or_default(),
                system.folder.clone(),
                entry.rel_path.to_string_lossy().into_owned(),
                entry.stem.clone(),
                entry.size.to_string(),
                entry.modified.clone(),
            ];
            row.extend(media.iter().map(|m| {
                match entry.art.get(m) {
                    Some(ArtState::Present { .. }) => "present",
                    Some(ArtState::Missing) => "missing",
                    Some(ArtState::Unsupported) | None => "unsupported",
                }
                .to_string()
            }));
            row
        })
}
