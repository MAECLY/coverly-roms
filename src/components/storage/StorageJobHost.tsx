import { CirclePause } from 'lucide-react';
import { useContext, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { useStorageJobStore } from '@/stores/storageJobStore';

import { MoveDialog } from './MoveDialog';
import { StorageJobDialog } from './StorageJobDialog';

import './storage.css';

/** «Mover a…» and the job it starts, over whatever screen shows. While
 * its dialog is hidden, a strip says how it goes. */
export function StorageJobHost(): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const s = useStorageJobStore();
  const paused = s.status === 'paused';
  if (s.job && s.hidden && (s.status === 'running' || paused)) {
    const n = new Intl.NumberFormat(locale);
    const name =
      s.job.kind === 'move'
        ? t('storage.move.running', { to: s.job.to })
        : t('storage.move.runningReclaim');
    return (
      <div role="status" className="storage-job">
        {paused ? (
          <CirclePause
            aria-hidden
            className="size-4 shrink-0 text-cr-manila-text"
          />
        ) : (
          <Spinner size="sm" decorative />
        )}
        <span className="truncate">
          {paused ? `${name}: ${t('storage.move.onHoldShort')}` : name}
        </span>
        {!paused && s.counts && (
          // Not read out on every game.
          <span aria-hidden className="tabular-nums text-cr-text-secondary">
            {t('storage.move.count', {
              done: n.format(s.counts.done),
              total: n.format(s.counts.total),
            })}
          </span>
        )}
        <Button size="sm" variant="ghost" onClick={() => s.setHidden(false)}>
          {t('storage.move.show')}
        </Button>
        {paused && (
          <Button size="sm" onClick={() => void s.resume()}>
            {t('storage.move.resume')}
          </Button>
        )}
      </div>
    );
  }
  if (s.job && s.status !== 'idle') return <StorageJobDialog />;
  return s.moving ? (
    <MoveDialog
      key={`${s.moving.games.join()}${s.moving.to ?? ''}`}
      games={s.moving.games}
      initialTo={s.moving.to}
    />
  ) : null;
}
