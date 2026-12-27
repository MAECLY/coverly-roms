//! libretro-thumbnails (spec §16.5, ADR-0005): the system list comes from
//! the live server root, each `<System>/<Named_Type>/` Apache listing is
//! cached in SQLite for two days and revalidated with its ETag. A server
//! that lists nothing is down, never empty: its answers are not kept. Names
//! are matched case-insensitively after the libretro sanitising; images come
//! from thumbnails.libretro.com with raw.githubusercontent.com as fallback.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use percent_encoding::{percent_decode_str, utf8_percent_encode};
use unicode_normalization::UnicodeNormalization;

use super::{sort_candidates, ArtQuery, ArtSource, Candidate, KeyCheck, MatchKind, SourceError};
use crate::cache::{now_unix, Cache, Stored};
use crate::identify::dat::SEGMENT;
use crate::identify::names::{
    compatible, libretro_key, parse_name, sanitise_libretro, score, ParsedName,
};
use crate::net::{Http, HttpRequest, NetError};
use crate::profiles::Media;
use crate::systems::{System, SystemDb};

pub const LIBRETRO_BASE: &str = crate::net::hosts::LIBRETRO_BASE;
pub const LIBRETRO_RAW_BASE: &str = crate::net::hosts::LIBRETRO_RAW_BASE;
pub const INDEX_TTL_SECS: i64 = 2 * 24 * 3600;
pub const MAX_INDEX_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_IMAGE_BYTES: u64 = 16 * 1024 * 1024;
const SOURCE_ID: &str = "libretro";
// Parsed listings are cached with their ETag, so a 304 would keep names
// parsed by an older parser forever: bump the suffix whenever parsing
// changes (2: HTML entities in hrefs are decoded).
const NS_ROOT: &str = "libretro-root-2";
const NS_INDEX: &str = "libretro-index-2";
/// Folders a healthy server said it does not have. Apart from the listings,
/// so the empty lists older versions stored in an outage count as unknown.
const NS_MISSING: &str = "libretro-missing-1";
const ROOT_KEY: &str = "root";
/// Server folders whose GitHub repo has another name (research, correction 2).
const RAW_RENAMES: [(&str, &str); 2] = [
    ("Atari - 8-bit", "Atari_-_8-bit_Family"),
    ("NEC - PC-8001 - PC-8801", "NEC_-_PC-88"),
];

/// The libretro folder of a media type; `None` when libretro has none
/// (no request is made for it).
pub fn named_dir(media: Media) -> Option<&'static str> {
    match media {
        Media::Cover => Some("Named_Boxarts"),
        Media::Screenshot => Some("Named_Snaps"),
        Media::Title => Some("Named_Titles"),
        Media::Logo => Some("Named_Logos"),
        _ => None,
    }
}

/// The libretro-thumbnails GitHub repo of a server system folder.
pub fn raw_repo_name(server_system: &str) -> String {
    RAW_RENAMES
        .iter()
        .find(|(s, _)| *s == server_system)
        .map(|(_, r)| r.to_string())
        .unwrap_or_else(|| server_system.replace(' ', "_"))
}

/// Percent-encodes one URL path segment.
pub fn encode_segment(s: &str) -> String {
    utf8_percent_encode(s, SEGMENT).to_string()
}

/// Every `href="…"` value, in order.
fn hrefs(html: &str) -> impl Iterator<Item = &str> {
    html.split("href=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
}

/// Bidirectional overrides and isolates (Trojan Source style spoofing).
fn is_bidi_control(c: char) -> bool {
    ('\u{202A}'..='\u{202E}').contains(&c) || ('\u{2066}'..='\u{2069}').contains(&c)
}

/// Undoes the HTML escaping of an attribute value: the five named entities
/// Apache emits (`&amp;` in `Tom &amp; Jerry`) and numeric references.
/// Anything else is left as it is; decoding happens exactly once.
fn unescape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let decoded = rest
            .get(1..rest.find(';').filter(|&end| end <= 10).unwrap_or(0))
            .and_then(|entity| {
                let c = match entity {
                    "amp" => '&',
                    "lt" => '<',
                    "gt" => '>',
                    "quot" => '"',
                    "apos" => '\'',
                    _ => {
                        let num = entity.strip_prefix('#')?;
                        let code = match num.strip_prefix(['x', 'X']) {
                            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                            None => num.parse().ok()?,
                        };
                        char::from_u32(code)?
                    }
                };
                Some((c, entity.len() + 2))
            });
        match decoded {
            Some((c, used)) => {
                out.push(c);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Decodes an href into a safe single path segment, or `None`.
fn safe_name(href: &str) -> Option<String> {
    let href = unescape_html(href);
    if href.starts_with('?') || href.starts_with('/') || href.contains("://") {
        return None;
    }
    let decoded = percent_decode_str(&href).decode_utf8().ok()?;
    let name: String = decoded.nfc().collect();
    // A single segment cannot traverse without a separator, so titles with
    // "..." (e.g. "Wait... What (USA).png") stay valid.
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\\'])
        || name.chars().any(|c| c.is_control() || is_bidi_control(c));
    (!bad).then_some(name)
}

/// The decoded `*.png` file names of an Apache listing; hostile ones dropped.
pub fn parse_apache_files(html: &str) -> Vec<String> {
    hrefs(html)
        .filter_map(safe_name)
        .filter(|n| n.to_lowercase().ends_with(".png"))
        .collect()
}

/// The decoded folder names of an Apache listing, without `/` and `stats`.
pub fn parse_apache_dirs(html: &str) -> Vec<String> {
    hrefs(html)
        .filter_map(|h| h.strip_suffix('/'))
        .filter_map(safe_name)
        .filter(|n| n != "stats")
        .collect()
}

/// Whether `folders` can be the server's root: it names at least one system
/// folder this build knows. An empty page, or one from something else that
/// answered in its place (a proxy, a login page), does not.
fn is_root(folders: &[String]) -> bool {
    static KNOWN: LazyLock<HashSet<String>> = LazyLock::new(|| {
        SystemDb::builtin()
            .all()
            .iter()
            .filter_map(|s| s.libretro.as_deref())
            .map(str::to_lowercase)
            .collect()
    });
    folders.iter().any(|f| KNOWN.contains(&f.to_lowercase()))
}

/// The folders of a root listing; none when the page is not the root.
fn parse_root(html: &str) -> Vec<String> {
    let folders = parse_apache_dirs(html);
    if is_root(&folders) {
        folders
    } else {
        Vec::new()
    }
}

/// «Probar conexión»: one read of the root, now. It is up when the page
/// names folders this build knows, whatever the status says.
pub fn check_server(http: &dyn Http, base: &str) -> KeyCheck {
    let url = format!("{}/", base.trim_end_matches('/'));
    match http.get(&HttpRequest::get(url)) {
        Ok(r) if (200..300).contains(&r.status) => {
            let page = String::from_utf8_lossy(&r.body);
            if parse_root(&page).is_empty() {
                KeyCheck::Unavailable
            } else {
                KeyCheck::Ok
            }
        }
        Ok(_) => KeyCheck::Unavailable,
        Err(e) => KeyCheck::of_error(&e.into()),
    }
}

/// Where libretro-thumbnails lives, and how long a listing stays fresh.
#[derive(Clone, Debug)]
pub struct LibretroConfig {
    pub base: String,
    pub raw_base: String,
    pub ttl_secs: i64,
}

impl Default for LibretroConfig {
    fn default() -> Self {
        LibretroConfig {
            base: LIBRETRO_BASE.into(),
            raw_base: LIBRETRO_RAW_BASE.into(),
            ttl_secs: INDEX_TTL_SECS,
        }
    }
}

/// One file of a parsed listing.
struct Entry {
    file: String,
    parsed: ParsedName,
}

/// A parsed listing with a case-insensitive lookup by libretro key.
#[derive(Default)]
struct Index {
    entries: Vec<Entry>,
    by_key: HashMap<String, usize>,
}

/// What the server said about one listing.
enum Answer {
    Names(Vec<String>),
    /// A page without names.
    Empty,
    /// A 404.
    NotFound,
}

/// Why a listing could not be read, remembered for the rest of the run.
#[derive(Clone)]
enum Miss {
    Net(NetError),
    /// The server is down.
    Down,
    /// The live root no longer lists this folder.
    Unlisted(String),
}

impl From<Miss> for SourceError {
    fn from(m: Miss) -> Self {
        match m {
            Miss::Net(e) => SourceError::Net(e),
            Miss::Down => down(),
            Miss::Unlisted(server) => unlisted(&server),
        }
    }
}

fn down() -> SourceError {
    SourceError::NotResponding {
        source: SOURCE_ID.into(),
    }
}

fn unlisted(system: &str) -> SourceError {
    SourceError::SystemUnavailable {
        source: SOURCE_ID.into(),
        system: system.into(),
    }
}

/// `result`, or what was `kept` from before when it failed.
fn or_kept<T>(result: Result<T, SourceError>, kept: Option<T>) -> Result<T, SourceError> {
    result.or_else(|e| kept.ok_or(e))
}

/// What is kept of one listing a run needs.
struct Listing {
    folder: String,
    media: Media,
    /// Its names, or that it does not exist.
    here: bool,
    missing: bool,
    fresh: bool,
}

/// A listing, or why it could not be read in this run.
type Remembered<T> = Result<Arc<T>, Miss>;
type IndexMap = HashMap<(String, Media), Remembered<Index>>;

/// The libretro-thumbnails source.
pub struct LibretroSource<'a> {
    http: &'a dyn Http,
    cache: &'a Cache,
    cfg: LibretroConfig,
    root: Mutex<Option<Remembered<Vec<String>>>>,
    live_root: Mutex<Option<Remembered<Vec<String>>>>,
    /// A folder and the root both failed: nothing else is asked in this run.
    server_down: AtomicBool,
    /// A request was refused or did not get through, after its retries: the
    /// same answer for the rest of the run ([`ArtSource::wake`] ends it).
    unreachable: Mutex<Option<NetError>>,
    /// Server folders with a listing with names read in this run.
    named: Mutex<HashSet<String>>,
    indexes: Mutex<IndexMap>,
}

/// Locks a mutex, ignoring poisoning: the guarded data are plain caches.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl<'a> LibretroSource<'a> {
    pub fn new(http: &'a dyn Http, cache: &'a Cache, mut cfg: LibretroConfig) -> Self {
        cfg.base = cfg.base.trim_end_matches('/').to_string();
        cfg.raw_base = cfg.raw_base.trim_end_matches('/').to_string();
        LibretroSource {
            http,
            cache,
            cfg,
            root: Mutex::default(),
            live_root: Mutex::default(),
            server_down: AtomicBool::new(false),
            unreachable: Mutex::default(),
            named: Mutex::default(),
            indexes: Mutex::default(),
        }
    }

    /// The names kept of a listing. An empty list is not one: no server
    /// folder of ours is empty, and older versions stored one in an outage.
    fn kept(&self, ns: &str, key: &str) -> Result<Option<Stored<Vec<String>>>, SourceError> {
        let stored = self.cache.get_json::<Vec<String>>(ns, key)?;
        Ok(stored.filter(|s| !s.value.is_empty()))
    }

    fn fresh(&self, fetched_at: i64) -> bool {
        now_unix() - fetched_at < self.cfg.ttl_secs
    }

    /// The kept root. A page that was not the root, kept by an older
    /// version, is not one either.
    fn kept_root(&self) -> Result<Option<Stored<Vec<String>>>, SourceError> {
        Ok(self.kept(NS_ROOT, ROOT_KEY)?.filter(|s| is_root(&s.value)))
    }

    /// Asks for one listing, conditionally when `kept` has an ETag: a 304
    /// refreshes the kept names, a listing with names replaces them. A 404
    /// or a listing without names changes nothing here: the caller tells a
    /// missing folder from a server that is down.
    fn ask(
        &self,
        ns: &str,
        key: &str,
        url: &str,
        parse: fn(&str) -> Vec<String>,
        kept: Option<&Stored<Vec<String>>>,
    ) -> Result<Answer, SourceError> {
        let req = HttpRequest::get(url)
            .max_bytes(MAX_INDEX_BYTES)
            .if_none_match(kept.and_then(|s| s.etag.clone()));
        let resp = self.http.get(&req).inspect_err(|e| {
            if e.pauses() {
                *lock(&self.unreachable) = Some(e.clone());
            }
        })?;
        match (resp.status, kept) {
            (304, Some(kept)) => {
                self.cache.touch_json(ns, key)?;
                Ok(Answer::Names(kept.value.clone()))
            }
            (404, _) => Ok(Answer::NotFound),
            (200..=299, _) => {
                let names = parse(&String::from_utf8_lossy(&resp.body));
                if names.is_empty() {
                    return Ok(Answer::Empty);
                }
                self.cache.put_json(ns, key, &names, resp.etag.as_deref())?;
                Ok(Answer::Names(names))
            }
            (status, _) => Err(NetError::Status {
                status,
                url: url.to_string(),
            }
            .into()),
        }
    }

    /// The root as the server gives it now. A root without folders, a 404
    /// or a server error is an outage: seen on 2026-12-22, a 200 with an
    /// empty listing and a 404 for every folder. A failure is remembered for
    /// the run; a good answer is asked for again when `again`, because the
    /// server can go down after it.
    fn live_root(&self, again: bool) -> Result<Arc<Vec<String>>, SourceError> {
        if let Some(e) = lock(&self.unreachable).clone() {
            return Err(e.into());
        }
        let mut live = lock(&self.live_root);
        if let Some(r) = live.as_ref().filter(|r| r.is_err() || !again) {
            return r.clone().map_err(SourceError::from);
        }
        let kept = self.kept_root()?;
        let url = format!("{}/", self.cfg.base);
        let list = match self.ask(NS_ROOT, ROOT_KEY, &url, parse_root, kept.as_ref()) {
            Ok(Answer::Names(names)) => Ok(Arc::new(names)),
            Ok(Answer::Empty | Answer::NotFound)
            | Err(SourceError::Net(NetError::Status { .. })) => Err(down()),
            Err(e) => Err(e),
        };
        let (result, keep) = remember(list);
        *live = keep;
        result
    }

    /// The system folders: the kept list while fresh, else the live one,
    /// else (server down, no network) the kept list whatever its age.
    fn root(&self) -> Result<Arc<Vec<String>>, SourceError> {
        let mut root = lock(&self.root);
        if let Some(r) = root.as_ref() {
            return r.clone().map_err(SourceError::from);
        }
        let list = match self.kept_root()? {
            Some(k) if self.fresh(k.fetched_at) => Ok(Arc::new(k.value)),
            kept => or_kept(self.live_root(false), kept.map(|k| Arc::new(k.value))),
        };
        let (result, keep) = remember(list);
        if keep.is_some() {
            *root = keep;
        }
        result
    }

    /// The files of `<server>/<dir>/`; none when that folder does not exist
    /// on a server that is otherwise up.
    fn files(&self, server: &str, dir: &str) -> Result<Vec<String>, SourceError> {
        let key = format!("{server}/{dir}");
        let kept = self.kept(NS_INDEX, &key)?;
        if let Some(k) = kept.as_ref().filter(|k| self.fresh(k.fetched_at)) {
            return Ok(k.value.clone());
        }
        // A folder that had names was never missing: they are kept instead.
        let missing = match kept {
            Some(_) => None,
            None => self.cache.get_json::<bool>(NS_MISSING, &key)?,
        };
        if missing.as_ref().is_some_and(|m| self.fresh(m.fetched_at)) {
            return Ok(Vec::new());
        }
        let result = self.ask_files(server, dir, &key, kept.as_ref());
        // What was last known for certain, whatever its age.
        let known = kept.map(|k| k.value).or(missing.map(|_| Vec::new()));
        or_kept(result, known)
    }

    fn ask_files(
        &self,
        server: &str,
        dir: &str,
        key: &str,
        kept: Option<&Stored<Vec<String>>>,
    ) -> Result<Vec<String>, SourceError> {
        if self.server_down.load(Ordering::Relaxed) {
            return Err(down());
        }
        if let Some(e) = lock(&self.unreachable).clone() {
            return Err(e.into());
        }
        let url = format!("{}/{}/{dir}/", self.cfg.base, encode_segment(server));
        let answer = match self.ask(NS_INDEX, key, &url, parse_apache_files, kept) {
            Ok(Answer::Names(names)) => {
                lock(&self.named).insert(server.to_string());
                return Ok(names);
            }
            Err(e) if !matches!(e, SourceError::Net(NetError::Status { .. })) => return Err(e),
            other => other,
        };
        // Nothing there. Only a root read after that answer can tell a
        // missing folder from a server that went down.
        let root = self.live_root(true);
        if matches!(root, Err(SourceError::NotResponding { .. })) {
            self.server_down.store(true, Ordering::Relaxed);
        }
        let listed = root?.iter().any(|s| s == server);
        match answer? {
            _ if !listed => Err(unlisted(server)),
            Answer::NotFound if kept.is_none() => {
                if !self.has_other_names(server, dir)? {
                    self.system_page(server, dir)?;
                }
                self.cache.put_json(NS_MISSING, key, &true, None)?;
                Ok(Vec::new())
            }
            // The server keeps no empty folder, and one that had names does
            // not vanish while its system stays: it is not well yet.
            _ => Err(down()),
        }
    }

    /// Whether another folder of `server` gives names now: only then is the
    /// one that is not there really missing, and not a server coming back.
    fn has_other_names(&self, server: &str, dir: &str) -> Result<bool, SourceError> {
        if lock(&self.named).contains(server) {
            return Ok(true);
        }
        for other in Media::ALL.into_iter().filter_map(named_dir) {
            if other == dir {
                continue;
            }
            let key = format!("{server}/{other}");
            let kept = self.kept(NS_INDEX, &key)?;
            let url = format!("{}/{}/{other}/", self.cfg.base, encode_segment(server));
            match self.ask(NS_INDEX, &key, &url, parse_apache_files, kept.as_ref()) {
                Ok(Answer::Names(_)) => {
                    lock(&self.named).insert(server.to_string());
                    return Ok(true);
                }
                Err(SourceError::Net(e)) if e.pauses() => return Err(e.into()),
                _ => {}
            }
        }
        Ok(false)
    }

    /// Whether `dir` is really missing, by the page of its system, when no
    /// other folder of it gives names. The page lists others but not `dir`:
    /// it is. It lists none: the system has no art, which is not remembered.
    /// It lists `dir`, or does not answer: the server is not well yet.
    fn system_page(&self, server: &str, dir: &str) -> Result<(), SourceError> {
        let url = format!("{}/{}/", self.cfg.base, encode_segment(server));
        let resp = self
            .http
            .get(&HttpRequest::get(&url).max_bytes(MAX_INDEX_BYTES))?;
        if !(200..=299).contains(&resp.status) {
            return Err(down());
        }
        let dirs = parse_apache_dirs(&String::from_utf8_lossy(&resp.body));
        if dirs.iter().any(|d| d == dir) {
            Err(down())
        } else if dirs.iter().any(|d| d.starts_with("Named_")) {
            Ok(())
        } else {
            Err(unlisted(server))
        }
    }

    /// What is kept of the listing of `system` and `media`; `None` when the
    /// kept root does not have that system.
    fn listing(
        &self,
        root: &Stored<Vec<String>>,
        system: &System,
        media: Media,
    ) -> Option<Listing> {
        let wanted = system.libretro.as_deref()?.to_lowercase();
        let folder = root.value.iter().find(|s| s.to_lowercase() == wanted)?;
        let key = format!("{folder}/{}", named_dir(media).unwrap_or_default());
        let names = self.kept(NS_INDEX, &key).ok().flatten();
        let missing = match names {
            Some(_) => None,
            None => self.cache.get_json::<bool>(NS_MISSING, &key).ok().flatten(),
        };
        let at = names
            .map(|k| k.fetched_at)
            .or(missing.as_ref().map(|m| m.fetched_at));
        Some(Listing {
            folder: folder.clone(),
            media,
            here: at.is_some(),
            missing: missing.is_some(),
            fresh: at.is_some_and(|t| self.fresh(t)),
        })
    }

    /// The server folder for `system`, matched case-insensitively against the live root.
    pub fn server_system(&self, system: &System) -> Result<String, SourceError> {
        let unavailable = || SourceError::SystemUnavailable {
            source: SOURCE_ID.into(),
            system: system.name.clone(),
        };
        let wanted = system
            .libretro
            .as_deref()
            .ok_or_else(unavailable)?
            .to_lowercase();
        self.root()?
            .iter()
            .find(|s| s.to_lowercase() == wanted)
            .cloned()
            .ok_or_else(unavailable)
    }

    fn index(&self, server: &str, media: Media) -> Result<Arc<Index>, SourceError> {
        let Some(dir) = named_dir(media) else {
            return Ok(Arc::new(Index::default()));
        };
        let map_key = (server.to_string(), media);
        if let Some(i) = lock(&self.indexes).get(&map_key) {
            return i.clone().map_err(SourceError::from);
        }
        let files = match self.files(server, dir) {
            Ok(files) => files,
            Err(e) => {
                let (result, keep) = remember::<Index>(Err(e));
                if let Some(keep) = keep {
                    lock(&self.indexes).insert(map_key, keep);
                }
                return result;
            }
        };
        let mut entries = Vec::with_capacity(files.len());
        let mut by_key = HashMap::new();
        for file in files {
            let parsed = parse_name(&key_display(&file), false);
            by_key.entry(libretro_key(&file)).or_insert(entries.len());
            entries.push(Entry { file, parsed });
        }
        let index = Arc::new(Index { entries, by_key });
        lock(&self.indexes).insert(map_key, Ok(index.clone()));
        Ok(index)
    }

    /// The live root's spelling of a folder name (any case), or `None`
    /// when the server does not list it.
    fn server_folder(&self, name: &str) -> Result<Option<String>, SourceError> {
        let wanted = name.to_lowercase();
        Ok(self
            .root()?
            .iter()
            .find(|s| s.to_lowercase() == wanted)
            .cloned())
    }

    /// Every match in one server folder: canonical name, then the file
    /// name, then (when `fuzzy` and nothing exact was found) fuzzy.
    /// Unsorted.
    fn matches(
        &self,
        server: &str,
        q: &ArtQuery,
        fuzzy: bool,
    ) -> Result<Vec<Candidate>, SourceError> {
        let index = self.index(server, q.media)?;
        let mut out: Vec<Candidate> = Vec::new();
        let mut taken = vec![false; index.entries.len()];
        let mut push = |i: usize, kind: MatchKind, score: u8, out: &mut Vec<Candidate>| {
            if !taken[i] {
                taken[i] = true;
                out.push(self.candidate(server, q.media, &index.entries[i], kind, score));
            }
        };
        // 1. canonical (DAT / arcade) name, then its other regions.
        if let Some(canon) = q.canonical {
            let key = libretro_key(&sanitise_libretro(canon));
            if let Some(&i) = index.by_key.get(&key) {
                push(i, MatchKind::Canonical, 100, &mut out);
            }
            let title = parse_name(canon, false).key;
            for (i, e) in index.entries.iter().enumerate() {
                if !title.is_empty() && e.parsed.key == title {
                    push(i, MatchKind::TitleExact, 95, &mut out);
                }
            }
        }
        if q.by_name {
            // 2. the ROM file name as is.
            let key = libretro_key(&sanitise_libretro(q.stem));
            if let Some(&i) = index.by_key.get(&key) {
                push(i, MatchKind::NameExact, 100, &mut out);
            }
            // 3. same title, any region.
            for (i, e) in index.entries.iter().enumerate() {
                if !q.rom.key.is_empty() && e.parsed.key == q.rom.key {
                    push(i, MatchKind::TitleExact, 95, &mut out);
                }
            }
            // 4. fuzzy, only when nothing exact was found.
            if out.is_empty() && fuzzy && q.fuzzy && !q.rom.key.is_empty() {
                let mut scored: Vec<(u8, usize)> = index
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| compatible(q.rom, &e.parsed))
                    .map(|(i, e)| {
                        let full = score(&q.rom.key, &e.parsed.key);
                        let short = score(&q.rom.short_key, &e.parsed.short_key).saturating_sub(10);
                        (full.max(short), i)
                    })
                    .filter(|(s, _)| *s >= q.min_score)
                    .collect();
                scored.sort_by(|a, b| {
                    b.0.cmp(&a.0)
                        .then_with(|| index.entries[a.1].file.cmp(&index.entries[b.1].file))
                });
                for (s, i) in scored.into_iter().take(q.max_candidates) {
                    push(i, MatchKind::Fuzzy, s.min(94), &mut out);
                }
            }
        }
        Ok(out)
    }

    fn candidate(
        &self,
        server: &str,
        media: Media,
        e: &Entry,
        kind: MatchKind,
        score: u8,
    ) -> Candidate {
        let dir = named_dir(media).unwrap_or_default();
        let file = encode_segment(&e.file);
        Candidate {
            source: SOURCE_ID.into(),
            media,
            name: key_display(&e.file),
            url: format!("{}/{}/{dir}/{file}", self.cfg.base, encode_segment(server)),
            fallback_url: Some(format!(
                "{}/{}/master/{dir}/{file}",
                self.cfg.raw_base,
                encode_segment(&raw_repo_name(server))
            )),
            regions: e.parsed.regions.clone(),
            kind,
            score,
            votes: None,
            consensus: 0,
            origin: None,
            ..Default::default()
        }
    }
}

/// What to remember of a listing fetch for the rest of the run: a listing,
/// an outage, or a network failure that does not pause (an HTTP 500, an
/// oversized listing), so it is not asked again for every ROM. A pausing
/// failure is not remembered (the re-run retries it), nor is a cache error.
fn remember<T>(
    r: Result<Arc<T>, SourceError>,
) -> (Result<Arc<T>, SourceError>, Option<Remembered<T>>) {
    let miss = match r {
        Ok(v) => return (Ok(v.clone()), Some(Ok(v))),
        Err(SourceError::Net(e)) if !e.pauses() => Miss::Net(e),
        Err(SourceError::NotResponding { .. }) => Miss::Down,
        Err(SourceError::SystemUnavailable { system, .. }) => Miss::Unlisted(system),
        Err(e) => return (Err(e), None),
    };
    (Err(miss.clone().into()), Some(Err(miss)))
}

/// File name without its `.png` extension (any case), as shown to users.
fn key_display(file: &str) -> String {
    // `get` instead of indexing: never slice inside a multi-byte character.
    match file
        .len()
        .checked_sub(4)
        .and_then(|i| Some((i, file.get(i..)?)))
    {
        Some((i, ext)) if i > 0 && ext.eq_ignore_ascii_case(".png") => file[..i].to_string(),
        _ => file.to_string(),
    }
}

impl ArtSource for LibretroSource<'_> {
    fn id(&self) -> &str {
        SOURCE_ID
    }

    fn offers(&self, system: &System, media: Media) -> bool {
        system.libretro.is_some() && named_dir(media).is_some()
    }

    /// The kept lists still answer for their systems.
    fn rest(&self) -> bool {
        if !self.is_down() {
            self.server_down.store(true, Ordering::Relaxed);
        }
        true
    }

    /// Only after a wait: an outage lasts for the run.
    fn wake(&self) {
        *lock(&self.unreachable) = None;
    }

    fn is_down(&self) -> bool {
        self.server_down.load(Ordering::Relaxed) || lock(&self.unreachable).is_some()
    }

    /// Reads the root first, unless every listing needed is here and
    /// fresh: an outage is known before any game. A bad root alone is not
    /// one: with a kept root, one folder that is needed is asked too.
    fn prepare(&self, units: &[(&System, Media)], asking: &dyn Fn()) -> Result<(), SourceError> {
        let kept_root = self.kept_root().ok().flatten();
        let fresh_root = kept_root.as_ref().is_some_and(|r| self.fresh(r.fetched_at));
        let listings: Vec<Listing> = units
            .iter()
            .filter_map(|(system, media)| self.listing(kept_root.as_ref()?, system, *media))
            .collect();
        let known = listings.len() == units.len() && listings.iter().all(|l| l.fresh);
        if known && fresh_root {
            return Ok(());
        }
        asking();
        let Err(e) = self.live_root(false) else {
            return Ok(());
        };
        if known {
            // Every listing is here: a kept root of any age is enough.
            return Ok(());
        }
        if !matches!(e, SourceError::Net(NetError::RateLimited { .. })) {
            let refused = lock(&self.unreachable).take();
            // The folder likeliest to exist, so that a 404 means something.
            let probe = listings
                .iter()
                .filter(|l| !l.fresh)
                .min_by_key(|l| (l.missing, l.media != Media::Cover));
            if let (Some(l), Some(dir)) = (probe, probe.and_then(|l| named_dir(l.media))) {
                let key = format!("{}/{dir}", l.folder);
                let kept = self.kept(NS_INDEX, &key)?;
                if self.ask_files(&l.folder, dir, &key, kept.as_ref()).is_ok() {
                    return Ok(());
                }
            }
            if refused.is_some() {
                *lock(&self.unreachable) = refused;
            }
        }
        if matches!(e, SourceError::NotResponding { .. }) {
            self.server_down.store(true, Ordering::Relaxed);
        }
        // Old lists still answer for their systems.
        if listings.iter().any(|l| l.here) {
            return Ok(());
        }
        Err(e)
    }

    fn candidates(&self, q: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        if named_dir(q.media).is_none() {
            return Ok(Vec::new());
        }
        let server = self.server_system(q.system)?;
        let mut out = self.matches(&server, q, q.system.libretro_also.is_empty())?;
        if out.is_empty() && !q.system.libretro_also.is_empty() {
            // Extra folders (spec D9): every folder by exact name first, in
            // order, so a near title in the primary never hides the exact
            // cover in an extra folder; fuzzy only when none had it, again
            // primary first. Folders missing from the live root are skipped.
            let mut folders = vec![server];
            for also in &q.system.libretro_also {
                if let Some(s) = self.server_folder(also)? {
                    folders.push(s);
                }
            }
            for server in folders.iter().skip(1) {
                out = self.matches(server, q, false)?;
                if !out.is_empty() {
                    break;
                }
            }
            if out.is_empty() {
                for server in &folders {
                    out = self.matches(server, q, true)?;
                    if !out.is_empty() {
                        break;
                    }
                }
            }
        }
        sort_candidates(&mut out);
        out.truncate(q.max_candidates.max(1) + 8); // keep every exact variant, bounded
        Ok(out)
    }

    fn has_name(&self, system: &System, media: Media, name: &str) -> Result<bool, SourceError> {
        if named_dir(media).is_none() {
            return Ok(false);
        }
        let key = libretro_key(name);
        let server = self.server_system(system)?;
        if self.index(&server, media)?.by_key.contains_key(&key) {
            return Ok(true);
        }
        for also in &system.libretro_also {
            if let Some(server) = self.server_folder(also)? {
                if self.index(&server, media)?.by_key.contains_key(&key) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn fetch(&self, c: &Candidate) -> Result<Vec<u8>, SourceError> {
        let mut last = SourceError::NotFound(c.url.clone());
        for url in std::iter::once(&c.url).chain(c.fallback_url.iter()) {
            match self
                .http
                .get(&HttpRequest::get(url.clone()).max_bytes(MAX_IMAGE_BYTES))
            {
                Ok(r) if (200..300).contains(&r.status) && !r.body.is_empty() => return Ok(r.body),
                Ok(_) => last = SourceError::NotFound(url.clone()),
                Err(e @ NetError::RateLimited { .. }) => return Err(e.into()),
                Err(e) => last = e.into(),
            }
        }
        Err(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The status code is not enough: seen on 2026-12-22, a 200 with an
    /// empty listing.
    #[test]
    fn the_check_reads_the_folders_not_the_status() {
        use crate::net::testing::{apache_listing, MockResponse, MockServer};
        use crate::net::{NetConfig, PoliteHttp, UreqHttp};

        let cfg = NetConfig {
            retries: 0,
            ..NetConfig::default()
        };
        let http = PoliteHttp::new(UreqHttp::new(&cfg), &cfg);
        let server = MockServer::start();
        let check = || check_server(&http, &server.base());
        server.serve_libretro_root(&["Nintendo - Game Boy Advance"]);
        assert_eq!(check(), KeyCheck::Ok);
        assert_eq!(server.requests().len(), 1, "one page, once");
        server.mock("/", MockResponse::ok(apache_listing("Index of /", &[])));
        assert_eq!(check(), KeyCheck::Unavailable);
        server.mock("/", MockResponse::ok("<html>Sign in to the hotel</html>"));
        assert_eq!(check(), KeyCheck::Unavailable);
        server.mock("/", MockResponse::status(503));
        assert_eq!(check(), KeyCheck::Unavailable);
        server.mock("/", MockResponse::status(429));
        assert_eq!(check(), KeyCheck::RateLimited);
        assert_eq!(check_server(&http, "http://127.0.0.1:1"), KeyCheck::Offline);
    }

    /// The DSiWare case (spec D9): `nds` keeps its primary folder and
    /// tries the DSi folder only when the primary has nothing.
    #[test]
    fn libretro_also_folder_is_tried_after_the_primary() {
        use crate::identify::names::parse_name;
        use crate::net::testing::MockServer;
        use crate::net::{NetConfig, PoliteHttp, UreqHttp};
        use crate::systems::SystemDb;

        const DS: &str = "Nintendo - Nintendo DS";
        const DSI: &str = "Nintendo - Nintendo DSi";
        let db = SystemDb::builtin()
            .with_overrides(&format!(
                "[[system]]\nid = \"nds\"\nlibretro = \"{DS}\"\nlibretro_also = [\"{DSI}\"]\n"
            ))
            .unwrap();
        let nds = db.get("nds").unwrap();
        let cfg = NetConfig {
            retries: 0,
            ..NetConfig::default()
        };
        let http = PoliteHttp::new(UreqHttp::new(&cfg), &cfg);
        let lookup = |server: &MockServer, stem: &str| {
            let cache = Cache::in_memory().unwrap();
            let src = LibretroSource::new(
                &http,
                &cache,
                LibretroConfig {
                    base: server.base(),
                    raw_base: server.url("/raw"),
                    ..LibretroConfig::default()
                },
            );
            let rom = parse_name(stem, false);
            let found = src
                .candidates(&ArtQuery {
                    system: nds,
                    media: Media::Cover,
                    canonical: None,
                    rom: &rom,
                    stem,
                    by_name: true,
                    fuzzy: true,
                    min_score: 65,
                    max_candidates: 5,
                    hash: None,
                    size: 0,
                    file_name: stem,
                    rom_path: None,
                    ext_ids: &[],
                    ids: None,
                    max_assets: 5,
                    bezel: Default::default(),
                })
                .unwrap();
            let has = src.has_name(nds, Media::Cover, stem).unwrap();
            (found, has)
        };

        // Only the extra folder has it: one candidate under that folder.
        let only_also = MockServer::start();
        only_also.serve_libretro_root(&[DS, DSI]);
        only_also.serve_libretro_index(DS, "Named_Boxarts", &["Other Game (USA).png"]);
        only_also.serve_libretro_index(DSI, "Named_Boxarts", &["Foo (USA).png"]);
        let (found, has) = lookup(&only_also, "Foo (USA)");
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].kind, MatchKind::NameExact);
        assert!(
            found[0]
                .url
                .contains(&format!("/{}/Named_Boxarts/", encode_segment(DSI))),
            "{}",
            found[0].url
        );
        assert!(has, "has_name looks in the extra folder too");

        // Both have it: the primary wins and the extra folder is not asked.
        let both = MockServer::start();
        both.serve_libretro_root(&[DS, DSI]);
        both.serve_libretro_index(DS, "Named_Boxarts", &["Foo (USA).png"]);
        both.serve_libretro_index(DSI, "Named_Boxarts", &["Foo (USA).png"]);
        let (found, has) = lookup(&both, "Foo (USA)");
        assert!(has);
        assert!(!found.is_empty());
        assert!(
            found.iter().all(|c| c
                .url
                .contains(&format!("/{}/Named_Boxarts/", encode_segment(DS)))),
            "{found:?}"
        );
        let dsi_dir = format!("/{}/", encode_segment(DSI));
        assert!(
            both.requests()
                .iter()
                .all(|r| !r.path.starts_with(&dsi_dir)),
            "the extra folder is not listed when the primary answers"
        );

        // Neither has it, and an extra folder missing from the live root
        // is skipped instead of failing the lookup.
        let missing = MockServer::start();
        missing.serve_libretro_root(&[DS]);
        missing.serve_libretro_index(DS, "Named_Boxarts", &["Other Game (USA).png"]);
        let (found, has) = lookup(&missing, "Foo (USA)");
        assert!(found.iter().all(|c| c.kind == MatchKind::Fuzzy) && !has);

        // A near title in the primary must not hide the exact cover in the
        // extra folder (spec §9: every folder by name before any fuzzy).
        let near = MockServer::start();
        near.serve_libretro_root(&[DS, DSI]);
        near.serve_libretro_index(DS, "Named_Boxarts", &["Puzzle Quest Galaxy (USA).png"]);
        near.serve_libretro_index(DSI, "Named_Boxarts", &["Puzzle Quest Galaxie (USA).png"]);
        let (found, has) = lookup(&near, "Puzzle Quest Galaxie (USA)");
        assert!(has);
        assert_eq!(
            found.first().map(|c| c.kind),
            Some(MatchKind::NameExact),
            "{found:?}"
        );
        assert!(
            found[0]
                .url
                .contains(&format!("/{}/Named_Boxarts/", encode_segment(DSI))),
            "{}",
            found[0].url
        );

        // Only near titles anywhere: the primary's fuzzy hit still answers.
        let fuzzy = MockServer::start();
        fuzzy.serve_libretro_root(&[DS, DSI]);
        fuzzy.serve_libretro_index(DS, "Named_Boxarts", &["Puzzle Quest Galaxy (USA).png"]);
        fuzzy.serve_libretro_index(DSI, "Named_Boxarts", &["Unrelated Thing (USA).png"]);
        let (found, has) = lookup(&fuzzy, "Puzzle Quest Galaxie (USA)");
        assert!(!has);
        assert_eq!(
            found.first().map(|c| c.kind),
            Some(MatchKind::Fuzzy),
            "{found:?}"
        );
        assert!(
            found[0]
                .url
                .contains(&format!("/{}/Named_Boxarts/", encode_segment(DS))),
            "{}",
            found[0].url
        );
    }

    #[test]
    fn key_display_strips_only_a_png_extension() {
        assert_eq!(key_display("Zelda (USA).PNG"), "Zelda (USA)");
        assert_eq!(key_display(".png"), ".png");
        assert_eq!(key_display("ab"), "ab");
        assert_eq!(key_display("éé"), "éé", "no slicing inside a character");
    }

    #[test]
    fn safe_name_keeps_ellipses_and_drops_bidi_and_urls() {
        assert_eq!(
            safe_name("Wait...%20What%20(USA).png").as_deref(),
            Some("Wait... What (USA).png")
        );
        assert_eq!(safe_name("https://evil/x.png"), None);
        assert_eq!(safe_name("%E2%81%A6x.png"), None);
        assert_eq!(safe_name("%FF.png"), None, "invalid UTF-8");
    }
}
