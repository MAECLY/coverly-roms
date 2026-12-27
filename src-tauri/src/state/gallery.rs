//! The art gallery of the game panel (art slots spec §6.6, §7): the
//! user's choices, the SteamGridDB game behind a ROM and the images kept
//! in Coverly for slots the layout lacks (D26).

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use coverly_core::art::choices::{
    kept_path, still_path, ArtChoice, ArtChoices, SgdbGameRef, CHOICES_DIR, CHOICES_FILE,
    MAX_ANIMATED_BYTES,
};
use coverly_core::plan::{confidence, NoneReason, PlanAction, PlanItem};
use coverly_core::profiles::Media;
use coverly_core::settings::{
    SGDB_STYLES_GRIDS, SGDB_STYLES_HEROES, SGDB_STYLES_ICONS, SGDB_STYLES_LOGOS,
};
use coverly_core::sources::steamgriddb::{game_of, SOURCE_ID as SGDB};
use coverly_core::sources::{Candidate, ExtId, ExtIdKind};
use coverly_core::systems::SystemDb;
use serde::{Deserialize, Serialize};

use super::AppState;
use crate::error::IpcError;
use crate::jobs::view::candidates_of;
use crate::jobs::{with_env, FillConfig};
use crate::library::art::{media_name, MAX_ART_BYTES};
use crate::library::refresh::EntryArtUpdate;
use crate::library::view::ArtMarks;

/// Images listed per source and game in the gallery (D22).
pub(super) const GALLERY_MAX_ASSETS: usize = 50;

/// Options of `entry_candidates` (D22): one more page, or one style.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateOpts {
    #[serde(default)]
    pub page: Option<u8>,
    #[serde(default)]
    pub style: Option<String>,
}

/// The game the user says a ROM is («No es este juego»): a SteamGridDB id
/// from the list, or a Steam app id typed in.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum SgdbGamePick {
    Id { id: u64 },
    Steam { steam: String },
}

/// A SteamGridDB game as the gallery lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SgdbGameView {
    pub id: u64,
    pub name: String,
    pub year: Option<i32>,
    pub verified: bool,
    /// The game the images come from now.
    pub current: bool,
}

/// A style name SteamGridDB knows, refused otherwise.
pub(super) fn check_style(style: &str) -> Result<&str, IpcError> {
    let known = SGDB_STYLES_GRIDS
        .iter()
        .chain(&SGDB_STYLES_HEROES)
        .chain(&SGDB_STYLES_LOGOS)
        .chain(&SGDB_STYLES_ICONS)
        .any(|s| *s == style);
    if known {
        Ok(style)
    } else {
        Err(IpcError::BadRequest(format!("unknown style `{style}`")))
    }
}

/// The SteamGridDB game of a listed candidate.
pub(super) fn sgdb_game_of(c: &Candidate) -> Option<u64> {
    game_of(c)
}

/// A written candidate as the choice to pin.
pub(super) fn choice_of(c: &Candidate) -> ArtChoice {
    ArtChoice {
        source: c.source.clone(),
        asset_id: c.asset_id,
        url: c.url.clone(),
        style: c.style.clone(),
        size: c.size,
        animated: c.animated,
        author: c.author.clone(),
        language: c.language.clone(),
        chosen_at: super::now_unix(),
        ..ArtChoice::default()
    }
}

/// Marks every slot the layout lacks but the user kept an image for.
pub(crate) fn overlay_kept(marks: &mut ArtMarks, choices: &ArtChoices, rom: &Path) {
    let Some(g) = choices.get(rom) else {
        return;
    };
    for (media, c) in &g.slots {
        if c.sha1.is_some() {
            marks.set_kept(*media);
        }
    }
}

/// Sets the candidates of a plan item (chosen first), keeping its kind.
fn set_candidates(item: &mut PlanItem, mut all: Vec<Candidate>) {
    if all.is_empty() {
        item.action = PlanAction::None {
            reason: NoneReason::NoCandidates,
        };
        return;
    }
    let chosen = all.remove(0);
    let c = confidence(&chosen);
    item.action = match item.action {
        PlanAction::Auto { .. } => PlanAction::Auto {
            chosen,
            confidence: c,
            alternatives: all,
        },
        _ => PlanAction::Review {
            chosen,
            confidence: c,
            alternatives: all,
        },
    };
}

/// Replaces the SteamGridDB candidates of `item` by `only` (one style).
pub(super) fn replace_sgdb(item: &mut PlanItem, only: Vec<Candidate>) {
    let mut rest: Vec<Candidate> = candidates_of(item)
        .into_iter()
        .filter(|c| c.source != SGDB)
        .cloned()
        .collect();
    let mut all = only;
    all.append(&mut rest);
    set_candidates(item, all);
}

/// Appends `more` after the item's candidates (continuing indices).
pub(super) fn append_candidates(item: &mut PlanItem, more: Vec<Candidate>) {
    let mut all: Vec<Candidate> = candidates_of(item).into_iter().cloned().collect();
    all.extend(more);
    set_candidates(item, all);
}

impl AppState {
    fn choices_path(cfg: &FillConfig) -> std::path::PathBuf {
        cfg.overrides_dir.join(CHOICES_FILE)
    }

    /// The user's art choices (empty when none or unreadable).
    pub(crate) fn read_choices(&self) -> ArtChoices {
        ArtChoices::read(&Self::choices_path(&self.fill_config()))
    }

    /// Loads, changes and saves the choices.
    pub(crate) fn update_choices(
        &self,
        cfg: &FillConfig,
        change: impl FnOnce(&mut ArtChoices),
    ) -> Result<(), IpcError> {
        self.update_choices_if(cfg, |c| {
            change(c);
            true
        })
    }

    /// Loads and changes the choices, saved only when `change` says it
    /// changed them. One at a time ([`AppState::choices_lock`]): a save
    /// from an older snapshot would drop a pin and sweep its kept image.
    pub(crate) fn update_choices_if(
        &self,
        cfg: &FillConfig,
        change: impl FnOnce(&mut ArtChoices) -> bool,
    ) -> Result<(), IpcError> {
        let _one = self
            .choices_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let path = Self::choices_path(cfg);
        if !path.exists() {
            let mut empty = ArtChoices::default();
            if !change(&mut empty) {
                return Ok(());
            }
            return empty.save(&path).map_err(|e| IpcError::Io(e.to_string()));
        }
        let mut c = ArtChoices::load_for_update(&path);
        if !change(&mut c) {
            return Ok(());
        }
        c.save(&path).map_err(|e| IpcError::Io(e.to_string()))
    }

    /// Forgets the pin of a slot after another image was written there or
    /// the art was removed (best effort).
    pub(super) fn forget_choice(&self, cfg: &FillConfig, rom: &Path, media: Media) {
        if let Err(e) = self.update_choices_if(cfg, |c| c.clear(rom, media)) {
            log::warn!("art choice not forgotten: {e}");
        }
    }

    /// Drops the pin of a slot and restores the one before it («Deshacer»).
    pub fn clear_entry_choice(
        &self,
        generation: u64,
        id: u32,
        media: Media,
    ) -> Result<Vec<EntryArtUpdate>, IpcError> {
        let (_writing, session, local, cfg) = self.writable_entry(generation, id)?;
        let rom = session.entries[local as usize].rom.path.clone();
        self.update_choices(&cfg, |c| {
            c.unpin(&rom, media);
        })?;
        self.rekeep_pick(generation, id, media);
        self.refresh_entries(generation, &[id], &SystemDb::builtin())
    }

    /// Forgets the pin of a slot and the one before it («Quitar» on a slot
    /// the layout lacks): nothing is kept for it any more.
    pub fn forget_entry_choice(
        &self,
        generation: u64,
        id: u32,
        media: Media,
    ) -> Result<Vec<EntryArtUpdate>, IpcError> {
        let (_writing, session, local, cfg) = self.writable_entry(generation, id)?;
        let rom = session.entries[local as usize].rom.path.clone();
        self.update_choices_if(&cfg, |c| c.clear(&rom, media))?;
        self.unkeep_pick(generation, id, media);
        self.refresh_entries(generation, &[id], &SystemDb::builtin())
    }

    /// SteamGridDB games for `query` (default: the entry's title), the
    /// current one marked.
    pub fn sgdb_games(
        &self,
        generation: u64,
        id: u32,
        query: Option<String>,
    ) -> Result<Vec<SgdbGameView>, IpcError> {
        let (session, local) = self.known_entry(generation, id)?;
        let entry = &session.entries[local as usize];
        let term = query.unwrap_or_else(|| {
            coverly_core::identify::names::parse_name(entry.rom.title_stem(), false).title
        });
        let cfg = self.fill_config();
        let current = self
            .read_choices()
            .get(&entry.rom.path)
            .and_then(|g| g.sgdb_game.as_ref().map(|g| g.id))
            .or_else(|| {
                let picks = self.picks.lock().unwrap_or_else(|e| e.into_inner());
                picks
                    .as_ref()
                    .filter(|p| p.generation == generation && p.id == id)
                    .and_then(|p| p.sgdb_game)
            });
        let games = with_env(&cfg, |env| Ok(env.sgdb_games(&term)?))?;
        Ok(games
            .into_iter()
            .map(|g| SgdbGameView {
                current: Some(g.id) == current,
                id: g.id,
                name: g.name,
                year: g.year,
                verified: g.verified,
            })
            .collect())
    }

    /// Records the SteamGridDB game the user says entry `id` is (`None`
    /// forgets it); a typed Steam app id is looked up once.
    pub fn set_sgdb_game(
        &self,
        generation: u64,
        id: u32,
        game: Option<SgdbGamePick>,
    ) -> Result<Option<SgdbGameView>, IpcError> {
        // A writer like any other: never beside an Organizar that rekeys
        // the same choices, nor a pick being pinned.
        let _writing = self.jobs.begin_manual()?;
        let (session, local) = self.known_entry(generation, id)?;
        let rom = session.entries[local as usize].rom.path.clone();
        let cfg = self.fill_config();
        let Some(pick) = game else {
            self.update_choices(&cfg, |c| c.set_sgdb_game(&rom, None))?;
            self.note_sgdb_game(generation, id, None);
            return Ok(None);
        };
        let ext = match pick {
            SgdbGamePick::Id { id } => ExtId {
                kind: ExtIdKind::SteamGridDb,
                value: id.to_string(),
            },
            SgdbGamePick::Steam { steam } => {
                let ok =
                    (1..=10).contains(&steam.len()) && steam.bytes().all(|b| b.is_ascii_digit());
                if !ok {
                    return Err(IpcError::BadRequest(
                        "a Steam app id is 1 to 10 digits".into(),
                    ));
                }
                ExtId {
                    kind: ExtIdKind::Steam,
                    value: steam,
                }
            }
        };
        let found = with_env(&cfg, |env| Ok(env.sgdb_resolve(&ext)?))?
            .ok_or_else(|| IpcError::BadRequest("SteamGridDB does not know that game".into()))?;
        let stored = SgdbGameRef {
            id: found.id,
            name: found.name.clone(),
            verified: found.verified,
        };
        self.update_choices(&cfg, |c| c.set_sgdb_game(&rom, Some(stored)))?;
        self.note_sgdb_game(generation, id, Some(found.id));
        Ok(Some(SgdbGameView {
            id: found.id,
            name: found.name,
            year: found.year,
            verified: found.verified,
            current: true,
        }))
    }

    /// The bytes of `media` of entry `id`: the file in the layout, else the
    /// image kept in Coverly (only from inside the app data dir).
    pub fn read_entry_art(
        &self,
        generation: u64,
        id: u32,
        media: Media,
    ) -> Result<Vec<u8>, IpcError> {
        self.read_entry_art_with(generation, id, media, false)
    }

    /// [`Self::read_entry_art`]; with `still`, a kept animated image is
    /// served as its first frame (reduced motion, animated art off).
    pub fn read_entry_art_with(
        &self,
        generation: u64,
        id: u32,
        media: Media,
        still: bool,
    ) -> Result<Vec<u8>, IpcError> {
        let (session, local) = self.entry_session(generation, id)?;
        match crate::library::art::read_art_bytes(&session, local, media) {
            Err(IpcError::ArtMissing(_)) => {}
            other => return other,
        }
        let entry = session
            .entries
            .get(local as usize)
            .ok_or(IpcError::UnknownEntry(id))?;
        let cfg = self.fill_config();
        let missing = || IpcError::ArtMissing(media_name(media));
        let choice = self
            .read_choices()
            .slot(&entry.rom.path, media)
            .cloned()
            .ok_or_else(missing)?;
        let (Some(sha1), Some(ext)) = (choice.sha1.as_deref(), choice.ext.as_deref()) else {
            return Err(missing());
        };
        let dir = cfg.overrides_dir.join(CHOICES_DIR);
        if choice.animated {
            if still {
                let path = still_path(&dir, sha1).ok_or_else(missing)?;
                if let Some(bytes) = read_kept(&dir, &path, MAX_ART_BYTES) {
                    return Ok(bytes);
                }
            }
            let path = kept_path(&dir, sha1, ext).ok_or_else(missing)?;
            return read_kept(&dir, &path, MAX_ANIMATED_BYTES as u64).ok_or_else(missing);
        }
        let path = kept_path(&dir, sha1, ext).ok_or_else(missing)?;
        read_kept(&dir, &path, MAX_ART_BYTES).ok_or_else(missing)
    }
}

/// A kept file, when its canonical path stays inside `dir` and it is a
/// file of at most `cap` bytes ([`MAX_ART_BYTES`], or 24 MB for a kept
/// animated original).
fn read_kept(dir: &Path, path: &Path, cap: u64) -> Option<Vec<u8>> {
    let canon_dir = fs::canonicalize(dir).ok()?;
    let canon = fs::canonicalize(path).ok()?;
    if !canon.starts_with(&canon_dir) {
        return None;
    }
    let meta = fs::metadata(&canon).ok()?;
    if !meta.is_file() || meta.len() > cap {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(&canon)
        .and_then(|f| f.take(cap + 1).read_to_end(&mut bytes))
        .ok()?;
    (bytes.len() as u64 <= cap).then_some(bytes)
}
