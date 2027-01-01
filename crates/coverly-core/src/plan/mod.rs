//! The plan (spec §7 step 6): one item per ROM and media, decided before
//! anything is written. `auto` when the chosen candidate's confidence
//! reaches the auto threshold, `review` between the thresholds, `none`
//! otherwise. Shown as the dry run; applied by `jobs::apply_plan`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::art::{target_path, OldFiles};
use crate::fill::search::{Gap, SearchFacts};
use crate::gather::{Gathered, CATALOGUES_ID};
use crate::identify::IdMethod;
use crate::matching::{
    default_region_order, explain, is_unreleased_variant, language_rank, strategy_for, PickReason,
    RankContext, RegionPref, StrategyKind,
};
use crate::profiles::{Media, Profile};
use crate::progress::{Ending, PauseKind, Tally};
use crate::sources::{Candidate, MatchKind, SourceTrouble};
use crate::systems::SystemDb;

/// Plan settings (spec §9 defaults).
#[derive(Clone, Debug)]
pub struct PlanOptions {
    pub strategy: StrategyKind,
    /// Region order for the region-aware strategies.
    pub regions: Vec<RegionPref>,
    /// Source ids in priority order.
    pub sources: Vec<String>,
    /// Confidence at or above which an item is `auto`.
    pub auto_threshold: f32,
    /// Confidence at or above which an item is `review` (below: `none`).
    pub review_threshold: f32,
    /// How many runner-up candidates each item keeps.
    pub max_alternatives: usize,
    /// Preferred languages (D28), two-letter lowercase codes; empty = no
    /// preference.
    pub languages: Vec<String>,
}

impl Default for PlanOptions {
    fn default() -> Self {
        Self {
            strategy: StrategyKind::RomRegion,
            regions: default_region_order(),
            sources: vec!["libretro".to_string()],
            auto_threshold: 0.90,
            review_threshold: 0.65,
            max_alternatives: 4,
            languages: Vec::new(),
        }
    }
}

/// D28: among the leading candidates the strategy ranks equal, the one
/// carrying the earliest preferred language comes first. "Equal" means the
/// same value for every key a strategy orders by: kind, score, regions,
/// source, votes, consensus and release-vs-variant (`rank_with`). Only the
/// name/url tail may differ. Stable, so ties keep the strategy order.
fn prefer_languages(order: &mut [usize], cands: &[Candidate], langs: &[String]) {
    if langs.is_empty() || order.len() < 2 {
        return;
    }
    let Some(top) = order.first().and_then(|&i| cands.get(i)) else {
        return;
    };
    let tied = order
        .iter()
        .take_while(|&&i| {
            cands.get(i).is_some_and(|c| {
                c.kind == top.kind
                    && c.score == top.score
                    && c.regions == top.regions
                    && c.source == top.source
                    && c.votes == top.votes
                    && c.consensus == top.consensus
                    && is_unreleased_variant(&c.name) == is_unreleased_variant(&top.name)
            })
        })
        .count();
    let rank = |i: usize| {
        cands
            .get(i)
            .map_or(langs.len(), |c| language_rank(c, langs))
    };
    order[..tied].sort_by_key(|&i| rank(i));
}

/// Why an item gets no art.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "reason", rename_all = "kebab-case")]
pub enum NoneReason {
    /// No source offered a candidate.
    NoCandidates,
    /// Those who answered have none; `sources` need a key to be asked.
    OnlyWithKey { sources: Vec<String> },
    /// `sources` offer this kind of image and gave no answer. `answered`:
    /// another source did, and has none.
    NotSearched {
        sources: Vec<String>,
        answered: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    /// No source that is on offers this kind of image.
    NotOffered,
    /// The best candidate is below the review threshold.
    BelowThreshold { best: f32 },
    /// A source failed and nothing else was found.
    SourceError { message: String },
    /// The profile cannot store this media for this ROM.
    NoTarget,
    /// The user skipped it in the review queue.
    Skipped,
}

/// What the user decided for one item in the review queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "choice", rename_all = "kebab-case")]
pub enum Decision {
    /// Write the chosen image (falling back to the alternatives).
    Accept,
    /// Write this image only: 0 is the chosen one, `n` is `alternatives[n - 1]`.
    Pick { candidate: usize },
    /// Write nothing.
    Skip,
}

/// Why an item needs a look although its match may be strong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlanNote {
    /// The best image is a beta, prototype, demo, hack or unlicensed
    /// variant while the ROM is not (M2-11, D22): never written as `auto`.
    UnreleasedVariant,
}

/// What the plan does for one ROM and media.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum PlanAction {
    /// Written without asking.
    Auto {
        chosen: Candidate,
        confidence: f32,
        alternatives: Vec<Candidate>,
    },
    /// Written only after a review (or by `--apply` without `--auto-only`).
    Review {
        chosen: Candidate,
        confidence: f32,
        alternatives: Vec<Candidate>,
    },
    /// Nothing is written.
    None {
        #[serde(flatten)]
        reason: NoneReason,
    },
}

/// One ROM and media of the plan.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlanItem {
    pub system_id: String,
    /// The system folder name as on disk.
    pub folder: String,
    /// The ROM path relative to the system folder.
    pub rel_path: PathBuf,
    pub stem: String,
    pub media: Media,
    /// Where the art goes; empty for [`NoneReason::NoTarget`].
    pub target: PathBuf,
    pub identity_method: IdMethod,
    pub canonical: Option<String>,
    /// Whether a file already exists at `target` (exact spelling), or in an
    /// older place.
    pub replaces_existing: bool,
    /// Why this item is in review although its confidence may be high.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<PlanNote>,
    /// Why the chosen image won (D9/D33); `None` when nothing is chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<PickReason>,
    /// The system folder (where a gamelist lives).
    #[serde(skip)]
    pub system_dir: PathBuf,
    /// Pictures of an earlier version, in places the frontend does not
    /// read: the new one replaces them too.
    #[serde(skip)]
    pub old_files: Vec<PathBuf>,
    #[serde(flatten)]
    pub action: PlanAction,
}

/// Item counts per action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub auto: usize,
    pub review: usize,
    pub none: usize,
    /// Those of `none` that were not searched ([`NoneReason::NotSearched`]).
    pub not_searched: usize,
}

impl Counts {
    fn add(&mut self, action: &PlanAction) {
        match action {
            PlanAction::Auto { .. } => self.auto += 1,
            PlanAction::Review { .. } => self.review += 1,
            PlanAction::None { reason } => {
                self.none += 1;
                if matches!(reason, NoneReason::NotSearched { .. }) {
                    self.not_searched += 1;
                }
            }
        }
    }
}

/// A fill plan: the dry run, and the input of `jobs::apply_plan`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Plan {
    pub root: PathBuf,
    pub profile_id: String,
    /// RFC 3339 UTC.
    pub created_at: String,
    pub strategy: StrategyKind,
    pub items: Vec<PlanItem>,
    pub totals: Counts,
    /// Counts per system folder.
    pub per_system: BTreeMap<String, Counts>,
    pub warnings: Vec<String>,
    /// Why gathering paused, when it did (the plan is partial).
    pub paused: Option<String>,
    /// The kind of `paused`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pause_kind: Option<PauseKind>,
    /// The sources that refused the gather (from [`Gathered::troubles`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub troubles: Vec<SourceTrouble>,
    /// The sources that answered the gather (from [`Gathered::answered`]).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub answered: BTreeSet<String>,
    /// What could be looked for and what was answered.
    #[serde(skip)]
    pub search: SearchFacts,
    /// The library of the fill: apply reads the kept art some items pin
    /// (`library:` URLs, tanda 3.3 §12.2) from its store, and notes there
    /// where each image it writes came from.
    #[serde(skip)]
    pub library_dir: Option<PathBuf>,
}

impl Plan {
    /// A plan of one item (the drawer's manual pick).
    pub fn single(root: &Path, profile: &Profile, item: PlanItem) -> Plan {
        let mut plan = Plan {
            root: root.to_path_buf(),
            profile_id: profile.id.clone(),
            created_at: crate::time::rfc3339_utc(std::time::SystemTime::now()),
            strategy: StrategyKind::Priority,
            items: vec![item],
            totals: Counts::default(),
            per_system: BTreeMap::new(),
            warnings: Vec::new(),
            paused: None,
            pause_kind: None,
            troubles: Vec::new(),
            answered: BTreeSet::new(),
            search: SearchFacts::default(),
            library_dir: None,
        };
        plan.recount();
        plan
    }

    /// A plan with only `indices` (in that order; out-of-range ones are
    /// skipped) and recomputed counts: what a resumed job still has to do.
    pub fn subset(&self, indices: &[usize]) -> Plan {
        let mut plan = Plan {
            items: indices
                .iter()
                .filter_map(|&n| self.items.get(n).cloned())
                .collect(),
            ..self.clone()
        };
        plan.recount();
        plan
    }

    /// Applies review decisions: an accepted or picked item becomes `auto`
    /// (with the confidence of its image), a skipped one `none`
    /// ([`NoneReason::Skipped`]). Unknown indices, `none` items and picks
    /// past the last alternative are ignored.
    pub fn decide(&mut self, decisions: &BTreeMap<usize, Decision>) {
        for (&n, decision) in decisions {
            let Some(item) = self.items.get_mut(n) else {
                continue;
            };
            let (chosen, alternatives) = match &item.action {
                PlanAction::Auto {
                    chosen,
                    alternatives,
                    ..
                }
                | PlanAction::Review {
                    chosen,
                    alternatives,
                    ..
                } => (chosen.clone(), alternatives.clone()),
                PlanAction::None { .. } => continue,
            };
            let reason = match *decision {
                Decision::Accept => item.reason.clone(),
                Decision::Pick { .. } => Some(PickReason::User),
                Decision::Skip => None,
            };
            item.action = match *decision {
                Decision::Accept => PlanAction::Auto {
                    confidence: confidence(&chosen),
                    chosen,
                    alternatives,
                },
                Decision::Pick { candidate } => {
                    let Some(c) = std::iter::once(&chosen)
                        .chain(alternatives.iter())
                        .nth(candidate)
                    else {
                        continue;
                    };
                    PlanAction::Auto {
                        confidence: confidence(c),
                        chosen: c.clone(),
                        alternatives: Vec::new(),
                    }
                }
                Decision::Skip => PlanAction::None {
                    reason: NoneReason::Skipped,
                },
            };
            item.note = None;
            item.reason = reason;
        }
        self.recount();
    }

    /// What each game came to, in order (the images of one game are
    /// together).
    pub fn endings(&self) -> impl Iterator<Item = Ending> + '_ {
        let same = |a: &PlanItem, b: &PlanItem| {
            a.rel_path == b.rel_path && a.system_dir == b.system_dir && a.folder == b.folder
        };
        self.items.chunk_by(same).map(|game| {
            let some = |f: fn(&PlanAction) -> bool| game.iter().any(|i| f(&i.action));
            let found = some(|a| !matches!(a, PlanAction::None { .. }));
            let missed = some(|a| {
                let PlanAction::None { reason } = a else {
                    return false;
                };
                matches!(reason, NoneReason::NotSearched { .. })
            });
            match (found, missed) {
                (true, false) => Ending::Found,
                (true, true) => Ending::FoundPartly,
                (false, true) => Ending::NotSearched,
                (false, false) => Ending::Nothing,
            }
        })
    }

    /// The counts of [`Plan::endings`].
    pub fn tally(&self) -> Tally {
        let mut t = Tally::default();
        self.endings().for_each(|e| t.count(e));
        t
    }

    /// Says why each item without an image has none, now that
    /// [`Plan::search`] and the troubles are known. `unanswered` is
    /// [`Gathered::unanswered`]; `off` are the sources that could not run.
    pub fn explain_gaps(
        &mut self,
        unanswered: &BTreeMap<(PathBuf, Media), BTreeSet<String>>,
        off: &BTreeSet<String>,
    ) {
        for item in &mut self.items {
            let PlanAction::None { reason } = &mut item.action else {
                continue;
            };
            let message = match reason {
                NoneReason::SourceError { message } => Some(message.clone()),
                NoneReason::NoCandidates | NoneReason::BelowThreshold { .. } => None,
                _ => continue,
            };
            let rom = item.system_dir.join(&item.rel_path);
            let mut silent = off.clone();
            silent.extend(
                unanswered
                    .get(&(rom, item.media))
                    .into_iter()
                    .flatten()
                    .cloned(),
            );
            match self
                .search
                .gap(&item.system_id, item.media, &silent, &self.troubles)
            {
                Gap::NotOffered => *reason = NoneReason::NotOffered,
                Gap::NotSearched { sources, answered } => {
                    self.search.unnamed |= sources.iter().any(|s| s == CATALOGUES_ID);
                    *reason = NoneReason::NotSearched {
                        sources,
                        answered,
                        message,
                    }
                }
                Gap::NoArt { with_key } if !with_key.is_empty() => {
                    *reason = NoneReason::OnlyWithKey { sources: with_key }
                }
                Gap::NoArt { .. } => {}
            }
        }
        self.recount();
    }

    /// Replaces the action of every item the user pinned an image for
    /// (art slots spec §6.4) by that image, sure and alone: a fill never
    /// replaces a pinned choice. `pinned` gets the ROM's absolute path and
    /// the item's media.
    pub fn apply_pins(&mut self, pinned: impl Fn(&Path, Media) -> Option<Candidate>) {
        let mut any = false;
        for item in &mut self.items {
            if item.target.as_os_str().is_empty() {
                continue;
            }
            let rom = item.system_dir.join(&item.rel_path);
            if let Some(chosen) = pinned(&rom, item.media) {
                item.action = PlanAction::Auto {
                    chosen,
                    confidence: 1.0,
                    alternatives: Vec::new(),
                };
                item.note = None;
                item.reason = Some(PickReason::User);
                any = true;
            }
        }
        if any {
            self.recount();
        }
    }

    fn recount(&mut self) {
        let mut totals = Counts::default();
        let mut per_system = BTreeMap::<String, Counts>::new();
        for item in &self.items {
            totals.add(&item.action);
            per_system
                .entry(item.folder.clone())
                .or_default()
                .add(&item.action);
        }
        self.totals = totals;
        self.per_system = per_system;
    }
}

/// How sure the plan is of a candidate: 1.0 for a canonical or exact file
/// name match, 0.95 for the same title, and the fuzzy score / 100 (capped
/// at 0.94, so a fuzzy match is never as sure as a title match).
pub fn confidence(c: &Candidate) -> f32 {
    match c.kind {
        MatchKind::Canonical | MatchKind::NameExact => 1.0,
        MatchKind::TitleExact => 0.95,
        MatchKind::Fuzzy => f32::from(c.score.min(94)) / 100.0,
    }
}

/// Builds the plan for `gathered`: ranks each media's candidates with the
/// strategy, picks the best and classifies it by the thresholds. Items of
/// a system missing from `systems` are skipped. Reads the disk only to set
/// [`PlanItem::replaces_existing`].
pub fn build_plan(
    root: &Path,
    profile: &Profile,
    systems: &SystemDb,
    gathered: &Gathered,
    opts: &PlanOptions,
) -> Plan {
    let strategy = strategy_for(opts.strategy);
    let mut old_places = OldFiles::new(root);
    let mut items = Vec::new();
    let mut totals = Counts::default();
    let mut per_system = BTreeMap::<String, Counts>::new();
    for g in &gathered.items {
        let t = &g.target;
        let Some(system) = systems.get(&t.system_id) else {
            continue;
        };
        // Systems batch 3 D21: the icon inside the game first where the
        // system asks for it (plan P-5).
        let sources = crate::fill::source_order(&opts.sources, system);
        for &media in &t.media {
            let target = target_path(
                root,
                profile,
                &t.system_dir,
                system,
                &t.rel_dir,
                &t.stem,
                media,
            );
            let cands = g.candidates.get(&media).map(Vec::as_slice).unwrap_or(&[]);
            let (action, note, reason) = match &target {
                None => (
                    PlanAction::None {
                        reason: NoneReason::NoTarget,
                    },
                    None,
                    None,
                ),
                Some(_) if cands.is_empty() => (
                    match g.errors.get(&media) {
                        Some(message) => PlanAction::None {
                            reason: NoneReason::SourceError {
                                message: message.clone(),
                            },
                        },
                        None => PlanAction::None {
                            reason: NoneReason::NoCandidates,
                        },
                    },
                    None,
                    None,
                ),
                Some(_) => {
                    let ctx = RankContext {
                        rom_regions: &g.identity.parsed.regions,
                        regions: &opts.regions,
                        sources: &sources,
                        embedded_first: system.embedded_first
                            && sources.iter().any(|s| s == crate::sources::embedded::ID),
                    };
                    let mut order = strategy.rank(&ctx, cands);
                    prefer_languages(&mut order, cands, &opts.languages);
                    choose(cands, &order, opts, &t.stem, &ctx)
                }
            };
            totals.add(&action);
            per_system.entry(t.folder.clone()).or_default().add(&action);
            let rel_path = t
                .path
                .strip_prefix(&t.system_dir)
                .map(Path::to_path_buf)
                .unwrap_or_else(|_| t.path.clone());
            let old_files =
                old_places.of(profile, &t.system_dir, system, &t.rel_dir, &t.stem, media);
            items.push(PlanItem {
                system_id: t.system_id.clone(),
                folder: t.folder.clone(),
                rel_path,
                stem: t.stem.clone(),
                media,
                replaces_existing: !old_files.is_empty()
                    || target.as_deref().is_some_and(Path::exists),
                note,
                reason,
                target: target.unwrap_or_default(),
                identity_method: g.identity.method,
                canonical: g.identity.canonical.clone(),
                system_dir: t.system_dir.clone(),
                old_files,
                action,
            });
        }
    }
    Plan {
        root: root.to_path_buf(),
        profile_id: profile.id.clone(),
        created_at: crate::time::rfc3339_utc(std::time::SystemTime::now()),
        strategy: opts.strategy,
        items,
        totals,
        per_system,
        warnings: gathered.warnings.clone(),
        paused: gathered.paused.clone(),
        pause_kind: gathered.pause_kind,
        troubles: gathered.troubles.clone(),
        answered: gathered.answered.clone(),
        search: SearchFacts::default(),
        library_dir: None,
    }
}

/// Whether `c` is a non-retail variant matched only by title or fuzzily
/// for a ROM that is not itself such a variant (M2-11).
fn variant_needs_review(c: &Candidate, rom_stem: &str) -> bool {
    is_unreleased_variant(&c.name)
        && !matches!(c.kind, MatchKind::Canonical | MatchKind::NameExact)
        && !is_unreleased_variant(rom_stem)
}

/// Picks the first of `order` (falling back to the first candidate if the
/// strategy returned nothing) and classifies it by the thresholds. A
/// non-retail first pick is replaced by the first retail candidate that
/// reaches the review threshold, and is never `auto` (D22).
fn choose(
    cands: &[Candidate],
    order: &[usize],
    opts: &PlanOptions,
    rom_stem: &str,
    ctx: &RankContext,
) -> (PlanAction, Option<PlanNote>, Option<PickReason>) {
    let mut order: Vec<usize> = order.iter().copied().filter(|&i| i < cands.len()).collect();
    if order.is_empty() {
        order = (0..cands.len()).collect();
    }
    let mut note = None;
    if variant_needs_review(&cands[order[0]], rom_stem) {
        note = Some(PlanNote::UnreleasedVariant);
        if let Some(pos) = order.iter().position(|&i| {
            !is_unreleased_variant(&cands[i].name) && confidence(&cands[i]) >= opts.review_threshold
        }) {
            let release = order.remove(pos);
            order.insert(0, release);
        }
    }
    // A fill never picks an animated image on its own (art slots D12):
    // they follow every static one, and one left first is never auto.
    order.sort_by_key(|&i| cands[i].animated);
    let reason = explain(
        opts.strategy,
        ctx,
        &cands[order[0]],
        order.get(1).map(|&i| &cands[i]),
        &opts.languages,
    );
    let chosen = cands[order[0]].clone();
    let alternatives: Vec<Candidate> = order[1..]
        .iter()
        .take(opts.max_alternatives)
        .map(|&i| cands[i].clone())
        .collect();
    let c = confidence(&chosen);
    if c >= opts.auto_threshold && note.is_none() && !chosen.animated {
        (
            PlanAction::Auto {
                chosen,
                confidence: c,
                alternatives,
            },
            None,
            Some(reason),
        )
    } else if c >= opts.review_threshold {
        (
            PlanAction::Review {
                chosen,
                confidence: c,
                alternatives,
            },
            note,
            Some(reason),
        )
    } else {
        (
            PlanAction::None {
                reason: NoneReason::BelowThreshold { best: c },
            },
            None,
            None,
        )
    }
}
