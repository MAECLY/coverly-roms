//! Coverly's own file on a card, as bytes (devices spec V45, V47): which
//! card it is, and an index of what was learned of its files. Any program
//! may have written it: a reader takes nothing from it on trust.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};

use super::evidence::{Evidence, FileEvidence};
use super::read::stays_beside;
use super::{is_left_out, Lineage};
use crate::paths::is_plain_name;
use crate::write::sha1_hex;

pub const FORMAT: u32 = 1;
/// How many of the indexes it comes from an index tells.
pub const ANCESTORS: usize = 64;
/// Most bytes of one copy of the index: two are under 4 MB.
pub const COPY_MOST: usize = 1_990_000;
pub const MOST_COMPRESSED: u64 = 8_000_000;
pub const MOST_EXPANDED: u64 = 64_000_000;
pub const MOST_ENTRIES: usize = 200_000;
/// Most bytes of a line, without its end.
pub const MOST_LINE: usize = 4_096;
/// Enough for the header line with its [`ANCESTORS`].
pub const HEAD: usize = 8_192;

/// More indexes than anybody writes: a number made to be the last one.
const MOST_NUMBER: u64 = u32::MAX as u64;
const DAY: i64 = 86_400;

const ES: &str = "Hecho por Coverly para reconocer esta tarjeta y leerla más rápido. \
                  Puedes borrarlo; no se pierde ningún juego.";
const EN: &str = "Made by Coverly to recognise this card and read it faster. \
                  You can delete it; no game is lost.";

/// 32 lowercase hexadecimal digits, at random.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CardId(String);

impl CardId {
    pub fn random() -> CardId {
        CardId(uuid::Uuid::new_v4().simple().to_string())
    }

    pub fn parse(s: &str) -> Option<CardId> {
        is_hex(s, 32).then(|| CardId(s.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn is_hex(s: &str, digits: usize) -> bool {
    s.len() == digits && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Which card it is, and what its disk was when that was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub id: CardId,
    pub total: Option<u64>,
    pub fat32: Option<bool>,
    /// The system that measured `total`: each counts in its own way.
    pub os: String,
}

/// What was learned of one file of a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexEntry {
    /// From the root of the card, with `/`.
    pub path: String,
    pub size: u64,
    pub mtime_ns: i64,
    /// When it was read, in days since 1970.
    pub day: i64,
    pub system: String,
    /// The folder of a game that is one.
    pub folder: Option<String>,
    pub items: Vec<Evidence>,
}

/// The first line of an index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub card: CardId,
    pub line: Lineage,
    pub files: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardIndex {
    pub head: Head,
    pub files: Vec<IndexEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parsed<T> {
    Ok(T),
    /// Ours, and not whole.
    Damaged,
    /// Of a later version of Coverly.
    Newer,
    /// Not ours.
    Foreign,
}

#[derive(Serialize, Deserialize)]
struct IdentityFile {
    coverly: u32,
    card: String,
    total: Option<u64>,
    fat32: Option<bool>,
    os: String,
    #[serde(default)]
    es: String,
    #[serde(default)]
    en: String,
}

#[derive(Serialize, Deserialize)]
struct HeadLine {
    coverly: u32,
    card: String,
    no: u64,
    sha1: String,
    files: usize,
    body: u64,
    expanded: u64,
    from: Vec<(u64, String)>,
}

#[derive(Serialize)]
struct LineOut<'a> {
    p: &'a str,
    s: u64,
    m: i64,
    d: i64,
    y: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    g: Option<&'a str>,
    e: Vec<Evidence>,
}

#[derive(Deserialize)]
struct LineIn {
    p: String,
    s: u64,
    m: i64,
    d: i64,
    y: String,
    #[serde(default)]
    g: Option<String>,
    /// A kind this version does not know is left out.
    #[serde(deserialize_with = "super::evidence::known_items")]
    e: Vec<Evidence>,
}

pub fn identity_bytes(i: &Identity) -> Vec<u8> {
    let file = IdentityFile {
        coverly: FORMAT,
        card: i.id.0.clone(),
        total: i.total,
        fat32: i.fat32,
        os: i.os.clone(),
        es: ES.into(),
        en: EN.into(),
    };
    let mut out = serde_json::to_vec_pretty(&file).expect("plain fields");
    out.push(b'\n');
    out
}

pub fn parse_identity(bytes: &[u8]) -> Parsed<Identity> {
    if let Some(other) = not_this_format(bytes) {
        return other;
    }
    let read = || {
        let file: IdentityFile = serde_json::from_slice(bytes).ok()?;
        Some(Identity {
            id: CardId::parse(&file.card)?,
            total: file.total,
            fat32: file.fat32,
            os: file.os,
        })
    };
    read().map_or(Parsed::Damaged, Parsed::Ok)
}

/// What can be told before reading the rest. `None`: ours, of this format.
fn not_this_format<T>(bytes: &[u8]) -> Option<Parsed<T>> {
    const MARK: &str = "\"coverly\":";
    if bytes.iter().all(|b| *b == 0) {
        return Some(Parsed::Damaged);
    }
    let start: String = (bytes.iter().take(64))
        .filter(|b| !b.is_ascii_whitespace())
        .map(|b| char::from(*b))
        .collect();
    if !start.starts_with('{') {
        return Some(Parsed::Foreign);
    }
    let Some(at) = start.find(MARK) else {
        // Cut before its version.
        let cut = MARK.starts_with(&start[1..]);
        return Some(if cut {
            Parsed::Damaged
        } else {
            Parsed::Foreign
        });
    };
    let after = &start[at + MARK.len()..];
    let digits = after.bytes().take_while(u8::is_ascii_digit).count();
    match after[..digits].parse::<u64>() {
        Ok(v) if v == u64::from(FORMAT) => None,
        Ok(0) => Some(Parsed::Damaged),
        Ok(_) => Some(Parsed::Newer),
        Err(_) if after.is_empty() => Some(Parsed::Damaged),
        Err(_) => Some(Parsed::Foreign),
    }
}

/// The bytes, their lineage, and how many entries did not fit. A path is
/// told once.
pub fn index_bytes(
    id: &CardId,
    before: Option<&Lineage>,
    files: &[IndexEntry],
) -> (Vec<u8>, Lineage, usize) {
    let mut sorted: Vec<&IndexEntry> = files.iter().filter(|f| says_something(f)).collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    sorted.dedup_by(|a, b| a.path == b.path);
    let all = sorted.len();
    let mut lines: Vec<Vec<u8>> = (sorted.into_iter())
        .filter(|f| is_inside(&f.path))
        .map(line_of)
        .filter(|l| l.len() <= MOST_LINE + 1)
        .take(MOST_ENTRIES)
        .collect();
    let mut expanded = 0;
    let fit = (lines.iter())
        .take_while(|l| {
            expanded += l.len() as u64;
            expanded <= MOST_EXPANDED
        })
        .count();
    lines.truncate(fit);
    let no = before.map_or(1, |b| b.no + 1);
    let from: Vec<(u64, String)> = (before.iter())
        .flat_map(|b| std::iter::once((b.no, b.sha1.clone())).chain(b.from.iter().cloned()))
        .take(ANCESTORS)
        .collect();
    loop {
        let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
        for line in &lines {
            z.write_all(line).expect("in memory");
        }
        let body = z.finish().expect("in memory");
        let mut head = HeadLine {
            coverly: FORMAT,
            card: id.0.clone(),
            no,
            sha1: String::new(),
            files: lines.len(),
            body: body.len() as u64,
            expanded: lines.iter().map(|l| l.len() as u64).sum(),
            from: from.clone(),
        };
        let line = |head: &HeadLine| {
            let mut out = serde_json::to_vec(head).expect("plain fields");
            out.push(b'\n');
            out
        };
        head.sha1 = sha1_of(&line(&head), &body);
        let mut out = line(&head);
        out.extend_from_slice(&body);
        if out.len() <= COPY_MOST || lines.is_empty() {
            let line = Lineage {
                no,
                sha1: head.sha1,
                from,
            };
            return (out, line, all - lines.len());
        }
        lines.truncate(lines.len() * COPY_MOST / out.len() * 95 / 100);
    }
}

fn line_of(f: &IndexEntry) -> Vec<u8> {
    let items = (f.items.iter().cloned())
        .map(|e| match e {
            Evidence::Full { crc32, read_at } => Evidence::Full {
                crc32,
                read_at: read_at.div_euclid(DAY) * DAY,
            },
            other => other,
        })
        .collect();
    let mut out = serde_json::to_vec(&LineOut {
        p: &f.path,
        s: f.size,
        m: f.mtime_ns,
        d: f.day,
        y: &f.system,
        g: f.folder.as_deref(),
        e: items,
    })
    .expect("plain fields");
    out.push(b'\n');
    out
}

/// Of the header line without its SHA-1, and of the body.
fn sha1_of(line: &[u8], body: &[u8]) -> String {
    sha1_hex(&[line, body].concat()).to_lowercase()
}

/// Whether it is a path from the root that never leaves it.
fn is_inside(path: &str) -> bool {
    path.split('/').all(is_plain_name)
}

/// An entry that may be told, whoever wrote it.
fn says_something(f: &IndexEntry) -> bool {
    let in_folder = f.folder.as_ref().is_none_or(|g| {
        (f.path.strip_prefix(g.as_str())).is_some_and(|r| r.len() > 1 && r.starts_with('/'))
    });
    let sheets = (f.items.iter()).all(|e| match e {
        Evidence::Sheet { names } => names.iter().all(|n| stays_beside(n)),
        _ => true,
    });
    in_folder && sheets && !is_left_out(&f.path)
}

/// Only the first line; what it says is not proven.
pub fn parse_head(bytes: &[u8]) -> Parsed<Head> {
    if let Some(other) = not_this_format(bytes) {
        return other;
    }
    head_of(bytes).map_or(Parsed::Damaged, |(_, head, _)| Parsed::Ok(head))
}

/// The header as it is written, what it says, and where the body starts.
fn head_of(bytes: &[u8]) -> Option<(HeadLine, Head, usize)> {
    let end = bytes.iter().take(HEAD).position(|b| *b == b'\n')?;
    let line: HeadLine = serde_json::from_slice(&bytes[..end]).ok()?;
    let mut last = line.no;
    let grows = line.from.iter().all(|(no, sha1)| {
        let older = *no < last;
        last = *no;
        older && *no > 0 && is_hex(sha1, 40)
    });
    let sound = (1..MOST_NUMBER).contains(&line.no)
        && is_hex(&line.sha1, 40)
        && line.from.len() <= ANCESTORS
        && grows
        && line.files <= MOST_ENTRIES
        && line.body <= MOST_COMPRESSED
        && line.expanded <= MOST_EXPANDED;
    if !sound {
        return None;
    }
    let head = Head {
        card: CardId::parse(&line.card)?,
        line: Lineage {
            no: line.no,
            sha1: line.sha1.clone(),
            from: line.from.clone(),
        },
        files: line.files,
    };
    Some((line, head, end + 1))
}

/// All of it, with its SHA-1 and its limits. `today`: days since 1970.
pub fn parse_index(bytes: &[u8], today: i64) -> Parsed<CardIndex> {
    if let Some(other) = not_this_format(bytes) {
        return other;
    }
    whole_index(bytes, today).map_or(Parsed::Damaged, Parsed::Ok)
}

fn whole_index(bytes: &[u8], today: i64) -> Option<CardIndex> {
    let (line, head, start) = head_of(bytes)?;
    let (first, body) = bytes.split_at(start);
    if body.len() as u64 != line.body {
        return None;
    }
    let written = format!("\"sha1\":\"{}\"", line.sha1);
    let first = std::str::from_utf8(first).ok()?;
    let blank = first.replacen(&written, "\"sha1\":\"\"", 1);
    if sha1_of(blank.as_bytes(), body) != line.sha1 {
        return None;
    }
    let mut lines = BufReader::new(ZlibDecoder::new(body).take(MOST_EXPANDED + 1));
    let (mut expanded, mut count) = (0u64, 0usize);
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    let mut one = Vec::new();
    loop {
        one.clear();
        let n = (lines.by_ref().take(MOST_LINE as u64 + 1))
            .read_until(b'\n', &mut one)
            .ok()?;
        if n == 0 {
            break;
        }
        expanded += n as u64;
        count += 1;
        if one.pop() != Some(b'\n') || count > line.files || expanded > line.expanded {
            return None;
        }
        let f: LineIn = serde_json::from_slice(&one).ok()?;
        if !is_inside(&f.p) || !seen.insert(f.p.clone()) {
            return None;
        }
        let entry = IndexEntry {
            path: f.p,
            size: f.s,
            mtime_ns: f.m,
            day: f.d,
            system: f.y,
            folder: f.g,
            items: f.e,
        };
        // A clock may be a day ahead, by its time zone.
        let past = |day: i64| (0..=today + 1).contains(&day);
        let read = (entry.items.iter()).all(|e| match e {
            Evidence::Full { read_at, .. } => past(read_at.div_euclid(DAY)),
            _ => true,
        });
        if past(entry.day) && read && says_something(&entry) {
            files.push(entry);
        }
    }
    (count == line.files && expanded == line.expanded).then_some(CardIndex { head, files })
}

impl IndexEntry {
    /// What the row of the file keeps: read at the start of that day.
    pub fn evidence(&self) -> FileEvidence {
        FileEvidence {
            at: self.day * DAY,
            settled: true,
            items: self.items.clone(),
        }
    }
}
