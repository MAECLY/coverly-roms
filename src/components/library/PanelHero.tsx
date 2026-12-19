import { useEffect, useState } from 'react';

import { useArtUrl } from '@/hooks/useArtUrl';
import type { EntryView } from '@/ipc/types';
import { artMark } from '@/lib/artMarks';
import { useSettingsStore } from '@/stores/settingsStore';

const REDUCE = '(prefers-reduced-motion: reduce)';

/** Whether the system asks for less motion (follows changes live). */
function useReducedMotion(): boolean {
  const [reduce, setReduce] = useState(
    () =>
      typeof window !== 'undefined' &&
      typeof window.matchMedia === 'function' &&
      window.matchMedia(REDUCE).matches,
  );
  useEffect(() => {
    if (typeof window.matchMedia !== 'function') return;
    const mq = window.matchMedia(REDUCE);
    const on = () => setReduce(mq.matches);
    mq.addEventListener?.('change', on);
    return () => mq.removeEventListener?.('change', on);
  }, []);
  return reduce;
}

const shown = (entry: EntryView, media: 'background' | 'logo') => {
  const m = artMark(entry, media);
  return m === 'present' || m === 'kept';
};

/**
 * The panel header band (art slots D21): the game's background at 3:1 with
 * its logo bottom-left. Decorative (`aria-hidden`): the heading below stays
 * the first heading and screen readers hear nothing new. No background, no
 * band; a scrim only sits behind a logo.
 */
export function PanelHero({
  generation,
  entry,
}: {
  generation: number;
  entry: EntryView;
}) {
  const hasBackground = shown(entry, 'background');
  const hasLogo = shown(entry, 'logo');
  const background = useArtUrl(
    generation,
    entry.id,
    'background',
    hasBackground,
  );
  const logo = useArtUrl(
    generation,
    entry.id,
    'logo',
    hasBackground && hasLogo,
  );
  const animatedOn = useSettingsStore(
    (s) => s.settings?.sources.steamgriddb.animated ?? false,
  );
  const reduce = useReducedMotion();
  if (!hasBackground) return null;
  return (
    <div
      className="drawer-hero"
      aria-hidden="true"
      data-panel-section="hero"
      data-motion={animatedOn && !reduce ? 'play' : 'still'}
      data-logo={hasLogo || undefined}
    >
      {background && (
        <img
          className="drawer-hero__bg"
          src={background}
          alt=""
          draggable={false}
        />
      )}
      {hasLogo && logo && (
        <img
          className="drawer-hero__logo"
          src={logo}
          alt=""
          draggable={false}
        />
      )}
    </div>
  );
}
