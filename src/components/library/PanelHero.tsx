import { useArtUrl } from '@/hooks/useArtUrl';
import type { EntryView } from '@/ipc/types';
import { artMark } from '@/lib/artMarks';
import { useReducedMotion } from '@/lib/useReducedMotion';
import { useSettingsStore } from '@/stores/settingsStore';

const shown = (entry: EntryView, media: 'background' | 'logo') => {
  const m = artMark(entry, media);
  return m === 'present' || m === 'kept';
};

/**
 * The panel header band (art slots D21): the game's background at 3:1 (or
 * 16:9 when backgrounds are cropped) with its logo bottom-left. Decorative (`aria-hidden`): the heading below stays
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
  const animatedOn = useSettingsStore(
    (s) => s.settings?.sources.steamgriddb.animated ?? false,
  );
  // «Recortar a 16:9» shows the centre of the background at 16:9, like the
  // file written to a 16:9 folder; the cached original stays whole.
  const crop = useSettingsStore(
    (s) => s.settings?.art.backgrounds === 'crop-16x9',
  );
  const reduce = useReducedMotion();
  // An animated background moves only with animated art on and motion
  // allowed; otherwise its first frame (D12).
  const still = !animatedOn || reduce;
  const background = useArtUrl(
    generation,
    entry.id,
    'background',
    hasBackground,
    still,
  );
  const logo = useArtUrl(
    generation,
    entry.id,
    'logo',
    hasBackground && hasLogo,
    still,
  );
  if (!hasBackground) return null;
  return (
    <div
      className="drawer-hero"
      aria-hidden="true"
      data-panel-section="hero"
      data-motion={still ? 'still' : 'play'}
      data-fit={crop ? 'crop-16x9' : undefined}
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
