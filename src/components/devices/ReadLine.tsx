import { useContext, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { Progress } from '@/components/ui/progress';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { readingText } from '@/lib/devices';
import { formatDecimalSize } from '@/lib/format';
import { useDevicesStore, type ReadProgress } from '@/stores/devicesStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

/** What is being read, at the foot of the screen: the table goes on
 * working above it. */
export function ReadLine({
  progress,
}: {
  progress: ReadProgress;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const names = useMyLibraryStore((s) => s.systemNames);
  const text = readingText(
    t,
    progress,
    locale,
    (id) => names[id] ?? id,
    (n) => formatDecimalSize(n, locale),
  );
  return (
    <div className="device-foot">
      <span role="status" className="tabular-nums">
        {text}
      </span>
      <Progress
        size="sm"
        aria-label={t('devices.reading.progress')}
        className="min-w-24 flex-1"
        value={progress.total > 0 ? progress.done : null}
        max={progress.total || 100}
      />
      <Button
        size="sm"
        onClick={() => void useDevicesStore.getState().stop(progress.id)}
      >
        {t('devices.reading.stop')}
      </Button>
    </div>
  );
}
