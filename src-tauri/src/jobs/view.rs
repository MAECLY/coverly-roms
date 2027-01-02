//! Wire types of fill jobs, drawer actions and exports, mirrored by
//! `src/ipc/types.ts` and pinned by `tests/contract.rs`. Paths never
//! cross: items are addressed by index and entries by id.

use coverly_core::fill::search::{SearchFacts, SearchSummary};
use coverly_core::identify::names::Region;
use coverly_core::jobs::{ItemErrorKind, ItemStatus};
use coverly_core::matching::{PickReason, StrategyKind};
use coverly_core::plan::{
    confidence, Counts, Decision, NoneReason, Plan, PlanAction, PlanItem, PlanNote,
};
use coverly_core::profiles::Media;
use coverly_core::progress::{Ending, PauseKind, Phase, Tally};
use coverly_core::sources::screenscraper::AccountCheck;
use coverly_core::sources::{Candidate, KeyCheck, MatchKind, SourceTrouble, TroubleKind, Votes};
use coverly_core::write::{JobKind, JobSummary, OverwritePolicy, UndoReport};
use serde::{Deserialize, Serialize};

use crate::library::refresh::EntryArtUpdate;

/// What the wizard asks for.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct FillRequest {
    /// The selection or the current filter; `None` = the whole library.
    pub entry_ids: Option<Vec<u32>>,
    pub media: Vec<Media>,
    pub strategy: StrategyKind,
    /// `rom`, `world`, `usa`, … (spec §9 region order).
    pub regions: Vec<String>,
    /// `never` = only missing art; `backup` = replace existing art too.
    pub overwrite: OverwritePolicy,
    /// Sources to ask again whatever is kept of them: the ones that had a
    /// problem in the fill this one repeats.
    #[serde(default)]
    pub refresh_sources: Vec<String>,
    /// Only what an earlier fill left behind.
    #[serde(default)]
    pub pending: Option<PendingOf>,
}

/// The images of fill `job` that one of `sources` could still have; with
/// no sources, every image that fill looked for.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PendingOf {
    pub job: u64,
    #[serde(default)]
    pub sources: Vec<String>,
}

/// Whether a source answers, asked just now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SourceAnswerView {
    pub source: String,
    pub answers: bool,
    /// Why not, when it is known: `exhausted`, its daily limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trouble: Option<TroubleKind>,
    /// Unix seconds.
    pub asked_at: i64,
}

impl SourceAnswerView {
    /// What the connection test of `source` means for a fill: a good key
    /// whose daily limit is reached would bring nothing.
    pub fn of_check(source: &str, check: &AccountCheck, asked_at: i64) -> SourceAnswerView {
        SourceAnswerView {
            source: source.to_string(),
            answers: check.verdict == KeyCheck::Ok && !check.spent,
            trouble: check.spent.then_some(TroubleKind::Exhausted),
            asked_at,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum JobState {
    Gathering,
    Planned,
    Applying,
    Paused,
    Cancelled,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct JobProgressView {
    pub phase: Phase,
    pub done: usize,
    pub total: usize,
    pub label: String,
    /// The source being asked whether it can answer, before the games.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asking: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PauseView {
    pub phase: Phase,
    pub kind: PauseKind,
    pub detail: String,
    /// The library location whose drive is not there (a `volume` pause of
    /// a location, library A.2 D54).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<PauseLocationView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PauseLocationView {
    pub id: String,
    pub label: String,
}

/// A part of a fill job (one location) and where it stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct JobLocationView {
    /// The library location id; `None` in folder mode.
    pub id: Option<String>,
    pub label: String,
    pub state: PartStateView,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PartStateView {
    Pending,
    Done,
    Paused,
    Skipped,
}

/// A location left out of the plan because it is not connected.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OfflineView {
    pub id: String,
    pub label: String,
    pub entries: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SystemCountsView {
    pub folder: String,
    pub auto: usize,
    pub review: usize,
    pub none: usize,
    /// Those of `none` whose sources gave no answer.
    pub not_searched: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlanSummaryView {
    pub totals: Counts,
    pub per_system: Vec<SystemCountsView>,
    pub warnings: Vec<String>,
    /// Locations not planned because they are not connected (A.2 D53).
    pub offline: Vec<OfflineView>,
    /// The sources that could not be used, once each.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub troubles: Vec<SourceTrouble>,
    /// Who could be asked and who answered.
    pub search: SearchSummary,
}

impl PlanSummaryView {
    pub fn of(plan: &Plan) -> PlanSummaryView {
        PlanSummaryView {
            totals: plan.totals,
            per_system: plan
                .per_system
                .iter()
                .map(|(folder, c)| SystemCountsView {
                    folder: folder.clone(),
                    auto: c.auto,
                    review: c.review,
                    none: c.none,
                    not_searched: c.not_searched,
                })
                .collect(),
            warnings: plan.warnings.clone(),
            offline: Vec::new(),
            troubles: plan.troubles.clone(),
            search: plan.search.summary(&plan.troubles),
        }
    }

    /// The parts' plans as one: totals summed, systems merged by folder
    /// name in first-seen order, warnings one after another, each trouble
    /// once.
    pub fn merge(parts: &[&Plan], offline: &[crate::jobs::OfflineSkip]) -> PlanSummaryView {
        let mut out = PlanSummaryView {
            totals: Counts::default(),
            per_system: Vec::new(),
            warnings: Vec::new(),
            offline: offline
                .iter()
                .map(|o| OfflineView {
                    id: o.id.clone(),
                    label: o.label.clone(),
                    entries: o.entries,
                })
                .collect(),
            troubles: Vec::new(),
            search: SearchFacts::default().summary(&[]),
        };
        let mut facts = SearchFacts::default();
        for plan in parts {
            let one = PlanSummaryView::of(plan);
            out.totals.auto += one.totals.auto;
            out.totals.review += one.totals.review;
            out.totals.none += one.totals.none;
            out.totals.not_searched += one.totals.not_searched;
            for sys in one.per_system {
                match out.per_system.iter_mut().find(|s| s.folder == sys.folder) {
                    Some(s) => {
                        s.auto += sys.auto;
                        s.review += sys.review;
                        s.none += sys.none;
                        s.not_searched += sys.not_searched;
                    }
                    None => out.per_system.push(sys),
                }
            }
            out.warnings.extend(one.warnings);
            for t in one.troubles {
                if !out.troubles.iter().any(|o| o.source == t.source) {
                    out.troubles.push(t);
                }
            }
            facts.merge(&plan.search);
        }
        out.search = facts.summary(&out.troubles);
        out
    }
}

/// Images with the same sources to blame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GapView {
    pub sources: Vec<String>,
    pub count: usize,
}

/// The games that had no cover when a job started, and those with one now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CoversView {
    pub games: usize,
    pub filled: usize,
}

/// How every image a job was asked for ended: the numbers add up to them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct JobTotalsView {
    pub filled: usize,
    /// Where those came from.
    pub from: Vec<String>,
    pub replaced: usize,
    /// Nobody who offers them answered.
    pub not_searched: Vec<GapView>,
    /// Somebody answered without art, and these sources did not.
    pub not_searched_in: Vec<GapView>,
    pub review: usize,
    pub failed: usize,
    pub no_art: usize,
    /// Those of `no_art` that a source without a key could still have.
    pub with_key: Vec<GapView>,
    pub not_offered: usize,
    pub skipped: usize,
    pub existing: usize,
    pub not_done: usize,
    /// Only when the job looked for covers of games without one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub covers: Option<CoversView>,
}

fn blame(list: &mut Vec<GapView>, sources: &[String]) {
    match list.iter_mut().find(|g| g.sources == sources) {
        Some(g) => g.count += 1,
        None => list.push(GapView {
            sources: sources.to_vec(),
            count: 1,
        }),
    }
}

impl JobTotalsView {
    /// Counts `item`, which ended as `status`.
    pub fn add(&mut self, item: &PlanItem, status: &ItemStatus) {
        // Another ROM of the job may have written the file both share.
        let has_one = matches!(
            status,
            ItemStatus::Filled { .. } | ItemStatus::SkippedExists
        );
        if item.media == Media::Cover && !item.replaces_existing {
            let covers = self.covers.get_or_insert_with(CoversView::default);
            covers.games += 1;
            covers.filled += usize::from(has_one);
        }
        match status {
            ItemStatus::Filled { source, .. } => {
                self.filled += 1;
                if !self.from.contains(source) {
                    self.from.push(source.clone());
                }
            }
            ItemStatus::Replaced { .. } => self.replaced += 1,
            ItemStatus::NotSearched {
                sources,
                answered: false,
            } => blame(&mut self.not_searched, sources),
            ItemStatus::NotSearched { sources, .. } => blame(&mut self.not_searched_in, sources),
            ItemStatus::SkippedReview => self.review += 1,
            ItemStatus::NoArt { with_key } => {
                self.no_art += 1;
                if !with_key.is_empty() {
                    blame(&mut self.with_key, with_key);
                }
            }
            ItemStatus::Failed {
                kind: ItemErrorKind::NoArt,
                ..
            } => self.no_art += 1,
            ItemStatus::Failed { .. } => self.failed += 1,
            ItemStatus::NotOffered => self.not_offered += 1,
            ItemStatus::Skipped => self.skipped += 1,
            ItemStatus::SkippedExists => self.existing += 1,
            ItemStatus::NotAttempted => self.not_done += 1,
        }
    }
}

/// The current job, as the webview sees it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct JobView {
    pub id: u64,
    /// The library generation the job belongs to.
    pub generation: u64,
    pub state: JobState,
    pub progress: Option<JobProgressView>,
    pub paused: Option<PauseView>,
    pub plan: Option<PlanSummaryView>,
    /// Review decisions recorded so far.
    pub decided: usize,
    /// Review items decided as skip: decided, but not written.
    pub skipped: usize,
    /// Images accepted in a review after the job ran, not written yet.
    pub ready: usize,
    /// The journal of each part that wrote (one per location).
    pub journals: Vec<String>,
    /// The job's parts, one per location, in order.
    pub locations: Vec<JobLocationView>,
    /// Locations the job wrote art to (the webview refreshes them when
    /// the job ends and its library was reopened meanwhile).
    pub locations_written: Vec<String>,
    pub result: Option<JobTotalsView>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CandidateView {
    /// 0 = the chosen image, `n` = alternative `n - 1` (see `Decision::Pick`).
    pub index: u32,
    pub source: String,
    pub name: String,
    pub regions: Vec<Region>,
    pub kind: MatchKind,
    pub score: u8,
    pub confidence: f32,
    /// Community votes (SteamGridDB), when the source has them.
    pub votes: Option<Votes>,
    /// Where in the source it came from (ids, never a credential).
    pub origin: Option<String>,
    /// Why it was chosen: only on the chosen image (index 0) of a plan
    /// item; `None` for alternatives and search results.
    pub reason: Option<PickReason>,
    /// The source has a small preview (`entry_candidate_art` with
    /// `thumb`); left out when false, like every gallery field below.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_thumb: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// `[width, height]` the source reports.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<(u32, u32)>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub animated: bool,
    /// The uploader's display name (SteamGridDB).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// SteamGridDB asset id (the gallery's «Elegida», tanda B).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_id: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ActionKind {
    Auto,
    Review,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NoneKind {
    NoCandidates,
    BelowThreshold,
    SourceError,
    OnlyWithKey,
    NotSearched,
    NotOffered,
    NoTarget,
    Skipped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutcomeKind {
    Filled,
    Replaced,
    SkippedExists,
    SkippedReview,
    Skipped,
    NoArt,
    NotSearched,
    NotOffered,
    NotAttempted,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ItemOutcomeView {
    pub status: OutcomeKind,
    pub error: Option<ItemErrorKind>,
    pub message: Option<String>,
}

impl ItemOutcomeView {
    pub fn of(status: &ItemStatus) -> ItemOutcomeView {
        let simple = |status| ItemOutcomeView {
            status,
            error: None,
            message: None,
        };
        match status {
            ItemStatus::Filled { .. } => simple(OutcomeKind::Filled),
            ItemStatus::Replaced { .. } => simple(OutcomeKind::Replaced),
            ItemStatus::SkippedExists => simple(OutcomeKind::SkippedExists),
            ItemStatus::SkippedReview => simple(OutcomeKind::SkippedReview),
            ItemStatus::Skipped => simple(OutcomeKind::Skipped),
            ItemStatus::NoArt { .. } => simple(OutcomeKind::NoArt),
            ItemStatus::NotSearched { .. } => simple(OutcomeKind::NotSearched),
            ItemStatus::NotOffered => simple(OutcomeKind::NotOffered),
            ItemStatus::NotAttempted => simple(OutcomeKind::NotAttempted),
            ItemStatus::Failed { kind, message } => ItemOutcomeView {
                status: OutcomeKind::Failed,
                error: Some(*kind),
                message: Some(message.clone()),
            },
        }
    }
}

/// One plan item: one ROM and one media.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct JobItemView {
    /// Index in the plan (what decisions and candidate art name).
    pub index: u32,
    /// The library entry, when it is still in the open session.
    pub entry_id: Option<u32>,
    pub folder: String,
    /// The ROM file name without extension.
    pub name: String,
    pub media: Media,
    pub action: ActionKind,
    pub confidence: Option<f32>,
    pub note: Option<PlanNote>,
    pub none_reason: Option<NoneKind>,
    pub candidates: Vec<CandidateView>,
    pub replaces_existing: bool,
    pub decision: Option<Decision>,
    pub outcome: Option<ItemOutcomeView>,
}

/// The chosen image then the alternatives (empty for `none`).
pub fn candidates_of(item: &PlanItem) -> Vec<&Candidate> {
    match &item.action {
        PlanAction::Auto {
            chosen,
            alternatives,
            ..
        }
        | PlanAction::Review {
            chosen,
            alternatives,
            ..
        } => std::iter::once(chosen).chain(alternatives.iter()).collect(),
        PlanAction::None { .. } => Vec::new(),
    }
}

/// Candidate `c` listed at `index`; `reason` only for the chosen image
/// (index 0) of a plan item.
pub fn candidate_view(index: usize, c: &Candidate, reason: Option<PickReason>) -> CandidateView {
    CandidateView {
        index: u32::try_from(index).unwrap_or(u32::MAX),
        source: c.source.clone(),
        name: c.name.clone(),
        regions: c.regions.clone(),
        kind: c.kind,
        score: c.score,
        confidence: confidence(c),
        votes: c.votes,
        origin: c.origin.clone(),
        reason,
        has_thumb: c.thumb_url.is_some(),
        style: c.style.clone(),
        size: c.size,
        animated: c.animated,
        author: c.author.clone(),
        language: c.language.clone(),
        asset_id: c.asset_id,
    }
}

pub fn candidate_views(item: &PlanItem) -> Vec<CandidateView> {
    candidates_of(item)
        .into_iter()
        .enumerate()
        .map(|(i, c)| candidate_view(i, c, if i == 0 { item.reason.clone() } else { None }))
        .collect()
}

impl JobItemView {
    pub fn new(
        index: usize,
        item: &PlanItem,
        entry_id: Option<u32>,
        decision: Option<Decision>,
        outcome: Option<&ItemStatus>,
    ) -> JobItemView {
        let (action, confidence, none_reason) = match &item.action {
            PlanAction::Auto { confidence, .. } => (ActionKind::Auto, Some(*confidence), None),
            PlanAction::Review { confidence, .. } => (ActionKind::Review, Some(*confidence), None),
            PlanAction::None { reason } => (
                ActionKind::None,
                None,
                Some(match reason {
                    NoneReason::NoCandidates => NoneKind::NoCandidates,
                    NoneReason::BelowThreshold { .. } => NoneKind::BelowThreshold,
                    NoneReason::SourceError { .. } => NoneKind::SourceError,
                    NoneReason::OnlyWithKey { .. } => NoneKind::OnlyWithKey,
                    NoneReason::NotSearched { .. } => NoneKind::NotSearched,
                    NoneReason::NotOffered => NoneKind::NotOffered,
                    NoneReason::NoTarget => NoneKind::NoTarget,
                    NoneReason::Skipped => NoneKind::Skipped,
                }),
            ),
        };
        JobItemView {
            index: index as u32,
            entry_id,
            folder: item.folder.clone(),
            name: item.stem.clone(),
            media: item.media,
            action,
            confidence,
            note: item.note,
            none_reason,
            candidates: candidate_views(item),
            replaces_existing: item.replaces_existing,
            decision,
            outcome: outcome.map(ItemOutcomeView::of),
        }
    }
}

/// Which items `fill_job_items` returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ItemFilter {
    All,
    Auto,
    Review,
    Failed,
}

/// One review decision from the webview: `{ "index": 3, "choice": "pick", "candidate": 1 }`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct DecisionIn {
    pub index: u32,
    #[serde(flatten)]
    pub decision: Decision,
}

/// Payload of `fill-job-progress`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct JobProgressEvent {
    pub job: u64,
    pub phase: Phase,
    pub done: usize,
    pub total: usize,
    pub label: String,
    /// See [`JobProgressView::asking`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asking: Option<String>,
    /// What everything that is over came to, exact in every event.
    pub tally: Tally,
    /// What each game or image that ended since the last event came to: at
    /// most the last 32.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub landed: Vec<Ending>,
    /// The sources in trouble so far.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub troubles: Vec<SourceTrouble>,
}

/// Payload of `library-entries-updated`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EntriesUpdatedEvent {
    pub generation: u64,
    pub entries: Vec<EntryArtUpdate>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UndoView {
    pub job: String,
    pub removed: usize,
    pub restored: usize,
    /// Files the user changed after the job: left as they are.
    pub kept: usize,
    pub entries: Vec<EntryArtUpdate>,
}

impl UndoView {
    pub fn new(r: &UndoReport, entries: Vec<EntryArtUpdate>) -> UndoView {
        UndoView {
            job: r.job.clone(),
            removed: r.removed.len(),
            // A move of pictures makes the folders it emptied again.
            restored: r.restored.iter().filter(|p| !p.is_dir()).count(),
            kept: r.skipped_modified.len() + r.skipped_occupied.len(),
            entries,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct JobHistoryView {
    pub job: String,
    pub root: String,
    pub created_at: String,
    pub entries: usize,
    pub complete: bool,
    pub undone: bool,
    /// What the job did: fill art or organise a pile.
    pub kind: JobKind,
    /// False for a journal this build cannot undo (a newer Coverly's).
    pub undoable: bool,
    /// The game folder an Extras job wrote in (its root is the library,
    /// part D P-1); absent for every other kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
    /// The job group (one fill across locations writes one journal per
    /// location under one group, library A.2 D55).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The library location the journal wrote to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<HistoryLocationView>,
    /// Games moved between two locations of the library (storage spec).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved: Option<MovedHistoryView>,
    /// What a job of «Liberar espacio» set aside (storage spec S28).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reclaimed: Option<usize>,
    /// Games copied to a device (devices spec §11.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<DeviceHistoryView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeviceHistoryView {
    /// Its name when they were copied.
    pub nickname: String,
    pub task: crate::device_copy::Task,
    /// The device that has that card now; `None` for a forgotten one.
    pub id: Option<String>,
    /// The ones that were copied, removed or changed; of an undo that
    /// stopped, undone.
    pub games: usize,
    /// 0: its list cannot be read, and it cannot go on.
    pub of: usize,
    /// It is an undo of a copy that stopped before its end.
    pub undoing: bool,
    /// It is of pictures alone, and they are what is counted.
    pub pictures: bool,
    /// The card did not keep what was written on it.
    pub not_kept: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MovedHistoryView {
    /// The names of the locations; empty for one that was removed.
    pub from: String,
    pub to: String,
    pub games: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HistoryLocationView {
    pub id: String,
    pub label: String,
}

impl From<JobSummary> for JobHistoryView {
    fn from(s: JobSummary) -> Self {
        JobHistoryView {
            game: None,
            moved: None,
            reclaimed: None,
            device: None,
            group: s.group.clone(),
            location: s.location.as_ref().map(|l| HistoryLocationView {
                id: l.root_id.clone(),
                label: String::new(),
            }),
            job: s.job,
            root: s.root.display().to_string(),
            created_at: s.created_at,
            entries: s.entries,
            complete: s.complete,
            undone: s.undone,
            kind: s.kind,
            undoable: s.undoable,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Csv,
    Json,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dedupe_job_reaches_the_history_as_kind_dedupe() {
        let view = JobHistoryView::from(JobSummary {
            extra_roots: Vec::new(),
            job: "20261025T100000Z-0000-0000".into(),
            root: "/lib".into(),
            created_at: "2026-10-25T10:00:00Z".into(),
            entries: 2,
            complete: true,
            undone: false,
            kind: JobKind::Dedupe,
            source_root: None,
            disks: None,
            aside: Vec::new(),
            left: Vec::new(),
            trace: Default::default(),
            settled: false,
            undoable: true,
            group: None,
            location: None,
            device: None,
        });
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!(json["kind"], "dedupe");
    }
}
