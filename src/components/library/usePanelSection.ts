import { useEffect, useRef, type RefObject } from 'react';

import { useReducedMotion } from '@/lib/useReducedMotion';
import { useViewStore, type PanelSection } from '@/stores/viewStore';

function sectionIn(root: HTMLElement, section: PanelSection) {
  return root.querySelector<HTMLElement>(`[data-panel-section="${section}"]`);
}

/** The facts above a section load on their own, and push it down. */
const SETTLE_MS = 1500;
const HANDS = ['wheel', 'pointerdown', 'keydown'] as const;

/** Keeps `el` in place while the panel loads, until the person scrolls or
 * does anything else in it. */
function hold(host: HTMLElement, el: HTMLElement): () => void {
  const watch = new MutationObserver(() =>
    el.scrollIntoView?.({ block: 'start' }),
  );
  const stop = () => {
    watch.disconnect();
    clearTimeout(timer);
    for (const type of HANDS) host.removeEventListener(type, stop);
  };
  const timer = setTimeout(stop, SETTLE_MS);
  for (const type of HANDS)
    host.addEventListener(type, stop, { passive: true });
  watch.observe(host, { childList: true, subtree: true });
  return stop;
}

/**
 * Scrolls the panel to the section a view asked for (a click on a cover's
 * add-on summary opens it at Versión, addon views §8.2) and moves the focus
 * to its heading. The section may render after the panel (its facts load
 * on their own), so the request waits for it; it is dropped once served,
 * or when the panel opens or closes another way.
 */
export function usePanelSection(root: RefObject<HTMLElement | null>): void {
  const section = useViewStore((s) => s.panelSection);
  const clear = useViewStore((s) => s.clearPanelSection);
  const reduced = useReducedMotion();
  // It outlives the request, which is dropped as soon as it is served.
  const release = useRef<(() => void) | null>(null);
  useEffect(() => () => release.current?.(), []);
  useEffect(() => {
    const host = root.current;
    if (section === null || !host) return;
    const serve = (el: HTMLElement) => {
      el.scrollIntoView?.({
        block: 'start',
        behavior: reduced ? 'auto' : 'smooth',
      });
      const heading = el.querySelector<HTMLElement>('h2, h3, h4') ?? el;
      if (!heading.hasAttribute('tabindex')) heading.tabIndex = -1;
      heading.focus({ preventScroll: true });
      release.current?.();
      release.current = hold(host, el);
      clear();
    };
    const now = sectionIn(host, section);
    if (now) {
      serve(now);
      return;
    }
    const watch = new MutationObserver(() => {
      const el = sectionIn(host, section);
      if (!el) return;
      watch.disconnect();
      serve(el);
    });
    watch.observe(host, { childList: true, subtree: true });
    return () => watch.disconnect();
  }, [section, root, clear, reduced]);
}
