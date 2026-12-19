import { useArtUrl } from '@/hooks/useArtUrl';
import type { EntryView } from '@/ipc/types';
import { artMark } from '@/lib/artMarks';
import { useReducedMotion } from '@/lib/useReducedMotion';
import { useSettingsStore } from '@/stores/settingsStore';

import { HeroImage } from './HeroImage';

const shown = (entry: EntryView, media: 'background' | 'logo') => {
  const m = artMark(entry, media);
  return m === 'present' || m === 'kept';
};

/**
 * The panel header band (art slots D21): the game's background with its
 * logo bottom-left. «Enteros» shows the whole image (the band takes its
 * ratio, never taller than 16:9, letterboxed past that); «Recortados a
 * 16:9» shows its centre at 16:9, like the file written to a 16:9 folder.
 * Decorative (`aria-hidden`): the heading below stays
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
    <HeroImage
      background={background}
      logo={logo}
      hasLogo={hasLogo}
      crop={crop}
      still={still}
    />
  );
}
