//! Phase two of a fill (spec §7 steps 8–9, §10): apply a plan. Downloads go
//! through a content-addressed art store in the cache dir (re-applying,
//! e.g. after undo or with another profile, does not download again), are
//! re-encoded for the profile slot and written through the safe writer.
//! One failing item never stops the job; a rate limit, going offline or a
//! timeout, a full or read-only volume, or a cancel stop it cleanly with
//! the journal kept, so `undo` and a re-run both work.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::cache::Cache;
use crate::csv_util::{media_name, write_row};
use crate::gamelist::{merge_into, rel_slash, GameArt, GAMELIST_FILE};
use crate::image::{process_image, Fit, ImageError, ImageLimits, OutputSpec};
use crate::library::art_origins::ArtOrigin;
use crate::plan::{NoneReason, Plan, PlanAction, PlanItem};
use crate::profiles::{ImageFormat, Media, Profile};
use crate::progress::{Ending, PauseKind, Phase, ProgressEvent, ProgressSink};
use crate::sources::{ArtSource, Candidate, FetchHint, SourceError};
use crate::write::{sha1_hex, OverwritePolicy, RemoveOutcome, WriteError, WriteOutcome, Writer};

/// Content-addressed downloads: `<cache dir>/art/<sha1[0..2]>/<sha1>`, with
/// the URL → SHA-1 map in the cache database.
pub struct ArtStore<'a> {
    dir: PathBuf,
    cache: &'a Cache,
}

/// Makes temp file names unique between threads of this process.
static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn is_sha1_hex(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

impl<'a> ArtStore<'a> {
    pub fn new(cache_dir: &Path, cache: &'a Cache) -> ArtStore<'a> {
        ArtStore {
            dir: cache_dir.join("art"),
            cache,
        }
    }

    fn path_for(&self, sha1: &str) -> PathBuf {
        self.dir.join(&sha1[..2]).join(sha1)
    }

    /// The stored bytes of `url`, only when they still match their SHA-1.
    pub fn get(&self, url: &str) -> Option<Vec<u8>> {
        let (sha1, _) = self.cache.art_file(url).ok()??;
        let sha1 = sha1.to_ascii_lowercase();
        if !is_sha1_hex(&sha1) {
            return None;
        }
        let bytes = fs::read(self.path_for(&sha1)).ok()?;
        (sha1_hex(&bytes).eq_ignore_ascii_case(&sha1)).then_some(bytes)
    }

    /// Stores `bytes` as the content of `url` (temp file + rename).
    pub fn put(&self, url: &str, bytes: &[u8]) -> io::Result<()> {
        let sha1 = sha1_hex(bytes).to_ascii_lowercase();
        let path = self.path_for(&sha1);
        let intact = fs::read(&path).is_ok_and(|b| sha1_hex(&b).eq_ignore_ascii_case(&sha1));
        if !intact {
            let dir = path.parent().expect("art store path has a parent");
            fs::create_dir_all(dir)?;
            let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let tmp = dir.join(format!(".{sha1}.{}.{n}.tmp", std::process::id()));
            if let Err(e) = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, &path)) {
                let _ = fs::remove_file(&tmp);
                return Err(e);
            }
        }
        self.cache
            .put_art_file(url, &sha1, bytes.len() as u64)
            .map_err(io::Error::other)
    }
}

/// Apply settings (spec §9 defaults).
#[derive(Clone, Debug)]
pub struct ApplyOptions {
    pub overwrite: OverwritePolicy,
    /// Whether `review` items are written too (spec §7.7; `--auto-only` turns it off).
    pub include_review: bool,
    /// Worker threads, clamped to 1–6.
    pub concurrency: usize,
    pub image_limits: ImageLimits,
    pub fit: Fit,
    /// The fit of background slots (contain or a 16:9 crop); logos and
    /// icons are always contained whatever `fit` says (D7).
    pub background_fit: Fit,
    pub jpeg_quality: u8,
    /// How many alternatives are tried after the chosen candidate fails.
    pub max_alternatives: usize,
    /// Continue this paused job's journal instead of starting a new one (D21).
    pub resume_job: Option<String>,
    /// A one-shot manual apply (the drawer's "Change…"): when nothing was
    /// written, its journal is dropped instead of finished (and
    /// `report.job_id` is `None`), so a failed or paused change is never
    /// undone in place of a real job nor pushes one out of the history.
    /// Ignored when resuming. Fill jobs keep the journal to resume into.
    pub discard_empty: bool,
    /// Journals kept after the job (spec §9 undo history depth).
    pub keep_jobs: usize,
    /// Days organise journals are kept beyond `keep_jobs`
    /// (`settings.organize.keep_organize_journals_days`).
    pub keep_organize_days: u32,
    /// Trim the downloaded-art store to this size after the job.
    pub cache_max_bytes: Option<u64>,
    /// Delete AppleDouble junk in the folders the job wrote to.
    pub clean_apple_double: bool,
    /// The job group and library location a new journal is tagged with
    /// (library A.2 D45); ignored when resuming (the header stays).
    pub tag: crate::write::JournalTag,
    /// Set by the app when the location's drive left (A.2 D56): the job
    /// pauses as `Volume` before the next item, without waiting for a
    /// failed write.
    pub volume_lost: Option<std::sync::Arc<AtomicBool>>,
}

impl Default for ApplyOptions {
    fn default() -> Self {
        ApplyOptions {
            overwrite: OverwritePolicy::Never,
            include_review: true,
            concurrency: 4,
            image_limits: ImageLimits::default(),
            fit: Fit::Contain,
            background_fit: Fit::Contain,
            jpeg_quality: 90,
            max_alternatives: 2,
            resume_job: None,
            discard_empty: false,
            keep_jobs: crate::fill::KEEP_JOBS,
            keep_organize_days: crate::write::KEEP_ORGANIZE_DAYS,
            cache_max_bytes: None,
            clean_apple_double: false,
            tag: crate::write::JournalTag::default(),
            volume_lost: None,
        }
    }
}

/// Why one item failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ItemErrorKind {
    NoArt,
    Network,
    Decode,
    WriteDenied,
    DiskFull,
    NameInvalid,
    OutsideRoot,
    /// The library volume was ejected or went away.
    VolumeGone,
    Io,
}

impl ItemErrorKind {
    /// The stable name used on the wire and in reports (`no-art`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            ItemErrorKind::NoArt => "no-art",
            ItemErrorKind::Network => "network",
            ItemErrorKind::Decode => "decode",
            ItemErrorKind::WriteDenied => "write-denied",
            ItemErrorKind::DiskFull => "disk-full",
            ItemErrorKind::NameInvalid => "name-invalid",
            ItemErrorKind::OutsideRoot => "outside-root",
            ItemErrorKind::VolumeGone => "volume-gone",
            ItemErrorKind::Io => "io",
        }
    }
}

impl From<&WriteError> for ItemErrorKind {
    fn from(e: &WriteError) -> Self {
        match e {
            WriteError::Denied(_) => ItemErrorKind::WriteDenied,
            WriteError::DiskFull => ItemErrorKind::DiskFull,
            WriteError::NameInvalid(_) => ItemErrorKind::NameInvalid,
            WriteError::OutsideRoot(_) => ItemErrorKind::OutsideRoot,
            WriteError::NothingToUndo
            | WriteError::NotAFile(_)
            | WriteError::NotEmpty(_)
            | WriteError::CrossDevice(_)
            | WriteError::Journal(_)
            | WriteError::Unfinished { .. }
            | WriteError::DeviceJob(_)
            | WriteError::NeedsDevice(_)
            | WriteError::InUse(_)
            | WriteError::Io(_) => ItemErrorKind::Io,
        }
    }
}

/// What happened to one plan item.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum ItemStatus {
    Filled {
        source: String,
        name: String,
    },
    Replaced {
        source: String,
        name: String,
        backup: PathBuf,
        /// The file actually replaced: a case/NFC twin of the target keeps
        /// its own spelling (the gamelist must name it).
        #[serde(skip)]
        path: PathBuf,
    },
    SkippedExists,
    /// Waiting for the user to choose an image.
    SkippedReview,
    /// The user said no to it in the review.
    Skipped,
    /// Whoever answered has none; `with_key` need a key to be asked.
    NoArt {
        #[serde(skip_serializing_if = "Vec::is_empty")]
        with_key: Vec<String>,
    },
    /// `sources` have this kind of image and gave no answer; `answered`:
    /// another source did, and has none.
    NotSearched {
        sources: Vec<String>,
        answered: bool,
    },
    /// No source that is on has this kind of image.
    NotOffered,
    NotAttempted,
    Failed {
        kind: ItemErrorKind,
        message: String,
    },
}

impl From<&NoneReason> for ItemStatus {
    fn from(reason: &NoneReason) -> Self {
        match reason {
            NoneReason::Skipped => ItemStatus::Skipped,
            NoneReason::NotOffered | NoneReason::NoTarget => ItemStatus::NotOffered,
            NoneReason::NotSearched {
                sources, answered, ..
            } => ItemStatus::NotSearched {
                sources: sources.clone(),
                answered: *answered,
            },
            NoneReason::OnlyWithKey { sources } => ItemStatus::NoArt {
                with_key: sources.clone(),
            },
            NoneReason::NoCandidates
            | NoneReason::BelowThreshold { .. }
            | NoneReason::SourceError { .. } => ItemStatus::NoArt {
                with_key: Vec::new(),
            },
        }
    }
}

/// One plan item and its outcome.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ItemResult {
    pub folder: String,
    pub rel_path: PathBuf,
    pub media: Media,
    pub target: PathBuf,
    #[serde(flatten)]
    pub status: ItemStatus,
}

/// One image a job wrote and where it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// The ROM, absolute.
    pub rom: PathBuf,
    pub origin: ArtOrigin,
}

/// The outcome of [`apply_plan`].
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct JobReport {
    /// The journal id, for `undo`; `None` when nothing was to be written.
    pub job_id: Option<String>,
    pub filled: usize,
    pub replaced: usize,
    /// Images a source has that gave no answer.
    pub not_searched: usize,
    /// Images waiting for a choice.
    pub review: usize,
    pub failed: usize,
    /// Searched, and nobody has them.
    pub no_art: usize,
    /// Images no source that is on offers.
    pub not_offered: usize,
    /// Images the user said no to.
    pub skipped: usize,
    /// Images that were there already when their turn came.
    pub existing: usize,
    /// Images whose turn never came: the job stopped first.
    pub not_done: usize,
    pub items: Vec<ItemResult>,
    /// Where each image written by this run came from, for the library.
    #[serde(skip)]
    pub written: Vec<Written>,
    /// Why the job stopped early, when it did.
    pub paused: Option<String>,
    /// The kind of `paused`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pause_kind: Option<PauseKind>,
    pub cancelled: bool,
    /// Problems that did not fail an item (e.g. a gamelist left as it was).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Writes one row per item of `report`:
/// `folder,rel_path,media,status,source,name,error,message` (for one that
/// was not searched, `source` names who did not answer), quoted and
/// formula-neutralised like the audit CSV (names are hostile).
pub fn write_report_csv<W: Write>(report: &JobReport, mut w: W) -> io::Result<()> {
    let header = [
        "folder", "rel_path", "media", "status", "source", "name", "error", "message",
    ]
    .map(String::from);
    write_row(&mut w, &header)?;
    for item in &report.items {
        let asked: String;
        let (status, source, name, error, message) = match &item.status {
            ItemStatus::Filled { source, name } => {
                ("filled", source.as_str(), name.as_str(), "", "")
            }
            ItemStatus::Replaced { source, name, .. } => {
                ("replaced", source.as_str(), name.as_str(), "", "")
            }
            ItemStatus::SkippedExists => ("skipped-exists", "", "", "", ""),
            ItemStatus::SkippedReview => ("skipped-review", "", "", "", ""),
            ItemStatus::Skipped => ("skipped", "", "", "", ""),
            ItemStatus::NoArt { .. } => ("no-art", "", "", "", ""),
            ItemStatus::NotSearched { sources, .. } => {
                asked = sources.join(" ");
                ("not-searched", asked.as_str(), "", "", "")
            }
            ItemStatus::NotOffered => ("not-offered", "", "", "", ""),
            ItemStatus::NotAttempted => ("not-attempted", "", "", "", ""),
            ItemStatus::Failed { kind, message } => {
                ("failed", "", "", kind.as_str(), message.as_str())
            }
        };
        let row = [
            item.folder.clone(),
            item.rel_path.to_string_lossy().into_owned(),
            media_name(item.media),
            status.to_string(),
            source.to_string(),
            name.to_string(),
            error.to_string(),
            message.to_string(),
        ];
        write_row(&mut w, &row)?;
    }
    w.flush()
}

impl ItemStatus {
    /// Whether a resumed job tries it (again): it was never attempted, or a
    /// full, read-only or ejected volume stopped it.
    pub fn resumable(&self) -> bool {
        matches!(
            self,
            ItemStatus::NotAttempted
                | ItemStatus::Failed {
                    kind: ItemErrorKind::WriteDenied
                        | ItemErrorKind::DiskFull
                        | ItemErrorKind::VolumeGone,
                    ..
                }
        )
    }

    /// What a written item came to; `None` for one that was not tried, or
    /// that will be tried again.
    pub fn ending(&self) -> Option<Ending> {
        if self.resumable() {
            return None;
        }
        Some(match self {
            ItemStatus::Filled { .. } => Ending::Filled,
            ItemStatus::Replaced { .. } => Ending::Replaced,
            ItemStatus::SkippedExists => Ending::Kept,
            ItemStatus::NoArt { .. }
            | ItemStatus::Failed {
                kind: ItemErrorKind::NoArt,
                ..
            } => Ending::NoArt,
            ItemStatus::Failed { .. } => Ending::Failed,
            ItemStatus::SkippedReview
            | ItemStatus::Skipped
            | ItemStatus::NotSearched { .. }
            | ItemStatus::NotOffered
            | ItemStatus::NotAttempted => return None,
        })
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn wanted(action: &PlanAction, opts: &ApplyOptions) -> bool {
    match action {
        PlanAction::Auto { .. } => true,
        PlanAction::Review { .. } => opts.include_review,
        PlanAction::None { .. } => false,
    }
}

/// Applies `plan`: downloads, re-encodes and writes each `auto` item (and
/// `review` items when `opts.include_review`), in plan order, with
/// `opts.concurrency` workers. Errors only when the job journal cannot be
/// started or finished; every item outcome is in the report.
#[allow(clippy::too_many_arguments)]
pub fn apply_plan(
    plan: &Plan,
    profile: &Profile,
    sources: &[&dyn ArtSource],
    store: &ArtStore,
    data_dir: &Path,
    opts: &ApplyOptions,
    progress: &dyn ProgressSink,
    cancel: &AtomicBool,
) -> Result<JobReport, WriteError> {
    let todo: Vec<usize> = plan
        .items
        .iter()
        .enumerate()
        .filter(|(_, i)| wanted(&i.action, opts))
        .map(|(n, _)| n)
        .collect();
    let mut results: Vec<Option<ItemStatus>> = plan
        .items
        .iter()
        .map(|i| match &i.action {
            PlanAction::Review { .. } if !opts.include_review => Some(ItemStatus::SkippedReview),
            PlanAction::None { reason } => Some(reason.into()),
            _ => None,
        })
        .collect();
    let mut report = JobReport::default();
    if cancel.load(Ordering::SeqCst) {
        report.cancelled = true;
    } else if !todo.is_empty() {
        let started = match &opts.resume_job {
            Some(job) => Writer::resume(&plan.root, data_dir, job)?,
            None => Writer::begin_with(
                &plan.root,
                data_dir,
                crate::write::JobMeta {
                    tag: opts.tag.clone(),
                    ..crate::write::JobMeta::default()
                },
            )?,
        };
        let writer = Mutex::new(started);
        report.job_id = Some(lock(&writer).job_id().to_string());
        let next = AtomicUsize::new(0);
        let over = AtomicUsize::new(0);
        let stop: Mutex<Option<(String, PauseKind)>> = Mutex::new(None);
        let done = Mutex::new(Vec::<(usize, ItemStatus)>::new());
        let written = Mutex::new(Vec::new());
        let total = todo.len();
        progress.event(ProgressEvent::Started {
            phase: Phase::Apply,
            total,
        });
        let ctx = Ctx {
            root: &plan.root,
            profile,
            sources,
            store,
            writer: &writer,
            opts,
            stop: &stop,
            cancel,
            written: &written,
        };
        std::thread::scope(|s| {
            for _ in 0..opts.concurrency.clamp(1, 6) {
                s.spawn(|| loop {
                    let k = next.fetch_add(1, Ordering::SeqCst);
                    let Some(&n) = todo.get(k) else { break };
                    if ctx.halted() {
                        lock(&done).push((n, ItemStatus::NotAttempted));
                        continue;
                    }
                    let item = &plan.items[n];
                    progress.event(ProgressEvent::Item {
                        phase: Phase::Apply,
                        done: k,
                        total,
                        label: item.stem.clone(),
                    });
                    let status = ctx.apply_item(item);
                    if let Some(ending) = status.ending() {
                        progress.event(ProgressEvent::Ended {
                            phase: Phase::Apply,
                            done: over.fetch_add(1, Ordering::SeqCst) + 1,
                            total,
                            ending,
                            before: None,
                        });
                    }
                    lock(&done).push((n, status));
                });
            }
        });
        for (n, st) in done.into_inner().unwrap_or_else(|p| p.into_inner()) {
            results[n] = Some(st);
        }
        report.written = written.into_inner().unwrap_or_else(|p| p.into_inner());
        report.cancelled = cancel.load(Ordering::SeqCst);
        let stopped = stop.into_inner().unwrap_or_else(|p| p.into_inner());
        report.paused = stopped.as_ref().map(|(why, _)| why.clone());
        report.pause_kind = stopped.map(|(_, kind)| kind);
        progress.event(ProgressEvent::Finished {
            phase: Phase::Apply,
        });
        if opts.clean_apple_double {
            let mut dirs: Vec<PathBuf> = done_targets(&plan.items, &results)
                .filter_map(|t| t.parent().map(Path::to_path_buf))
                .collect();
            dirs.sort();
            dirs.dedup();
            for d in dirs {
                crate::write::clean_apple_doubles(&d);
            }
        }
        if profile.gamelist {
            let replace = opts.overwrite == OverwritePolicy::Backup;
            report.warnings = merge_gamelists(&plan.items, &results, &mut lock(&writer), replace);
        }
        let writer = writer.into_inner().unwrap_or_else(|p| p.into_inner());
        if opts.discard_empty && opts.resume_job.is_none() && !writer.has_entries() {
            writer.discard()?;
            report.job_id = None;
        } else {
            writer.finish()?;
        }
    }
    for (item, st) in plan.items.iter().zip(results) {
        report.items.push(ItemResult {
            folder: item.folder.clone(),
            rel_path: item.rel_path.clone(),
            media: item.media,
            target: item.target.clone(),
            status: st.unwrap_or(ItemStatus::NotAttempted),
        });
    }
    report.recount();
    Ok(report)
}

/// Merges the art written by this run into the `gamelist.xml` of each
/// system folder (D31) through `writer`; returns one warning per gamelist
/// left as it was.
fn merge_gamelists(
    items: &[PlanItem],
    results: &[Option<ItemStatus>],
    writer: &mut Writer,
    replace: bool,
) -> Vec<String> {
    let mut by_dir: BTreeMap<PathBuf, BTreeMap<String, GameArt>> = BTreeMap::new();
    for (item, st) in items.iter().zip(results) {
        // The path written: the target, or the twin (same folder, its own
        // spelling) the writer replaced.
        let written = match st {
            Some(ItemStatus::Filled { .. }) => item.target.clone(),
            Some(ItemStatus::Replaced { path, .. }) => match path.file_name() {
                Some(twin) => item.target.with_file_name(twin),
                None => item.target.clone(),
            },
            _ => continue,
        };
        // `strip_prefix("")` succeeds: an item without a system dir (a
        // hand-built plan) never reaches a gamelist.
        if item.system_dir.as_os_str().is_empty() {
            continue;
        }
        let Ok(art_rel) = written.strip_prefix(&item.system_dir) else {
            continue;
        };
        let rom = rel_slash(&item.rel_path);
        by_dir
            .entry(item.system_dir.clone())
            .or_default()
            .entry(rom.clone())
            .or_insert_with(|| GameArt {
                rom,
                name: item.stem.clone(),
                art: Vec::new(),
            })
            .art
            .push((item.media, rel_slash(art_rel)));
    }
    let mut warnings = Vec::new();
    for (dir, games) in by_dir {
        let games: Vec<GameArt> = games.into_values().collect();
        if let Err(w) = merge_into(writer, &dir, &games, replace) {
            warnings.push(format!("{}: {w}", dir.join(GAMELIST_FILE).display()));
        }
    }
    warnings
}

/// Targets of the items written (filled or replaced) so far.
fn done_targets<'a>(
    items: &'a [PlanItem],
    results: &'a [Option<ItemStatus>],
) -> impl Iterator<Item = &'a Path> + 'a {
    items.iter().zip(results).filter_map(|(item, st)| {
        matches!(
            st,
            Some(ItemStatus::Filled { .. } | ItemStatus::Replaced { .. })
        )
        .then_some(item.target.as_path())
    })
}

/// Deletes the oldest files (by modification time) of the art store until
/// it holds at most `max_bytes`; returns the bytes removed. A removed
/// file is a cache miss next time (`ArtStore::get` checks the bytes).
pub fn trim_art_store(cache_dir: &Path, max_bytes: u64) -> io::Result<u64> {
    let mut files = Vec::new();
    let art = cache_dir.join("art");
    let shards = match fs::read_dir(&art) {
        Ok(r) => r,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    for shard in shards.flatten() {
        let Ok(read) = fs::read_dir(shard.path()) else {
            continue;
        };
        for f in read.flatten() {
            if let Ok(meta) = f.metadata() {
                if meta.is_file() {
                    let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                    files.push((mtime, meta.len(), f.path()));
                }
            }
        }
    }
    let mut total: u64 = files.iter().map(|(_, len, _)| len).sum();
    files.sort();
    let mut removed = 0;
    for (_, len, path) in files {
        if total <= max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total -= len;
            removed += len;
        }
    }
    Ok(removed)
}

impl JobReport {
    /// Items a resumed job must still try: never attempted, or stopped by
    /// a full, read-only or ejected volume.
    pub fn resumable_items(&self) -> Vec<usize> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.status.resumable())
            .map(|(n, _)| n)
            .collect()
    }

    /// Puts the outcomes of a resumed run (`other.items[k]` is item
    /// `indices[k]` of this report) into this report and recounts.
    pub fn merge_resumed(&mut self, indices: &[usize], other: JobReport) {
        for (&n, item) in indices.iter().zip(other.items) {
            if let Some(slot) = self.items.get_mut(n) {
                *slot = item;
            }
        }
        self.paused = other.paused;
        self.pause_kind = other.pause_kind;
        self.cancelled = other.cancelled;
        self.warnings.extend(other.warnings);
        self.written.extend(other.written);
        if self.job_id.is_none() {
            self.job_id = other.job_id;
        }
        self.recount();
    }

    /// Counts the items again (after items were added or replaced).
    pub fn recount(&mut self) {
        for n in [
            &mut self.filled,
            &mut self.replaced,
            &mut self.not_searched,
            &mut self.review,
            &mut self.failed,
            &mut self.no_art,
            &mut self.not_offered,
            &mut self.skipped,
            &mut self.existing,
            &mut self.not_done,
        ] {
            *n = 0;
        }
        for item in &self.items {
            *match &item.status {
                ItemStatus::Filled { .. } => &mut self.filled,
                ItemStatus::Replaced { .. } => &mut self.replaced,
                ItemStatus::NotSearched { .. } => &mut self.not_searched,
                ItemStatus::SkippedReview => &mut self.review,
                ItemStatus::NoArt { .. }
                | ItemStatus::Failed {
                    kind: ItemErrorKind::NoArt,
                    ..
                } => &mut self.no_art,
                ItemStatus::Failed { .. } => &mut self.failed,
                ItemStatus::NotOffered => &mut self.not_offered,
                ItemStatus::Skipped => &mut self.skipped,
                ItemStatus::SkippedExists => &mut self.existing,
                ItemStatus::NotAttempted => &mut self.not_done,
            } += 1;
        }
    }
}

/// What every worker shares.
struct Ctx<'a, 's> {
    root: &'a Path,
    profile: &'a Profile,
    sources: &'a [&'a dyn ArtSource],
    store: &'a ArtStore<'s>,
    writer: &'a Mutex<Writer>,
    opts: &'a ApplyOptions,
    /// Why the queue stopped (the first reason wins).
    stop: &'a Mutex<Option<(String, PauseKind)>>,
    cancel: &'a AtomicBool,
    written: &'a Mutex<Vec<Written>>,
}

impl Ctx<'_, '_> {
    fn halted(&self) -> bool {
        self.cancel.load(Ordering::SeqCst) || lock(self.stop).is_some()
    }

    fn pause(&self, why: String, kind: PauseKind) {
        lock(self.stop).get_or_insert((why, kind));
    }

    /// Pauses the job when the library root is gone or unreachable (an
    /// ejected volume, spec §10).
    fn volume_gone(&self) -> bool {
        if self
            .opts
            .volume_lost
            .as_ref()
            .is_some_and(|f| f.load(Ordering::SeqCst))
        {
            self.pause(
                format!(
                    "the location's drive was disconnected: {}",
                    self.root.display()
                ),
                PauseKind::Volume,
            );
            return true;
        }
        match fs::metadata(self.root) {
            Ok(meta) if meta.is_dir() => false,
            Ok(_) => {
                self.pause_gone("not a folder".into());
                true
            }
            Err(e) => {
                self.pause_gone(e.to_string());
                true
            }
        }
    }

    fn pause_gone(&self, why: String) {
        self.pause(
            format!("the library volume is gone: {}: {why}", self.root.display()),
            PauseKind::Volume,
        );
    }

    fn apply_item(&self, item: &PlanItem) -> ItemStatus {
        if self.volume_gone() {
            // Nothing is downloaded for a library that is not there.
            return ItemStatus::NotAttempted;
        }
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
            } => (chosen, alternatives),
            PlanAction::None { reason } => return reason.into(),
        };
        let Some(slot) = self.profile.slot(item.media) else {
            return failed(
                ItemErrorKind::NameInvalid,
                format!("profile {} has no {:?} slot", self.profile.id, item.media),
            );
        };
        let fit = crate::image::fit_for_media(self.opts.fit, self.opts.background_fit, item.media);
        let spec = OutputSpec::for_slot(slot, fit, self.opts.jpeg_quality);
        // A box that only shrinks the image: the source may shrink it first.
        let shrinks = matches!(spec.fit, Fit::Contain | Fit::Pad { .. });
        let hint = spec.max_size.filter(|_| shrinks).map(|max_size| FetchHint {
            max_size,
            // JPEG would lose the transparency.
            format: if item.media.needs_alpha() {
                ImageFormat::Png
            } else {
                spec.format
            },
        });
        let mut last = (
            ItemErrorKind::NoArt,
            "no candidate could be fetched".to_string(),
        );
        let candidates =
            std::iter::once(chosen).chain(alternatives.iter().take(self.opts.max_alternatives));
        for c in candidates {
            if self.halted() {
                // Another worker paused the job, or the user cancelled.
                return ItemStatus::NotAttempted;
            }
            let Some(src) = self.sources.iter().find(|s| s.id() == c.source) else {
                continue;
            };
            // An original already downloaded serves every size.
            let original = self.store.get(&c.url);
            let small = match &original {
                Some(_) => None,
                None => hint.and_then(|h| src.at_size(c, &h)),
            };
            let asked = small.as_ref().unwrap_or(c);
            let (bytes, cached) = match original.or_else(|| self.store.get(&asked.url)) {
                Some(b) => (b, true),
                None => match src.fetch_unless(asked, &|| self.halted()) {
                    Ok(b) => (b, false),
                    Err(SourceError::Stopped) => return ItemStatus::NotAttempted,
                    Err(e @ SourceError::NotFound(_)) => {
                        last = (ItemErrorKind::NoArt, e.to_string());
                        continue;
                    }
                    Err(e) => {
                        if let Some(kind) = e.pause_kind() {
                            self.pause(e.to_string(), kind);
                            return ItemStatus::NotAttempted;
                        }
                        last = (ItemErrorKind::Network, e.to_string());
                        continue;
                    }
                },
            };
            // An animated pick downloads up to its own cap (D12): its first
            // frame decodes within that cap, not the still one.
            let limits = if c.animated {
                crate::art::choices::animated_limits(&self.opts.image_limits)
            } else {
                self.opts.image_limits
            };
            let img = match process_image(&bytes, &spec, &limits) {
                Ok(img) => img,
                Err(e) => {
                    last = (ItemErrorKind::Decode, decode_message(c, &e));
                    continue;
                }
            };
            if !cached {
                // Only images that decode are kept: an error page served
                // with a 200 is downloaded again next time.
                let _ = self.store.put(&asked.url, &bytes);
            }
            if self.halted() {
                // Stopped while it was downloading: kept for next time, and
                // nothing is written after a cancel.
                return ItemStatus::NotAttempted;
            }
            let status = self.write(item, c, &img.bytes);
            if matches!(
                status,
                ItemStatus::Filled { .. } | ItemStatus::Replaced { .. }
            ) {
                lock(self.written).push(Written {
                    rom: item.system_dir.join(&item.rel_path),
                    origin: ArtOrigin::of(c, item.media, spec.format, &img),
                });
            }
            return status;
        }
        failed(last.0, last.1)
    }

    fn write(&self, item: &PlanItem, c: &Candidate, bytes: &[u8]) -> ItemStatus {
        if self.opts.overwrite == OverwritePolicy::Never && !item.old_files.is_empty() {
            return ItemStatus::SkippedExists;
        }
        let mut writer = lock(self.writer);
        let mut outcome = writer.write(&item.target, bytes, self.opts.overwrite);
        // The picture it replaces, where an earlier version wrote it. One
        // that cannot be removed stays: the frontend reads the new one.
        if matches!(
            outcome,
            Ok(WriteOutcome::Created { .. } | WriteOutcome::Replaced { .. })
        ) {
            for old in &item.old_files {
                let removed = writer.remove(old);
                if let (
                    Ok(WriteOutcome::Created { path }),
                    Ok(RemoveOutcome::Removed { backup, .. }),
                ) = (&outcome, removed)
                {
                    outcome = Ok(WriteOutcome::Replaced {
                        path: path.clone(),
                        backup,
                    });
                }
            }
        }
        drop(writer);
        match outcome {
            Ok(WriteOutcome::Created { .. }) => ItemStatus::Filled {
                source: c.source.clone(),
                name: c.name.clone(),
            },
            Ok(WriteOutcome::Replaced { backup, path }) => ItemStatus::Replaced {
                source: c.source.clone(),
                name: c.name.clone(),
                backup,
                path,
            },
            Ok(WriteOutcome::SkippedExists { .. }) => ItemStatus::SkippedExists,
            Err(e @ (WriteError::DiskFull | WriteError::Denied(_))) => {
                self.pause(
                    format!("the library volume is full or read-only: {e}"),
                    PauseKind::Volume,
                );
                let kind = if matches!(e, WriteError::DiskFull) {
                    ItemErrorKind::DiskFull
                } else {
                    ItemErrorKind::WriteDenied
                };
                failed(kind, e.to_string())
            }
            Err(e @ WriteError::NameInvalid(_)) => {
                failed(ItemErrorKind::NameInvalid, e.to_string())
            }
            Err(e @ WriteError::OutsideRoot(_)) => {
                failed(ItemErrorKind::OutsideRoot, e.to_string())
            }
            Err(e) if self.volume_gone() => failed(ItemErrorKind::VolumeGone, e.to_string()),
            Err(e) => failed(ItemErrorKind::Io, e.to_string()),
        }
    }
}

fn decode_message(c: &Candidate, e: &ImageError) -> String {
    format!("{}: {e}", c.name)
}

fn failed(kind: ItemErrorKind, message: String) -> ItemStatus {
    ItemStatus::Failed { kind, message }
}
