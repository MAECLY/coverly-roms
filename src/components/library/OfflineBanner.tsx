import { Unplug } from 'lucide-react';
import { useContext, useState } from 'react';

import { UpdatePathDialog } from '@/components/start/UpdatePathDialog';

import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { LocationView } from '@/ipc/types';
import { formatDateTime } from '@/lib/format';
import { getBackend } from '@/ipc/backend';
import { useLibraryStore } from '@/stores/libraryStore';

/**
 * Locations whose drive is not connected (library A.2 §9.6): their games
 * stay in the view as the last read, greyed, and the banner says which
 * drive brings the files back, with a way to the locations on Inicio
 * (where a moved drive's path is updated). A status: announced politely
 * when it changes.
 */
export function OfflineBanner({ away }: { away: readonly LocationView[] }) {
  const t = useT();
  const close = useLibraryStore((s) => s.close);
  const locale = useContext(LocaleContext);
  const [picked, setPicked] = useState<string | null>(null);
  const [first] = away;
  if (!first) return null;
  // One away location of a library: its path can be updated from here
  // (a drive that came back under another name, A.2 D49).
  const one = away.length === 1 && first.id !== null ? first : null;
  async function updatePath() {
    try {
      const path = await (await getBackend()).pickFolder();
      if (path) setPicked(path);
    } catch {
      // No folder: nothing to check.
    }
  }
  const date = (l: LocationView) =>
    l.read_at && l.read_at > 0 ? formatDateTime(l.read_at, locale) : '—';
  return (
    <div
      role="status"
      className="flex items-start gap-2.5 border-b border-cr-border bg-cr-manila/25 px-4 py-2.5 text-ui text-cr-text"
    >
      <Unplug
        aria-hidden
        className="mt-0.5 size-4 shrink-0 text-cr-manila-text"
      />
      <p className="m-0 min-w-0 flex-1">
        {away.length === 1
          ? t('library.offlineBanner', {
              volume: first.label,
              date: date(first),
            })
          : t('library.offlineBannerMany', {
              count: away.length,
              volumes: away
                .map((l) =>
                  t('library.awayRead', { volume: l.label, date: date(l) }),
                )
                .join(', '),
            })}
      </p>
      {one && (
        <Button
          variant="link"
          size="sm"
          className="h-auto shrink-0 p-0 text-cr-text"
          onClick={() => void updatePath()}
        >
          {t('library.updatePath')}
        </Button>
      )}
      <Button
        variant="link"
        size="sm"
        className="h-auto shrink-0 p-0 text-cr-text"
        onClick={close}
      >
        {t('library.manageLocations')}
      </Button>
      {one && picked !== null && (
        <UpdatePathDialog
          open
          location={{ id: one.id!, label: one.label, path: one.path }}
          initialPath={picked}
          onOpenChange={(open) => {
            if (!open) setPicked(null);
          }}
        />
      )}
    </div>
  );
}
