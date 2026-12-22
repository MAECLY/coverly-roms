import { useContext, type JSX } from 'react';

import { Tip } from '@/components/library/Tip';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { LocationStorage } from '@/ipc/types';
import { formatDate, formatDecimalSize } from '@/lib/format';
import { otherBytes, segments } from '@/lib/storage';

const pct = (part: number) => `${(part * 100).toFixed(3)}%`;

/**
 * The disk of a location, drawn as a shelf board (storage spec §7): your
 * games, everything else and what is free. Every figure is also written
 * under it, so colour is never the only signal; a disk that is away is
 * outlined, with the figures it had when it was last seen.
 */
export function DiskBar({
  location,
}: {
  location: LocationStorage;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const size = (n: number) => formatDecimalSize(n, locale);
  const away = location.root.state !== 'online';
  const s = segments(location);
  const other = otherBytes(location);
  if (!s || !location.disk || other === null)
    return (
      <p className="storage-figures m-0">
        <span>
          {t('storage.bar.games')} <strong>{size(location.games_bytes)}</strong>
        </span>
        <span>{t('storage.bar.unknown')}</span>
      </p>
    );
  const free = t('storage.bar.freeOf', {
    free: size(location.disk.free),
    total: size(location.disk.total),
  });
  return (
    <>
      <div
        role="img"
        aria-label={t('storage.bar.alt', {
          games: size(location.games_bytes),
          other: size(other),
          free: size(location.disk.free),
          total: size(location.disk.total),
        })}
        className="disk-bar"
        data-away={away || undefined}
      >
        {s.games > 0 && (
          <span
            className="disk-bar__part"
            data-part="games"
            style={{ width: pct(s.games) }}
          />
        )}
        {s.other > 0 && (
          <span
            className="disk-bar__part"
            data-part="other"
            style={{ width: pct(s.other) }}
          />
        )}
      </div>
      <p className="storage-figures m-0" data-away={away || undefined}>
        <span>
          <i aria-hidden className="disk-key" data-part="games" />
          {t('storage.bar.games')} <strong>{size(location.games_bytes)}</strong>
        </span>
        <Tip content={t('storage.bar.otherHint')}>
          <button type="button" className="storage-hinted">
            <i aria-hidden className="disk-key" data-part="other" />
            {t('storage.bar.other')} <strong>{size(other)}</strong>
          </button>
        </Tip>
        <span>
          <i aria-hidden className="disk-key" data-part="free" />
          {t('storage.bar.free')} <strong>{free}</strong>
          {location.disk_seen_at !== null &&
            `, ${t('storage.bar.seen', {
              date: formatDate(location.disk_seen_at, locale),
            })}`}
        </span>
      </p>
    </>
  );
}
