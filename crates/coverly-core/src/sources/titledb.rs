//! Images of Switch games (block 3.1, tanda 2): the icon, the banner and
//! the screenshots whose addresses the optional Switch catalogue kept.
//! Nothing is asked while planning. Off unless the catalogue, its images
//! and this source are on; the images stay on the person's own disk.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::steamgriddb::MAX_IMAGE_BYTES;
use super::{ArtQuery, ArtSource, Candidate, MatchKind, SourceError};
use crate::catalog::{is_eshop_image, SwitchCatalog, TitleNames, CATALOG_FILE};
use crate::net::{Http, HttpRequest};
use crate::profiles::Media;
use crate::systems::System;

/// Source id, in settings, candidates and journals.
pub const ID: &str = "titledb";

/// The Switch catalogue as an image source.
pub struct TitledbSource<'a> {
    http: &'a dyn Http,
    /// Holds the catalogue, opened when a game is looked up; never created.
    data_dir: PathBuf,
    on: bool,
    catalog: OnceLock<Option<SwitchCatalog>>,
}

impl<'a> TitledbSource<'a> {
    pub fn new(http: &'a dyn Http, data_dir: &Path) -> Self {
        TitledbSource {
            http,
            data_dir: data_dir.to_path_buf(),
            on: false,
            catalog: OnceLock::new(),
        }
    }

    /// Whether the catalogue and its images are on
    /// (`SwitchCatalogSettings::icons_on`): without them there is no
    /// candidate, whatever an old catalogue file still holds.
    pub fn set_on(&mut self, on: bool) {
        self.on = on;
    }

    fn catalog(&self) -> Option<&SwitchCatalog> {
        self.catalog
            .get_or_init(|| {
                let here = self.on && self.data_dir.join(CATALOG_FILE).is_file();
                here.then(|| SwitchCatalog::open(&self.data_dir).ok())
                    .flatten()
            })
            .as_ref()
    }
}

impl ArtSource for TitledbSource<'_> {
    fn is_local(&self) -> bool {
        true
    }

    fn offers(&self, system: &System, media: Media) -> bool {
        system.id == "switch"
            && matches!(
                media,
                Media::Icon | Media::CoverSquare | Media::CoverWide | Media::Screenshot
            )
            && self.catalog().is_some()
    }

    fn id(&self) -> &str {
        ID
    }

    fn candidates(&self, q: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        if q.system.id != "switch" {
            return Err(SourceError::SystemUnavailable {
                source: ID.into(),
                system: q.system.name.clone(),
            });
        }
        let Some(tid) = q
            .ids
            .and_then(|i| i.title_id.as_deref())
            .filter(|t| t.len() == 16)
            .and_then(|t| u64::from_str_radix(t, 16).ok())
        else {
            return Ok(Vec::new());
        };
        let Some(catalog) = self.catalog() else {
            return Ok(Vec::new());
        };
        let art = catalog.art_urls(tid);
        let urls: Vec<String> = match q.media {
            Media::Icon | Media::CoverSquare => art.icon.into_iter().collect(),
            Media::CoverWide => art.banner.into_iter().collect(),
            Media::Screenshot => art.screenshots,
            _ => Vec::new(),
        };
        Ok(urls
            .into_iter()
            .map(|url| Candidate {
                source: ID.into(),
                media: q.media,
                name: q.canonical.unwrap_or(q.stem).to_string(),
                url,
                kind: MatchKind::Canonical,
                score: 100,
                consensus: 1,
                origin: Some(format!("{:016X}", crate::consoles::switch_base(tid))),
                ..Candidate::default()
            })
            .collect())
    }

    fn has_name(&self, _: &System, _: Media, _: &str) -> Result<bool, SourceError> {
        Ok(false)
    }

    fn fetch(&self, c: &Candidate) -> Result<Vec<u8>, SourceError> {
        let missing = || SourceError::NotFound(c.url.clone());
        if !is_eshop_image(&c.url) {
            return Err(missing());
        }
        let resp = self.http.get(
            &HttpRequest::get(c.url.clone())
                .same_host_redirects()
                .max_bytes(MAX_IMAGE_BYTES),
        )?;
        if !(200..300).contains(&resp.status) || resp.body.is_empty() {
            return Err(missing());
        }
        Ok(resp.body)
    }
}
