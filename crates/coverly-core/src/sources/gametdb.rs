//! GameTDB images (block 3.1, tanda 2 §4.3): front, 3D box, disc, and the
//! back and spine cut from its whole wrap. Off unless the person turns it
//! on.
//!
//! Its image host does not want to be crawled, so nothing is asked while
//! planning (N7): a candidate is an address that may answer 404, and
//! fetching it tries the next language of the same image. Every request
//! waits its turn in the same queue as the lists, 30 seconds apart.
//!
//! No image or folder name here was seen live: the host's robots rules
//! refuse automatic visits, so [`KINDS`] is **to be confirmed live** by a
//! person who turns the source on.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use super::steamgriddb::MAX_IMAGE_BYTES;
use super::{ArtQuery, ArtSource, Candidate, MatchKind, SourceError};
use crate::identify::names::Region;
use crate::image::ImageLimits;
use crate::matching::RegionPref;
use crate::metadata::gametdb_store::{gametdb_db, gametdb_ids, GametdbStore, GAMETDB_FILE};
use crate::net::hosts::GAMETDB_BASE;
use crate::net::{Http, HttpRequest, Limiter};
use crate::profiles::Media;
use crate::systems::System;

/// Source id, in settings, candidates and journals.
pub const ID: &str = "gametdb";

/// Languages tried for one image: each miss costs half a minute.
const MAX_LANGS: usize = 4;

/// `(platform folder, slot, image folder, extension)`: to be confirmed
/// live.
const KINDS: &[(&str, Media, &str, &str)] = &[
    ("wii", Media::Cover, "cover", "png"),
    ("wii", Media::Box3d, "cover3D", "png"),
    ("wii", Media::Physical, "disc", "png"),
    ("wii", Media::BoxBack, "coverfullHQ", "png"),
    ("wii", Media::BoxSpine, "coverfullHQ", "png"),
    ("wiiu", Media::Cover, "coverM", "jpg"),
    ("wiiu", Media::Box3d, "cover3D", "png"),
    ("wiiu", Media::Physical, "disc", "png"),
    ("wiiu", Media::BoxBack, "coverfullHQ", "jpg"),
    ("wiiu", Media::BoxSpine, "coverfullHQ", "jpg"),
    ("3ds", Media::Cover, "coverM", "jpg"),
    ("3ds", Media::Box3d, "box", "png"),
    ("ds", Media::Cover, "coverM", "jpg"),
    ("ds", Media::Box3d, "box", "jpg"),
    ("ps3", Media::Cover, "coverM", "jpg"),
    ("ps3", Media::Box3d, "cover3D", "png"),
    ("ps3", Media::Physical, "disc", "png"),
];

/// Whether GameTDB has `media` images for `system`.
pub fn has_images(system: &str, media: Media) -> bool {
    platform(system).is_some_and(|p| KINDS.iter().any(|(k, m, _, _)| *k == p && *m == media))
}

fn platform(system: &str) -> Option<&'static str> {
    Some(match system {
        "wii" | "gamecube" => "wii",
        "wiiu" => "wiiu",
        "3ds" => "3ds",
        "nds" => "ds",
        "ps3" => "ps3",
        _ => return None,
    })
}

/// The language folders of a region, best first.
fn folders(region: Region) -> &'static [&'static str] {
    match region {
        Region::Usa => &["US"],
        Region::World | Region::Europe => &["EN"],
        Region::Japan => &["JA"],
        Region::UnitedKingdom => &["EN"],
        Region::Australia => &["AU", "EN"],
        Region::Canada => &["US", "FR"],
        Region::Brazil => &["PT", "US"],
        Region::France => &["FR", "EN"],
        Region::Germany => &["DE", "EN"],
        Region::Italy => &["IT", "EN"],
        Region::Spain => &["ES", "EN"],
        Region::Netherlands => &["NL", "EN"],
        Region::Sweden => &["SE", "EN"],
        Region::Russia => &["RU", "EN"],
        Region::Korea => &["KO"],
        Region::China => &["ZHCN"],
        Region::Taiwan | Region::HongKong => &["ZHTW"],
        Region::Asia => &["ZHTW", "EN"],
    }
}

/// Where a language folder's art was sold, for the region ranking.
fn region_of(folder: &str) -> Option<Region> {
    Some(match folder {
        "US" => Region::Usa,
        "EN" => Region::Europe,
        "JA" => Region::Japan,
        "KO" => Region::Korea,
        "AU" => Region::Australia,
        "FR" => Region::France,
        "DE" => Region::Germany,
        "IT" => Region::Italy,
        "ES" => Region::Spain,
        "NL" => Region::Netherlands,
        "SE" => Region::Sweden,
        "RU" => Region::Russia,
        "PT" => Region::Brazil,
        "ZHCN" => Region::China,
        "ZHTW" => Region::Taiwan,
        _ => return None,
    })
}

/// A piece of the wrap: millimetres of a DVD case's paper (273 wide, the
/// back 129.5, the spine 14).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrapPart {
    Back,
    Spine,
}

/// Cuts `part` out of a whole wrap; `None` when its shape is not that of
/// a DVD case.
pub fn cut_wrap(bytes: &[u8], part: WrapPart) -> Option<Vec<u8>> {
    let img = crate::image::decode_limited(bytes, &ImageLimits::default()).ok()?;
    let (w, h) = (img.width(), img.height());
    let ratio = f64::from(w) / f64::from(h.max(1));
    if !(1.35..=1.60).contains(&ratio) {
        return None;
    }
    let at = |mm: f64| (f64::from(w) * mm / 273.0).round() as u32;
    let (from, to) = match part {
        WrapPart::Back => (0, at(129.5)),
        WrapPart::Spine => (at(129.5), at(143.5)),
    };
    let mut out = Cursor::new(Vec::new());
    img.crop_imm(from, 0, (to - from).max(1), h)
        .write_to(&mut out, ::image::ImageFormat::Png)
        .ok()?;
    Some(out.into_inner())
}

/// The GameTDB image source.
pub struct GametdbSource<'a> {
    http: &'a dyn Http,
    /// Holds the lists, opened when a game is looked up; never created.
    cache_dir: PathBuf,
    lists: OnceLock<Option<GametdbStore>>,
    limiter: Arc<Limiter>,
    base: String,
    regions: Vec<RegionPref>,
}

impl<'a> GametdbSource<'a> {
    pub fn new(
        http: &'a dyn Http,
        cache_dir: &Path,
        limiter: Arc<Limiter>,
        base: &str,
        regions: &[RegionPref],
    ) -> Self {
        GametdbSource {
            http,
            cache_dir: cache_dir.to_path_buf(),
            lists: OnceLock::new(),
            limiter,
            base: base.trim_end_matches('/').to_string(),
            regions: regions.to_vec(),
        }
    }

    /// The person's region order (Ajustes › Coincidencias).
    pub fn set_regions(&mut self, regions: &[RegionPref]) {
        self.regions = regions.to_vec();
    }

    fn lists(&self) -> Option<&GametdbStore> {
        self.lists
            .get_or_init(|| {
                let here = self.cache_dir.join(GAMETDB_FILE).is_file();
                here.then(|| GametdbStore::open(&self.cache_dir, GAMETDB_BASE).ok())
                    .flatten()
            })
            .as_ref()
    }

    /// The id its images are filed under: six characters on disc systems,
    /// four on DS and 3DS, nine on PS3. A shorter one is completed from
    /// the list, when it is here.
    fn image_id(&self, q: &ArtQuery) -> Option<String> {
        let ids = q.ids?;
        let system = q.system.id.as_str();
        let listed = self.lists().and_then(|l| l.lookup(system, ids));
        let id = match listed {
            Some(g) => g.id,
            None => gametdb_ids(system, ids).into_iter().next()?,
        };
        let len = match gametdb_db(system)? {
            "3dstdb" | "dstdb" => 4,
            "ps3tdb" => 9,
            _ => 6,
        };
        // It goes into a path: letters and digits only.
        (id.len() == len && id.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(id)
    }

    /// The language folders to try, in the person's region order.
    fn languages(&self, rom: &[Region]) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        let mut push = |r: Region| {
            for f in folders(r) {
                if !out.contains(f) {
                    out.push(f);
                }
            }
        };
        for pref in &self.regions {
            match pref {
                RegionPref::RomOwn => rom.iter().copied().for_each(&mut push),
                RegionPref::Region(r) => push(*r),
            }
        }
        if out.is_empty() {
            out.push("EN");
        }
        out.truncate(MAX_LANGS);
        out
    }

    /// The addresses `url` stands for, in order, and the cut it asks for.
    /// `None` for an address this source did not write.
    fn expand(&self, url: &str) -> Option<(Vec<String>, Option<WrapPart>)> {
        let (first, fragment) = url.split_once('#').unwrap_or((url, ""));
        let rest = first.strip_prefix(&self.base)?.strip_prefix('/')?;
        let parts: Vec<&str> = rest.split('/').collect();
        let [platform, kind, lang, file] = parts.as_slice() else {
            return None;
        };
        let (id, ext) = file.split_once('.')?;
        let plain = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric());
        if !plain(id)
            || !KINDS
                .iter()
                .any(|(p, _, k, e)| p == platform && k == kind && *e == ext)
        {
            return None;
        }
        let mut langs = vec![*lang];
        let mut part = None;
        for pair in fragment.split('&') {
            match pair.split_once('=') {
                Some(("or", more)) => langs.extend(more.split(',')),
                Some(("wrap", "back")) => part = Some(WrapPart::Back),
                Some(("wrap", "spine")) => part = Some(WrapPart::Spine),
                _ => {}
            }
        }
        langs.truncate(MAX_LANGS);
        langs.iter().all(|l| region_of(l).is_some()).then(|| {
            let urls = langs
                .iter()
                .map(|l| format!("{}/{platform}/{kind}/{l}/{file}", self.base))
                .collect();
            (urls, part)
        })
    }
}

impl ArtSource for GametdbSource<'_> {
    fn is_local(&self) -> bool {
        true
    }

    fn offers(&self, system: &System, media: Media) -> bool {
        has_images(&system.id, media)
    }

    fn id(&self) -> &str {
        ID
    }

    fn candidates(&self, q: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        let Some(platform) = platform(&q.system.id) else {
            return Err(SourceError::SystemUnavailable {
                source: ID.into(),
                system: q.system.name.clone(),
            });
        };
        let Some((_, _, kind, ext)) = KINDS
            .iter()
            .find(|(p, m, _, _)| *p == platform && *m == q.media)
        else {
            return Ok(Vec::new());
        };
        let Some(id) = self.image_id(q) else {
            return Ok(Vec::new());
        };
        let langs = self.languages(&q.rom.regions);
        let (first, more) = langs.split_first().expect("never empty");
        let mut fragment: Vec<String> = Vec::new();
        if !more.is_empty() {
            fragment.push(format!("or={}", more.join(",")));
        }
        match q.media {
            Media::BoxBack => fragment.push("wrap=back".into()),
            Media::BoxSpine => fragment.push("wrap=spine".into()),
            _ => {}
        }
        let mut url = format!("{}/{platform}/{kind}/{first}/{id}.{ext}", self.base);
        if !fragment.is_empty() {
            url.push('#');
            url.push_str(&fragment.join("&"));
        }
        Ok(vec![Candidate {
            source: ID.into(),
            media: q.media,
            name: q.canonical.unwrap_or(q.stem).to_string(),
            url,
            regions: region_of(first).into_iter().collect(),
            kind: MatchKind::Canonical,
            score: 100,
            consensus: 1,
            origin: Some(id),
            ..Candidate::default()
        }])
    }

    fn has_name(&self, _: &System, _: Media, _: &str) -> Result<bool, SourceError> {
        Ok(false)
    }

    fn fetch(&self, c: &Candidate) -> Result<Vec<u8>, SourceError> {
        self.fetch_unless(c, &|| false)
    }

    fn fetch_unless(&self, c: &Candidate, stop: &dyn Fn() -> bool) -> Result<Vec<u8>, SourceError> {
        let missing = || SourceError::NotFound(c.url.clone());
        let (urls, part) = self.expand(&c.url).ok_or_else(missing)?;
        for url in urls {
            let resp = {
                let turn = self.limiter.acquire_unless(stop);
                let _turn = turn.ok_or(SourceError::Stopped)?;
                // One attempt: a repeat would skip the queue of this host.
                self.http.get(
                    &HttpRequest::get(url)
                        .same_host_redirects()
                        .single_attempt()
                        .max_bytes(MAX_IMAGE_BYTES),
                )?
            };
            if resp.status == 404 {
                continue;
            }
            if !(200..300).contains(&resp.status) || resp.body.is_empty() {
                return Err(missing());
            }
            return match part {
                None => Ok(resp.body),
                Some(p) => cut_wrap(&resp.body, p).ok_or_else(missing),
            };
        }
        Err(missing())
    }
}
