import { useContext, type JSX } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceCard } from '@/ipc/types';
import {
  gamesText,
  isAsLast,
  missingGames,
  readingText,
  unreadFolders,
} from '@/lib/devices';
import { formatDate, formatDecimalSize } from '@/lib/format';
import { answerQuestion } from '@/stores/answerQuestion';
import { useDevicesStore } from '@/stores/devicesStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { DeviceIcon } from './DeviceIcon';
import { DeviceState } from './DeviceState';
import { QuestionTag } from './Question';

/** A device on Inicio: how it is, what it has and its button. */
export function DeviceRowItem({
  device: d,
  ask,
  onOpen,
}: {
  device: DeviceCard;
  /** Its question is asked here, not in the row of another it may be. */
  ask: boolean;
  onOpen(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const reading = useDevicesStore((s) => s.reading[d.id]);
  const names = useMyLibraryStore((s) => s.systemNames);
  const size = (n: number) => formatDecimalSize(n, locale);
  const date =
    d.last_read_at === null ? null : formatDate(d.last_read_at, locale);
  const missing = missingGames(d.problem);

  const what =
    d.state === 'reading'
      ? reading
        ? readingText(t, reading, locale, (id) => names[id] ?? id, size)
        : t('devices.reading.listing')
      : date === null
        ? t('devices.neverRead')
        : d.state === 'connected'
          ? gamesText(t, d.games, locale)
          : t('devices.readOn', { date });
  return (
    <li className="device-line" aria-label={d.nickname}>
      <span className="device-line__icon">
        <DeviceIcon icon={d.icon} />
      </span>
      <span className="device-line__name" title={d.nickname}>
        {d.nickname}
      </span>
      <span className="device-line__facts">
        <DeviceState state={d.state} />
        <span className="truncate" title={what}>
          {what}
        </span>
        <span>
          {d.free !== null && t('devices.free', { size: size(d.free) })}
        </span>
      </span>
      <span className="device-line__actions">
        {d.job && <Badge variant="tag">{t('devices.job')}</Badge>}
        {missing && (
          <Badge variant="tag">
            {t('devices.manyMissingShort', { ...missing })}
          </Badge>
        )}
        {unreadFolders(d.problem).length > 0 && (
          <Badge variant="tag">{t('devices.couldNotRead')}</Badge>
        )}
        <Button
          size="sm"
          aria-label={t('devices.openNamed', { name: d.nickname })}
          onClick={onOpen}
        >
          {t('devices.open')}
        </Button>
      </span>
      {!d.problem && isAsLast(d) && date !== null && (
        <span className="device-line__below text-cr-text-secondary">
          {t('devices.asLast', { date })}
        </span>
      )}
      {d.question && ask && (
        <div className="device-line__below">
          <QuestionTag
            question={d.question}
            onAnswer={(id) => void answerQuestion(d.question!, id)}
          />
        </div>
      )}
    </li>
  );
}
