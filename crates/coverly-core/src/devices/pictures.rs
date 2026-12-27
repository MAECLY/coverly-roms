//! The pictures that go with the games to a device (devices spec V18, V35):
//! which ones the library has, and where the frontend looks for them. One
//! that is on the card already stays, whatever it is, and none is asked for
//! on the network.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::listing::join;
use super::lists::InList;
use super::shows::Folders;
use super::{ArtPlace, DeviceError};
use crate::art::{resolve_art, target_path, ArtState, IMAGE_EXTS};
use crate::library::art_store::path_of;
use crate::library::LibraryDb;
use crate::profiles::{fit_art, fit_to_root, ImageFormat, Media, Profile};
use crate::scan::{scan_systems, ScanOptions};
use crate::systems::SystemDb;
use crate::write::{mtime_ns, name_key};

/// Whether every picture that the console shows goes, or only the covers.
const EVERY_KIND: bool = true;

/// Where the pictures of the library are, and which games get them.
#[derive(Clone, Copy)]
pub struct ArtQuery<'a> {
    /// The folder of the library's database: it has the chosen ones.
    pub library_dir: &'a Path,
    /// How the library's folders are laid out.
    pub layout: &'a Profile,
    /// Also the games that were on the card from the first day.
    pub of_all: bool,
}

/// How a picture is written on the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PictureSpec {
    pub media: Media,
    pub format: ImageFormat,
    pub max_size: Option<(u32, u32)>,
}

/// What an item of a copy is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ItemOf {
    #[default]
    Game,
    /// Of its game, that may be on the card already.
    Picture(PictureSpec),
    /// The list of the games of a system, that names their pictures.
    List,
}

impl ItemOf {
    pub fn is_game(&self) -> bool {
        *self == ItemOf::Game
    }

    pub fn picture(&self) -> Option<PictureSpec> {
        match self {
            ItemOf::Game | ItemOf::List => None,
            ItemOf::Picture(spec) => Some(*spec),
        }
    }
}

/// Why no picture goes to a console.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NoPictures {
    /// Its frontend keeps them in the memory of the console.
    Memory,
    /// Nobody knows where its frontend looks for them.
    Unknown,
}

impl NoPictures {
    pub(super) fn of(profile: &Profile, card: &Path) -> Option<NoPictures> {
        match ArtPlace::of(profile, card) {
            ArtPlace::Card => None,
            ArtPlace::Internal => Some(NoPictures::Memory),
            ArtPlace::Unknown => Some(NoPictures::Unknown),
        }
    }
}

/// What happens with the pictures. All but the first two are games.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PictureTally {
    pub covers: usize,
    /// Screenshots, logos and the like.
    pub others: usize,
    /// They have a cover on the card.
    pub taken: usize,
    /// The library has no cover of them.
    pub without: usize,
    /// On the card from the first day, or without the cover that the user
    /// removed there: the library has one, and it goes only if they say so.
    pub offered: usize,
    pub none: Option<NoPictures>,
}

/// A picture of the library, as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Picture {
    /// Empty: in the store beside the database, from its folder.
    pub root_id: String,
    pub from: String,
    pub size: u64,
    pub mtime_ns: i64,
}

impl Picture {
    fn at(base: &Path, root_id: &str, path: &Path) -> Option<Picture> {
        let from: Vec<&str> = (path.strip_prefix(base).ok()?.components())
            .map(|c| c.as_os_str().to_str())
            .collect::<Option<_>>()?;
        let meta = fs::metadata(path).ok().filter(fs::Metadata::is_file)?;
        Some(Picture {
            root_id: root_id.to_string(),
            from: from.join("/"),
            size: meta.len(),
            mtime_ns: meta.modified().map_or(0, mtime_ns),
        })
    }
}

/// A game on the card, by the name that its frontend shows.
pub(super) struct Shown {
    pub game: String,
    pub title: String,
    pub system: String,
    /// From the root of the card.
    system_dir: String,
    rel_dir: String,
    /// Of its file or folder.
    name: String,
    stem: String,
    /// It is copied now.
    pub new: bool,
    /// It goes there because it was there.
    pub as_is: bool,
}

impl Shown {
    /// The game whose file or folder is `to` on the card, below the folder of
    /// its system, that is one in `roms`.
    pub fn of(folders: &Folders, system: &str, to: &str, is_dir: bool) -> Option<Shown> {
        let below = match &*folders.roms {
            "" => to,
            roms => to.strip_prefix(roms)?.strip_prefix('/')?,
        };
        let (own, rel) = below.split_once('/')?;
        let (rel_dir, name) = rel.rsplit_once('/').unwrap_or(("", rel));
        let profile = &folders.profile;
        let stem = match is_dir {
            true => {
                let suffix = profile.folder_game_suffix.get(system);
                let suffix = suffix.filter(|_| !profile.folder_stem_keeps_suffix);
                let cut = suffix.and_then(|s| name.len().checked_sub(s.len()).zip(Some(s)));
                match cut {
                    Some((n, s)) if n > 0 && name.is_char_boundary(n) => {
                        match name[n..].eq_ignore_ascii_case(s) {
                            true => &name[..n],
                            false => name,
                        }
                    }
                    _ => name,
                }
            }
            false => name.rsplit_once('.').map_or(name, |(stem, _)| stem),
        };
        Some(Shown {
            game: String::new(),
            title: String::new(),
            system: system.to_string(),
            system_dir: join(&folders.roms, own),
            rel_dir: rel_dir.to_string(),
            name: name.to_string(),
            stem: stem.to_string(),
            new: false,
            as_is: false,
        })
    }

    /// Where the frontend of `slots` looks for each picture of it, the cover
    /// first.
    pub fn places(&self, slots: &Slots, systems: &SystemDb) -> Vec<(PictureSpec, String)> {
        let Some(system) = systems.get(&self.system) else {
            return Vec::new();
        };
        let place = |spec: &PictureSpec| {
            let path = target_path(
                &slots.card,
                &slots.profile,
                &slots.card.join(&self.system_dir),
                system,
                Path::new(&self.rel_dir),
                &self.stem,
                spec.media,
            )?;
            let rel: Vec<&str> = (path.strip_prefix(&slots.card).ok()?.components())
                .map(|c| c.as_os_str().to_str())
                .collect::<Option<_>>()?;
            Some((*spec, rel.join("/")))
        };
        slots.kinds.iter().filter_map(place).collect()
    }

    pub fn system_dir(&self) -> &str {
        &self.system_dir
    }

    /// As the list of its system has it.
    pub fn in_list(&self) -> InList {
        InList {
            dir: self.system_dir.clone(),
            rom: format!("./{}", join(&self.rel_dir, &self.name)),
            name: self.stem.clone(),
        }
    }
}

/// The pictures that a frontend shows, and where they are on its card.
pub(super) struct Slots {
    card: PathBuf,
    profile: Profile,
    kinds: Vec<PictureSpec>,
}

impl Slots {
    pub fn of(profile: &Profile, card: &Path) -> Slots {
        let profile = fit_art(profile, card);
        let kinds = (Media::ALL.into_iter())
            .filter(|m| EVERY_KIND || *m == Media::Cover)
            .filter_map(|media| {
                let slot = profile.slot(media)?;
                Some(PictureSpec {
                    media,
                    format: slot.format,
                    max_size: slot.max_size,
                })
            });
        Slots {
            card: card.to_path_buf(),
            kinds: kinds.collect(),
            profile,
        }
    }
}

/// The names, by [`name_key`], that a picture may have at `name`: one in
/// another format is the picture of that game too.
pub(super) fn alike(name: &str) -> impl Iterator<Item = String> + '_ {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    IMAGE_EXTS
        .iter()
        .map(move |e| name_key(&format!("{stem}.{e}")))
}

/// The pictures that the library has of `games`: the ones that the user
/// chose, if they are kept, and the ones in its folders. It opens none.
pub(super) fn pictures(
    db: &LibraryDb,
    q: &ArtQuery,
    roots: &HashMap<String, PathBuf>,
    systems: &SystemDb,
    games: &HashSet<&str>,
) -> Result<HashMap<String, BTreeMap<Media, Picture>>, DeviceError> {
    let mut out: HashMap<String, BTreeMap<Media, Picture>> = HashMap::new();
    if games.is_empty() {
        return Ok(out);
    }
    let mut of_root: HashMap<String, HashSet<String>> = HashMap::new();
    let mut query = (db.conn())
        .prepare_cached("SELECT id, root_id, system_id FROM games WHERE missing_since IS NULL")?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        if games.contains(r.get_ref(0)?.as_str().unwrap_or_default()) {
            of_root.entry(r.get(1)?).or_default().insert(r.get(2)?);
        }
    }
    for (root_id, own) in of_root {
        let Some(path) = roots.get(&root_id) else {
            continue;
        };
        let ids =
            (db.game_ids_by_path(&root_id)).map_err(|e| std::io::Error::other(e.to_string()))?;
        let flat = Profile {
            roms_root: String::new(),
            ..q.layout.clone()
        };
        let layout = fit_to_root(&flat, path, systems);
        let kinds: Vec<Media> = (Media::ALL.into_iter())
            .filter(|m| layout.slot(*m).is_some())
            .collect();
        let only: Vec<String> = own.into_iter().collect();
        let scan = scan_systems(path, &layout, systems, &ScanOptions::default(), &only);
        for rom in (resolve_art(&scan, &layout, systems, &kinds).into_iter()).flat_map(|s| s.roms) {
            let Some(rel) = rom.rom.path.strip_prefix(path).ok().and_then(Path::to_str) else {
                continue;
            };
            let rel = rel.replace(std::path::MAIN_SEPARATOR, "/");
            let Some((id, _)) = ids.get(&rel).filter(|(id, _)| games.contains(&**id)) else {
                continue;
            };
            let found = (rom.art.iter()).filter_map(|(media, state)| match state {
                ArtState::Present { path: at } => Some((*media, Picture::at(path, &root_id, at)?)),
                _ => None,
            });
            out.entry(id.clone()).or_default().extend(found);
        }
    }
    let mut query = db.conn().prepare_cached(
        "SELECT game_id, slot, store_sha1, ext FROM art_assets
         WHERE chosen = 1 AND store_sha1 IS NOT NULL AND ext IS NOT NULL",
    )?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        let (slot, sha1, ext): (String, String, String) = (r.get(1)?, r.get(2)?, r.get(3)?);
        let media = Media::ALL.into_iter().find(|m| m.key() == slot);
        let Some(media) = media.filter(|_| games.contains(&*id)) else {
            continue;
        };
        let kept = path_of(q.library_dir, &sha1, &ext);
        if let Some(kept) = kept.and_then(|p| Picture::at(q.library_dir, "", &p)) {
            out.entry(id).or_default().insert(media, kept);
        }
    }
    Ok(out)
}

/// About what a picture takes there: it is written again, and nobody knows
/// how much until then.
pub(super) fn about(from: &Picture, spec: &PictureSpec) -> u64 {
    // A photograph kept without loss is several times larger.
    let again = from.size.saturating_mul(match from.from.ends_with(".png") {
        true => 1,
        false => 6,
    });
    match spec.max_size {
        Some((w, h)) => again.min(u64::from(w) * u64::from(h) * 2),
        None => again,
    }
}
