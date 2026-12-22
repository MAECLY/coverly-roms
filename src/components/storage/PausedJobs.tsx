import { useEffect, useId, useState, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import type { JobHistoryItem } from '@/ipc/types';
import { leaveForLater, leftForLater } from '@/lib/laterJobs';
import { useStorageJobStore } from '@/stores/storageJobStore';

/** Moves and files set aside that stopped halfway, from this run of the
 * app or an earlier one: said until each goes on, is undone or is left for
 * later. */
export function PausedJobs(): JSX.Element | null {
  const status = useStorageJobStore((s) => s.status);
  const current = useStorageJobStore((s) => s.id);
  const [jobs, setJobs] = useState<readonly JobHistoryItem[]>([]);
  const [later, setLater] = useState(leftForLater);

  useEffect(() => {
    let live = true;
    void getBackend()
      .then((b) => b.jobHistory())
      .then((all) => {
        if (!live) return;
        setJobs(
          all.filter(
            (h) =>
              (h.moved ?? h.reclaimed) !== undefined &&
              !h.complete &&
              !h.undone &&
              h.undoable,
          ),
        );
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [status]);

  if (status === 'running' || status === 'undoing') return null;
  // The one in hand has its own dialog and its strip.
  const shown = jobs.filter(
    (h) => !later.includes(h.job) && (status === 'idle' || h.job !== current),
  );
  return shown.length === 0 ? null : (
    <>
      {shown.map((h) => (
        <Paused
          key={h.job}
          job={h}
          onLater={() => {
            leaveForLater(h.job);
            setLater(leftForLater());
          }}
        />
      ))}
    </>
  );
}

function Paused({
  job,
  onLater,
}: {
  job: JobHistoryItem;
  onLater(): void;
}): JSX.Element {
  const t = useT();
  const id = useId();
  return (
    <section aria-labelledby={id} className="storage-notice">
      <div className="grid gap-1">
        <h2 id={id} className="m-0 text-dense font-semibold">
          {job.moved
            ? t('storage.halfway.move', {
                from: job.moved.from,
                to: job.moved.to,
              })
            : t('storage.halfway.reclaim')}
        </h2>
        <p className="m-0 max-w-[70ch] text-ui">{t('storage.halfway.body')}</p>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          onClick={() => void useStorageJobStore.getState().resume(job)}
        >
          {t('storage.move.resume')}
        </Button>
        <Button size="sm" variant="ghost" onClick={onLater}>
          {t('storage.halfway.later')}
        </Button>
      </div>
    </section>
  );
}
