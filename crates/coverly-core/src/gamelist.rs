//! Batocera/Knulli `gamelist.xml` (spec §16.8, M2-10, D31): after a fill,
//! the art paths are merged into `<system dir>/gamelist.xml`. The file is
//! untrusted. It is parsed with `quick-xml` only to find byte offsets; the
//! output is the input with a few spliced edits, so every byte the merge
//! does not change (declaration, BOM, comments, unknown elements and
//! attributes, line endings) is kept. Entities are never expanded and a
//! DOCTYPE is refused. The write goes through the job's `Writer` (backup +
//! journal), so Undo restores the file byte for byte.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use quick_xml::events::Event;
use quick_xml::Reader;
use unicode_normalization::UnicodeNormalization;

use crate::profiles::Media;
use crate::write::{OverwritePolicy, Writer};

pub const GAMELIST_FILE: &str = "gamelist.xml";
pub const MAX_GAMELIST_BYTES: usize = 32 * 1024 * 1024;
const MAX_DEPTH: usize = 64;

/// The art written for one ROM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameArt {
    /// ROM path relative to the system dir, `./`-prefixed, `/`-separated.
    pub rom: String,
    /// Display name for a new `<game>` (the ROM stem).
    pub name: String,
    /// Media and art path (relative like `rom`).
    pub art: Vec<(Media, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MergeError {
    #[error("gamelist.xml is larger than 32 MiB")]
    TooLarge,
    #[error("gamelist.xml is not UTF-8")]
    NotUtf8,
    #[error("gamelist.xml declares a DOCTYPE; it is left as it is")]
    Doctype,
    #[error("gamelist.xml is not well-formed: {0}")]
    Malformed(String),
    #[error("gamelist.xml has no <gameList> root")]
    NoRoot,
    #[error("gamelist.xml is not a regular file")]
    NotAFile,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Set when missing, empty or pointing to a missing file; replaced in
    /// a "replace existing art" job.
    Normal,
    /// Set only when missing, empty or pointing to a missing file.
    OnlyIfUnusable,
}

/// D31: cover → thumbnail (+ image when unusable), screenshot → image,
/// title → titleshot; logo → marquee, background → fanart; back → boxback,
/// support → cartridge, bezel → bezel.
fn wanted(art: &[(Media, String)]) -> Vec<(&'static str, String, Mode)> {
    let of = |m: Media| art.iter().find(|(x, _)| *x == m).map(|(_, v)| v.clone());
    let (cover, shot, title) = (of(Media::Cover), of(Media::Screenshot), of(Media::Title));
    let mut out = Vec::new();
    if let Some(c) = &cover {
        out.push(("thumbnail", c.clone(), Mode::Normal));
    }
    match (shot, &cover) {
        (Some(s), _) => out.push(("image", s, Mode::Normal)),
        (None, Some(c)) => out.push(("image", c.clone(), Mode::OnlyIfUnusable)),
        _ => {}
    }
    if let Some(t) = title {
        out.push(("titleshot", t, Mode::Normal));
    }
    // Art slots spec D17: logo → marquee, background → fanart.
    if let Some(l) = of(Media::Logo) {
        out.push(("marquee", l, Mode::Normal));
    }
    if let Some(b) = of(Media::Background) {
        out.push(("fanart", b, Mode::Normal));
    }
    // Batocera's own tags (block 3.1, tanda 2 §4.6).
    for (media, tag) in [
        (Media::BoxBack, "boxback"),
        (Media::Physical, "cartridge"),
        (Media::Bezel, "bezel"),
    ] {
        if let Some(path) = of(media) {
            out.push((tag, path, Mode::Normal));
        }
    }
    out
}

/// Byte offsets of one element: `start..inner_start` is the start tag,
/// `inner_end..end` the end tag (all equal ends for `<x/>`).
#[derive(Clone, Debug)]
struct Elem {
    name: String,
    start: usize,
    inner_start: usize,
    inner_end: usize,
    end: usize,
    empty: bool,
}

struct GameNode {
    elem: Elem,
    children: Vec<Elem>,
}

struct Doc {
    root: Elem,
    games: Vec<GameNode>,
}

/// Offset in the whole file of the reader's position in the parsed part
/// (`base` bytes in: quick-xml skips a BOM without counting it).
fn pos(reader: &Reader<&[u8]>, base: usize) -> usize {
    usize::try_from(reader.buffer_position())
        .ok()
        .and_then(|p| p.checked_add(base))
        .unwrap_or(usize::MAX)
}

/// The offsets of `e` lie inside `xml`, in order and on char boundaries,
/// so slicing with them can never panic.
fn sliceable(xml: &str, e: &Elem) -> bool {
    let offs = [e.start, e.inner_start, e.inner_end, e.end];
    offs.windows(2).all(|w| w[0] <= w[1]) && offs.iter().all(|&o| xml.is_char_boundary(o))
}

fn scan(xml: &str) -> Result<Doc, MergeError> {
    // The BOM is parsed away by hand so every offset counts it.
    let (body, base) = match xml.strip_prefix('\u{feff}') {
        Some(rest) => (rest, xml.len() - rest.len()),
        None => (xml, 0),
    };
    let mut reader = Reader::from_str(body);
    reader.config_mut().check_end_names = true;
    let mut stack: Vec<(String, usize, usize)> = Vec::new();
    let mut root: Option<Elem> = None;
    let mut games = Vec::new();
    let mut current: Option<GameNode> = None;
    let malformed = |m: &str| MergeError::Malformed(m.to_string());
    loop {
        let before = pos(&reader, base);
        let event = reader
            .read_event()
            .map_err(|e| MergeError::Malformed(e.to_string()))?;
        let after = pos(&reader, base);
        if after > xml.len() || !xml.is_char_boundary(before) || !xml.is_char_boundary(after) {
            return Err(malformed("offsets out of place"));
        }
        match event {
            Event::DocType(_) => return Err(MergeError::Doctype),
            Event::Text(t) if stack.is_empty() => {
                if !t.iter().all(u8::is_ascii_whitespace) {
                    return Err(malformed("text outside the root element"));
                }
            }
            Event::CData(_) | Event::GeneralRef(_) if stack.is_empty() => {
                return Err(malformed("text outside the root element"));
            }
            Event::Start(e) => {
                if stack.len() >= MAX_DEPTH {
                    return Err(malformed("nested too deeply"));
                }
                if stack.is_empty() && root.is_some() {
                    return Err(malformed("two root elements"));
                }
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                if stack.len() == 1 && name == "game" {
                    current = Some(GameNode {
                        elem: Elem {
                            name: name.clone(),
                            start: before,
                            inner_start: after,
                            inner_end: after,
                            end: after,
                            empty: false,
                        },
                        children: Vec::new(),
                    });
                }
                stack.push((name, before, after));
            }
            Event::Empty(e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let elem = Elem {
                    name,
                    start: before,
                    inner_start: after,
                    inner_end: after,
                    end: after,
                    empty: true,
                };
                match stack.len() {
                    0 if root.is_some() => return Err(malformed("two root elements")),
                    0 => root = Some(elem),
                    2 => {
                        if let Some(g) = current.as_mut() {
                            g.children.push(elem);
                        }
                    }
                    _ => {}
                }
            }
            Event::End(_) => {
                let (name, start, inner_start) =
                    stack.pop().ok_or_else(|| malformed("unexpected end tag"))?;
                let elem = Elem {
                    name,
                    start,
                    inner_start,
                    inner_end: before,
                    end: after,
                    empty: false,
                };
                match stack.len() {
                    0 => root = Some(elem),
                    1 if elem.name == "game" => {
                        if let Some(mut g) = current.take() {
                            g.elem = elem;
                            games.push(g);
                        }
                    }
                    2 => {
                        if let Some(g) = current.as_mut() {
                            g.children.push(elem);
                        }
                    }
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !stack.is_empty() {
        return Err(malformed("unclosed element"));
    }
    let root = root.ok_or(MergeError::NoRoot)?;
    if root.name != "gameList" {
        return Err(MergeError::NoRoot);
    }
    let all_sliceable = sliceable(xml, &root)
        && games
            .iter()
            .all(|g| sliceable(xml, &g.elem) && g.children.iter().all(|c| sliceable(xml, c)));
    if !all_sliceable {
        return Err(malformed("offsets out of place"));
    }
    Ok(Doc { root, games })
}

/// The text of an element. Quotes stay as they are, as the console writes
/// them.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c if c.is_control() && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

/// Decodes the five predefined entities and character references; `None`
/// for any other entity (never expanded).
fn unescape(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp + 1..];
        let semi = tail.find(';')?;
        let name = &tail[..semi];
        let c = match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            n if n.starts_with("#x") || n.starts_with("#X") => {
                char::from_u32(u32::from_str_radix(&n[2..], 16).ok()?)?
            }
            n if n.starts_with('#') => char::from_u32(n[1..].parse().ok()?)?,
            _ => return None,
        };
        out.push(c);
        rest = &tail[semi + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// The plain text of `e` (`None` when it holds markup or an unknown entity).
fn text_of(xml: &str, e: &Elem) -> Option<String> {
    if e.empty {
        return Some(String::new());
    }
    let raw = xml.get(e.inner_start..e.inner_end)?.trim();
    if let Some(inner) = raw
        .strip_prefix("<![CDATA[")
        .and_then(|r| r.strip_suffix("]]>"))
    {
        return Some(inner.to_string());
    }
    if raw.contains('<') {
        return None;
    }
    unescape(raw)
}

/// Comparison form of a gamelist path.
/// Control characters are dropped, as [`escape`] drops them on write.
/// Surrounding whitespace is trimmed (as ES-DE does when it reads a path),
/// so two ROMs whose names differ only by leading or trailing whitespace
/// share one key: only the first gets its art in the gamelist. Such names
/// are accepted as a known edge; the art files themselves are written.
fn norm(p: &str) -> String {
    (plain(p).nfc())
        .filter(|c| !c.is_control() || *c == '\t')
        .collect()
}

/// A gamelist path from its folder, with its very letters.
fn plain(p: &str) -> String {
    let p = p.trim().replace('\\', "/");
    p.strip_prefix("./").map(str::to_string).unwrap_or(p)
}

/// Whether the game that a list names so, from its folder, is another one
/// than the one that is looked for in other letters. `Two.gba` and `TWO.gba`
/// are two games of a Linux card.
pub(crate) type IsAnother<'a> = dyn Fn(&str) -> bool + 'a;

/// The games by normalised `<path>`: exact spelling and lower case, each
/// in file order (a game without a plain-text path is not indexed).
struct PathIndex {
    exact: HashMap<String, usize>,
    folded: HashMap<String, Vec<usize>>,
    /// As the list has them, by game.
    plain: HashMap<usize, String>,
}

impl PathIndex {
    fn new(xml: &str, doc: &Doc) -> PathIndex {
        let mut index = PathIndex {
            exact: HashMap::new(),
            folded: HashMap::new(),
            plain: HashMap::new(),
        };
        for (i, g) in doc.games.iter().enumerate() {
            let Some(p) = g
                .children
                .iter()
                .find(|c| c.name == "path")
                .and_then(|c| text_of(xml, c))
            else {
                continue;
            };
            index.plain.insert(i, plain(&p));
            let p = norm(&p);
            index.folded.entry(p.to_lowercase()).or_default().push(i);
            index.exact.entry(p).or_insert(i);
        }
        index
    }

    /// The game whose path is `key`: the exact spelling first, then the
    /// first one equal ignoring case (as ES does), among the games no other
    /// ROM of this merge claimed (`used`: two edits of one game would
    /// overlap).
    fn find(&self, key: &str, used: &[bool]) -> Option<usize> {
        let free = |i: usize| !used.get(i).copied().unwrap_or(false);
        if let Some(&i) = self.exact.get(key) {
            return free(i).then_some(i);
        }
        self.folded
            .get(&key.to_lowercase())?
            .iter()
            .copied()
            .find(|&i| free(i))
    }

    /// The game of `rom`: the one with its very letters, or the first that
    /// [`PathIndex::find`] would take and is not another.
    fn find_own(&self, rom: &str, used: &[bool], is_another: &IsAnother) -> Option<usize> {
        let (own, key) = (plain(rom), norm(rom));
        let same = self.folded.get(&key.to_lowercase())?;
        let free = |i: &usize| !used.get(*i).copied().unwrap_or(false);
        let is_own = |i: &usize| self.plain.get(i) == Some(&own);
        if let Some(i) = same.iter().find(|i| is_own(i)) {
            return free(i).then_some(*i);
        }
        let may_be = |i: &usize| free(i) && self.plain.get(i).is_some_and(|p| !is_another(p));
        let exact = self.exact.get(&key).filter(|i| may_be(i));
        exact.or_else(|| same.iter().find(|i| may_be(i))).copied()
    }
}

/// Whitespace before `at` on its line (the indentation of an element).
fn indent_before(xml: &str, at: usize) -> &str {
    let Some(head) = xml.get(..at) else {
        return "";
    };
    let line_start = head.rfind('\n').map_or(0, |i| i + 1);
    let ws = &head[line_start..];
    if ws.chars().all(|c| c == ' ' || c == '\t') {
        ws
    } else {
        ""
    }
}

fn newline_of(xml: &str) -> &'static str {
    if xml.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// Merges `games` into `existing` (a new file when `None`). `exists` says
/// whether a gamelist path (as written in the file) points to a file.
pub fn merge(
    existing: Option<&str>,
    games: &[GameArt],
    replace: bool,
    exists: &dyn Fn(&str) -> bool,
) -> Result<Option<String>, MergeError> {
    if games.is_empty() {
        return Ok(None);
    }
    let fresh = "<?xml version=\"1.0\"?>\n<gameList>\n</gameList>\n";
    let xml = existing.unwrap_or(fresh);
    if xml.len() > MAX_GAMELIST_BYTES {
        return Err(MergeError::TooLarge);
    }
    let doc = scan(xml)?;
    let nl = newline_of(xml);
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut appended = String::new();
    let index = PathIndex::new(xml, &doc);
    let mut used = vec![false; doc.games.len()];
    let mut seen: HashSet<String> = HashSet::new();
    // ROMs spelled exactly as in the file claim their games before any
    // match ignoring case; the same ROM twice is merged once.
    let mut order: Vec<(String, &GameArt)> = games.iter().map(|g| (norm(&g.rom), g)).collect();
    order.sort_by_key(|(key, _)| !index.exact.contains_key(key));
    for (key, game) in order {
        if !seen.insert(key.clone()) {
            continue;
        }
        let tags = wanted(&game.art);
        match index.find(&key, &used) {
            Some(i) => {
                used[i] = true;
                let g = &doc.games[i];
                let child_indent = g
                    .children
                    .first()
                    .map(|c| indent_before(xml, c.start).to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "\t\t".to_string());
                let mut inserted = String::new();
                for (tag, value, mode) in tags {
                    let escaped = escape(&value);
                    match g.children.iter().find(|c| c.name == tag) {
                        Some(child) => {
                            let current = text_of(xml, child).unwrap_or_default();
                            if norm(&current) == norm(&value) {
                                continue;
                            }
                            let usable = !current.trim().is_empty() && exists(&current);
                            let set = match mode {
                                Mode::Normal => !usable || replace,
                                Mode::OnlyIfUnusable => !usable,
                            };
                            if !set {
                                continue;
                            }
                            if child.empty {
                                edits.push((
                                    child.start,
                                    child.end,
                                    format!("<{tag}>{escaped}</{tag}>"),
                                ));
                            } else {
                                edits.push((child.inner_start, child.inner_end, escaped));
                            }
                        }
                        None => {
                            inserted
                                .push_str(&format!("{nl}{child_indent}<{tag}>{escaped}</{tag}>"));
                        }
                    }
                }
                if !inserted.is_empty() {
                    let inner = xml
                        .get(g.elem.inner_start..g.elem.inner_end)
                        .ok_or_else(|| MergeError::Malformed("offsets out of place".into()))?;
                    let at = g.elem.inner_start + inner.trim_end().len();
                    let compact = !inner.contains('\n');
                    let text = if compact {
                        inserted.replace(&format!("{nl}{child_indent}"), "")
                    } else {
                        inserted
                    };
                    edits.push((at, at, text));
                }
            }
            None => {
                appended.push_str(&format!(
                    "{nl}\t<game>{nl}\t\t<path>{}</path>{nl}\t\t<name>{}</name>",
                    escape(&game.rom),
                    escape(&game.name)
                ));
                for (tag, value, _) in tags {
                    appended.push_str(&format!("{nl}\t\t<{tag}>{}</{tag}>", escape(&value)));
                }
                appended.push_str(&format!("{nl}\t</game>"));
            }
        }
    }
    if !appended.is_empty() {
        let r = &doc.root;
        if r.empty {
            edits.push((
                r.start,
                r.end,
                format!("<gameList>{appended}{nl}</gameList>"),
            ));
        } else {
            let inner = xml
                .get(r.inner_start..r.inner_end)
                .ok_or_else(|| MergeError::Malformed("offsets out of place".into()))?;
            let at = r.inner_start + inner.trim_end().len();
            let tail = if inner[inner.trim_end().len()..].contains('\n') {
                ""
            } else {
                nl
            };
            edits.push((at, at, format!("{appended}{tail}")));
        }
    }
    if edits.is_empty() {
        return Ok(None);
    }
    // One pass: edits never overlap (each game is edited by one ROM), and
    // an insertion sorts before a replacement starting at the same byte.
    edits.sort_by_key(|(start, end, _)| (*start, *end));
    let mut out = String::with_capacity(xml.len() + edits.iter().map(|e| e.2.len()).sum::<usize>());
    let out_of_place = || MergeError::Malformed("offsets out of place".into());
    let mut at = 0;
    for (start, end, text) in edits {
        if start < at {
            return Err(MergeError::Malformed("overlapping edits".into()));
        }
        out.push_str(xml.get(at..start).ok_or_else(out_of_place)?);
        out.push_str(&text);
        at = end;
    }
    out.push_str(xml.get(at..).ok_or_else(out_of_place)?);
    // Defense in depth: a result that does not parse is never written.
    scan(&out)
        .map_err(|e| MergeError::Malformed(format!("the merged file would be broken: {e}")))?;
    Ok(Some(out))
}

/// `existing` without the `<game>` entries whose `<path>` is one of
/// `roms` (relative to the system folder, `./`-prefixed), matched as
/// [`merge`] matches them (the exact spelling first, then ignoring case).
/// A game standing on its own lines takes its line with it; every other
/// byte is kept. `None` when no entry matched.
pub fn remove_games(existing: &str, roms: &[String]) -> Result<Option<String>, MergeError> {
    remove_own_games(existing, roms, &|_| false)
}

/// [`remove_games`], but for the games that are another one.
pub(crate) fn remove_own_games(
    existing: &str,
    roms: &[String],
    is_another: &IsAnother,
) -> Result<Option<String>, MergeError> {
    if existing.len() > MAX_GAMELIST_BYTES {
        return Err(MergeError::TooLarge);
    }
    let doc = scan(existing)?;
    let index = PathIndex::new(existing, &doc);
    let mut used = vec![false; doc.games.len()];
    let mut cuts: Vec<(usize, usize, &str)> = Vec::new();
    let mut roms: Vec<&String> = roms.iter().collect();
    roms.sort_by_key(|r| !index.exact.contains_key(&norm(r)));
    for rom in roms {
        let Some(i) = index.find_own(rom, &used, is_another) else {
            continue;
        };
        used[i] = true;
        let (start, end) = with_its_line(existing, &doc.games[i].elem);
        cuts.push((start, end, ""));
    }
    if cuts.is_empty() {
        return Ok(None);
    }
    replaced(existing, cuts).map(Some)
}

/// The `<game>` of `rom` in a list, as it is written, matched as
/// [`remove_own_games`] does.
pub(crate) fn game_xml(existing: &str, rom: &str, is_another: &IsAnother) -> Option<String> {
    let doc = scan_bounded(existing).ok()?;
    let i = PathIndex::new(existing, &doc).find_own(rom, &[], is_another)?;
    let game = &doc.games.get(i)?.elem;
    existing.get(game.start..game.end).map(str::to_string)
}

/// What a console says of a game, and not of one of its files.
const OF_THE_GAME: [&str; 4] = ["favorite", "playcount", "lastplayed", "gametime"];

/// A game whose file changed for another version of it.
pub(crate) struct Swapped {
    /// As the list has them: `./A.gba`.
    pub old: String,
    pub new: String,
    /// The name of a new `<game>`.
    pub name: String,
}

/// The list with the new version of each game instead of the old one: what
/// the console knew of the game goes with it. One that the list names already
/// stays as it is there. `None`: no change.
pub(crate) fn swap_versions(
    existing: &str,
    games: &[Swapped],
    is_another: &IsAnother,
) -> Result<Option<String>, MergeError> {
    let doc = scan_bounded(existing)?;
    let index = PathIndex::new(existing, &doc);
    let nl = newline_of(existing);
    let (mut added, mut gone) = (Vec::new(), Vec::new());
    for g in games.iter().filter(|g| norm(&g.old) != norm(&g.new)) {
        let Some(old) = index
            .find_own(&g.old, &[], is_another)
            .and_then(|i| doc.games.get(i))
        else {
            continue;
        };
        gone.push(g.old.clone());
        let mut text = format!(
            "<game>{nl}\t\t<path>{}</path>{nl}\t\t<name>{}</name>",
            escape(&g.new),
            escape(&g.name)
        );
        for child in old
            .children
            .iter()
            .filter(|c| OF_THE_GAME.contains(&&*c.name))
        {
            if let Some(child) = existing.get(child.start..child.end) {
                text.push_str(&format!("{nl}\t\t{child}"));
            }
        }
        text.push_str(&format!("{nl}\t</game>"));
        added.push((g.new.clone(), text));
    }
    if gone.is_empty() {
        return Ok(None);
    }
    let with = put_back_games(existing, &added, is_another)?;
    let with = with.unwrap_or_else(|| existing.to_string());
    Ok(remove_own_games(&with, &gone, is_another)?.or(Some(with)))
}

/// Puts whole `<game>`s at the end of a list, each with the path it is of.
/// One that the list names again stays as it is there. `None`: no change.
pub(crate) fn put_back_games(
    existing: &str,
    games: &[(String, String)],
    is_another: &IsAnother,
) -> Result<Option<String>, MergeError> {
    let doc = scan_bounded(existing)?;
    let index = PathIndex::new(existing, &doc);
    let nl = newline_of(existing);
    let mut seen = HashSet::new();
    let mut text = String::new();
    for (rom, xml) in games {
        // Its line may name it in other letters.
        let named = path_in(xml).unwrap_or_else(|| rom.clone());
        let has = |rom: &str| index.find_own(rom, &[], is_another).is_some();
        if !has(rom) && !has(&named) && seen.insert(plain(&named)) {
            text.push_str(&format!("{nl}\t{xml}"));
        }
    }
    if text.is_empty() {
        return Ok(None);
    }
    let r = &doc.root;
    let out_of_place = || MergeError::Malformed("offsets out of place".into());
    let (from, to, text) = if r.empty {
        (r.start, r.end, format!("<gameList>{text}{nl}</gameList>"))
    } else {
        let inner = existing
            .get(r.inner_start..r.inner_end)
            .ok_or_else(out_of_place)?;
        let at = r.inner_start + inner.trim_end().len();
        let ends = inner[inner.trim_end().len()..].contains('\n');
        (at, at, if ends { text } else { text + nl })
    };
    let before = existing.get(..from).ok_or_else(out_of_place)?;
    let after = existing.get(to..).ok_or_else(out_of_place)?;
    let out = format!("{before}{text}{after}");
    scan(&out).map_err(|e| MergeError::Malformed(format!("the list would be broken: {e}")))?;
    Ok(Some(out))
}

/// The path of a whole `<game>`.
fn path_in(game: &str) -> Option<String> {
    let xml = format!("<gameList>{game}</gameList>");
    let index = PathIndex::new(&xml, &scan(&xml).ok()?);
    index.plain.into_values().next()
}

/// Where `game` is in `xml`, with its line if nothing else is on it.
fn with_its_line(xml: &str, game: &Elem) -> (usize, usize) {
    let indent = indent_before(xml, game.start);
    let head = &xml[..game.start - indent.len()];
    let (start, end) = (game.start, game.end);
    if !head.is_empty() && !head.ends_with('\n') {
        return (start, end);
    }
    let tail = &xml[end..];
    let ws = tail.len() - tail.trim_start_matches([' ', '\t']).len();
    let rest = &tail[ws..];
    let nl = if rest.starts_with("\r\n") {
        2
    } else if rest.starts_with('\n') {
        1
    } else {
        0
    };
    match nl > 0 || rest.is_empty() {
        true => (start - indent.len(), end + ws + nl),
        false => (start, end),
    }
}

/// `xml` with another text at each of those places. A result that does not
/// parse is an error.
fn replaced(xml: &str, mut edits: Vec<(usize, usize, &str)>) -> Result<String, MergeError> {
    edits.sort_unstable();
    let mut out = String::with_capacity(xml.len());
    let mut at = 0;
    for (start, end, text) in edits {
        if start < at {
            return Err(MergeError::Malformed("overlapping edits".into()));
        }
        out.push_str(&xml[at..start]);
        out.push_str(text);
        at = end;
    }
    out.push_str(&xml[at..]);
    scan(&out)
        .map_err(|e| MergeError::Malformed(format!("the edited file would be broken: {e}")))?;
    Ok(out)
}

fn scan_bounded(xml: &str) -> Result<Doc, MergeError> {
    match xml.len() > MAX_GAMELIST_BYTES {
        true => Err(MergeError::TooLarge),
        false => scan(xml),
    }
}

/// The form of a path of the list that says which game it is, whatever its
/// case.
pub(crate) fn path_key(rom: &str) -> String {
    norm(rom).to_lowercase()
}

/// The games of a list that name an image, and which one, by [`path_key`].
/// Whether it is there is the user's business.
pub(crate) fn with_image(xml: &str) -> Result<HashMap<String, String>, MergeError> {
    let doc = scan_bounded(xml)?;
    let games = doc.games.iter().filter_map(|g| {
        let child = |name: &str| g.children.iter().find(|c| c.name == name);
        // Markup in it is something, also if it cannot be told what.
        let image = child("image").map(|c| text_of(xml, c).unwrap_or("?".into()))?;
        let image = Some(path_key(&image)).filter(|i| !i.is_empty())?;
        text_of(xml, child("path")?).map(|p| (path_key(&p), image))
    });
    Ok(games.collect())
}

/// Adds `games` to a list of the user's (a new one when `None`), and changes
/// nothing that it says: a game that names another image stays as it is, and
/// in the others only what is empty or missing is filled. `None`: there is
/// nothing to add.
pub(crate) fn add(existing: Option<&str>, games: &[GameArt]) -> Result<Option<String>, MergeError> {
    let own = existing.map(with_image).transpose()?.unwrap_or_default();
    let games: Vec<GameArt> = (games.iter())
        .filter(|g| {
            let image = own.get(&path_key(&g.rom));
            image.is_none_or(|i| g.art.iter().any(|(_, ours)| path_key(ours) == *i))
        })
        .cloned()
        .collect();
    merge(existing, &games, false, &|_| true)
}

/// What is left of a list without what [`add`] put in it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Without {
    /// `None`: it is already so.
    pub text: Option<String>,
    /// Something wrote in a game after it was added or filled: it stays.
    pub stays: bool,
}

/// Takes out of the list `now` what was put in `before` to make `written`:
/// a game that was added goes, and one that was filled is again as it was.
/// Only if nothing wrote in it since, and it is not one of `keep`, by
/// [`path_key`].
pub(crate) fn remove_added(
    now: &str,
    before: Option<&str>,
    written: &str,
    keep: &HashSet<String>,
) -> Result<Without, MergeError> {
    let before = before.unwrap_or("<gameList></gameList>");
    let docs = (scan_bounded(now)?, scan(before)?, scan(written)?);
    let in_now = PathIndex::new(now, &docs.0);
    let in_before = PathIndex::new(before, &docs.1);
    let in_written = PathIndex::new(written, &docs.2);
    fn text<'a>(xml: &'a str, g: &GameNode) -> &'a str {
        &xml[g.elem.start..g.elem.end]
    }
    let mut stays = false;
    let mut edits = Vec::new();
    for (path, i) in &in_written.exact {
        let ours = text(written, &docs.2.games[*i]);
        let was = in_before.exact.get(path);
        let was = was.map(|b| text(before, &docs.1.games[*b]));
        if was == Some(ours) || keep.contains(&path.to_lowercase()) {
            continue;
        }
        let Some(n) = in_now.exact.get(path) else {
            continue;
        };
        let (game, is) = (&docs.0.games[*n].elem, text(now, &docs.0.games[*n]));
        // An undo that was cut had done it.
        if was.is_some_and(|w| says_the_same(w, is)) {
            continue;
        }
        if !says_the_same(is, ours) {
            stays = true;
            continue;
        }
        edits.push(match was {
            Some(was) => (game.start, game.end, was),
            None => {
                let (start, end) = with_its_line(now, game);
                (start, end, "")
            }
        });
    }
    let text = match edits.is_empty() {
        true => None,
        false => Some(replaced(now, edits)?),
    };
    Ok(Without { text, stays })
}

/// Whether two games of a list say the same. A console that saves the list
/// writes its own way the spaces between elements, what is empty and the
/// entities, and drops the comments.
fn says_the_same(a: &str, b: &str) -> bool {
    a == b || said(a).is_some_and(|a| said(b) == Some(a))
}

#[derive(Debug, PartialEq)]
enum Said {
    Start(String, Vec<(String, String)>),
    Text(String),
    End,
}

/// What `xml` says, decoded. `None`: it cannot be told.
fn said(xml: &str) -> Option<Vec<Said>> {
    fn end_text(text: &mut String, out: &mut Vec<Said>) {
        let text = std::mem::take(text);
        if !text.trim().is_empty() {
            out.push(Said::Text(text.replace("\r\n", "\n")));
        }
    }
    let mut reader = Reader::from_str(xml);
    let (mut out, mut text) = (Vec::new(), String::new());
    loop {
        let event = reader.read_event().ok()?;
        match &event {
            Event::Start(e) | Event::Empty(e) => {
                end_text(&mut text, &mut out);
                let mut attributes = Vec::new();
                for a in e.attributes() {
                    let a = a.ok()?;
                    let name = std::str::from_utf8(a.key.as_ref()).ok()?;
                    let value = std::str::from_utf8(&a.value).ok()?;
                    attributes.push((name.to_string(), unescape(value)?));
                }
                let name = std::str::from_utf8(e.name().into_inner()).ok()?;
                out.push(Said::Start(name.to_string(), attributes));
                if matches!(event, Event::Empty(_)) {
                    out.push(Said::End);
                }
            }
            Event::End(_) => {
                end_text(&mut text, &mut out);
                out.push(Said::End);
            }
            Event::Text(t) => text.push_str(&unescape(std::str::from_utf8(t).ok()?)?),
            Event::CData(t) => text.push_str(std::str::from_utf8(t).ok()?),
            Event::GeneralRef(r) => {
                let name = std::str::from_utf8(r).ok()?;
                text.push_str(&unescape(&format!("&{name};"))?);
            }
            Event::Eof => return Some(out),
            _ => {}
        }
    }
}

/// Removes the `<game>` entries of `roms` from the game list at `path`
/// through `writer` (backed up and journaled `Replaced`; undo restores it
/// byte for byte). `Ok(false)` when there is no file or nothing matched.
pub fn remove_from(writer: &mut Writer, path: &Path, roms: &[String]) -> Result<bool, String> {
    let Some(existing) = read_existing(path)? else {
        return Ok(false);
    };
    match remove_games(&existing, roms).map_err(|e| e.to_string())? {
        None => Ok(false),
        Some(text) => {
            writer
                .write(path, text.as_bytes(), OverwritePolicy::Backup)
                .map_err(|e| e.to_string())?;
            Ok(true)
        }
    }
}

/// `./a/b` form of a relative path.
pub fn rel_slash(p: &Path) -> String {
    let parts: Vec<String> = p
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    format!("./{}", parts.join("/"))
}

/// The gamelist of `system_dir` as spelled on disk. `Writer` treats a
/// case/NFC variant (`GameList.xml`) as the same file, so reading only the
/// canonical name on a case-sensitive disk would make the merge start from
/// an empty list and then *replace* the user's file: read the variant.
pub(crate) fn gamelist_path(system_dir: &Path) -> PathBuf {
    let mut variant = None;
    if let Ok(read) = fs::read_dir(system_dir) {
        for e in read.flatten() {
            let name = e.file_name();
            let Some(n) = name.to_str() else { continue };
            if n == GAMELIST_FILE {
                return e.path();
            }
            if variant.is_none() && n.nfc().collect::<String>().to_lowercase() == GAMELIST_FILE {
                variant = Some(e.path());
            }
        }
    }
    variant.unwrap_or_else(|| system_dir.join(GAMELIST_FILE))
}

/// The text of the gamelist at `path`, bounded; `None` when there is none.
fn read_existing(path: &Path) -> Result<Option<String>, String> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_file() => {
            if m.len() > MAX_GAMELIST_BYTES as u64 {
                return Err(MergeError::TooLarge.to_string());
            }
            // Bounded even if the file grows or is swapped after the check.
            let mut bytes = Vec::new();
            fs::File::open(path)
                .and_then(|f| {
                    f.take(MAX_GAMELIST_BYTES as u64 + 1)
                        .read_to_end(&mut bytes)
                })
                .map_err(|e| e.to_string())?;
            if bytes.len() > MAX_GAMELIST_BYTES {
                return Err(MergeError::TooLarge.to_string());
            }
            Ok(Some(
                String::from_utf8(bytes).map_err(|_| MergeError::NotUtf8.to_string())?,
            ))
        }
        Ok(_) => Err(MergeError::NotAFile.to_string()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// The plain-text fields of the `<game>` of `system_dir/gamelist.xml`
/// whose `<path>` is `rom` (relative to the system dir), in file order:
/// the exact spelling first, then ignoring case (as ES does). `None` when
/// there is no gamelist, it cannot be read or parsed, or no game matches.
/// Fields holding markup are left out.
pub fn game_fields(system_dir: &Path, rom: &Path) -> Option<Vec<(String, String)>> {
    let xml = read_existing(&gamelist_path(system_dir)).ok()??;
    let doc = scan(&xml).ok()?;
    let index = PathIndex::new(&xml, &doc);
    let i = index.find(&norm(&rel_slash(rom)), &[])?;
    let game = doc.games.get(i)?;
    Some(
        game.children
            .iter()
            .filter(|c| sliceable(&xml, c))
            .filter_map(|c| text_of(&xml, c).map(|t| (c.name.clone(), t)))
            .collect(),
    )
}

/// Merges `games` into `system_dir/gamelist.xml` (or its on-disk spelling)
/// through `writer` (backed up and journaled; Undo restores it).
/// `Ok(false)` when nothing changed. Errors are warnings for the job
/// report: the art is written either way.
pub fn merge_into(
    writer: &mut Writer,
    system_dir: &Path,
    games: &[GameArt],
    replace: bool,
) -> Result<bool, String> {
    if system_dir.as_os_str().is_empty() {
        return Err("no system folder for gamelist.xml".into());
    }
    let path = gamelist_path(system_dir);
    let existing = read_existing(&path)?;
    let exists = |rel: &str| {
        let n = norm(rel);
        let p = Path::new(&n);
        // Absolute or `..` paths are the user's business: treat as usable.
        if p.components().any(|c| !matches!(c, Component::Normal(_))) {
            return true;
        }
        system_dir.join(p).exists()
    };
    match merge(existing.as_deref(), games, replace, &exists).map_err(|e| e.to_string())? {
        None => Ok(false),
        Some(text) => {
            writer
                .write(&path, text.as_bytes(), OverwritePolicy::Backup)
                .map_err(|e| e.to_string())?;
            Ok(true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = "<game><path>./Two.gba</path><playcount>7</playcount></game>";

    fn list(games: &str) -> String {
        format!("<gameList>\n{games}\n</gameList>\n")
    }

    /// The card has both files, or only the one that is looked for.
    #[test]
    fn a_game_in_other_letters_is_its_own_only_if_it_is_not_another() {
        let (xml, rom) = (list(TWO), "./TWO.gba".to_string());
        let gone = |is_another: &IsAnother| {
            let roms = std::slice::from_ref(&rom);
            remove_own_games(&xml, roms, is_another).unwrap()
        };
        assert_eq!(gone(&|p| p == "Two.gba"), None);
        assert!(!gone(&|_| false).unwrap().contains("playcount"));
        assert_eq!(game_xml(&xml, &rom, &|p| p == "Two.gba"), None);
        assert_eq!(game_xml(&xml, &rom, &|_| false).as_deref(), Some(TWO));
    }

    #[test]
    fn a_new_version_takes_nothing_of_another_game() {
        let swap = [Swapped {
            old: "./TWO.gba".into(),
            new: "./TWO (Rev 1).gba".into(),
            name: "TWO".into(),
        }];
        let xml = list(TWO);
        let other = swap_versions(&xml, &swap, &|p| p == "Two.gba").unwrap();
        assert_eq!(other, None);
        let own = swap_versions(&xml, &swap, &|_| false).unwrap().unwrap();
        assert!(own.contains("(Rev 1)") && own.contains("<playcount>7<"));
        assert!(!own.contains("./Two.gba"), "{own}");
    }

    /// The same name with its accent together and apart: two files of Linux.
    #[test]
    fn accents_written_in_two_ways_may_be_two_games() {
        let line = |p: &str| format!("<game><path>./{p}</path></game>");
        let (one, two) = ("Pok\u{e9}.gba", "Poke\u{301}.gba");
        let roms = [format!("./{two}")];
        let both = list(&(line(one) + &line(two)));
        let left = remove_own_games(&both, &roms, &|p| p == one).unwrap();
        assert_eq!(left, Some(list(&line(one))));
        let alone = list(&line(one));
        assert_eq!(remove_own_games(&alone, &roms, &|p| p == one), Ok(None));
        let mac = remove_own_games(&alone, &roms, &|_| false).unwrap();
        assert_eq!(mac.as_deref(), Some("<gameList>\n</gameList>\n"));
    }

    #[test]
    fn a_line_comes_back_beside_the_one_of_another_game() {
        let (xml, twin) = (list(TWO), TWO.replace("Two", "TWO"));
        let back = [("./TWO.gba".to_string(), twin.clone())];
        let both = put_back_games(&xml, &back, &|p| p == "Two.gba").unwrap();
        assert!(both.is_some_and(|b| b.contains(TWO) && b.contains(&twin)));
        assert_eq!(put_back_games(&xml, &back, &|_| false), Ok(None));
        // A line in other letters than the file, that the list has.
        let back = [("./TWO.gba".to_string(), TWO.to_string())];
        assert_eq!(put_back_games(&xml, &back, &|_| true), Ok(None));
    }
}
