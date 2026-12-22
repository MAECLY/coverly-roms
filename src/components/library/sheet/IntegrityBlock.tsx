import { useContext, useEffect, useId, useState, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT, type TFunction } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError } from '@/ipc/errors';
import type { IntegrityView } from '@/ipc/libraryDTypes';
import type { EntryView, LibraryView } from '@/ipc/types';
import { formatRelative } from '@/lib/format';
import { useCheckStore } from '@/stores/checkStore';

/** The phrase after a colon: its first letter in lower case. */
function afterColon(text: string, locale: string): string {
  const [first = '', ...rest] = Array.from(text);
  return first.toLocaleLowerCase(locale) + rest.join('');
}

/** «Defectuoso: no coincide con «Super Metroid (Japan, USA)»». A verdict
 * about bytes that changed since is not repeated. */
function verdict(v: IntegrityView, t: TFunction, locale: string): string {
  if (v.stale) return t('integrity.stale');
  if (!v.status) return t('integrity.never');
  const status = t(`integrity.status.${v.status}`);
  if (!v.reason) return status;
  const reason = t(`integrity.reason.${v.reason}`, {
    dat: v.dat ?? '',
    game: v.dat_game ?? '',
  });
  return `${status}: ${afterColon(reason, locale)}`;
}

const nameOf = (rel: string) => rel.split('/').pop() || rel;

/**
 * «Integridad» in the game sheet (tanda D §8.2): what the last check said
 * against the catalogue, in words, and the files that do not match, are
 * missing or changed. Opening the sheet reads no game file; «Comprobar
 * ahora» does, and only reads.
 */
export function IntegrityBlock({
  view,
  entry,
  headingLevel = 3,
}: {
  view: LibraryView;
  entry: EntryView;
  headingLevel?: 3 | 4;
}): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const headingId = useId();
  const gameId = view.library ? (entry.game_id ?? null) : null;
  const location = view.locations[entry.location ?? 0];
  const away = location !== undefined && location.state !== 'online';
  const rev = useCheckStore((s) => s.rev);
  const running = useCheckStore((s) => s.running !== null);
  const start = useCheckStore((s) => s.start);
  const [data, setData] = useState<IntegrityView | null>(null);
  const [error, setError] = useState<string | null>(null);

  const say = (e: unknown) => {
    const err = toBackendError(e);
    return t(errorKey(err.code), { detail: err.detail ?? '' });
  };

  useEffect(() => {
    if (gameId === null) return;
    let live = true;
    void (async () => {
      try {
        const v = await (await getBackend()).gameIntegrity(gameId);
        if (live) setData(v);
      } catch (e) {
        if (live) setError(say(e));
      }
    })();
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- again when a check ends, not when the language changes
  }, [gameId, rev]);

  if (gameId === null) return null;

  async function check() {
    if (gameId === null || running) return;
    setError(null);
    try {
      await start(
        { kind: 'games', ids: [gameId] },
        { integrity: true, ra: false, downloadDats: true },
      );
    } catch (e) {
      setError(say(e));
    }
  }

  const H = headingLevel === 3 ? 'h3' : 'h4';
  const nf = new Intl.NumberFormat(locale);
  const files = data?.files ?? [];
  const missing = files.filter((f) => f.state === 'missing');
  const changed = files.filter((f) => f.state === 'changed');
  const wrong = files.filter((f) => f.state === 'mismatch');
  const counted = (key: string, count: number) =>
    count === 1 ? t(`${key}One`) : t(key, { count: nf.format(count) });
  const crc = (c: string | undefined) => (c ?? '—').toUpperCase();

  return (
    <section className="integrity-block" aria-labelledby={headingId}>
      <H id={headingId} className="game-sheet__h">
        {t('integrity.title')}
      </H>
      {data && (
        <p className="integrity-block__line">{verdict(data, t, locale)}</p>
      )}
      {data?.status === 'good' && !data.stale && data.dat_game && (
        <p className="integrity-block__line integrity-block__quiet">
          «{data.dat_game}»
        </p>
      )}
      {missing.length > 0 && (
        <p className="integrity-block__line">
          {counted('integrity.missing', missing.length)}
        </p>
      )}
      {(wrong.length > 0 || missing.length > 0) && (
        <ul className="integrity-files">
          {[...wrong, ...missing].map((f) => (
            <li key={f.rel_path} title={f.rel_path}>
              <span className="integrity-files__name">
                {nameOf(f.rel_path)}
              </span>
              <span className="integrity-files__fact">
                {f.state === 'missing'
                  ? t('integrity.fileMissing')
                  : t('integrity.fileCrc', {
                      crc: crc(f.crc32),
                      expected: crc(f.expected_crc32),
                    })}
              </span>
            </li>
          ))}
        </ul>
      )}
      {changed.length > 0 && (
        <p className="integrity-block__line integrity-block__quiet">
          {counted('integrity.changed', changed.length)}
        </p>
      )}
      {away && location && (
        <p className="ra-block__offline">
          {t('integrity.offlineNote', { volume: location.label })}
        </p>
      )}
      {error && (
        <p role="alert" className="ra-block__error">
          {error}
        </p>
      )}
      <div className="integrity-block__actions">
        <Button
          variant="ghost"
          size="sm"
          disabled={away}
          // Another check runs, maybe this one: it keeps the focus.
          aria-disabled={running || undefined}
          className="aria-disabled:opacity-60"
          onClick={() => void check()}
        >
          {t('integrity.checkNow')}
        </Button>
        {data?.checked_at !== undefined && (
          <span className="ra-block__when">
            {t('integrity.checkedAt', {
              when: formatRelative(data.checked_at * 1000, locale),
            })}
          </span>
        )}
      </div>
    </section>
  );
}
