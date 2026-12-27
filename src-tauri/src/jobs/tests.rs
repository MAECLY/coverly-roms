//! What a [`Bridge`] says when several workers speak at once.

use super::*;

#[derive(Default)]
struct Heard(Mutex<Vec<JobProgressEvent>>);

impl JobEvents for Heard {
    fn progress(&self, e: JobProgressEvent) {
        lock(&self.0).push(e);
    }
    fn changed(&self, _: JobView) {}
    fn written(&self, _: u64, _: Vec<u32>) {}
}

fn job() -> Job {
    Job {
        id: 1,
        generation: 1,
        cfg: Arc::new(FillConfig {
            cache_dir: PathBuf::new(),
            data_dir: PathBuf::new(),
            endpoints: Endpoints::default(),
            net: NetConfig::default(),
            settings: Settings::default(),
            overrides_dir: PathBuf::new(),
            library_dir: None,
            keys: SourceKeys::default(),
            observer: None,
        }),
        overwrite: OverwritePolicy::Never,
        cancel: AtomicBool::new(false),
        halt: Arc::default(),
        check: None,
        data: Mutex::new(JobData {
            state: JobState::Applying,
            progress: None,
            paused: None,
            parts: Vec::new(),
            cursor: 0,
            offline: Vec::new(),
            warnings: Vec::new(),
            error: None,
            rounds: 0,
        }),
    }
}

/// Six workers, no work in between: any gap between reading how many are
/// over and saying it shows up here.
#[test]
fn done_only_goes_up_with_six_workers() {
    const TOTAL: usize = 3_000;
    let phase = Phase::Apply;
    for round in 0..20 {
        let (job, heard) = (job(), Heard::default());
        let sink = Bridge::spanning(&job, &heard, (0, 0), Tally::default(), Vec::new());
        sink.event(ProgressEvent::Started {
            phase,
            total: TOTAL,
        });
        let (next, over) = (AtomicU64::new(0), AtomicU64::new(0));
        std::thread::scope(|s| {
            for _ in 0..APPLY_WORKERS {
                s.spawn(|| loop {
                    let k = next.fetch_add(1, Ordering::SeqCst) as usize;
                    if k >= TOTAL {
                        break;
                    }
                    sink.event(ProgressEvent::Item {
                        phase,
                        done: k,
                        total: TOTAL,
                        label: String::new(),
                    });
                    sink.event(ProgressEvent::Ended {
                        phase,
                        done: over.fetch_add(1, Ordering::SeqCst) as usize + 1,
                        total: TOTAL,
                        ending: Ending::Filled,
                        before: None,
                    });
                });
            }
        });
        let stored = lock(&job.data).progress.as_ref().unwrap().done;
        assert_eq!(stored, TOTAL, "round {round}");
        sink.event(ProgressEvent::Finished { phase });
        let all = lock(&heard.0);
        assert_eq!(all.last().unwrap().done, TOTAL, "round {round}");
        for w in all.windows(2) {
            assert!(w[0].done <= w[1].done, "round {round}: {w:?}");
        }
        assert!(all.iter().all(|e| e.done == e.tally.filled));
    }
}
