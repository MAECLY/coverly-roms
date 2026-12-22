import { useContext, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { GameStorage, PartSize } from '@/ipc/types';
import { formatDecimalSize } from '@/lib/format';
import { counted, shownParts } from '@/lib/storage';

/** What fills a game (or a system), as one thin strip. The figures are in
 * the opened row, so it is only a hint and says nothing by itself. */
export function PartsStrip({
  parts,
}: {
  parts: readonly PartSize[];
}): JSX.Element {
  const shown = shownParts(parts);
  const total = shown.reduce((n, p) => n + p.bytes, 0);
  return (
    <span aria-hidden className="parts-strip">
      {shown.map((p) => (
        <i
          key={p.part}
          data-part={p.part}
          style={{ width: `${((p.bytes / total) * 100).toFixed(3)}%` }}
        />
      ))}
    </span>
  );
}

/** One game's parts with their sizes, the empty ones left out. */
export function PartsBreakdown({
  game,
  onShow,
}: {
  game: GameStorage;
  onShow(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const size = (n: number) => formatDecimalSize(n, locale);
  const parts = shownParts(game.parts);
  return (
    <div className="parts">
      {game.measured ? (
        <table
          className="parts__table"
          aria-label={t('storage.games.partsOf', { name: game.title })}
        >
          <thead>
            <tr>
              <th scope="col">{t('storage.games.part')}</th>
              <th scope="col">{t('storage.games.files')}</th>
              <th scope="col">{t('storage.games.size')}</th>
            </tr>
          </thead>
          <tbody>
            {parts.map((p) => (
              <tr key={p.part}>
                <th scope="row">
                  <i aria-hidden className="parts__key" data-part={p.part} />
                  {t(`storage.part.${p.part}`)}
                </th>
                <td>{counted(t, 'storage.games.nFiles', p.files, locale)}</td>
                <td>{size(p.bytes)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <p className="parts__note">{t('storage.games.unmeasured')}</p>
      )}
      {parts
        .filter((p) => p.shared > 0)
        .map((p) => (
          <p key={p.part} className="parts__note">
            {t('storage.games.shared', {
              name: t(`storage.part.${p.part}`),
              size: size(p.shared),
            })}
          </p>
        ))}
      <div className="parts__foot">
        <Button variant="link" size="sm" onClick={onShow}>
          {t('storage.games.reveal')}
        </Button>
      </div>
    </div>
  );
}
