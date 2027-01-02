import { useContext, type JSX } from 'react';

import { useLaterJobs } from '@/components/organize/laterJobs';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { BackQuestion } from '@/ipc/types';
import { counted } from '@/lib/storage';

/** Before games leave the library again: how many, what has to be undone
 * first, and what waits for the device. */
export function BackAsk({
  ask,
  busy,
  onYes,
  onNo,
}: {
  ask: BackQuestion;
  busy: boolean;
  onYes(): void;
  onNo(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const { nickname: name, games, away, later } = ask;
  const jobs = useLaterJobs(later.length > 0 ? later : null);
  const say = (key: string, vars = {}) => t(`devices.bring.ask.${key}`, vars);
  return (
    <div role="group" aria-label={say('label')} className="device-question">
      <p>
        <strong>
          {games === 0
            ? say('takeNone', { name })
            : counted(t, 'devices.bring.ask.take', games, locale, { name })}
        </strong>
      </p>
      <p>
        {say('safe')} {away && say('away', { name })}
      </p>
      {later.length > 0 && <p>{say('later', { jobs })}</p>}
      <div className="device-question__answers">
        <Button size="sm" disabled={busy} onClick={onYes}>
          {later.length > 0
            ? t('organize.undo.all')
            : games === 0
              ? say('yesNone')
              : counted(t, 'devices.bring.ask.yes', games, locale)}
        </Button>
        <Button size="sm" disabled={busy} onClick={onNo}>
          {t('devices.copy.ask.no')}
        </Button>
      </div>
    </div>
  );
}
