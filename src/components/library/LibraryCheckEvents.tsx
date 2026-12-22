import { useContext, useEffect, useRef } from 'react';

import { toast } from '@/components/ui/toaster';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError } from '@/ipc/errors';
import type { CheckDoneEvent } from '@/ipc/libraryDTypes';
import { useCheckStore } from '@/stores/checkStore';
import { useCollectionsStore } from '@/stores/collectionsStore';
import { useFilterStore } from '@/stores/filterStore';
import { useLibraryStore } from '@/stores/libraryStore';
import { useNavStore } from '@/stores/navStore';
import { useViewStore } from '@/stores/viewStore';

const TOAST_MS = 10_000;

/** «Ver defectuosos»: the library, every game, only the bad ones. */
function showBad() {
  const nav = useNavStore.getState();
  if (nav.screen === 'settings') nav.closeSettings();
  const view = useViewStore.getState();
  view.closeFullSheet();
  view.setScope({ kind: 'all' });
  const filters = useFilterStore.getState();
  filters.reset();
  filters.toggleIntegrity('bad');
}

/**
 * The library check's events for the whole app, whatever screen shows
 * (tanda D §8.3): progress into the store, and at the end the facts
 * again and a toast with the counts, with «Ver defectuosos» when there
 * are any. Renders nothing.
 */
export function LibraryCheckEvents(): null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const say = useRef<(e: CheckDoneEvent) => void>(() => undefined);
  useEffect(() => {
    say.current = ({ summary: s, ra_error }) => {
      if (s.cancelled) {
        toast(t('check.cancelled'));
        return;
      }
      // Rust answers an empty summary when it could not start reading.
      if (s.checked === 0 && s.offline_skipped === 0) {
        toast.error(t('check.failed'));
        return;
      }
      const n = new Intl.NumberFormat(locale);
      const counted = (key: string, count: number) =>
        count === 1 ? t(`${key}One`) : t(key, { count: n.format(count) });
      const { asked } = useCheckStore.getState();
      const integrity = asked?.opts.integrity ?? true;
      // One game, from its sheet: the verdict, with nothing to go and see.
      const one =
        integrity &&
        asked?.scope.kind === 'games' &&
        asked.scope.ids.length === 1 &&
        s.checked === 1;
      const status = s.good > 0 ? 'good' : s.bad > 0 ? 'bad' : 'unknown';
      const text = !integrity
        ? counted('check.doneRa', s.checked)
        : one
          ? t('check.doneGame', { status: t(`check.game.${status}`) })
          : t('check.done', {
              total: counted('check.nChecked', s.checked),
              good: counted('check.nGood', s.good),
              bad: counted('check.nBad', s.bad),
              unknown: counted('check.nUnknown', s.unknown),
            });
      const missing = (why: string) => {
        const { code } = toBackendError({ code: why });
        const reason = code === 'unknown' ? '' : t(errorKey(code));
        return `${t('check.raMissing')} ${reason}`.trim();
      };
      const library = Boolean(useLibraryStore.getState().view?.library);
      toast(text, {
        duration: TOAST_MS,
        ...(ra_error ? { description: missing(ra_error) } : {}),
        ...(s.bad > 0 && library && !one
          ? { action: { label: t('check.seeBad'), onClick: showBad } }
          : {}),
      });
    };
  }, [t, locale]);
  useEffect(() => {
    let alive = true;
    const off: (() => void)[] = [];
    const keep = (release: () => void) => {
      if (alive) off.push(release);
      else release();
    };
    void (async () => {
      try {
        const b = await getBackend();
        keep(
          await b.onLibraryCheck(
            (e) => useCheckStore.getState().onProgress(e),
            (e) => {
              useCheckStore.getState().onDone(e);
              void useCollectionsStore.getState().reloadFacts();
              say.current(e);
            },
          ),
        );
        // After a scan: the tiles, the filters and an open sheet again.
        keep(
          await b.onAchievementsChanged(() => {
            useCheckStore.getState().onAchievements();
            void useCollectionsStore.getState().reloadFacts();
          }),
        );
      } catch {
        // Without events the check still runs; the sheet shows its result.
      }
    })();
    return () => {
      alive = false;
      for (const release of off) release();
    };
  }, []);
  return null;
}
