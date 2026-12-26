//! Layout profiles: where a frontend or handheld firmware expects ROMs and
//! each kind of art.
//!
//! A [`Profile`] names the folder holding the system dirs, the folders that
//! hold art (never scanned as ROMs) and one [`MediaSlot`] per media type it
//! can store. Slot paths are templates rendered with [`render`]; [`detect`]
//! guesses the profile of a library from marker folders.

mod builtin;
pub mod custom;
mod detect;
mod fit;
pub mod frontends;
pub mod naming;
mod template;

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::archive::ContainerKind;
use crate::settings::OrganizeSettings;
use crate::systems::System;
use crate::translate::EmulatorId;

pub use builtin::{builtin_art_dir_names, builtin_profiles, LIBRARY_PROFILE_ID};
pub use detect::{detect, detect_with_fallback, has_frontend, Detection};
pub use fit::{art_is_here, fit_art, fit_to_root, games_folder};
pub use naming::art_folder;
pub use template::{render, TemplateVars};

/// How organise names the system folders it creates (spec §8.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FolderNaming {
    /// The system's first folder alias (`GBA`, `SFC`, `FC`…): handheld SD
    /// card names.
    #[default]
    FirstAlias,
    /// The system id (`gba`, `snes`…), as frontends name their folders.
    Id,
}

/// Where organise extracts a disc game's sheet and tracks (spec §8.2,
/// research R1 in `docs/02-research/layouts.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum DiscLayout {
    /// Sheet and tracks straight into the system folder (`PS/<cue>`).
    Flat {
        /// Generate `<stem>.m3u` beside a multi-disc game's sheets.
        #[serde(default)]
        m3u_for_multi: bool,
    },
    /// One folder per game, named like its primary sheet
    /// (`PS/<stem>/<stem>.cue`).
    GameFolder {
        /// Generate `<stem>/<stem>.m3u` for a multi-disc game.
        #[serde(default)]
        m3u_for_multi: bool,
    },
}

impl Default for DiscLayout {
    fn default() -> Self {
        Self::Flat {
            m3u_for_multi: false,
        }
    }
}

impl DiscLayout {
    /// Whether each game gets its own folder.
    pub fn is_game_folder(self) -> bool {
        matches!(self, Self::GameFolder { .. })
    }

    /// Whether a multi-disc game gets a generated `.m3u`.
    pub fn m3u_for_multi(self) -> bool {
        match self {
            Self::Flat { m3u_for_multi } | Self::GameFolder { m3u_for_multi } => m3u_for_multi,
        }
    }
}

/// The containers a profile loads as they are when nothing else is known
/// (spec §8.3): zip and 7z.
pub fn default_accepts_containers() -> Vec<ContainerKind> {
    vec![ContainerKind::Zip, ContainerKind::SevenZip]
}

/// Systems whose emulators read no archive (R1-9, R1-20: spruceOS lists
/// none for PSP and the PPSSPP core reads none).
const NO_ARCHIVE_SYSTEMS: [&str; 1] = ["psp"];

/// The per-system container overrides every profile starts from: the
/// systems in [`NO_ARCHIVE_SYSTEMS`] always extract, and a `ps5` app
/// archive keeps its zip, 7z or rar (systems batch 3 D13: the archive is
/// the app's distribution form, not a compressed ROM).
pub fn default_container_overrides() -> BTreeMap<String, Vec<ContainerKind>> {
    let mut m: BTreeMap<String, Vec<ContainerKind>> = NO_ARCHIVE_SYSTEMS
        .iter()
        .map(|s| (s.to_string(), Vec::new()))
        .collect();
    m.insert(
        "ps5".to_string(),
        vec![
            ContainerKind::Zip,
            ContainerKind::SevenZip,
            ContainerKind::Rar,
        ],
    );
    m
}

/// A built-in frontend's folder for one system (systems batch 1, spec D5
/// and §6.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileFolder {
    /// The frontend's folder for the system (spec §6.1).
    Named(String),
    /// The frontend has no folder for it: organise uses the naming rule
    /// and marks the folder as not on the device (D5).
    Absent,
}

/// A kind of game art.
///
/// The serde names are a wire contract (`cover`, `cover-wide`,
/// `cover-square`, `background`, `logo`, `icon`, `screenshot`, `title`,
/// `marquee`, `box-back`, `box-spine`, `box-3d`, `physical`, `bezel`):
/// settings, the webview and the library store read them. Never rename.
/// The declaration order is the display order and the `BTreeMap` order.
#[derive(
    Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum Media {
    /// Box art (front cover).
    #[default]
    Cover,
    /// Wide cover (Steam's horizontal capsule, about 2.14:1).
    CoverWide,
    /// Square cover (1:1).
    CoverSquare,
    /// Background or hero image (ES-DE and Batocera `fanart`).
    Background,
    /// Game logo on a transparent background (ES-DE `marquees`).
    Logo,
    /// Small square icon.
    Icon,
    /// In-game screenshot.
    Screenshot,
    /// Title screen.
    Title,
    /// The lit sign of an arcade cabinet (block 3.1, tanda 2). ES-DE's
    /// `marquees` folder holds [`Media::Logo`], not this.
    Marquee,
    /// Back of the box.
    BoxBack,
    /// Spine of the box.
    BoxSpine,
    /// The box drawn in perspective.
    #[serde(rename = "box-3d")]
    Box3d,
    /// The cartridge or disc itself.
    Physical,
    /// Frame around the picture of the game.
    Bezel,
}

impl Media {
    /// Every media type, in display order.
    pub const ALL: [Media; 14] = [
        Media::Cover,
        Media::CoverWide,
        Media::CoverSquare,
        Media::Background,
        Media::Logo,
        Media::Icon,
        Media::Screenshot,
        Media::Title,
        Media::Marquee,
        Media::BoxBack,
        Media::BoxSpine,
        Media::Box3d,
        Media::Physical,
        Media::Bezel,
    ];

    /// The three media every version before the art slots knew: the
    /// default of `art.media`, and the only media consensus counts.
    pub const LEGACY: [Media; 3] = [Media::Cover, Media::Screenshot, Media::Title];

    /// The serialised name, e.g. `cover-wide`.
    pub fn key(self) -> &'static str {
        match self {
            Media::Cover => "cover",
            Media::CoverWide => "cover-wide",
            Media::CoverSquare => "cover-square",
            Media::Background => "background",
            Media::Logo => "logo",
            Media::Icon => "icon",
            Media::Screenshot => "screenshot",
            Media::Title => "title",
            Media::Marquee => "marquee",
            Media::BoxBack => "box-back",
            Media::BoxSpine => "box-spine",
            Media::Box3d => "box-3d",
            Media::Physical => "physical",
            Media::Bezel => "bezel",
        }
    }

    /// Whether the media is one of [`Media::LEGACY`].
    pub fn is_legacy(self) -> bool {
        matches!(self, Media::Cover | Media::Screenshot | Media::Title)
    }

    /// Box written when the slot sets none. The legacy three keep the
    /// profile's own box (`None`).
    pub fn default_box(self) -> Option<(u32, u32)> {
        match self {
            Media::CoverWide => Some((920, 430)),
            Media::CoverSquare => Some((1024, 1024)),
            Media::Background => Some((1920, 1080)),
            Media::Logo => Some((800, 400)),
            Media::Icon => Some((256, 256)),
            Media::Marquee => Some((1280, 400)),
            Media::BoxBack | Media::Box3d | Media::Physical => Some((1024, 1024)),
            Media::BoxSpine => Some((256, 1024)),
            Media::Bezel => Some((1920, 1080)),
            Media::Cover | Media::Screenshot | Media::Title => None,
        }
    }

    /// The SteamGridDB asset family that serves it, if any.
    pub fn sgdb_family(self) -> Option<crate::sources::steamgriddb::SgdbFamily> {
        use crate::sources::steamgriddb::SgdbFamily;
        match self {
            Media::Cover | Media::CoverWide | Media::CoverSquare => Some(SgdbFamily::Grids),
            Media::Background => Some(SgdbFamily::Heroes),
            Media::Logo => Some(SgdbFamily::Logos),
            Media::Icon => Some(SgdbFamily::Icons),
            Media::Screenshot
            | Media::Title
            | Media::Marquee
            | Media::BoxBack
            | Media::BoxSpine
            | Media::Box3d
            | Media::Physical
            | Media::Bezel => None,
        }
    }

    /// Always written as PNG whatever the output format: it carries
    /// transparency.
    pub fn needs_alpha(self) -> bool {
        matches!(
            self,
            Media::Logo | Media::Icon | Media::Box3d | Media::Physical | Media::Bezel
        )
    }
}

/// Image file format a slot is written in.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    /// PNG.
    Png,
    /// JPEG.
    Jpg,
}

/// Shape of the bezels a layout wants: which screen they frame.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum BezelRatio {
    #[serde(rename = "4:3")]
    R4x3,
    #[default]
    #[serde(rename = "16:9")]
    R16x9,
}

/// Where and how a profile stores one media type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaSlot {
    /// Path template, e.g. `{system_dir}/{rel_dir}/Imgs/{stem}.png`
    /// (see [`render`] for the tokens).
    pub template: String,
    /// Format the image is written in.
    pub format: ImageFormat,
    /// Largest size the frontend displays well, as `(width, height)`.
    pub max_size: Option<(u32, u32)>,
    /// Shape of the bezel to look for ([`Media::Bezel`] only); `None` =
    /// 16:9.
    pub bezel_ratio: Option<BezelRatio>,
}

/// A layout definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// Stable id, e.g. `anbernic-stock`.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Folder, relative to the library root, whose children are the system
    /// dirs: `""` (the root itself), `"ROMS"`, `"Roms"`… Compared
    /// case-insensitively.
    pub roms_root: String,
    /// Folder names that hold art and are never scanned as ROMs
    /// (compared case-insensitively).
    pub art_dir_names: Vec<String>,
    /// Whether art mirrors ROM subfolders (templates use `{rel_dir}`). Flat
    /// layouts can have stem collisions between subfolders.
    pub mirror_subdirs: bool,
    /// One slot per media the profile can store; absent media cannot be
    /// stored by this layout.
    pub slots: HashMap<Media, MediaSlot>,
    /// The frontend reads one format only (RetroArch: PNG); the output
    /// format setting does not apply.
    pub fixed_format: bool,
    /// The frontend reads art paths from `<system dir>/gamelist.xml`
    /// (Batocera/Knulli): fills merge them in (spec §16.8, D31).
    pub gamelist: bool,
    /// How organise names system folders (spec §8.1).
    pub system_folder: FolderNaming,
    /// Systems the device keeps in another system's folder (Anbernic:
    /// `ngpc → ngp`, `wonderswancolor → wonderswan`).
    pub host_folders: BTreeMap<String, String>,
    /// Arcade systems, preferred first, when a set is in several DATs.
    pub arcade_order: Vec<String>,
    /// Folders the device shows, when known (empty = unknown).
    pub known_folders: Vec<String>,
    /// Where disc games are extracted (spec §8.2).
    pub disc_layout: DiscLayout,
    /// Containers whose cartridge ROMs are moved as they are; any other
    /// container is extracted (spec §8.3).
    pub accepts_containers: Vec<ContainerKind>,
    /// Per-system replacements of `accepts_containers` (system id →
    /// containers; empty = always extract).
    pub container_overrides: BTreeMap<String, Vec<ContainerKind>>,
    /// Per-system folders of this frontend (system id → folder), checked
    /// before the global aliases (spec D5, D6). Systems not listed use the
    /// naming rule as before.
    pub folders: BTreeMap<String, ProfileFolder>,
    /// Names the frontend had in earlier versions, newest first (system
    /// id → names). A folder with one of them is still its own.
    pub older_folders: BTreeMap<String, Vec<String>>,
    /// Extensions the frontend does not list (system id → extensions, see
    /// [`frontends::Unlisted`]). Empty: not known.
    pub unlisted: BTreeMap<String, Vec<String>>,
    /// Folder the frontend keeps the art of a system in, where it is not
    /// the one of its games (system id → name; muOS's catalogue). When it
    /// is not empty, a system that is not here has none.
    pub art_folders: BTreeMap<String, String>,
    /// Templates earlier versions of Coverly wrote a media to, newest
    /// first. The frontend does not look there.
    pub old_slots: HashMap<Media, Vec<String>>,
    /// The frontend was told to keep its art in a folder outside this one
    /// (see [`fit_art`]): what is here counts, and nothing is moved.
    pub art_elsewhere: bool,
    /// Suffix a folder game of a system must end in on this layout
    /// (system id → suffix with its dot: `ps3` → `.ps3` on ES-DE and
    /// Batocera, systems batch 2 D13). Empty elsewhere.
    pub folder_game_suffix: BTreeMap<String, String>,
    /// The frontend names the media of a folder game after the folder's
    /// whole name, suffix included (ES-DE: `getStem` keeps a directory's
    /// extension, so `Game.ps3/` has `Game.ps3.png`). Otherwise the stem
    /// drops the suffix (Batocera cuts at the last dot, folders too).
    pub folder_stem_keeps_suffix: bool,
    /// Folder, relative to a system's folder, where the frontend reads a
    /// system's DLC (system id → template whose only token is
    /// `{title_id}`, the base game's id): Batocera `ps4 → DLC/{title_id}`
    /// (systems batch 3 D16). Empty elsewhere: DLC sits beside its game.
    pub dlc_folder: BTreeMap<String, String>,
    /// Organise puts a modern game's base, updates and DLC in one folder
    /// (`<System>/<Game>/`, `Updates/`, `DLC/`; game folders spec D1).
    /// On for the `coverly-library` profile only; the user's per-profile
    /// override in `organize.game_folders` wins (see
    /// [`Profile::uses_game_folders`]). It governs only what Organizar
    /// creates: existing game folders are respected whatever it says.
    pub game_folders: bool,
    /// The emulator Organizar lays each system out for when the run names
    /// none (mods spec D16): system id → emulator. A default runs its
    /// translator in the conservative scope. Empty for the library
    /// profile, which is the master layout.
    pub emulators: BTreeMap<String, EmulatorId>,
    /// The frontend shows the art of a game's updates and DLC (part C
    /// D16). Off on every built-in: no device frontend shows child art
    /// today, so Organizar never copies child art slots to such a layout.
    /// Saved files write it only when on, so their shape is unchanged.
    pub child_art: bool,
}

impl Profile {
    /// Whether Organizar builds game folders under this layout: the
    /// user's override for this profile id, else the profile's own value
    /// (game folders spec D1).
    pub fn uses_game_folders(&self, settings: &OrganizeSettings) -> bool {
        settings
            .game_folders
            .get(&self.id)
            .copied()
            .unwrap_or(self.game_folders)
    }

    /// The system id whose `Named` folder is `name` (case-insensitive).
    pub fn folder_owner(&self, name: &str) -> Option<&str> {
        let key = name.trim().to_lowercase();
        if key.is_empty() {
            return None;
        }
        self.folders.iter().find_map(|(id, f)| match f {
            ProfileFolder::Named(n) if n.to_lowercase() == key => Some(id.as_str()),
            _ => None,
        })
    }

    /// The slot for `media`, if this layout can store it.
    pub fn slot(&self, media: Media) -> Option<&MediaSlot> {
        self.slots.get(&media)
    }

    /// Whether the frontend is known not to list files of `system_id` with
    /// `ext` (without the dot, any case); devices spec V20.
    pub fn hides(&self, system_id: &str, ext: &str) -> bool {
        (self.unlisted.get(system_id))
            .is_some_and(|all| all.iter().any(|e| e.eq_ignore_ascii_case(ext)))
    }

    /// Whether the frontend lists the games of `system` with `ext`, as far as
    /// is known.
    pub fn lists(&self, system: &System, ext: &str) -> bool {
        system.extensions.iter().any(|e| e == ext) && !self.hides(&system.id, ext)
    }

    /// Whether a `system` ROM inside a `kind` container is moved as it is
    /// (`false` = extracted). Disc systems never take an archive as-is,
    /// whatever the profile says: their sets are extracted (spec D4).
    pub fn accepts_as_is(&self, system: &System, kind: ContainerKind) -> bool {
        if system.multi_file {
            return false;
        }
        self.container_overrides
            .get(&system.id)
            .unwrap_or(&self.accepts_containers)
            .contains(&kind)
    }
}

#[cfg(test)]
mod tests {
    use super::Media;

    #[test]
    fn media_serde_keeps_old_names_and_uses_kebab_for_new() {
        let names = [
            (Media::Cover, "cover"),
            (Media::CoverWide, "cover-wide"),
            (Media::CoverSquare, "cover-square"),
            (Media::Background, "background"),
            (Media::Logo, "logo"),
            (Media::Icon, "icon"),
            (Media::Screenshot, "screenshot"),
            (Media::Title, "title"),
            (Media::Marquee, "marquee"),
            (Media::BoxBack, "box-back"),
            (Media::BoxSpine, "box-spine"),
            (Media::Box3d, "box-3d"),
            (Media::Physical, "physical"),
            (Media::Bezel, "bezel"),
        ];
        for (m, n) in names {
            assert_eq!(serde_json::to_value(m).unwrap(), n);
            assert_eq!(m.key(), n);
            assert_eq!(serde_json::from_value::<Media>(n.into()).unwrap(), m);
        }
        assert!(serde_json::from_value::<Media>("Logo".into()).is_err());
        assert!(serde_json::from_value::<Media>("hologram".into()).is_err());
    }

    #[test]
    fn media_all_is_display_order_and_legacy_is_the_old_three() {
        assert_eq!(
            Media::ALL,
            [
                Media::Cover,
                Media::CoverWide,
                Media::CoverSquare,
                Media::Background,
                Media::Logo,
                Media::Icon,
                Media::Screenshot,
                Media::Title,
                Media::Marquee,
                Media::BoxBack,
                Media::BoxSpine,
                Media::Box3d,
                Media::Physical,
                Media::Bezel,
            ]
        );
        assert_eq!(
            Media::LEGACY,
            [Media::Cover, Media::Screenshot, Media::Title]
        );
        for m in Media::ALL {
            assert_eq!(m.is_legacy(), Media::LEGACY.contains(&m));
        }
    }

    #[test]
    fn default_boxes_match_d3() {
        assert_eq!(Media::CoverWide.default_box(), Some((920, 430)));
        assert_eq!(Media::CoverSquare.default_box(), Some((1024, 1024)));
        assert_eq!(Media::Background.default_box(), Some((1920, 1080)));
        assert_eq!(Media::Logo.default_box(), Some((800, 400)));
        assert_eq!(Media::Icon.default_box(), Some((256, 256)));
        // Block 3.1, tanda 2 §4.6.
        assert_eq!(Media::Marquee.default_box(), Some((1280, 400)));
        assert_eq!(Media::BoxBack.default_box(), Some((1024, 1024)));
        assert_eq!(Media::BoxSpine.default_box(), Some((256, 1024)));
        assert_eq!(Media::Box3d.default_box(), Some((1024, 1024)));
        assert_eq!(Media::Physical.default_box(), Some((1024, 1024)));
        assert_eq!(Media::Bezel.default_box(), Some((1920, 1080)));
        for m in Media::LEGACY {
            assert_eq!(m.default_box(), None);
        }
        for m in Media::ALL {
            assert_eq!(
                m.needs_alpha(),
                matches!(
                    m,
                    Media::Logo | Media::Icon | Media::Box3d | Media::Physical | Media::Bezel
                )
            );
        }
    }
}
