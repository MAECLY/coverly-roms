import { Trophy, TriangleAlert } from 'lucide-react';
import type { JSX } from 'react';

import { useT } from '@/i18n/useT';
import type { RaFactsView } from '@/ipc/collectionTypes';
import { useSettingsStore } from '@/stores/settingsStore';

export type AchievementMark = 'has' | 'complete' | 'unsupported-version';

/** Which mark a game's achievements earn on a tile (spec T9): a trophy
 * outline when it has achievements, filled when all are earned, a warning
 * for a version RetroAchievements does not know; nothing else (a tile is
 * not a status board). The completed check (tanda C) wins the slot. */
// eslint-disable-next-line react-refresh/only-export-components -- the rule beside the glyph it drives
export function achievementMark(
  ra: RaFactsView | undefined,
  completed: boolean,
): AchievementMark | null {
  if (completed || !ra) return null;
  if (ra.state === 'has-achievements') return ra.complete ? 'complete' : 'has';
  if (ra.state === 'unsupported-version') return 'unsupported-version';
  return null;
}

/** The 12 px mark itself, named for screen readers; nothing while
 * «Activar logros» is off. */
export function AchievementGlyph({
  ra,
  completed,
}: {
  ra: RaFactsView | undefined;
  completed: boolean;
}): JSX.Element | null {
  const t = useT();
  const on = useSettingsStore(
    (s) => s.settings?.sources.achievements.retroachievements ?? false,
  );
  const mark = on ? achievementMark(ra, completed) : null;
  if (!mark) return null;
  const label =
    mark === 'complete'
      ? t('ra.tileComplete')
      : mark === 'has'
        ? t('ra.tileHas')
        : t('ra.tileUnsupported');
  return (
    <span
      className="achievement-glyph"
      data-mark={mark}
      role="img"
      aria-label={label}
      title={label}
    >
      {mark === 'unsupported-version' ? (
        <TriangleAlert aria-hidden />
      ) : (
        <Trophy
          aria-hidden
          fill={mark === 'complete' ? 'currentColor' : 'none'}
        />
      )}
    </span>
  );
}
