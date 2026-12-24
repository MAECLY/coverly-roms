import { useContext, useState } from 'react';

import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { LocationView, OtherCovers } from '@/ipc/types';
import { closeCoversNote, coversNoteClosed } from '@/lib/coversNote';
import { useLibraryStore } from '@/stores/libraryStore';

/**
 * Why games that do have a cover say «Sin portada»: their location keeps
 * the covers in a device's layout (`Imgs/`), and the library reads all its
 * locations with its own. Opening the folder on its own shows them. One
 * note at a time, closed for good per location.
 */
export function OtherCoversNote({
  locations,
}: {
  locations: readonly LocationView[];
}) {
  const t = useT();
  const n = new Intl.NumberFormat(useContext(LocaleContext));
  const open = useLibraryStore((s) => s.open);
  const [, redraw] = useState(0);
  const found = locations.find(
    (l): l is LocationView & { id: string; other_covers: OtherCovers } =>
      l.id !== null &&
      l.state === 'online' &&
      l.other_covers !== undefined &&
      !coversNoteClosed(l.id, l.other_covers.layout),
  );
  if (!found) return null;
  const { games, layout, name } = found.other_covers;
  return (
    <Alert
      variant="info"
      className="rounded-none border-b border-b-cr-border"
      action={
        <Button
          variant="link"
          size="sm"
          className="h-auto shrink-0 p-0 text-cr-text"
          onClick={() => void open(found.path, layout)}
        >
          {t('library.otherCovers.open')}
        </Button>
      }
      onDismiss={() => {
        closeCoversNote(found.id, layout);
        redraw((k) => k + 1);
      }}
    >
      <p className="m-0 max-w-[75ch]">
        {t('library.otherCovers.body', {
          n: n.format(games),
          location: found.label,
          layout: name,
        })}
      </p>
    </Alert>
  );
}
