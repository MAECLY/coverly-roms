//! Reads one of GameTDB's own lists: a ZIP with one XML of every game of a
//! console (block 3.1, tanda 2 §4.3, §5.6). The file is downloaded, so it
//! is hostile until read: one entry, bounded on every side, streamed, no
//! document type that declares anything and no entity but the predefined
//! ones. The entry's name never becomes a path.

use std::cell::Cell;
use std::io::{self, BufReader, Read, Seek};

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use serde::{Deserialize, Serialize};

use super::fields::PartialDate;
use crate::sources::clean_text;

/// One game of a GameTDB list, reduced to what Coverly shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GametdbGame {
    pub id: String,
    /// `(language, title)`, the language as GameTDB writes it (`EN`).
    pub names: Vec<(String, String)>,
    pub developer: Option<String>,
    pub publisher: Option<String>,
    pub date: Option<PartialDate>,
    pub genres: Vec<String>,
    /// Most players at one console.
    pub players: Option<u8>,
    /// `(organisation, value)`: `("ESRB", "E")`.
    pub rating: Option<(String, String)>,
    /// Upper case codes: `EN`, `FR`.
    pub languages: Vec<String>,
    /// `NTSC-U`, `PAL`, `NTSC-J`…
    pub region: Option<String>,
}

/// Bounds of one list (spec §5.6).
#[derive(Clone, Copy, Debug)]
pub struct GametdbLimits {
    pub max_packed: u64,
    pub max_unpacked: u64,
    pub max_ratio: u64,
    pub max_depth: usize,
    /// Longest text, tag, comment or CDATA section.
    pub max_text: usize,
    pub max_games: usize,
}

impl Default for GametdbLimits {
    fn default() -> GametdbLimits {
        GametdbLimits {
            max_packed: 64 << 20,
            max_unpacked: 300 << 20,
            max_ratio: 100,
            max_depth: 16,
            max_text: 64 << 10,
            max_games: 200_000,
        }
    }
}

/// Why a list was not read.
#[derive(Debug, thiserror::Error)]
pub enum GametdbError {
    #[error("the list is not a readable ZIP: {0}")]
    Zip(String),
    #[error("the list must hold exactly one XML file")]
    NotOneXml,
    #[error("the list is larger than allowed ({0})")]
    TooLarge(&'static str),
    #[error("the list declares a document type or an entity")]
    Doctype,
    #[error("the list is not valid XML: {0}")]
    Xml(String),
    #[error("GameTDB does not list this system")]
    NoList,
    /// The person stopped the job that wanted the list.
    #[error("stopped")]
    Stopped,
    #[error(transparent)]
    Net(#[from] crate::net::NetError),
    #[error("GameTDB's local list: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("GameTDB's local list: {0}")]
    Io(String),
}

/// Longest title, name or value kept.
const MAX_VALUE: usize = 256;
/// Most languages, genres or titles kept of one game.
const MAX_ITEMS: usize = 40;

/// Reads the one XML of the ZIP and gives every game to `sink`, in file
/// order. How many there were. Nothing is written anywhere.
pub fn reduce_zip(
    reader: impl Read + Seek,
    limits: &GametdbLimits,
    sink: &mut dyn FnMut(GametdbGame) -> Result<(), GametdbError>,
) -> Result<usize, GametdbError> {
    let zip_err = |e: zip::result::ZipError| GametdbError::Zip(e.to_string());
    let mut zip = zip::ZipArchive::new(reader).map_err(zip_err)?;
    let mut xml = None;
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i).map_err(zip_err)?;
        let is_xml = entry
            .name()
            .map_err(zip_err)?
            .to_ascii_lowercase()
            .ends_with(".xml");
        if entry.is_file() && is_xml && xml.replace(i).is_some() {
            return Err(GametdbError::NotOneXml);
        }
    }
    let entry = zip
        .by_index(xml.ok_or(GametdbError::NotOneXml)?)
        .map_err(zip_err)?;
    let packed = entry.compressed_size();
    if packed > limits.max_packed {
        return Err(GametdbError::TooLarge("packed size"));
    }
    // The declared size may lie: the bytes really read are what is capped.
    let cap = limits
        .max_unpacked
        .min(packed.saturating_mul(limits.max_ratio).max(1 << 20));
    let run = Cell::new(0);
    let mut guard = Guard {
        inner: entry,
        left: cap,
        run: &run,
        max_run: limits.max_text + READ_AHEAD,
        broke: None,
    };
    let reader = BufReader::with_capacity(READ_AHEAD, &mut guard);
    let read = reduce_xml(reader, &run, limits, sink);
    match guard.broke {
        Some(what) => Err(GametdbError::TooLarge(what)),
        None => read,
    }
}

/// Bytes read from the ZIP ahead of what the XML reader has used.
const READ_AHEAD: usize = 8 * 1024;

/// Caps the unpacked bytes and those read since the XML reader last gave
/// an event ([`reduce_xml`] sets `run` back), so one text, comment, CDATA
/// section or tag never gathers more, whatever characters it is made of.
struct Guard<'a, R> {
    inner: R,
    left: u64,
    run: &'a Cell<usize>,
    max_run: usize,
    broke: Option<&'static str>,
}

impl<R: Read> Read for Guard<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        let mut stop = |what| {
            self.broke = Some(what);
            Err(io::Error::other(what))
        };
        if n as u64 > self.left {
            return stop("unpacked size");
        }
        self.left -= n as u64;
        self.run.set(self.run.get() + n);
        if self.run.get() > self.max_run {
            return stop("one text");
        }
        Ok(n)
    }
}

/// Where the reader stands: the names of the open elements.
type Path = Vec<String>;

fn at(path: &Path, want: &[&str]) -> bool {
    path.len() == want.len() && path.iter().zip(want).all(|(a, b)| a == b)
}

fn xml_err(e: impl std::fmt::Display) -> GametdbError {
    GametdbError::Xml(e.to_string())
}

fn name_of(e: &BytesStart<'_>) -> String {
    String::from_utf8_lossy(e.name().as_ref()).into_owned()
}

/// The attribute `key`, with predefined and numeric entities only.
fn attr(e: &BytesStart<'_>, key: &str) -> Result<Option<String>, GametdbError> {
    for a in e.attributes() {
        let a = a.map_err(xml_err)?;
        if a.key.as_ref() == key.as_bytes() {
            let v = a.unescape_value().map_err(xml_err)?;
            return Ok(clean_text(&v, MAX_VALUE));
        }
    }
    Ok(None)
}

fn reduce_xml(
    reader: impl io::BufRead,
    run: &Cell<usize>,
    limits: &GametdbLimits,
    sink: &mut dyn FnMut(GametdbGame) -> Result<(), GametdbError>,
) -> Result<usize, GametdbError> {
    let mut reader = Reader::from_reader(reader);
    reader.config_mut().check_end_names = true;
    let mut buf = Vec::new();
    let mut path: Path = Vec::new();
    let mut game = GametdbGame::default();
    let mut lang = String::new();
    let mut text = String::new();
    let (mut games, mut rooted) = (0usize, false);
    loop {
        buf.clear();
        let event = reader.read_event_into(&mut buf).map_err(xml_err)?;
        run.set(0);
        match event {
            Event::DocType(d) => {
                // `<!DOCTYPE datafile>` and nothing else: no internal
                // subset, no external identifier.
                if d.trim_ascii() != b"datafile" {
                    return Err(GametdbError::Doctype);
                }
            }
            Event::Start(e) => {
                if path.len() >= limits.max_depth {
                    return Err(GametdbError::TooLarge("depth"));
                }
                path.push(name_of(&e));
                text.clear();
                if path.len() == 1 {
                    if path[0] != "datafile" {
                        return Err(GametdbError::Xml("not a GameTDB list".into()));
                    }
                    rooted = true;
                }
                open(&path, &e, &mut game, &mut lang)?;
            }
            Event::Empty(e) => {
                if path.len() >= limits.max_depth {
                    return Err(GametdbError::TooLarge("depth"));
                }
                path.push(name_of(&e));
                open(&path, &e, &mut game, &mut lang)?;
                path.pop();
            }
            Event::Text(t) => push(&mut text, &t.decode().map_err(xml_err)?, limits)?,
            Event::CData(t) => push(&mut text, &t.decode().map_err(xml_err)?, limits)?,
            Event::GeneralRef(r) => {
                let c = if r.is_char_ref() {
                    r.resolve_char_ref()
                        .map_err(xml_err)?
                        .ok_or(GametdbError::Doctype)?
                } else {
                    match &*r {
                        b"lt" => '<',
                        b"gt" => '>',
                        b"amp" => '&',
                        b"apos" => '\'',
                        b"quot" => '"',
                        _ => return Err(GametdbError::Doctype),
                    }
                };
                text.push(c);
            }
            Event::End(_) => {
                close(&path, &text, &mut game, &lang);
                text.clear();
                let whole = at(&path, &["datafile", "game"]);
                path.pop();
                if whole {
                    let done = std::mem::take(&mut game);
                    if !done.id.is_empty() {
                        games += 1;
                        if games > limits.max_games {
                            return Err(GametdbError::TooLarge("number of games"));
                        }
                        sink(done)?;
                    }
                }
            }
            Event::Eof => break,
            Event::Decl(_) | Event::PI(_) | Event::Comment(_) => {}
        }
    }
    if !rooted || !path.is_empty() {
        return Err(GametdbError::Xml("the file ends early".into()));
    }
    Ok(games)
}

fn push(text: &mut String, more: &str, limits: &GametdbLimits) -> Result<(), GametdbError> {
    if text.len() + more.len() > limits.max_text {
        return Err(GametdbError::TooLarge("one text"));
    }
    text.push_str(more);
    Ok(())
}

/// The facts an element carries in its attributes.
fn open(
    path: &Path,
    e: &BytesStart<'_>,
    game: &mut GametdbGame,
    lang: &mut String,
) -> Result<(), GametdbError> {
    let at = |leaf: &str| at(path, &["datafile", "game", leaf]);
    if at("locale") {
        *lang = attr(e, "lang")?.unwrap_or_default().to_ascii_uppercase();
    } else if at("date") {
        let part = |k: &str| -> Result<Option<u16>, GametdbError> {
            Ok(attr(e, k)?.and_then(|v| v.parse().ok()).filter(|n| *n > 0))
        };
        let small = |n: Option<u16>| n.and_then(|n| u8::try_from(n).ok());
        let (year, month, day) = (part("year")?, small(part("month")?), small(part("day")?));
        // A day without its month says nothing.
        let day = month.and(day);
        game.date = year.and_then(|y| {
            PartialDate::new(y, month, day)
                .or_else(|| PartialDate::new(y, month, None))
                .or_else(|| PartialDate::new(y, None, None))
        });
    } else if at("rating") && game.rating.is_none() {
        if let (Some(org), Some(value)) = (attr(e, "type")?, attr(e, "value")?) {
            game.rating = Some((org, value));
        }
    } else if at("input") {
        game.players = attr(e, "players")?
            .and_then(|v| v.parse().ok())
            .filter(|n| *n > 0);
    }
    Ok(())
}

fn items(text: &str) -> Vec<String> {
    text.split(',')
        .filter_map(|p| clean_text(p, MAX_VALUE))
        .take(MAX_ITEMS)
        .collect()
}

/// The facts an element carries as text.
fn close(path: &Path, text: &str, game: &mut GametdbGame, lang: &str) {
    if at(path, &["datafile", "game", "locale", "title"]) {
        if let Some(t) = clean_text(text, MAX_VALUE) {
            if game.names.len() < MAX_ITEMS && !game.names.iter().any(|(l, _)| l == lang) {
                game.names.push((lang.to_string(), t));
            }
        }
        return;
    }
    let [root, parent, leaf] = path.as_slice() else {
        return;
    };
    if root != "datafile" || parent != "game" {
        return;
    }
    let value = || clean_text(text, MAX_VALUE);
    match leaf.as_str() {
        "id" => {
            // Letters and digits only: it goes into a URL later.
            game.id = value()
                .map(|v| v.to_ascii_uppercase())
                .filter(|v| v.len() <= 16 && v.bytes().all(|b| b.is_ascii_alphanumeric()))
                .unwrap_or_default();
        }
        "region" => game.region = value(),
        "developer" => game.developer = value(),
        "publisher" => game.publisher = value(),
        "genre" => game.genres = items(text),
        "languages" => {
            game.languages = items(text)
                .into_iter()
                .map(|l| l.to_ascii_uppercase())
                .collect()
        }
        _ => {}
    }
}
