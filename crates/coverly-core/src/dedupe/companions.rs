//! Files that travel with a set-aside copy, and files that stay because
//! the keeper shares them (duplicates spec §9.1).
//!
//! For each extra copy: same-stem companions in the same folder (every
//! dot, case-insensitive), art in every profile media slot, macOS `._`
//! twins of everything that moves, and the copy's `gamelist.xml` entry.
//! A companion or an image the keeper also uses stays where it is.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::art::{target_path, unsanitised_target_path, OldFiles};
use crate::gamelist::{game_fields, gamelist_path, rel_slash};
use crate::organize::target::{companion_ext_matches, is_wbfs_part};
use crate::profiles::{Media, Profile};
use crate::systems::SystemDb;
use crate::write::{find_twin, name_key};

use super::group::RawGroup;
use super::saves::is_save_suffix;
use super::units::Unit;

/// What a travelling file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "media", rename_all = "kebab-case")]
#[non_exhaustive]
pub enum TravelKind {
    Save,
    State,
    Cheat,
    Patch,
    Text,
    Art(Media),
    /// A macOS `._` twin.
    AppleDouble,
    /// Any other companion extension of `organize.companion_exts` (an image
    /// beside the ROM, a user-added extension).
    Other,
}

/// A file that leaves with the extra copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Travel {
    pub from: PathBuf,
    pub kind: TravelKind,
}

/// A companion with a stem shared with another member; it stays in place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedStay {
    pub path: PathBuf,
    /// The member (`Member::id`) that keeps using it.
    pub with: usize,
}

/// The `<game>` of an extra copy in its system's `gamelist.xml`, removed
/// when the copy is set aside (profiles with `gamelist: true`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GamelistEntry {
    /// The game list as spelled on disk.
    pub gamelist: PathBuf,
    /// The copy's path relative to the system folder, `./`-prefixed, as
    /// looked up (the file may spell it in another case).
    pub path: String,
}

/// Media slots whose art leaves with the extra while the keeper has none:
/// the keeper ends up without that art (spec §9.1, "Art leaving with the
/// extra").
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtLeaves {
    pub media: Vec<Media>,
}

impl ArtLeaves {
    /// No art leaves.
    pub fn is_empty(&self) -> bool {
        self.media.is_empty()
    }
}

/// What travels with one member, what stays because another member uses
/// it, its game-list entry and the art the keeper is left without. Empty
/// for the keeper.
pub type MemberCompanions = (
    Vec<Travel>,
    Vec<SharedStay>,
    Option<GamelistEntry>,
    ArtLeaves,
);

/// What [`companions_for`] needs to know about the library.
#[derive(Clone, Copy, Debug)]
pub struct CompanionCtx<'a> {
    /// Library root (art templates use `{root}`).
    pub root: &'a Path,
    pub profile: &'a Profile,
    pub db: &'a SystemDb,
    /// `settings.organize.companion_exts`; save extensions always count.
    pub companion_exts: &'a [String],
}

/// Extensions of soft patches, which always travel with their copy.
const PATCH_EXTS: [&str; 5] = ["ips", "bps", "ups", "xdelta", "ppf"];
/// Image extensions an art slot may hold besides the rendered one.
const ART_EXTS: [&str; 3] = ["png", "jpg", "jpeg"];

/// Whether a file with the extension `ext` (lowercase) is a part of the
/// game beside it, which plays badly or not at all without: the other parts
/// of a split `.wbfs`, the image of an `.mds`, the protected sectors of a
/// PlayStation disc (`.sbi`, `.lsd`, `.sub`), the `.toc` of a disc, the key
/// of a PS3 one, the music of an MSU-1 game.
fn is_side(ext: &str) -> bool {
    is_wbfs_part(ext)
        || matches!(
            ext,
            "mdf" | "sbi" | "lsd" | "sub" | "toc" | "dkey" | "key" | "msu"
        )
}

/// Each side file ([`is_side`]) that leaves with `extra`, after the one of
/// the same name and size that `keeper` has. `None` when it has not all of
/// them.
pub(super) fn sides(
    keeper: &[PathBuf],
    extra: &[PathBuf],
    travels: &[Travel],
) -> Option<Vec<(PathBuf, PathBuf)>> {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    let stem = |p: &Path| p.file_stem().map(|n| n.to_string_lossy().into_owned());
    let len = |p: &Path| fs::metadata(p).ok().map(|m| m.len());
    let mut out = Vec::new();
    for side in travels.iter().filter(|t| t.kind == TravelKind::Other) {
        let own = name_key(&name(&side.from)?);
        let ext = own.rsplit('.').next().unwrap_or_default();
        if !is_side(ext) && ext != "pcm" {
            continue;
        }
        // What its name has after the one of the game.
        let after = extra
            .iter()
            .flat_map(|f| [stem(f), name(f)])
            .flatten()
            .filter_map(|n| own.strip_prefix(&name_key(&n)).map(str::to_string))
            .min_by_key(String::len)?;
        let twin = keeper.iter().find_map(|f| {
            let dir = f.parent()?;
            [stem(f)?, name(f)?]
                .iter()
                .find_map(|n| find_twin(dir, &format!("{n}{after}")).ok().flatten())
        })?;
        if len(&twin)? != len(&side.from)? {
            return None;
        }
        out.push((twin, side.from.clone()));
    }
    Some(out)
}

/// The companions of every member of `group`, index-aligned with
/// `group.members`. `keeper` is a unit index (as in
/// [`RawGroup::relations_to`]); its entry is empty. A file is listed for
/// one member at most: a companion two extras share travels with the
/// first. A companion or image that a unit outside the group also uses
/// (another game with the same stem beside the extra) neither travels nor
/// is listed as a shared stay: it is simply left where it is.
pub fn companions_for(
    group: &RawGroup,
    keeper: usize,
    units: &[Unit],
    ctx: &CompanionCtx,
) -> Vec<MemberCompanions> {
    companions_with(group, keeper, units, ctx, &mut DirListings::default())
}

/// [`companions_for`] with folder listings kept across calls: a planner
/// looking at many groups in one folder lists it once.
pub fn companions_with(
    group: &RawGroup,
    keeper: usize,
    units: &[Unit],
    ctx: &CompanionCtx,
    dirs: &mut DirListings,
) -> Vec<MemberCompanions> {
    let in_group: HashSet<usize> = group.members.iter().map(|(u, _)| *u).collect();
    let extra_stems: HashSet<String> = group
        .members
        .iter()
        .filter(|(u, _)| *u != keeper)
        .filter_map(|(u, _)| units.get(*u))
        .flat_map(|u| file_stems(u).into_iter().map(|(_, s)| s))
        .collect();
    // Units outside the group whose stem could share a companion or an
    // image with an extra: the same stem, or one a dot-prefix of the other.
    let neighbours: Vec<&Unit> = units
        .iter()
        .enumerate()
        .filter(|(i, _)| !in_group.contains(i))
        .map(|(_, u)| u)
        .filter(|u| {
            file_stems(u).iter().any(|(_, s)| {
                extra_stems.iter().any(|e| {
                    e == s || e.starts_with(&format!("{s}.")) || s.starts_with(&format!("{e}."))
                })
            })
        })
        .collect();
    let unit_files: HashSet<String> = group
        .members
        .iter()
        .filter_map(|(u, _)| units.get(*u))
        .chain(neighbours.iter().copied())
        .flat_map(|u| u.files.iter())
        .map(|f| path_key(f))
        .collect();
    let keeper_pos = group.members.iter().position(|(u, _)| *u == keeper);
    let keeper_unit = units.get(keeper).filter(|_| keeper_pos.is_some());

    // What units outside the group use: never moved.
    let mut outside = Used::default();
    for n in &neighbours {
        outside.note(used_by(n, ctx, &unit_files, dirs.with_links()));
    }

    // What the keeper uses, by path key: its companions and its art.
    let mut kept = Used::default();
    let mut keeper_art: HashMap<Media, PathBuf> = HashMap::new();
    if let Some(k) = keeper_unit {
        kept.note(used_by(k, ctx, &unit_files, dirs.with_links()));
        keeper_art.extend(art_of(k, ctx, dirs.with_links()));
        let next = next_art_of(k, ctx, dirs.with_links());
        keeper_art.extend(next.iter().cloned());
        kept.note(as_art(next));
    }

    let mut claimed: HashSet<String> = HashSet::new();
    group
        .members
        .iter()
        .map(|(u, _)| {
            let unit = match units.get(*u) {
                Some(unit) if *u != keeper => unit,
                _ => return empty(),
            };
            let with = keeper_pos.unwrap_or(0);
            let mut travels: Vec<Travel> = Vec::new();
            let mut stays: Vec<SharedStay> = Vec::new();
            let mut leaves = ArtLeaves::default();
            let mut take = |path: PathBuf, kind: TravelKind, travels: &mut Vec<Travel>| {
                let key = path_key(&path);
                if kept.has(&path) {
                    stays.push(SharedStay { path, with });
                    false
                } else if outside.has(&path) {
                    false
                } else if claimed.insert(key) {
                    travels.push(Travel { from: path, kind });
                    true
                } else {
                    false
                }
            };

            for (path, kind) in same_stem(unit, ctx, &unit_files, dirs) {
                take(path, kind, &mut travels);
            }
            for patch in &unit.patches {
                if !unit_files.contains(&path_key(patch)) {
                    take(patch.clone(), TravelKind::Patch, &mut travels);
                }
            }
            for (media, path) in art_of(unit, ctx, dirs) {
                if take(path, TravelKind::Art(media), &mut travels)
                    && !keeper_art.contains_key(&media)
                {
                    leaves.media.push(media);
                }
            }
            // A thumbnail under the name used before RetroArch names were
            // sanitised is the copy's too: it leaves with it (and comes
            // back on undo) rather than staying behind as an orphan. It is
            // not art the keeper loses: RetroArch never showed it.
            for (media, path) in old_art_of(unit, ctx, dirs) {
                take(path, TravelKind::Art(media), &mut travels);
            }

            // `._` twins of the copy's own files and of what travels.
            let movers: Vec<PathBuf> = unit
                .files
                .iter()
                .cloned()
                .chain(travels.iter().map(|t| t.from.clone()))
                .collect();
            for path in movers {
                if let Some(twin) = apple_double(&path, dirs) {
                    take(twin, TravelKind::AppleDouble, &mut travels);
                }
            }

            travels.sort_by(|a, b| a.from.cmp(&b.from));
            stays.sort_by(|a, b| a.path.cmp(&b.path));
            stays.dedup();
            let entry = gamelist_entry(unit, ctx);
            (travels, stays, entry, leaves)
        })
        .collect()
}

/// Takes from what travels with each member the files that `keeper`, member
/// `with`, uses in its own location, where `ctx` is the layout.
pub(super) fn leave_what_is_used(
    members: &mut [MemberCompanions],
    with: usize,
    keeper: &Unit,
    ctx: &CompanionCtx,
    dirs: &mut DirListings,
) {
    let own: HashSet<String> = keeper.files.iter().map(|f| path_key(f)).collect();
    let mut used = Used::default();
    used.note(used_by(keeper, ctx, &own, dirs.with_links()));
    used.note(as_art(next_art_of(keeper, ctx, dirs.with_links())));
    for (travels, stays, _, leaves) in members {
        travels.retain(|t| {
            let keep = used.has(&t.from);
            if keep {
                stays.push(SharedStay {
                    path: t.from.clone(),
                    with,
                });
                if let TravelKind::Art(media) = t.kind {
                    leaves.media.retain(|m| *m != media);
                }
            }
            !keep
        });
    }
}

/// The files that go with `unit` when it changes place: same-stem
/// companions, saves, patches and art slots, sorted by path. A file any
/// of `others` also uses is left out, and so are the files of `others`
/// themselves. `others` are the games near it: the same system, any stem.
pub fn companions_of(
    unit: &Unit,
    others: &[&Unit],
    ctx: &CompanionCtx,
    dirs: &mut DirListings,
) -> Vec<Travel> {
    let unit_files: HashSet<String> = std::iter::once(unit)
        .chain(others.iter().copied())
        .flat_map(|u| u.files.iter())
        .map(|f| path_key(f))
        .collect();
    let mut used: HashSet<String> = HashSet::new();
    for other in others {
        for travel in used_by(other, ctx, &unit_files, dirs) {
            used.insert(path_key(&travel.from));
        }
    }
    let mut travels = used_by(unit, ctx, &unit_files, dirs);
    travels.retain(|t| used.insert(path_key(&t.from)));
    travels.sort_by(|a, b| a.from.cmp(&b.from));
    travels
}

/// Files a copy that stays uses, by path and by what the path leads to: a
/// save or a cover may be a link to the one beside the copy that leaves.
#[derive(Default)]
struct Used {
    keys: HashSet<String>,
    real: HashSet<PathBuf>,
}

impl Used {
    fn note(&mut self, files: Vec<Travel>) {
        for file in files {
            self.keys.insert(path_key(&file.from));
            self.real.extend(fs::canonicalize(&file.from));
        }
    }

    fn has(&self, path: &Path) -> bool {
        self.keys.contains(&path_key(path))
            || (!self.real.is_empty()
                && fs::canonicalize(path).is_ok_and(|p| self.real.contains(&p)))
    }
}

/// Every file on disk that `unit` uses besides its own: same-stem
/// companions, its patches and its art, under today's names and the ones
/// used before RetroArch names were sanitised.
fn used_by(
    unit: &Unit,
    ctx: &CompanionCtx,
    unit_files: &HashSet<String>,
    dirs: &mut DirListings,
) -> Vec<Travel> {
    let mut out: Vec<Travel> = same_stem(unit, ctx, unit_files, dirs)
        .into_iter()
        .map(|(from, kind)| Travel { from, kind })
        .collect();
    out.extend(
        unit.patches
            .iter()
            .filter(|p| !unit_files.contains(&path_key(p)))
            .map(|p| Travel {
                from: p.clone(),
                kind: TravelKind::Patch,
            }),
    );
    out.extend(as_art(art_of(unit, ctx, dirs)));
    out.extend(as_art(old_art_of(unit, ctx, dirs)));
    out
}

/// The profile's art slots `unit` has, with each file's size (one
/// `fs::metadata` per file found; `DirListings` keeps names only). Two media
/// mapped to one file are listed once, under the first media in `Media::ALL`.
/// A non-empty result is what the `cover` rule calls "has a cover".
pub fn art_slots(unit: &Unit, ctx: &CompanionCtx) -> Vec<(Media, PathBuf, u64)> {
    let mut seen = HashSet::new();
    art_of(unit, ctx, &mut DirListings::default())
        .into_iter()
        .filter(|(_, p)| seen.insert(path_key(p)))
        .filter_map(|(m, p)| {
            fs::metadata(&p)
                .ok()
                .filter(|md| md.is_file())
                .map(|md| (m, p, md.len()))
        })
        .collect()
}

fn empty() -> MemberCompanions {
    (Vec::new(), Vec::new(), None, ArtLeaves::default())
}

/// Same-folder files whose name is a stem of one of `unit`'s files, a dot,
/// and a companion or save extension: `Game.sav`, `GAME.STATE.AUTO`.
/// Files of any member are never companions.
fn same_stem(
    unit: &Unit,
    ctx: &CompanionCtx,
    unit_files: &HashSet<String>,
    dirs: &mut DirListings,
) -> Vec<(PathBuf, TravelKind)> {
    let stems = file_stems(unit);
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (folder, stem) in &stems {
        for (name, path, dots) in dirs.with_prefix(folder, stem) {
            if name.starts_with("._") || unit_files.contains(&path_key(&path)) {
                continue;
            }
            // The stem may end at any dot, the last one first.
            let kind = dots
                .iter()
                .find_map(|&i| kind_of(&name[i + 1..], ctx.companion_exts));
            if let Some(kind) = kind {
                if seen.insert(path_key(&path)) {
                    out.push((path, kind));
                }
            }
        }
    }
    // `Game-1.pcm` is a track of `Game.msu`.
    for (folder, stem) in &stems {
        let msu = path_key(&folder.join(format!("{stem}.msu")));
        if !seen.contains(&msu) {
            continue;
        }
        for (name, path) in dirs.list(folder) {
            let name = name_key(name);
            let track = name
                .strip_prefix(stem.as_str())
                .and_then(|n| n.strip_prefix('-')?.strip_suffix(".pcm"))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
            if track && seen.insert(path_key(path)) {
                out.push((path.clone(), TravelKind::Other));
            }
        }
    }
    out
}

/// The folder and the FAT-compared stem of each of `unit`'s files, and the
/// whole name too: some emulators write `Game.gba.sav`.
fn file_stems(unit: &Unit) -> Vec<(PathBuf, String)> {
    let mut stems: Vec<(PathBuf, String)> = unit
        .files
        .iter()
        .filter_map(|f| {
            let name = f.file_name()?.to_string_lossy().into_owned();
            let stem = match name.rfind('.') {
                Some(i) if i > 0 => &name[..i],
                _ => name.as_str(),
            };
            let dir = f.parent()?.to_path_buf();
            Some([(dir.clone(), name_key(stem)), (dir, name_key(&name))])
        })
        .flatten()
        .collect();
    stems.sort();
    stems.dedup();
    stems
}

/// What a companion with the suffix `suffix` (everything after the stem's
/// dot) is, or `None` when it is no companion.
fn kind_of(suffix: &str, companion_exts: &[String]) -> Option<TravelKind> {
    let lower = suffix.to_lowercase();
    if lower.starts_with("state") {
        return Some(TravelKind::State);
    }
    if is_save_suffix(&lower) {
        return Some(TravelKind::Save);
    }
    if PATCH_EXTS.contains(&lower.as_str()) {
        return Some(TravelKind::Patch);
    }
    if is_side(&lower) {
        return Some(TravelKind::Other);
    }
    if !companion_ext_matches(companion_exts, &lower) {
        return None;
    }
    Some(match lower.as_str() {
        "cht" => TravelKind::Cheat,
        "txt" | "nfo" => TravelKind::Text,
        _ => TravelKind::Other,
    })
}

/// The art of `unit` on disk, per media slot of the profile. The rendered
/// file is found ignoring case, in PNG or JPEG.
fn art_of(unit: &Unit, ctx: &CompanionCtx, dirs: &mut DirListings) -> Vec<(Media, PathBuf)> {
    let mut found = art_at(unit, ctx, dirs, target_path);
    let missing = |m: &Media| !found.iter().any(|(there, _)| there == m);
    let old: Vec<_> = Media::ALL
        .into_iter()
        .filter(missing)
        .filter_map(|m| Some((m, old_places_of(unit, ctx, dirs, m).into_iter().next()?)))
        .collect();
    found.extend(old);
    found.sort_by_key(|(m, _)| *m);
    found
}

/// The pictures `unit` shows once the copy that leaves is gone: ES-DE has
/// two folders for some systems, and up to 0.6.0 one picture served both.
fn next_art_of(unit: &Unit, ctx: &CompanionCtx, dirs: &mut DirListings) -> Vec<(Media, PathBuf)> {
    let Some(system) = (ctx.db.get(&unit.system)).filter(|_| !ctx.profile.old_slots.is_empty())
    else {
        return Vec::new();
    };
    let has: HashSet<Media> = (art_of(unit, ctx, dirs).into_iter())
        .map(|(m, _)| m)
        .collect();
    let dir = system_dir(unit);
    let places = (dirs.old).get_or_insert_with(|| OldFiles::new(ctx.root));
    Media::ALL
        .into_iter()
        .filter(|m| !has.contains(m))
        .filter_map(|m| {
            let all = places.all(ctx.profile, &dir, system, &unit.rel_dir, &unit.stem, m);
            Some((m, all.into_iter().next()?.0))
        })
        .collect()
}

fn as_art(files: Vec<(Media, PathBuf)>) -> Vec<Travel> {
    files
        .into_iter()
        .map(|(media, from)| Travel {
            from,
            kind: TravelKind::Art(media),
        })
        .collect()
}

/// The pictures of `unit` where earlier versions wrote them.
fn old_places_of(
    unit: &Unit,
    ctx: &CompanionCtx,
    dirs: &mut DirListings,
    media: Media,
) -> Vec<PathBuf> {
    if ctx.profile.old_slots.is_empty() {
        return Vec::new();
    }
    let Some(system) = ctx.db.get(&unit.system) else {
        return Vec::new();
    };
    let dir = system_dir(unit);
    let places = (dirs.old).get_or_insert_with(|| OldFiles::new(ctx.root));
    let mut found = places.of(ctx.profile, &dir, system, &unit.rel_dir, &unit.stem, media);
    if !dirs.links {
        found.retain(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_file()));
    }
    found
}

/// The thumbnails of `unit` on disk under the name used before the slot
/// sanitised it ([`unsanitised_target_path`]), and what is still in an
/// older place although the right one has another: the ROM's, never its
/// art.
fn old_art_of(unit: &Unit, ctx: &CompanionCtx, dirs: &mut DirListings) -> Vec<(Media, PathBuf)> {
    let mut found = art_at(unit, ctx, dirs, unsanitised_target_path);
    let art = art_of(unit, ctx, dirs);
    for media in Media::ALL {
        found.extend(
            old_places_of(unit, ctx, dirs, media)
                .into_iter()
                .filter(|p| !art.iter().any(|(_, used)| used == p))
                .map(|p| (media, p)),
        );
    }
    found
}

/// The files on disk at the paths `path_of` renders for `unit`, per media
/// slot, found ignoring case, in PNG or JPEG.
fn art_at(
    unit: &Unit,
    ctx: &CompanionCtx,
    dirs: &mut DirListings,
    path_of: ArtPathFn,
) -> Vec<(Media, PathBuf)> {
    let Some(system) = ctx.db.get(&unit.system) else {
        return Vec::new();
    };
    let system_dir = system_dir(unit);
    Media::ALL
        .iter()
        .filter_map(|&media| {
            let want = path_of(
                ctx.root,
                ctx.profile,
                &system_dir,
                system,
                &unit.rel_dir,
                &unit.stem,
                media,
            )?;
            let folder = want.parent()?;
            let name = want.file_name()?.to_string_lossy().into_owned();
            let (stem, ext) = match name.rfind('.') {
                Some(i) if i > 0 => (&name[..i], &name[i + 1..]),
                _ => (name.as_str(), ""),
            };
            let stem = name_key(stem);
            let ext = ext.to_lowercase();
            let list = dirs.list(folder);
            let found = std::iter::once(ext.as_str())
                .chain(ART_EXTS.iter().copied().filter(|e| *e != ext))
                .find_map(|e| {
                    let wanted = format!("{stem}.{e}");
                    list.iter()
                        .find(|(n, _)| name_key(n) == wanted)
                        .map(|(_, p)| p.clone())
                })?;
            Some((media, found))
        })
        .collect()
}

/// [`target_path`] or [`unsanitised_target_path`].
type ArtPathFn =
    fn(&Path, &Profile, &Path, &crate::systems::System, &Path, &str, Media) -> Option<PathBuf>;

/// The `._` twin of `path`, ignoring case.
fn apple_double(path: &Path, dirs: &mut DirListings) -> Option<PathBuf> {
    let folder = path.parent()?;
    let name = path.file_name()?.to_string_lossy();
    let wanted = name_key(&format!("._{name}"));
    dirs.list(folder)
        .iter()
        .find(|(n, _)| name_key(n) == wanted)
        .map(|(_, p)| p.clone())
}

/// The `<game>` of `unit` in its system's `gamelist.xml`, when the profile
/// reads one.
fn gamelist_entry(unit: &Unit, ctx: &CompanionCtx) -> Option<GamelistEntry> {
    if !ctx.profile.gamelist {
        return None;
    }
    let system_dir = system_dir(unit);
    let rel = unit.primary.strip_prefix(&system_dir).ok()?;
    game_fields(&system_dir, rel)?;
    Some(GamelistEntry {
        gamelist: gamelist_path(&system_dir),
        path: rel_slash(rel),
    })
}

/// The system folder of `unit`: the primary's folder less `rel_dir`.
fn system_dir(unit: &Unit) -> PathBuf {
    let mut dir = unit
        .primary
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    for _ in unit.rel_dir.components() {
        dir.pop();
    }
    dir
}

/// A path compared as FAT and exFAT compare it.
fn path_key(path: &Path) -> String {
    name_key(&path.to_string_lossy())
}

/// Folder listings (hidden files included), read once.
#[derive(Debug, Default)]
pub struct DirListings {
    listed: HashMap<PathBuf, Vec<(String, PathBuf)>>,
    /// Per folder: the FAT-compared name before each dot → `(entry, dot)`,
    /// entries in listing order and dots last first.
    prefixes: HashMap<PathBuf, HashMap<String, Vec<(usize, usize)>>>,
    /// Links to files are listed too.
    links: bool,
    /// The older places of the art.
    old: Option<OldFiles>,
    /// The listings of [`DirListings::with_links`].
    linked: Option<Box<DirListings>>,
}

impl DirListings {
    /// The same folders with the links to files in them, which a copy uses
    /// and never leave with it.
    fn with_links(&mut self) -> &mut DirListings {
        self.linked.get_or_insert_with(|| {
            Box::new(DirListings {
                links: true,
                ..DirListings::default()
            })
        })
    }

    fn list(&mut self, dir: &Path) -> &[(String, PathBuf)] {
        let links = self.links;
        self.listed.entry(dir.to_path_buf()).or_insert_with(|| {
            let Ok(read) = fs::read_dir(dir) else {
                return Vec::new();
            };
            let mut out: Vec<(String, PathBuf)> = read
                .filter_map(Result::ok)
                .filter(|e| {
                    e.file_type().is_ok_and(|t| {
                        t.is_file() || (links && t.is_symlink() && e.path().is_file())
                    })
                })
                .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
                .collect();
            out.sort();
            out
        })
    }

    /// Entries of `dir` whose name, up to a dot that is neither first nor
    /// last, compares as `key`: `(name, path, those dots, last first)`, in
    /// listing order.
    fn with_prefix(&mut self, dir: &Path, key: &str) -> Vec<(String, PathBuf, Vec<usize>)> {
        if !self.prefixes.contains_key(dir) {
            let mut index: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
            for (n, (name, _)) in self.list(dir).iter().enumerate() {
                let dots = name
                    .match_indices('.')
                    .map(|(i, _)| i)
                    .rev()
                    .filter(|&i| i > 0 && i + 1 < name.len());
                for i in dots {
                    index.entry(name_key(&name[..i])).or_default().push((n, i));
                }
            }
            self.prefixes.insert(dir.to_path_buf(), index);
        }
        // Both were filled above (a folder is indexed after it is listed).
        let list = &self.listed[dir];
        let mut out: Vec<(String, PathBuf, Vec<usize>)> = Vec::new();
        for &(n, i) in self.prefixes[dir].get(key).map_or(&[][..], Vec::as_slice) {
            let (name, path) = &list[n];
            match out.last_mut() {
                Some(last) if last.1 == *path => last.2.push(i),
                _ => out.push((name.clone(), path.clone(), vec![i])),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dedupe::units::UnitKind;

    struct Fx {
        _tmp: tempfile::TempDir,
        root: PathBuf,
        profile: Profile,
        db: SystemDb,
        exts: Vec<String>,
    }

    fn fx() -> Fx {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().join("L");
        fs::create_dir_all(root.join("GBA/.media")).unwrap();
        Fx {
            _tmp: tmp,
            root,
            profile: crate::profiles::builtin_profiles()
                .into_iter()
                .find(|p| p.id == crate::profiles::LIBRARY_PROFILE_ID)
                .unwrap(),
            db: SystemDb::builtin(),
            exts: vec!["cht".into()],
        }
    }

    impl Fx {
        fn ctx(&self) -> CompanionCtx<'_> {
            CompanionCtx {
                root: &self.root,
                profile: &self.profile,
                db: &self.db,
                companion_exts: &self.exts,
            }
        }

        fn put(&self, rel: &str) -> PathBuf {
            let path = self.root.join(rel);
            fs::write(&path, b"x").unwrap();
            path
        }

        fn unit(&self, id: usize, rel: &str) -> Unit {
            let primary = self.put(rel);
            let stem = primary.file_stem().unwrap().to_string_lossy().into_owned();
            Unit {
                stem,
                ext: "gba".into(),
                ..Unit::placed(id, "gba", primary, UnitKind::Single)
            }
        }
    }

    fn found(travels: &[Travel]) -> Vec<(String, TravelKind)> {
        travels
            .iter()
            .map(|t| {
                let name = t.from.file_name().unwrap().to_string_lossy().into_owned();
                (name, t.kind)
            })
            .collect()
    }

    #[test]
    fn finds_save_patch_and_art() {
        let fx = fx();
        let game = fx.unit(0, "GBA/Aurora.gba");
        for f in ["GBA/Aurora.sav", "GBA/Aurora.ips", "GBA/Aurora.xyz"] {
            fx.put(f);
        }
        fx.put("GBA/.media/Aurora.png");
        let got = companions_of(&game, &[], &fx.ctx(), &mut DirListings::default());
        assert_eq!(
            found(&got),
            [
                ("Aurora.png".into(), TravelKind::Art(Media::Cover)),
                ("Aurora.ips".into(), TravelKind::Patch),
                ("Aurora.sav".into(), TravelKind::Save),
            ]
        );
    }

    #[test]
    fn shared_art_is_left() {
        let fx = fx();
        let game = fx.unit(0, "GBA/Aurora.gba");
        let other = fx.unit(1, "GBA/Aurora.zip");
        fx.put("GBA/.media/Aurora.png");
        fx.put("GBA/Aurora.sav");
        let got = companions_of(&game, &[&other], &fx.ctx(), &mut DirListings::default());
        assert_eq!(got, [], "the other game uses them too");
    }

    #[test]
    fn two_calls_list_a_folder_once() {
        let fx = fx();
        let a = fx.unit(0, "GBA/Aurora.gba");
        let b = fx.unit(1, "GBA/Bright.gba");
        let mut dirs = DirListings::default();
        assert_eq!(companions_of(&a, &[], &fx.ctx(), &mut dirs), []);
        // It appeared after the folder was listed: the listing is kept.
        fx.put("GBA/Bright.sav");
        assert_eq!(companions_of(&b, &[], &fx.ctx(), &mut dirs), []);
    }
}
