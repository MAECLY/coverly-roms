//! ROM identification: content hashes, names, DAT lookups (spec §16.2–§16.7).

pub mod dat;
pub mod evidence;
pub mod hash;
pub mod names;
pub mod overrides;
pub mod rahash;
pub mod sniff;
pub mod title_ids;

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::cache::Cache;
use crate::consoles::TitleKind;
use crate::metadata::libretro_meta::{cartridge_serial, MetadatStore};
use crate::scan::RomEntry;
use crate::systems::System;
use dat::{DatError, DatStore};
use hash::{HashOutcome, DEFAULT_HASH_MAX_BYTES};
use names::ParsedName;
use title_ids::TitleIds;

/// How ROMs are identified (spec §9 "matching method").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MatchMethod {
    /// Content hash against the DAT, then the file name.
    #[default]
    HashThenName,
    /// Content hash only: a ROM not in the DAT stays unknown. Arcade sets
    /// (never hashed) must have their short name in the arcade DAT.
    HashOnly,
    /// File name only: nothing is hashed.
    NameOnly,
}

/// How a ROM was identified.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IdMethod {
    /// Its content hash matched a DAT game.
    Hash,
    /// Its arcade short name matched a MAME/FBNeo set.
    ArcadeDat,
    /// The serial or package id in its own header named one DAT game
    /// (block 3.1, tanda 2 N3).
    Serial,
    /// Only its (parsed) file name is known.
    Name,
    /// Hash-only and not identified by a DAT (arcade sets included):
    /// never matched by name.
    Unknown,
    /// The user picked it in "Search by title" (D32).
    Manual,
}

/// What is known about one ROM.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Identity {
    /// The DAT or arcade name, when identified.
    pub canonical: Option<String>,
    pub method: IdMethod,
    /// 1.0 for a DAT hit, [`SERIAL_CONFIDENCE`] for a serial one, 0.0
    /// otherwise.
    pub confidence: f32,
    /// The canonical name parsed, or else the ROM stem parsed.
    pub parsed: ParsedName,
    /// The hashes, when the ROM was hashed.
    pub hash: Option<HashOutcome>,
    /// The ids the game's own headers carry (empty for a manual identity:
    /// the file may be another game than the person says).
    #[serde(default, skip_serializing_if = "TitleIds::is_empty")]
    pub ids: TitleIds,
}

/// Confidence of a serial: it proves the game, not the dump.
pub const SERIAL_CONFIDENCE: f32 = 0.95;

/// Identification settings (spec §9 defaults).
#[derive(Clone, Debug)]
pub struct IdentifyOptions {
    pub method: MatchMethod,
    /// Larger ROMs are identified by name.
    pub hash_max_bytes: u64,
    /// Translate arcade short names (`10yard`) to their description.
    pub arcade_translation: bool,
}

impl Default for IdentifyOptions {
    fn default() -> Self {
        IdentifyOptions {
            method: MatchMethod::HashThenName,
            hash_max_bytes: DEFAULT_HASH_MAX_BYTES,
            arcade_translation: true,
        }
    }
}

/// Identifies ROMs with the hash memo in the cache and on-demand DATs.
pub struct Identifier<'a> {
    cache: &'a Cache,
    dats: &'a DatStore<'a>,
    opts: IdentifyOptions,
    overrides: Option<&'a overrides::Overrides>,
    /// Downloads the serial lists of cartridges; the cached ones serve
    /// without it.
    serials: Option<&'a MetadatStore<'a>>,
    /// The list could not be asked for: not tried again for every ROM.
    serials_failed: AtomicBool,
}

impl<'a> Identifier<'a> {
    pub fn new(cache: &'a Cache, dats: &'a DatStore<'a>, opts: IdentifyOptions) -> Self {
        Identifier {
            cache,
            dats,
            opts,
            overrides: None,
            serials: None,
            serials_failed: AtomicBool::new(false),
        }
    }

    /// Cartridges get their serial from these lists, downloaded when
    /// needed (block 3.1, tanda 2 §4.2).
    pub fn with_serials(mut self, serials: &'a MetadatStore<'a>) -> Self {
        self.serials = Some(serials);
        self
    }

    /// Manual identities (D32) win over every other method.
    pub fn with_overrides(mut self, overrides: &'a overrides::Overrides) -> Self {
        self.overrides = Some(overrides);
        self
    }

    /// The server of the name catalogues does not answer: the rest of the
    /// games go by what is here, their file name at the least.
    pub fn rest_catalogues(&self) {
        self.dats.rest();
        self.serials_failed.store(true, Ordering::Relaxed);
    }

    /// Whether a name catalogue that is not here was wanted since the last
    /// call ([`DatStore::take_lacked`]).
    pub fn take_lacked(&self) -> bool {
        self.dats.take_lacked()
    }

    /// A manual identity (D32) first. Arcade: short name → description (no
    /// hashing). Otherwise, unless
    /// name-only: hash (memoised by path + size + mtime) → DAT game. A miss
    /// falls back to the parsed name; under hash-only every miss (arcade,
    /// no DAT, not in the DAT) is `Unknown` and never matched by name.
    pub fn identify(
        &self,
        rom: &RomEntry,
        system: &System,
        strip_numbering: bool,
    ) -> Result<Identity, DatError> {
        let mut found = self.identify_rom(rom, system, strip_numbering)?;
        if let Some(hash) = found.hash.as_ref().filter(|_| found.ids.is_empty()) {
            let store = self
                .serials
                .filter(|_| !self.serials_failed.load(Ordering::Relaxed));
            // One more way to ask, never a reason to stop.
            match cartridge_serial(self.cache, store, system, hash) {
                Ok(serial) => found.ids.serials.extend(serial),
                Err(_) => self.serials_failed.store(true, Ordering::Relaxed),
            }
        }
        Ok(found)
    }

    fn identify_rom(
        &self,
        rom: &RomEntry,
        system: &System,
        strip_numbering: bool,
    ) -> Result<Identity, DatError> {
        if let Some(m) = self.overrides.and_then(|o| o.get(&rom.path)) {
            return Ok(Identity {
                parsed: names::parse_name(&m.name, false),
                canonical: Some(m.name.clone()),
                method: IdMethod::Manual,
                confidence: 1.0,
                hash: None,
                ids: TitleIds::default(),
            });
        }
        let parsed = names::parse_name(rom.title_stem(), strip_numbering);
        let dats = dat::dat_sources(system);
        let mut hash = None;
        if system.arcade {
            // Arcade sets are never hashed: the short-name lookup is their
            // DAT identification.
            if self.opts.arcade_translation {
                if let Some(desc) = self.dats.arcade_description(&dats, rom.title_stem())? {
                    return Ok(Identity {
                        parsed: names::parse_name(&desc, false),
                        canonical: Some(desc),
                        method: IdMethod::ArcadeDat,
                        confidence: 1.0,
                        hash: None,
                        ids: TitleIds::default(),
                    });
                }
            }
            return Ok(self.unidentified(parsed));
        }
        if self.opts.method != MatchMethod::NameOnly && !dats.is_empty() && !rom.is_dir {
            // A folder game (systems batch 2 D26) is never opened as a
            // file: it is identified by name, so no hash reaches
            // ScreenScraper either.
            let mtime = crate::cache::mtime_ns(rom.modified);
            let outcome = match self.cache.quick_id(&rom.path, rom.size, mtime)? {
                Some(o) => o,
                None => {
                    // An unreadable file is identified by name.
                    let o = hash::hash_rom(
                        &rom.path,
                        &rom.ext,
                        system.header,
                        self.opts.hash_max_bytes,
                    )
                    .unwrap_or(HashOutcome::NameOnly);
                    self.cache.put_quick_id(&rom.path, rom.size, mtime, &o)?;
                    o
                }
            };
            if let Some(game) = self.dats.lookup(&dats, &outcome)? {
                return Ok(Identity {
                    parsed: names::parse_name(&game, false),
                    canonical: Some(game),
                    method: IdMethod::Hash,
                    confidence: 1.0,
                    hash: Some(outcome),
                    ids: title_ids::read_title_ids(&rom.path, system, self.cache),
                });
            }
            if self.opts.method == MatchMethod::HashOnly {
                return Ok(Identity {
                    canonical: None,
                    method: IdMethod::Unknown,
                    confidence: 0.0,
                    parsed,
                    hash: Some(outcome),
                    ids: TitleIds::default(),
                });
            }
            hash = Some(outcome);
        }
        if self.opts.method != MatchMethod::HashThenName {
            return Ok(self.unidentified(parsed));
        }
        let ids = title_ids::read_title_ids(&rom.path, system, self.cache);
        if let Some(game) = self.by_ids(&dats, system, &ids, &parsed, rom.title_stem())? {
            return Ok(Identity {
                parsed: names::parse_name(&game, false),
                canonical: Some(game),
                method: IdMethod::Serial,
                confidence: SERIAL_CONFIDENCE,
                hash,
                ids,
            });
        }
        Ok(Identity {
            hash,
            ids,
            ..self.unidentified(parsed)
        })
    }

    /// The DAT game the ids name (N4): the package prefix, else the first
    /// serial with hits. Several games are one answer only when they share
    /// a title; then the one of the file's region and disc, else the first
    /// by name. An update or DLC carries its game's serial and a hack or a
    /// translation the original's, so none of them is named by it.
    fn by_ids(
        &self,
        dats: &[String],
        system: &System,
        ids: &TitleIds,
        parsed: &ParsedName,
        stem: &str,
    ) -> Result<Option<String>, DatError> {
        let disc = ids.disc_no.or_else(|| names::parse_tags(stem).disc);
        if let Some(prefix) = &ids.stfs_prefix {
            let hits = self.dats.games_by_name_prefix(dats, prefix)?;
            if !hits.is_empty() {
                return Ok(one_title(hits, parsed, disc));
            }
        }
        if names::has_modification_tag(stem) {
            return Ok(None);
        }
        if matches!(
            ids.kind,
            TitleKind::Update | TitleKind::Dlc | TitleKind::System
        ) {
            return Ok(None);
        }
        for serial in &ids.serials {
            let hits = self.dats.by_serial(dats, &system.id, serial)?;
            if !hits.is_empty() {
                return Ok(one_title(hits, parsed, disc));
            }
        }
        Ok(None)
    }

    /// The identity of a ROM no DAT identified (or whose identification
    /// failed): its parsed name, unless hash-only, which never falls back
    /// to the name (`Unknown`): not without a DAT, not for an arcade set
    /// missing from it (or with translation off), not after a DAT error.
    pub fn unidentified(&self, parsed: ParsedName) -> Identity {
        Identity {
            canonical: None,
            method: if self.opts.method == MatchMethod::HashOnly {
                IdMethod::Unknown
            } else {
                IdMethod::Name
            },
            confidence: 0.0,
            parsed,
            hash: None,
            ids: TitleIds::default(),
        }
    }
}

/// The game to take from `hits` (N4); `None` when they are different
/// titles.
fn one_title(mut hits: Vec<String>, file: &ParsedName, disc: Option<u8>) -> Option<String> {
    hits.sort();
    let key = names::parse_name(hits.first()?, false).key;
    if hits.iter().any(|h| names::parse_name(h, false).key != key) {
        return None;
    }
    let fit = |h: &String| {
        let regions = names::parse_name(h, false).regions;
        let region = regions.iter().any(|r| file.regions.contains(r));
        let same_disc = disc.is_some() && names::parse_tags(h).disc == disc;
        (region, same_disc)
    };
    // The first of the best: `max_by_key` alone would keep the last.
    let best = hits.iter().map(fit).max()?;
    hits.iter().find(|h| fit(h) == best).cloned()
}
