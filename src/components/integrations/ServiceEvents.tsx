import { useEffect, useRef, useState, type JSX } from 'react';

import { changesOf } from '@/lib/services';
import { useIntegrationsStore } from '@/stores/integrationsStore';

import { nowSeconds, readServices, useTexts } from './useServices';

/**
 * Follows how the services stand for the whole app, and says once, for
 * who listens to the screen, that one failed or recovered by itself
 * (integration status spec §7). A check the person started is said by its
 * toast; growing old is never said.
 */
export function ServiceEvents(): JSX.Element {
  const [news, setNews] = useState('');
  const texts = useTexts(0);
  const latest = useRef(texts);
  useEffect(() => {
    latest.current = texts;
  }, [texts]);

  useEffect(() => {
    let alive = true;
    let off: (() => void) | undefined;
    void useIntegrationsStore
      .getState()
      .connect()
      .then(
        (release) => {
          if (alive) off = release;
          else release();
        },
        () => undefined,
      );
    return () => {
      alive = false;
      off?.();
    };
  }, []);

  useEffect(() => {
    let before = readServices();
    return useIntegrationsStore.subscribe((s, was) => {
      if (s.views === was.views) return;
      const now = nowSeconds();
      const after = readServices(now);
      const said =
        s.busy || was.views === null
          ? []
          : changesOf(before, after, { ...latest.current, now });
      before = after;
      if (said.length > 0) setNews(said.join(' '));
    });
  }, []);

  return (
    <p className="sr-only" aria-live="polite" data-testid="service-news">
      {news}
    </p>
  );
}
