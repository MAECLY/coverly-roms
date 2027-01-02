//! Wire types of organising a loose pile (organise spec §4, §11): snake_case
//! fields, kebab-case enums, mirrored in `src/ipc/types.ts`.

use std::collections::BTreeMap;

use coverly_core::organize::{
    EmulatorChoice, FolderProbe, NameMode, OrganizePhase, OrganizePlan, OrganizeReport,
    TransferMode,
};
use coverly_core::settings::OrganizeDedupeMode;
use coverly_core::write::UndoReport;
use serde::{Deserialize, Serialize};

use crate::error::IpcError;
use crate::jobs::view::JobHistoryView;

/// Event carrying an [`OrganizeProgressEvent`] while a plan is made or
/// applied.
pub const ORGANIZE_PROGRESS_EVENT: &str = "organize-progress";
/// Event carrying the [`OrganizeJobView`] when an apply or resume ends.
pub const ORGANIZE_CHANGED_EVENT: &str = "organize-changed";

/// What a quick, name-only look at a folder found (start-screen offer).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FolderProbeView {
    pub rom_like: usize,
    pub partial_downloads: usize,
    pub cloud_only: usize,
    /// Names of folders that already resolve to a system.
    pub sorted_folders: Vec<String>,
    pub writable: bool,
    pub broad_root: bool,
    /// Stopped after 5 000 entries: counts are "5 000+".
    pub truncated: bool,
}

impl From<FolderProbe> for FolderProbeView {
    fn from(p: FolderProbe) -> Self {
        FolderProbeView {
            rom_like: p.rom_like,
            partial_downloads: p.partial_downloads,
            cloud_only: p.cloud_only,
            sorted_folders: p.sorted_folders,
            writable: p.writable,
            broad_root: p.broad_root,
            truncated: p.truncated,
        }
    }
}

/// What to plan; `None` fields take `settings.organize`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct OrganizeRequest {
    /// The folder holding the loose ROMs.
    pub source: String,
    /// Profile id of the target layout.
    pub layout: Option<String>,
    /// Where the system folders go (`None` = the source).
    pub target: Option<String>,
    /// System folders straight in the target, without the ROMs folder.
    pub flat: Option<bool>,
    /// `None` = move on the same volume, copy across volumes (or the setting).
    pub mode: Option<TransferMode>,
    pub names: Option<NameMode>,
    /// Cached catalogues only: no download, no online lookup.
    pub offline: Option<bool>,
    /// Read the folder again instead of reusing a kept survey (the user
    /// added or removed files). Never kept with a stored plan.
    pub rescan: bool,
    /// What the duplicates step does (`None` = `dedupe.organize_step`).
    pub duplicates: Option<OrganizeDedupeMode>,
    /// Game folders for this run (`None` = the layout's own value with
    /// the user's override in `organize.game_folders`; game folders spec
    /// D1).
    pub game_folders: Option<bool>,
    /// The emulator chosen per system for this run (mods spec D16):
    /// `{"ps4": "shadps4", "snes": "none"}`; a system left out uses the
    /// layout's default.
    pub emulators: BTreeMap<String, EmulatorChoice>,
    /// An import into this library root (library spec D23): the layout,
    /// target, flat, game folders and duplicates above are then ignored
    /// and derived from the library; `mode` is copy unless it says move.
    pub import: Option<crate::library_db::ImportRequest>,
    /// The files of an OS drop on an empty system (library A.2 D52): the
    /// token `extras://drop` named. `source` is then their folder and only
    /// they (with their companions) are planned.
    pub drop: Option<u64>,
}

/// A dry run kept by the backend under `plan_id`: the webview only sends
/// the id and its decisions back, never the plan.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OrganizePlanView {
    pub plan_id: u64,
    pub plan: OrganizePlan,
    /// Dropped files in other folders, left for another import (A.2 D52).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_rest: Option<DropRestView>,
    /// What an import left for other locations (storage spec S25).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rule_legs: Vec<coverly_core::organize::RuleLeg>,
}

/// «Importa {n} más desde {carpeta}»: the dropped files under another
/// folder than the one imported.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DropRestView {
    pub count: usize,
    pub folder: String,
}

/// Planning or apply progress of plan `plan_id` (at most every 100 ms;
/// phase changes and ends always). On the wire the phase is a plain
/// kebab-case name; an `extract` event also carries the `item` being
/// extracted and `bytes_done` of the `bytes_total` its decode pass goes
/// through (archives spec §12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(into = "ProgressWire")]
pub struct OrganizeProgressEvent {
    pub plan_id: u64,
    pub phase: OrganizePhase,
    pub done: usize,
    pub total: usize,
}

/// The wire form of an [`OrganizeProgressEvent`].
#[derive(Serialize)]
struct ProgressWire {
    plan_id: u64,
    phase: PhaseName,
    done: usize,
    total: usize,
    /// The item being extracted (`extract` only).
    #[serde(skip_serializing_if = "Option::is_none")]
    item: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bytes_done: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bytes_total: Option<u64>,
    /// Entries of the item staged so far (`extract` only).
    #[serde(skip_serializing_if = "Option::is_none")]
    entries_done: Option<usize>,
    /// The item's entries (`extract` only).
    #[serde(skip_serializing_if = "Option::is_none")]
    entries_total: Option<usize>,
}

/// [`OrganizePhase`] without its byte counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum PhaseName {
    Walk,
    Identify,
    Dats,
    Hash,
    Apply,
    Extract,
}

impl From<OrganizeProgressEvent> for ProgressWire {
    fn from(e: OrganizeProgressEvent) -> Self {
        // (item, bytes done, bytes total, entries done, entries total)
        type Counts = (usize, u64, u64, Option<usize>, Option<usize>);
        let (phase, counts): (PhaseName, Option<Counts>) = match e.phase {
            OrganizePhase::Walk => (PhaseName::Walk, None),
            OrganizePhase::Identify => (PhaseName::Identify, None),
            OrganizePhase::Dats => (PhaseName::Dats, None),
            OrganizePhase::Hash => (PhaseName::Hash, None),
            OrganizePhase::Apply => (PhaseName::Apply, None),
            OrganizePhase::Extract {
                item,
                bytes_done,
                bytes_total,
                entries_done,
                entries_total,
            } => (
                PhaseName::Extract,
                Some((
                    item,
                    bytes_done,
                    bytes_total,
                    Some(entries_done),
                    Some(entries_total),
                )),
            ),
            // A folder game being copied (spec D25): still the apply
            // phase on the wire, with the item and its byte counts.
            OrganizePhase::Folder {
                item,
                bytes_done,
                bytes_total,
            } => (
                PhaseName::Apply,
                Some((item, bytes_done, bytes_total, None, None)),
            ),
        };
        ProgressWire {
            plan_id: e.plan_id,
            phase,
            done: e.done,
            total: e.total,
            item: counts.map(|x| x.0),
            bytes_done: counts.map(|x| x.1),
            bytes_total: counts.map(|x| x.2),
            entries_done: counts.and_then(|x| x.3),
            entries_total: counts.and_then(|x| x.4),
        }
    }
}

/// Where an organise apply (or resume) stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum OrganizeJobState {
    Applying,
    Done,
    /// Stopped on a full, read-only or vanished volume: `organize_resume`
    /// continues it.
    Paused,
    Cancelled,
    Failed,
}

/// The organise apply of the app (at most one at a time).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OrganizeJobView {
    /// The journal, once known (always for a resume).
    pub job: Option<String>,
    /// The plan applied; a resume gets a new id for its progress events.
    pub plan_id: u64,
    pub state: OrganizeJobState,
    /// The last progress, while applying.
    pub progress: Option<OrganizeProgressEvent>,
    /// What was done, once it ended (`done`, `paused`, `cancelled`).
    pub report: Option<OrganizeReport>,
    /// The folder the library opens from afterwards.
    pub target_root: String,
    /// Profile id of the layout: the library opens with it.
    pub layout: String,
    /// Why it failed (`failed` only), as an IPC error (`no-space`, …).
    pub error: Option<IpcError>,
}

/// What `organize_undo` did: one report per job, newest first, and the
/// later jobs undone with it (empty unless asked to include them).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OrganizeUndoView {
    pub report: Vec<UndoReport>,
    /// What had come from a device, and left the library or stays in it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub brought: Vec<crate::device_bring::BroughtBack>,
    pub later_jobs: Vec<JobHistoryView>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn requests_read_partial_json() {
        let req: OrganizeRequest = serde_json::from_value(json!({
            "source": "/Users/me/ROMs-Downloaded",
            "layout": "anbernic-stock",
            "mode": "copy",
            "names": "catalogue",
            "offline": true
        }))
        .unwrap();
        assert_eq!(req.source, "/Users/me/ROMs-Downloaded");
        assert_eq!(req.layout.as_deref(), Some("anbernic-stock"));
        assert_eq!(req.mode, Some(TransferMode::Copy));
        assert_eq!(req.names, Some(NameMode::Catalogue));
        assert_eq!(req.offline, Some(true));
        assert_eq!(req.target, None);
        assert_eq!(req.flat, None);
    }

    #[test]
    fn progress_events_are_snake_case_with_kebab_phases() {
        let e = OrganizeProgressEvent {
            plan_id: 3,
            phase: OrganizePhase::Identify,
            done: 4,
            total: 17,
        };
        assert_eq!(
            serde_json::to_value(e).unwrap(),
            json!({ "plan_id": 3, "phase": "identify", "done": 4, "total": 17 })
        );
    }

    #[test]
    fn extract_progress_has_a_plain_phase_and_byte_counts() {
        let e = OrganizeProgressEvent {
            plan_id: 3,
            phase: OrganizePhase::Extract {
                item: 5,
                bytes_done: 1024,
                bytes_total: 405_749_493,
                entries_done: 4,
                entries_total: 12,
            },
            done: 1,
            total: 3,
        };
        assert_eq!(
            serde_json::to_value(e).unwrap(),
            json!({
                "plan_id": 3,
                "phase": "extract",
                "done": 1,
                "total": 3,
                "item": 5,
                "bytes_done": 1024,
                "bytes_total": 405_749_493u64,
                "entries_done": 4,
                "entries_total": 12,
            })
        );
    }

    #[test]
    fn folder_progress_is_an_apply_event_with_byte_counts() {
        let e = OrganizeProgressEvent {
            plan_id: 3,
            phase: OrganizePhase::Folder {
                item: 7,
                bytes_done: 4096,
                bytes_total: 25_000_000_000,
            },
            done: 2,
            total: 9,
        };
        assert_eq!(
            serde_json::to_value(e).unwrap(),
            json!({
                "plan_id": 3,
                "phase": "apply",
                "done": 2,
                "total": 9,
                "item": 7,
                "bytes_done": 4096,
                "bytes_total": 25_000_000_000u64,
            })
        );
    }

    #[test]
    fn other_phases_carry_no_entry_counts() {
        let e = OrganizeProgressEvent {
            plan_id: 3,
            phase: OrganizePhase::Apply,
            done: 1,
            total: 3,
        };
        let v = serde_json::to_value(e).unwrap();
        assert!(v.get("entries_done").is_none(), "{v}");
        assert!(v.get("entries_total").is_none(), "{v}");
    }
}
