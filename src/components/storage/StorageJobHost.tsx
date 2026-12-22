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
  if (s.job && s.hidden && s.status === 'running') {
    const n = new Intl.NumberFormat(locale);
    return (
      <div role="status" className="storage-job">
        <Spinner size="sm" decorative />
        <span>
          {s.job.kind === 'move'
            ? t('storage.move.running', { to: s.job.to })
            : t('storage.move.runningReclaim')}
        </span>
        {s.counts && (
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
