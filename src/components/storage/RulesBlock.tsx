import { useContext, useState, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { StorageView } from '@/ipc/types';
import { counted, nameList } from '@/lib/storage';
import { useMyLibraryStore } from '@/stores/myLibraryStore';
import { useStorageStore } from '@/stores/storageStore';

import { RuleDialog } from './RuleDialog';

/**
 * Where new games go (S24, S25): one sentence per location. The rules act
 * on imports only, so what is already elsewhere is offered as a move.
 */
export function RulesBlock({
  view,
  onMove,
}: {
  view: StorageView;
  onMove(games: readonly string[], to: string): void;
}): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const names = useMyLibraryStore((s) => s.systemNames);
  const [editing, setEditing] = useState(false);
  const { locations, rules, misplaced } = view;
  const main = locations.find((l) => l.root.main) ?? locations[0];
  if (locations.length < 2 || !main) return null;

  const systemName = (id: string) => names[id] ?? id;
  const label = (id: string) =>
    locations.find((l) => l.root.id === id)?.label ?? id;
  const online = (id: string) =>
    locations.find((l) => l.root.id === id)?.root.state === 'online';
  const groups = locations.flatMap((l) => {
    const systems = rules
      .filter((r) => r.root_id === l.root.id)
      .map((r) => systemName(r.system_id));
    return systems.length > 0 ? [{ location: l, systems }] : [];
  });
  const rootOf = new Map(view.games.map((g) => [g.id, g.root_id]));

  return (
    <section aria-labelledby="storage-rules" className="storage-section">
      <div className="flex items-center gap-3">
        <h2
          id="storage-rules"
          className="m-0 text-dense font-semibold text-cr-text"
        >
          {t('storage.rules.title')}
        </h2>
        <Button
          size="sm"
          variant="outline"
          onClick={() => {
            // A refusal of something else is not this dialog's.
            useStorageStore.getState().clearError();
            setEditing(true);
          }}
        >
          {t('storage.rules.change')}
        </Button>
      </div>
      <ul className="storage-rules">
        {groups.map(({ location: l, systems }) => (
          <li key={l.root.id}>
            {t(
              systems.length === 1
                ? 'storage.rules.someOne'
                : 'storage.rules.some',
              { systems: nameList(systems, locale), name: l.label },
            )}
            {l.root.state !== 'online' && (
              <p>{t('storage.rules.away', { name: l.label })}</p>
            )}
          </li>
        ))}
        <li>
          {t(groups.length > 0 ? 'storage.rules.rest' : 'storage.rules.all', {
            name: main.label,
          })}
          {main.root.state !== 'online' && (
            <p>{t('storage.rules.mainAway', { name: main.label })}</p>
          )}
        </li>
      </ul>
      {misplaced.map((m) => {
        const from = [
          ...new Set(
            m.games.flatMap((id) => {
              const root = rootOf.get(id);
              return root ? [root] : [];
            }),
          ),
        ];
        const n = m.games.length;
        return (
          <div key={m.system_id} className="storage-misplaced">
            <span>
              {counted(t, 'storage.rules.misplaced', n, locale, {
                system: systemName(m.system_id),
                from: nameList(from.map(label), locale),
              })}
            </span>
            {online(m.to) && from.some(online) && (
              <Button size="sm" onClick={() => onMove(m.games, m.to)}>
                {t(n === 1 ? 'storage.rules.moveOne' : 'storage.rules.move')}
              </Button>
            )}
          </div>
        );
      })}
      {editing && (
        <RuleDialog
          view={view}
          main={main.label}
          onClose={() => setEditing(false)}
        />
      )}
    </section>
  );
}
