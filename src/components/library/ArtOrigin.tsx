import { ExternalLink } from 'lucide-react';
import { useContext, useState } from 'react';

import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import type { ArtOriginView } from '@/ipc/types';
import { formatSize } from '@/lib/format';

import { languageName } from './sheet/format';
import { sourceName } from './sourceName';

/** Where the image of the open slot came from (sources tanda 2 §7): its
 * source, language and format, its size, and the image at its source.
 * A file somebody changed later keeps only its history. */
export function ArtOrigin({
  generation,
  entryId,
  origin: o,
}: {
  generation: number;
  entryId: number;
  origin: ArtOriginView;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [error, setError] = useState<BackendError | null>(null);
  const source = sourceName(t, o.source);
  const from = o.author
    ? t('art.origin.fromBy', { source, author: o.author })
    : t('art.origin.from', { source });
  const open = async () => {
    setError(null);
    try {
      await (await getBackend()).openArtOrigin(generation, entryId, o.slot);
    } catch (e) {
      setError(toBackendError(e));
    }
  };
  return (
    <div className="art-origin">
      <p>
        {[
          from,
          o.language && languageName(o.language, locale),
          !o.changed && (o.format === 'jpg' ? 'JPEG' : 'PNG'),
        ]
          .filter(Boolean)
          .join(' · ')}
      </p>
      <p>
        {o.changed
          ? t('art.origin.changed')
          : `${t('drawer.gallery.size', {
              w: String(o.size[0]),
              h: String(o.size[1]),
            })} · ${formatSize(o.bytes, locale)}`}
      </p>
      {o.link && (
        <Button
          variant="link"
          size="sm"
          className="h-auto justify-self-start p-0"
          onClick={() => void open()}
        >
          {t('art.origin.open')}
          <ExternalLink aria-hidden />
        </Button>
      )}
      {error && (
        <p role="alert" className="text-cr-danger">
          {t(errorKey(error.code), { detail: error.detail ?? '' })}
        </p>
      )}
    </div>
  );
}
