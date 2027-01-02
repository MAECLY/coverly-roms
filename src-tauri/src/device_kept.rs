//! What this computer keeps of the games that left a card (devices spec V33
//! and §11.7): to see it, to put it back, and to delete it.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use coverly_core::devices::keep::{empty_kept, list_kept, Emptied, KeptJob};
use coverly_core::devices::leave::WriteProof;
use coverly_core::devices::resume::storage_of;
use coverly_core::write::list_jobs;
use serde::Serialize;

use crate::device_copy::{
    begin, forget_view, run, CopyAnswer, CopyKind, CopyQuestion, Doing, Job, JobRequest, Of,
    Question, Task,
};
use crate::devices::DeviceEvents;
use crate::error::IpcError;
use crate::locations::StateHost;
use crate::state::AppState;

/// A game of a job that is kept, also only in part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeptGame {
    pub title: String,
    pub system: String,
    pub bytes: u64,
    /// No other copy is known of some file of it.
    pub only_copy: bool,
}

/// What a job keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeptCard {
    pub job: String,
    /// The device that has that card now; `None` for a forgotten one.
    pub device: Option<String>,
    /// Its name when they left; `None`: it cannot be read.
    pub nickname: Option<String>,
    pub games: Vec<KeptGame>,
    pub bytes: u64,
    /// Of the files that no other copy is known of, and of the ones that
    /// nobody knows what they are.
    pub only_bytes: u64,
    /// Files that are not there any more.
    pub lost: usize,
    /// Files that nobody knows what they are.
    pub unnamed: usize,
    /// The job did not end: it needs them to go on or back.
    pub paused: bool,
    /// The job was undone: they went back to the card, and stay here too.
    pub undone: bool,
    /// When they left the card, in UTC; `None`: the job does not say it.
    pub created_at: Option<String>,
}

/// The ids of the jobs begin with their date: `20261225T101500Z-…`.
fn date_of(job: &str) -> Option<String> {
    let (date, time) = job.split_once('Z')?.0.split_once('T')?;
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    (digits(date, 8) && digits(time, 6)).then(|| {
        format!(
            "{}-{}-{}T{}:{}:{}Z",
            &date[..4],
            &date[4..6],
            &date[6..],
            &time[..2],
            &time[2..4],
            &time[4..]
        )
    })
}

fn card(k: KeptJob, device: Option<String>, undone: bool) -> KeptCard {
    let mut games: BTreeMap<usize, KeptGame> = BTreeMap::new();
    for f in &k.files {
        let game = games.entry(f.item).or_insert_with(|| KeptGame {
            title: f.title.clone(),
            system: f.system.clone(),
            bytes: 0,
            only_copy: false,
        });
        game.bytes += f.size;
        game.only_copy |= f.only_copy;
    }
    let only = k.files.iter().filter(|f| f.only_copy).map(|f| f.size);
    let unnamed = k.unnamed.iter().map(|(_, size)| *size);
    KeptCard {
        device,
        bytes: k.bytes(),
        only_bytes: only.chain(unnamed).sum(),
        games: games.into_values().collect(),
        lost: k.lost.len(),
        unnamed: k.unnamed.len(),
        paused: k.paused,
        undone,
        created_at: date_of(&k.job),
        nickname: k.tag.map(|t| t.nickname),
        job: k.job,
    }
}

impl AppState {
    /// All that is kept, the newest job first. Settings asks for it also when
    /// there is no library yet, and then nothing ever left a card.
    pub fn kept_files(&self) -> Result<Vec<KeptCard>, IpcError> {
        let Some(db) = self.library_db()? else {
            return Ok(Vec::new());
        };
        let all = list_kept(&self.data_dir(), &self.connected_roots(&db)?)?;
        let jobs = list_jobs(&self.data_dir())?.into_iter();
        let undone: HashSet<String> = jobs.filter(|j| j.undone).map(|j| j.job).collect();
        let cards = all.into_iter().map(|k| {
            let back = undone.contains(&k.job);
            let now = k.tag.as_ref().and_then(|t| storage_of(&db, t).ok());
            card(k, now.map(|(device, _)| device.id), back)
        });
        Ok(cards.collect())
    }

    /// Deletes for good what `jobs` keep. What no other copy is known of
    /// stays unless `also_only_copies`.
    pub fn empty_kept_files(
        &self,
        jobs: &[String],
        also_only_copies: bool,
    ) -> Result<Emptied, IpcError> {
        if self.devices.copying.is_running() {
            return Err(IpcError::JobRunning);
        }
        let (db, _) = self.require_library_db()?;
        let roots = self.connected_roots(&db)?;
        let gone = empty_kept(
            self.library_dir(),
            &self.data_dir(),
            &roots,
            jobs,
            also_only_copies,
        )?;
        log::info!("kept files deleted: {} ({} bytes)", gone.files, gone.bytes);
        Ok(gone)
    }
}

/// Puts back on its card what a job keeps, when its journal is lost. It is
/// always asked. `why`: what is wrong with the journal, told when nothing is
/// kept either.
pub(crate) fn put_back<H: StateHost + Clone>(
    host: &H,
    request: &JobRequest,
    said: Option<Question>,
    why: IpcError,
    events: &Arc<dyn DeviceEvents>,
) -> Result<CopyAnswer, IpcError> {
    let state = host.state();
    let (mut db, _) = state.require_library_db()?;
    let all = list_kept(&state.data_dir(), &state.connected_roots(&db)?)?;
    let kept = all.into_iter().find(|k| k.job == request.job);
    let Some((kept, tag)) = kept.and_then(|k| k.tag.clone().map(|tag| (k, tag))) else {
        return Err(why);
    };
    let (device, storage_id) = storage_of(&db, &tag)?;
    let stored = db.device_storage(&storage_id)?;
    let games = card(kept, None, false).games.len();
    let Some(Question { asked, .. }) = said else {
        let asked = state.ask(&db, &storage_id)?;
        let token = state.devices.copying.token();
        let question = CopyQuestion {
            nickname: device.nickname.clone(),
            face: asked.face().clone(),
            task: Task::Remove,
            undo: Some(games),
            pictures: 0,
            only_covers: true,
            sure: asked.proof() == WriteProof::Proven && storage_id == tag.storage,
        };
        state.devices.copying.lock().question = Some(Question {
            token: token.clone(),
            of: Of::Job(request.job.clone()),
            asked,
        });
        return Ok(CopyAnswer::Ask { token, question });
    };
    let sure = asked.proof() == WriteProof::Proven && storage_id == tag.storage;
    let running = begin(host, &device, CopyKind::Undo, Task::Remove, games)?;
    let leave = state.accept(&mut db, asked, &stored, !sure);
    let leave = leave.inspect_err(|_| forget_view(state))?;
    run(
        running,
        device,
        Doing::Writes(leave, Job::Kept(request.job.clone())),
        events,
    );
    Ok(CopyAnswer::Started)
}
