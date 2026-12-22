import { useContext, useEffect, useRef } from 'react';

import { toast } from '@/components/ui/toaster';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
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
    say.current = ({ summary: s }) => {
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
      const library = Boolean(useLibraryStore.getState().view?.library);
      toast(
        t('check.done', {
          total: n.format(s.checked),
          good: n.format(s.good),
          bad: n.format(s.bad),
          unknown: n.format(s.unknown),
        }),
        {
          duration: TOAST_MS,
          ...(s.bad > 0 && library
            ? { action: { label: t('check.seeBad'), onClick: showBad } }
            : {}),
        },
      );
    };
  }, [t, locale]);
  useEffect(() => {
    let alive = true;
    let off: (() => void) | undefined;
    void (async () => {
      try {
        const release = await (
          await getBackend()
        ).onLibraryCheck(
          (e) => useCheckStore.getState().onProgress(e),
          (e) => {
            useCheckStore.getState().onDone(e);
            void useCollectionsStore.getState().reloadFacts();
            say.current(e);
          },
        );
        if (alive) off = release;
        else release();
      } catch {
        // Without events the check still runs; the sheet shows its result.
      }
    })();
    return () => {
      alive = false;
      off?.();
    };
  }, []);
  return null;
}
