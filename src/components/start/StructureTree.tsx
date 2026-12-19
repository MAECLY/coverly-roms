import { useId } from 'react';

import { useT } from '@/i18n/useT';
import type { SystemInfo } from '@/ipc/types';
import { treeSystems } from '@/lib/onboarding';

export interface StructureTreeProps {
  /** System ids picked so far, in the order they were picked. */
  picked: readonly string[];
  systems: readonly SystemInfo[];
}

/**
 * «Así se organiza cada juego» (library A.2 D51): one modern system's game
 * folder and one retro system's loose game, with what each part is for.
 * It explains a shape, so it names the systems as people know them.
 */
export function StructureTree({ picked, systems }: StructureTreeProps) {
  const t = useT();
  const id = useId();
  const { modern, modernExt, retro, retroExt } = treeSystems(picked, systems);
  const game = t('onboard.fresh.tree.game');
  const rows: [depth: number, path: string, note?: string][] = [
    [0, `${modern}/`],
    [1, `${game}/`, t('onboard.fresh.tree.folder')],
    [2, `${game}.${modernExt}`, t('onboard.fresh.tree.base')],
    [2, 'Updates/', t('onboard.fresh.tree.updates')],
    [2, 'DLC/', t('onboard.fresh.tree.dlc')],
    [2, 'Mods/  Cheats/', t('onboard.fresh.tree.mods')],
    [2, 'Extras/', t('onboard.fresh.tree.extras')],
    [2, 'Saves/', t('onboard.fresh.tree.saves')],
    [0, `${retro}/`],
    [1, `${game} (USA).${retroExt}`, t('onboard.fresh.tree.retro')],
  ];
  return (
    <figure aria-labelledby={id} className="m-0 flex flex-col gap-2">
      <figcaption id={id} className="text-ui font-semibold text-cr-text">
        {t('onboard.fresh.treeTitle')}
      </figcaption>
      <dl className="m-0 grid grid-cols-[minmax(0,max-content)_minmax(0,1fr)] gap-x-6 gap-y-1 rounded-md border border-cr-border bg-cr-bg px-4 py-3">
        {rows.map(([depth, path, note]) => (
          <div key={`${depth}-${path}`} className="contents">
            <dt
              className="truncate font-mono text-caption text-cr-text"
              style={{ paddingLeft: `${depth * 1.25}rem` }}
            >
              {path}
            </dt>
            <dd className="m-0 truncate text-caption text-cr-text-secondary">
              {note ?? ''}
            </dd>
          </div>
        ))}
      </dl>
    </figure>
  );
}
