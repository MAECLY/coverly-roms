import { Unplug } from 'lucide-react';
import { useContext } from 'react';

import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { OfflineInfo } from '@/ipc/types';
import { formatDateTime } from '@/lib/format';

/**
 * A library root whose volume is not connected (library spec D20, §8.5):
 * what shows is the last read, and which drive brings the files back.
 */
export function OfflineBanner({ offline }: { offline: OfflineInfo }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  return (
    <div
      role="status"
      className="flex items-start gap-2.5 border-b border-cr-border bg-cr-manila/25 px-4 py-2.5 text-ui text-cr-text"
    >
      <Unplug
        aria-hidden
        className="mt-0.5 size-4 shrink-0 text-cr-manila-text"
      />
      <p className="m-0">
        {t('library.offlineBanner', {
          volume: offline.volume,
          date:
            offline.read_at > 0 ? formatDateTime(offline.read_at, locale) : '—',
        })}
      </p>
    </div>
  );
}
