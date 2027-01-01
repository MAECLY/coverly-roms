import { TriangleAlert } from 'lucide-react';
import { useContext, type ReactNode } from 'react';

import type { FillStage } from '@/components/progress/seatQueue';
import { SeatStage } from '@/components/progress/SeatStage';
import { useStage } from '@/components/progress/useStage';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { Phase, SourceTrouble, Tally } from '@/ipc/types';
import { CATALOGUES } from '@/lib/fillOutcome';
import { cn } from '@/lib/utils';
import { counted } from '@/lib/storage';

import { spokenSource } from './fillSources';

/** What is counted in each phase, in the order it is read. The first one is
 * always said; the others, when there are any. */
const COUNTED: Record<Phase, (keyof Tally)[]> = {
  gather: ['found', 'not_searched'],
  apply: ['filled', 'replaced', 'no_art', 'failed'],
};

/** What stops an art source for a while. The ones without a key were said
 * before the search. */
const TROUBLE: Partial<Record<SourceTrouble['kind'], string>> = {
  'not-responding': 'fill.trouble.down',
  offline: 'fill.trouble.offline',
  limited: 'fill.trouble.limited',
  closed: 'fill.trouble.closed',
  exhausted: 'fill.trouble.exhausted',
  auth: 'fill.trouble.auth',
  'app-rejected': 'fill.trouble.rejected',
};

/**
 * A fill as it goes: the scene, the numbers of the host (`children`: they
 * change on every event), then the game in turn, what the others came to and
 * the sources in trouble. The name changes with the scene, or it would name
 * a game that is not the one under the line. `over`: only the picture stays,
 * beside the result.
 */
export function FillScene({
  stage,
  stopped,
  over = false,
  children,
}: {
  stage: FillStage;
  stopped: boolean;
  over?: boolean;
  children?: ReactNode;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const { shown, still } = useStage(stage, stopped);
  const { phase, tally } = stage;
  const name = stopped ? '' : shown.of.label;
  const counts = COUNTED[phase].filter((k, i) => i === 0 || tally[k] > 0);
  const said = counts
    .map((k) => counted(t, `fill.tally.${k}`, tally[k], locale))
    .join(', ');
  const troubles = stage.troubles.flatMap((x) => {
    const copy = TROUBLE[x.kind];
    return copy ? [{ id: x.source, copy }] : [];
  });
  const scene = (
    <SeatStage
      shown={shown}
      still={still}
      low={over}
      label={t(`fill.scene.${phase}`)}
    />
  );
  if (over) return scene;
  return (
    <div className="grid w-full max-w-[480px] gap-2">
      {scene}
      {children}
      <div className="flex min-w-0 items-baseline justify-between gap-4 text-dense text-cr-text-secondary">
        {name && (
          <span className="mono min-w-0 truncate" title={name}>
            {name}
          </span>
        )}
        <span className={cn('tabular-nums', name && 'shrink-0')}>
          {/* Paused, the counts of the whole job stand under these. */}
          {stopped && phase === 'apply'
            ? t('fill.scene.thisWrite', { counts: said })
            : said}
        </span>
      </div>
      {troubles.length > 0 && (
        <ul className="m-0 grid list-none gap-1 p-0 text-ui text-cr-text">
          {troubles.map(({ id, copy }) => (
            <li key={id} className="flex items-start gap-1.5">
              <TriangleAlert
                aria-hidden
                className="mt-0.5 size-3.5 shrink-0 text-cr-warning"
              />
              {t(copy, {
                source:
                  id === CATALOGUES
                    ? t('fill.catalogues')
                    : spokenSource(t, id),
              })}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
