//! Settings → the option structs the scan, fill and writes take.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::fill::{FillSettings, ManualOptions};
use crate::image::Fit;
use crate::jobs::ApplyOptions;
use crate::matching::{default_region_order, parse_region_order};
use crate::net::{NetConfig, ProxyMode};
use crate::profiles::{ImageFormat, Media, Profile};
use crate::scan::ScanOptions;
use crate::write::OverwritePolicy;

use super::model::{
    BackgroundFit, OutputFormat, OverwriteSetting, ProxyChoice, Settings, MAX_REVISION_ROOTS,
};

/// `template` with its image extension (any case: `.png`, `.JPG`,
/// `.Jpeg`) set to `format`'s lowercase one.
fn with_extension(template: &str, format: ImageFormat) -> String {
    let ext = match format {
        ImageFormat::Png => "png",
        ImageFormat::Jpg => "jpg",
    };
    for old in [".png", ".jpg", ".jpeg"] {
        let Some(cut) = template.len().checked_sub(old.len()) else {
            continue;
        };
        if template.is_char_boundary(cut) && template[cut..].eq_ignore_ascii_case(old) {
            return format!("{}.{ext}", &template[..cut]);
        }
    }
    template.to_string()
}

impl Settings {
    /// The Library group as scan options.
    pub fn scan_options(&self) -> ScanOptions {
        ScanOptions {
            include_hidden: self.library.include_hidden,
            follow_symlinks: self.library.follow_symlinks,
            ignored_dirs: self.library.ignored_dirs.clone(),
            ignored_exts: self.library.ignored_exts.clone(),
            quarantine_names: {
                let mut names = ScanOptions::default().quarantine_names;
                if let Some(name) = self.dedupe.quarantine_name.as_deref().map(str::trim) {
                    if !name.is_empty() && !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                        names.push(name.to_string());
                    }
                }
                names
            },
            confine_references: false,
            only_folders: None,
            archive_notes: None,
            not_yet: Default::default(),
        }
    }

    /// The Art media + Matching + Sources groups as fill settings (systems,
    /// scope and refresh keep their defaults; callers set them).
    pub fn fill_settings(&self) -> FillSettings {
        let m = &self.matching;
        FillSettings {
            media: self.art.media.clone(),
            strategy: m.strategy,
            regions: parse_region_order(&m.regions.join(","))
                .unwrap_or_else(|_| default_region_order()),
            match_method: m.match_method,
            hash_max_bytes: u64::from(m.max_hash_mb) * 1024 * 1024,
            arcade_translation: m.arcade_translation,
            fuzzy: m.fuzzy,
            auto_threshold: m.auto_threshold,
            review_threshold: m.review_threshold,
            languages: m.languages.clone(),
            sources: self
                .sources
                .order
                .iter()
                .filter(|e| e.enabled)
                .map(|e| e.id.clone())
                .collect(),
            index_ttl_secs: i64::from(self.network.index_refresh_hours) * 3600,
            sgdb: self.sources.steamgriddb.clone(),
            wikidata: self.sources.metadata.wikidata,
            switch_images: self.catalogs.switch.icons_on(),
            ..FillSettings::default()
        }
    }

    /// `base` with the Art group applied: the one slot of a single-slot
    /// layout holds `single_slot_media`; the output format (unless the
    /// layout fixes it) and the per-profile max size override the slots.
    /// Idempotent.
    /// `base` plus, for one of the new media the layout lacks, the
    /// `coverly-library` slot of that media (D26): used only to list and
    /// preview candidates, never to write (a choice for it is kept in the
    /// choice store instead).
    pub fn kept_profile(&self, base: &Profile, media: Media) -> Profile {
        let mut p = base.clone();
        if media.is_legacy() || p.slots.contains_key(&media) {
            return p;
        }
        let library = crate::profiles::builtin_profiles()
            .into_iter()
            .find(|b| b.id == crate::profiles::LIBRARY_PROFILE_ID);
        if let Some(slot) = library.and_then(|l| l.slots.get(&media).cloned()) {
            p.slots.insert(media, slot);
        }
        p
    }

    pub fn art_profile(&self, base: &Profile) -> Profile {
        let mut p = base.clone();
        // A handheld's one slot is the layout's cover box, whatever media
        // it shows (cover or square cover).
        let single = p.slots.len() == 1;
        if single {
            let slot = p.slots.drain().next().map(|(_, slot)| slot);
            if let Some(slot) = slot {
                p.slots.insert(self.art.single_slot_media, slot);
            }
        }
        let format = match (p.fixed_format, self.art.output_format) {
            (true, _) | (_, OutputFormat::Profile) => None,
            (false, OutputFormat::Png) => Some(ImageFormat::Png),
            (false, OutputFormat::Jpg) => Some(ImageFormat::Jpg),
        };
        let size = self.art.max_size.get(&p.id).map(|m| (m.width, m.height));
        for (media, slot) in p.slots.iter_mut() {
            // Logos and icons carry transparency: always PNG (D7).
            let f = if media.needs_alpha() {
                Some(ImageFormat::Png)
            } else {
                format
            };
            if let Some(f) = f {
                if !(p.fixed_format && f != slot.format) {
                    slot.format = f;
                    slot.template = with_extension(&slot.template, f);
                }
            }
            // The per-profile size is a cover box: only the legacy three
            // and a handheld's one slot take it; the new slots keep their
            // own (D3, D7). That one slot keeps the layout's box (none =
            // the image's size), never a default one.
            if media.is_legacy() || single {
                if size.is_some() {
                    slot.max_size = size;
                }
            } else if slot.max_size.is_none() {
                slot.max_size = media.default_box();
            }
        }
        p
    }

    /// How images fit the slot box ("keep aspect").
    pub fn fit(&self) -> Fit {
        if self.art.keep_aspect {
            Fit::Contain
        } else {
            Fit::Stretch
        }
    }

    /// How backgrounds fit their slot: contained (default) or cropped to
    /// 16:9 (art follow-ups, item 4). Never stretched (D7).
    pub fn background_fit(&self) -> Fit {
        match self.art.backgrounds {
            BackgroundFit::Contain => Fit::Contain,
            BackgroundFit::Crop16x9 => Fit::Crop { w: 16, h: 9 },
        }
    }

    /// How images of `media` fit the slot box: backgrounds follow
    /// [`Self::background_fit`], logos and icons are never stretched (D7),
    /// the rest follow "keep aspect".
    pub fn fit_for(&self, media: Media) -> Fit {
        crate::image::fit_for_media(self.fit(), self.background_fit(), media)
    }

    /// The overwrite policy inside a job (D25: `ask` is asked before the
    /// job starts, so inside it, it is `never` unless the user chose to
    /// replace).
    pub fn overwrite_policy(&self) -> OverwritePolicy {
        match self.art.overwrite {
            OverwriteSetting::Backup => OverwritePolicy::Backup,
            OverwriteSetting::Never | OverwriteSetting::Ask => OverwritePolicy::Never,
        }
    }

    /// The Network group as HTTP settings (D26: `system` = environment).
    pub fn net_config(&self) -> NetConfig {
        let n = &self.network;
        NetConfig {
            concurrency: n.concurrency.clamp(1, 6) as usize,
            timeout: Duration::from_secs(u64::from(n.timeout_secs)),
            retries: n.retries,
            proxy: match n.proxy {
                ProxyChoice::System | ProxyChoice::Env => ProxyMode::Env,
                ProxyChoice::Manual => ProxyMode::Manual(n.proxy_url.trim().to_string()),
            },
            ..NetConfig::default()
        }
    }

    /// Apply options for a job on the library at `root` (scope, review and
    /// resume are set by the caller).
    pub fn apply_options(&self, root: &Path) -> ApplyOptions {
        ApplyOptions {
            overwrite: self.overwrite_policy(),
            concurrency: self.network.concurrency.clamp(1, 6) as usize,
            fit: self.fit(),
            background_fit: self.background_fit(),
            jpeg_quality: self.art.jpeg_quality.clamp(1, 100),
            keep_jobs: self.safety.undo_depth.max(1) as usize,
            keep_organize_days: self.organize.keep_organize_journals_days.max(1),
            cache_max_bytes: Some(u64::from(self.network.cache_max_mb) * 1024 * 1024),
            clean_apple_double: self.safety.clean_apple_double
                && crate::write::on_removable_volume(root),
            ..ApplyOptions::default()
        }
    }

    /// Options of the drawer's manual writes (output and history).
    pub fn manual_options(&self) -> ManualOptions {
        ManualOptions {
            fit: self.fit(),
            background_fit: self.background_fit(),
            jpeg_quality: self.art.jpeg_quality.clamp(1, 100),
            keep_jobs: self.safety.undo_depth.max(1) as usize,
            keep_organize_days: self.organize.keep_organize_journals_days.max(1),
            tag: Default::default(),
            library_dir: None,
        }
    }

    /// Where jobs keep journals and backups (D27).
    pub fn data_dir(&self, default: &Path) -> PathBuf {
        self.safety
            .backup_dir
            .clone()
            .unwrap_or_else(|| default.to_path_buf())
    }

    /// Whether going from `self` to `next` changes what an open library
    /// shows (scan options, the single-slot media, the output format, the
    /// max sizes or the custom profiles folder): the library must be
    /// reopened.
    pub fn needs_reopen(&self, next: &Settings) -> bool {
        let lib = |s: &Settings| {
            (
                s.library.ignored_dirs.clone(),
                s.library.ignored_exts.clone(),
                s.library.include_hidden,
                s.library.follow_symlinks,
            )
        };
        lib(self) != lib(next)
            || self.art.single_slot_media != next.art.single_slot_media
            || self.art.output_format != next.art.output_format
            || self.art.max_size != next.art.max_size
            || self.advanced.custom_dir != next.advanced.custom_dir
    }
}

/// Revision defaults keyed by library root (addon views D7).
impl Settings {
    /// The key of `root` in the revision defaults: an existing key naming
    /// the same folder (compared by components, so `/SD` and `/SD/` are
    /// one library), else `root` as [`super::RecentLibrary::path`] stores it.
    fn revision_root_key(&self, root: &Path) -> Option<&String> {
        self.library
            .revision_defaults
            .keys()
            .find(|k| Path::new(k.as_str()) == root)
    }

    /// The `rel_path` (`/`-separated) chosen for version group `group` in
    /// the library at `root`, if any. The caller checks it is still a
    /// member of the group (compare with [`super::same_rel`]) and falls
    /// back to the highest revision when it is not.
    pub fn revision_default(&self, root: &Path, group: &str) -> Option<&str> {
        let key = self.revision_root_key(root)?;
        self.library.revision_defaults[key]
            .get(group)
            .map(String::as_str)
    }

    /// Every choice of the library at `root` (version group → `rel_path`),
    /// if any. Membership is not checked (see [`Self::revision_default`]).
    pub fn revision_defaults_of(&self, root: &Path) -> Option<&BTreeMap<String, String>> {
        let key = self.revision_root_key(root)?;
        self.library.revision_defaults.get(key)
    }

    /// Chooses `rel_path` for `group` in the library at `root`, stored
    /// `/`-separated, then keeps the map within [`MAX_REVISION_ROOTS`]
    /// (never dropping `root` itself). An empty group or path is ignored.
    pub fn set_revision_default(&mut self, root: &Path, group: &str, rel_path: &str) {
        let rel = normalise_rel(rel_path);
        if group.is_empty() || rel.is_empty() {
            return;
        }
        let key = self
            .revision_root_key(root)
            .cloned()
            .unwrap_or_else(|| root.to_string_lossy().into_owned());
        self.library
            .revision_defaults
            .entry(key.clone())
            .or_default()
            .insert(group.to_string(), rel);
        self.cap_revision_roots(Some(&key));
    }

    /// Drops the choices of the library at `root` for which
    /// `live(group, rel_path)` is false (a file gone or no longer in a
    /// group of more than one). Only that library's map is touched: the
    /// others are not mounted, so nothing is known about them.
    pub fn prune_revision_defaults(&mut self, root: &Path, live: &dyn Fn(&str, &str) -> bool) {
        let Some(key) = self.revision_root_key(root).cloned() else {
            return;
        };
        let map = self
            .library
            .revision_defaults
            .get_mut(&key)
            .expect("key just found");
        map.retain(|group, rel| live(group, rel));
        if map.is_empty() {
            self.library.revision_defaults.remove(&key);
        }
    }

    /// Paths `/`-separated, empty groups, paths and libraries dropped, two
    /// spellings of one root (`/SD`, `/SD/`) merged under the first (its
    /// choice wins a clash), the map capped.
    pub(super) fn normalise_revision_defaults(&mut self) {
        let maps = std::mem::take(&mut self.library.revision_defaults);
        // `Path` hashes and compares by components, so this finds the first
        // spelling of a root without a scan per entry.
        let mut first: std::collections::HashMap<PathBuf, String> = Default::default();
        for (root, groups) in maps {
            let groups: BTreeMap<String, String> = groups
                .into_iter()
                .map(|(g, rel)| (g, normalise_rel(&rel)))
                .filter(|(g, rel)| !g.trim().is_empty() && !rel.is_empty())
                .collect();
            if root.trim().is_empty() || groups.is_empty() {
                continue;
            }
            let key = first.entry(PathBuf::from(&root)).or_insert(root).clone();
            let merged = self.library.revision_defaults.entry(key).or_default();
            for (g, rel) in groups {
                merged.entry(g).or_insert(rel);
            }
        }
        self.cap_revision_roots(None);
    }

    /// Past [`MAX_REVISION_ROOTS`], drops the roots not in the recent list
    /// first (by name, so the result is stable), then the ones opened
    /// longest ago; `keep` is never dropped.
    fn cap_revision_roots(&mut self, keep: Option<&str>) {
        let map = &self.library.revision_defaults;
        if map.len() <= MAX_REVISION_ROOTS {
            return;
        }
        let excess = map.len() - MAX_REVISION_ROOTS;
        let opened = |root: &str| {
            self.library
                .recent
                .iter()
                .filter(|r| r.path == Path::new(root))
                .map(|r| r.opened_at)
                .max()
        };
        let mut ranked: Vec<(Option<i64>, String)> = map
            .keys()
            .filter(|k| Some(k.as_str()) != keep)
            .map(|k| (opened(k), k.clone()))
            .collect();
        // `None` (not in recent) sorts before any `Some`.
        ranked.sort();
        for (_, root) in ranked.into_iter().take(excess) {
            self.library.revision_defaults.remove(&root);
        }
    }
}

/// `rel` trimmed of empty and `.` components, joined with `/`.
fn normalise_rel(rel: &str) -> String {
    rel.split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
        .collect::<Vec<_>>()
        .join("/")
}
