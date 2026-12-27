//! The space that what goes on a device will take (devices spec V25, V27).
//! It reads the database only: a card that is away is counted too.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde::Serialize;

use super::choice::{resolve, ChoicePart, Rules, Take};
use super::parts::{going_with, GameParts, Item};
use super::whole::extension;
use super::{is_left_out, ArtPlace, Device, DeviceError};
use crate::archive::ContainerKind;
use crate::dedupe::keeper::dump_rank;
use crate::identify::names::{languages, parse_tags, Revision};
use crate::library::snapshot::FileRole;
use crate::organize::SPACE_RESERVE;
use crate::profiles::Profile;
use crate::settings::{same_rel, Settings};
use crate::systems::SystemDb;

/// A block of a card whose own is not known yet: the largest a card of up
/// to 2 TB has from the factory.
const UNKNOWN_BLOCK: u64 = 128 * 1024;

/// An image is written again for the device, never larger than this.
const LARGEST_IMAGE: u64 = 512 * 1024;

/// What of the locations is not in the database: where they are, and the
/// version the user chose there of each game that has several.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Versions {
    chosen: HashMap<String, BTreeMap<String, String>>,
    /// Where each location is, or was.
    roots: HashMap<String, PathBuf>,
}

impl Versions {
    /// `roots`: the id of each location and its folder, also of one that is
    /// not connected.
    pub fn of<'a>(settings: &Settings, roots: impl Iterator<Item = (&'a str, &'a Path)>) -> Self {
        let mut out = Versions::default();
        for (id, path) in roots {
            if let Some(chosen) = settings.revision_defaults_of(path) {
                out.chosen.insert(id.to_string(), chosen.clone());
            }
            out.roots.insert(id.to_string(), path.to_path_buf());
        }
        out
    }

    /// The same, with the locations at `roots`.
    pub(super) fn at(self, roots: &HashMap<String, PathBuf>) -> Versions {
        Versions {
            roots: roots.clone(),
            ..self
        }
    }

    pub(super) fn root(&self, id: &str) -> Option<&PathBuf> {
        self.roots.get(id)
    }

    fn is_chosen(&self, root: &str, group: &str, rel_path: &str) -> bool {
        (self.chosen.get(root).and_then(|groups| groups.get(group)))
            .is_some_and(|rel| same_rel(rel, rel_path))
    }
}

/// What a game that goes is on the device already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Now {
    There,
    Absent,
    /// As [`Now::Absent`], and the user chose it by hand.
    Picked,
    /// The user removed it there; it was seen then.
    Held(i64),
}

/// The one that goes instead of a game, or is there: of each version group,
/// one (V27).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Instead {
    pub title: String,
    pub there: bool,
    /// The same revision: another location has it too.
    pub same: bool,
    /// Nor does this one go: the user removed it there, and it was seen then.
    pub held_since: Option<i64>,
}

pub(super) struct OneOfEach {
    /// The games that give way to another.
    pub instead: HashMap<String, Instead>,
    /// The ones that go for being compatible with RetroAchievements, and the
    /// title of the version that would go without that.
    pub by_ra: HashMap<String, String>,
}

/// How a version that RetroAchievements names may be called here: it gives
/// them with the extension of their file, or without it.
fn as_named(name: &str) -> impl Iterator<Item = String> {
    let name = name.trim().to_lowercase();
    let is_extension =
        |ext: &str| (1..=4).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric());
    let stem = name.rsplit_once('.').filter(|(_, ext)| is_extension(ext));
    let stem = stem.map(|(stem, _)| stem.to_string());
    std::iter::once(name).chain(stem)
}

/// What the library knows of RetroAchievements already.
#[derive(Default)]
struct Compatible {
    games: HashSet<String>,
    /// The names of the versions that are, by a game that is not.
    names: HashMap<String, Vec<String>>,
}

fn known_compatible(conn: &Connection) -> Result<Compatible, DeviceError> {
    let mut out = Compatible::default();
    let mut query = conn.prepare_cached(
        "SELECT game_id, state, compatible FROM game_achievements
         WHERE state = 'has-achievements' OR compatible IS NOT NULL",
    )?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        let (id, state, json): (String, String, Option<String>) = (r.get(0)?, r.get(1)?, r.get(2)?);
        if state == "has-achievements" {
            out.games.insert(id);
        } else if let Some(json) = json {
            let of: Vec<String> = serde_json::from_str(&json).unwrap_or_default();
            out.names
                .insert(id, of.iter().flat_map(|n| as_named(n)).collect());
        }
    }
    Ok(out)
}

/// Of the games of `now`, the ones that give way to another.
pub(super) fn one_of_each(
    conn: &Connection,
    now: &HashMap<&str, Now>,
    versions: &Versions,
    offline: &HashSet<String>,
    prefer_ra: bool,
) -> Result<OneOfEach, DeviceError> {
    struct Member {
        id: String,
        root: String,
        rel_path: String,
        title: String,
        state: Now,
    }
    // Two releases of a region in other languages are not versions of one
    // game here: the user may want the one in theirs.
    let mut groups: HashMap<(String, String, Vec<String>), Vec<Member>> = HashMap::new();
    let mut query = conn.prepare_cached(
        "SELECT id, version_group, root_id, rel_path, title, system_id FROM games
         WHERE missing_since IS NULL AND version_group IS NOT NULL AND kind <> 'unknown'",
    )?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        let Some(state) = now.get(r.get_ref(0)?.as_str().unwrap_or_default()) else {
            continue;
        };
        let title: String = r.get(4)?;
        let mut spoken = languages(&title);
        spoken.sort();
        (groups.entry((r.get(5)?, r.get(1)?, spoken)).or_default()).push(Member {
            id: r.get(0)?,
            root: r.get(2)?,
            rel_path: r.get(3)?,
            title,
            state: *state,
        });
    }
    let known = match prefer_ra {
        true => known_compatible(conn)?,
        false => Compatible::default(),
    };
    let (mut out, mut by_ra) = (HashMap::new(), HashMap::new());
    for ((_, group, _), members) in groups.into_iter().filter(|(_, m)| m.len() > 1) {
        let revision = |m: &Member| -> Revision {
            (parse_tags(&m.title).revision).unwrap_or(Revision {
                major: 0,
                minor: 0,
                letter: 0,
            })
        };
        let any = |state| members.iter().any(|m| m.state == state);
        // One that was removed holds the rest back with it, unless there is
        // one there or the user chose another.
        let holds = !any(Now::There) && !any(Now::Picked);
        // What the user chose by hand goes before what is compatible.
        let picked = any(Now::Picked);
        let named: HashSet<&String> = (members.iter())
            .flat_map(|m| known.names.get(&m.id).into_iter().flatten())
            .collect();
        let is_compatible = |m: &Member| {
            (known.games.contains(&m.id) || named.contains(&m.title.to_lowercase()))
                && (!picked || m.state == Now::Picked)
        };
        let rank = |m: &&Member, with_ra: bool| {
            (
                m.state == Now::There,
                matches!(m.state, Now::Held(_)) == holds,
                versions.is_chosen(&m.root, &group, &m.rel_path),
                with_ra && is_compatible(m),
                dump_rank(parse_tags(&m.title).flags),
                revision(m),
                !offline.contains(&m.root),
                std::cmp::Reverse((m.rel_path.clone(), m.root.clone())),
            )
        };
        let Some(first) = members.iter().max_by_key(|m| rank(m, true)) else {
            continue;
        };
        if prefer_ra {
            let without = members.iter().max_by_key(|m| rank(m, false));
            if let Some(other) = without.filter(|m| m.id != first.id) {
                by_ra.insert(first.id.clone(), other.title.clone());
            }
        }
        for m in (members.iter()).filter(|m| m.state != Now::There && m.id != first.id) {
            let instead = Instead {
                title: first.title.clone(),
                there: first.state == Now::There,
                held_since: match first.state {
                    Now::Held(since) => Some(since),
                    _ => None,
                },
                same: revision(first) == revision(m),
            };
            out.insert(m.id.clone(), instead);
        }
    }
    Ok(OneOfEach {
        instead: out,
        by_ra,
    })
}

/// A game that will be copied, with its files: all, or what it lacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Going {
    pub game: String,
    pub system: String,
    /// The path of each one in its location, and its size.
    pub files: Vec<(String, u64)>,
    /// The folders that will be made for it.
    folders: usize,
    images: u64,
    pub(super) image_bytes: u64,
    /// It may be there already, or the size of nothing of it is known.
    unsure: bool,
}

impl Going {
    /// One whose files and folders are known one by one.
    pub(super) fn exact(
        game: &str,
        system: &str,
        files: Vec<(String, u64)>,
        folders: usize,
    ) -> Going {
        Going {
            game: game.into(),
            system: system.into(),
            files,
            folders,
            images: 0,
            image_bytes: 0,
            unsure: false,
        }
    }

    /// Whether it is only an archive that `profile` does not open, and that
    /// is taken out of it.
    pub(super) fn is_taken_out(&self, profile: &Profile, systems: &SystemDb) -> bool {
        let [(rel, _)] = &self.files[..] else {
            return false;
        };
        let system = systems.get(&self.system);
        let kinds = profile.container_overrides.get(&self.system);
        let kinds = kinds.unwrap_or(&profile.accepts_containers);
        // The discs are always taken out of theirs.
        let takes = |kind| !system.is_some_and(|s| s.multi_file) && kinds.contains(&kind);
        match &*extension(rel) {
            ext @ "zip" => profile.hides(&self.system, ext) || !takes(ContainerKind::Zip),
            ext @ "7z" => profile.hides(&self.system, ext) || !takes(ContainerKind::SevenZip),
            _ => false,
        }
    }

    /// Counts it with the size that it has out of its archive. Without it,
    /// the figure is about.
    pub(super) fn take_out(&mut self, size: Option<u64>) {
        match (size, &mut self.files[..]) {
            (Some(size), [(_, bytes)]) => *bytes = size,
            _ => self.unsure = true,
        }
    }
}

/// A game to copy: whole, or only `lacks`.
pub(super) struct Wanted<'a> {
    pub game: &'a str,
    pub system: &'a str,
    pub lacks: Option<Vec<&'a Item>>,
    /// Not all of it was compared: it may be there already.
    pub unsure: bool,
}

/// The files of each of `wanted`. Cheats and extras are not counted: nothing
/// copies them yet.
pub(super) fn going(
    conn: &Connection,
    rules: &Rules,
    parts: &HashMap<String, GameParts>,
    wanted: &[Wanted],
) -> Result<Vec<Going>, DeviceError> {
    let mut out: Vec<Going> = Vec::with_capacity(wanted.len());
    let mut at: HashMap<&str, usize> = HashMap::new();
    for w in wanted {
        if w.lacks.is_none() {
            at.insert(w.game, out.len());
        }
        let items = w.lacks.as_deref().unwrap_or_default();
        // A mod has no folder: it goes beside the game.
        let mut kinds: Vec<&ChoicePart> = (items.iter().map(|i| &i.part))
            .filter(|p| **p != ChoicePart::Mods)
            .collect();
        kinds.dedup();
        out.push(Going {
            game: w.game.into(),
            system: w.system.into(),
            files: items.iter().map(|i| (i.rel.clone(), i.bytes)).collect(),
            folders: kinds.len(),
            images: 0,
            image_bytes: 0,
            unsure: w.unsure,
        });
    }
    if at.is_empty() {
        return Ok(out);
    }
    let mut query = conn.prepare_cached(
        "SELECT game_id, rel_path, role, size FROM files WHERE missing_since IS NULL",
    )?;
    let mut rows = query.query([])?;
    // A folder of the library is one there, its system's too.
    let mut dirs: HashSet<String> = HashSet::new();
    while let Some(r) = rows.next()? {
        let Some(i) = at.get(r.get_ref(0)?.as_str().unwrap_or_default()) else {
            continue;
        };
        let rel: String = r.get(1)?;
        let role = FileRole::parse(r.get_ref(2)?.as_str().unwrap_or_default());
        let counted = matches!(role, FileRole::Rom | FileRole::DiscMember);
        if !counted || is_left_out(&rel) {
            continue;
        }
        let dir = rel.rsplit_once('/').map_or("", |(dir, _)| dir);
        if !dirs.contains(dir) {
            dirs.insert(dir.to_string());
            out[*i].folders += 1;
        }
        let size = u64::try_from(r.get::<_, i64>(3)?).unwrap_or(0);
        out[*i].files.push((rel, size));
    }
    for (game, i) in &at {
        let Some(parts) = parts.get(*game) else {
            continue;
        };
        let going = &mut out[*i];
        let mut kinds: HashSet<&ChoicePart> = HashSet::new();
        for item in going_with(rules, &going.system, game, parts) {
            if item.part != ChoicePart::Mods {
                kinds.insert(&item.part);
            }
            going.files.push((item.rel.clone(), item.bytes));
        }
        going.folders += kinds.len();
    }
    let mut query =
        conn.prepare_cached("SELECT game_id, files, bytes FROM game_parts WHERE part = 'art'")?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        let id = r.get_ref(0)?.as_str().unwrap_or_default();
        let Some(going) = at.get(id).map(|i| &mut out[*i]) else {
            continue;
        };
        if resolve(rules, &going.system, id, &ChoicePart::Art).take != Take::No {
            going.images = u64::from(r.get::<_, u32>(1)?);
            going.image_bytes = u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0);
        }
    }
    Ok(out)
}

/// The space that copying takes, and what there is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Space {
    pub games: usize,
    /// What stays on the card, in whole blocks, without the covers.
    pub adds: u64,
    /// The covers: about, they are written again for the device.
    pub art: u64,
    /// Whether the covers go on this card, or where they go is not known.
    pub art_place: Option<ArtPlace>,
    /// All that has to be free: what stays, the largest file once more while
    /// it is written, and a margin.
    pub need: u64,
    pub free: Option<u64>,
    pub total: Option<u64>,
    pub short_by: u64,
    /// What each system takes, the largest first.
    pub systems: Vec<(String, u64)>,
    /// The size of a block of the card is known, and everything that goes
    /// was compared and has a size.
    pub sure: bool,
    /// The chosen games that are not in the figure: what the card has is
    /// not the same, or not all of it is known.
    pub waiting: usize,
}

impl Space {
    /// Adds what the pictures take, that is known one by one here.
    pub(super) fn with_pictures(&mut self, bytes: u64) {
        if bytes == 0 {
            return;
        }
        self.art = self.art.saturating_add(bytes);
        let reserve = if self.need == 0 { SPACE_RESERVE } else { 0 };
        self.need = self.need.saturating_add(bytes).saturating_add(reserve);
        self.short_by = (self.free).map_or(0, |free| self.need.saturating_sub(free));
    }
}

/// What copying `going` takes on `device`. `images`: how many of each game
/// its frontend shows.
pub(super) fn device_space_needed(device: &Device, going: &[Going], images: usize) -> Space {
    let storage = device.storages.first();
    let cluster = storage.and_then(|s| s.cluster).filter(|c| *c > 0);
    let block = cluster.unwrap_or(UNKNOWN_BLOCK);
    let round = |n: u64| n.div_ceil(block).saturating_mul(block);
    let art_place = storage.and_then(|s| s.art_place);
    let mut each: BTreeMap<&str, u64> = BTreeMap::new();
    let (mut adds, mut art, mut largest) = (0u64, 0u64, 0u64);
    for g in going {
        let mut bytes = block.saturating_mul(g.folders as u64);
        for (_, size) in &g.files {
            bytes = bytes.saturating_add(round(*size));
            largest = largest.max(round(*size));
        }
        adds = adds.saturating_add(bytes);
        if art_place == Some(ArtPlace::Card) && g.images > 0 {
            // The library may keep videos and manuals beside the images.
            let each = (g.image_bytes / g.images).min(LARGEST_IMAGE);
            let own = g.images.min(images as u64) * round(each);
            art = art.saturating_add(own);
            bytes = bytes.saturating_add(own);
        }
        *each.entry(&g.system).or_default() += bytes;
    }
    let need = match going.is_empty() {
        true => 0,
        false => (adds.saturating_add(art))
            .saturating_add(largest)
            .saturating_add(SPACE_RESERVE),
    };
    let mut systems: Vec<(String, u64)> = (each.into_iter())
        .map(|(s, bytes)| (s.to_string(), bytes))
        .collect();
    systems.sort_by_key(|(_, bytes)| std::cmp::Reverse(*bytes));
    let free = storage.and_then(|s| s.disk_free);
    Space {
        games: going.len(),
        adds,
        art,
        art_place,
        need,
        free,
        total: storage.and_then(|s| s.disk_total),
        short_by: free.map_or(0, |free| need.saturating_sub(free)),
        systems,
        sure: cluster.is_some()
            && !(going.iter()).any(|g| g.unsure || g.files.iter().all(|(_, size)| *size == 0)),
        waiting: 0,
    }
}
