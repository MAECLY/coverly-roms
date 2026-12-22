import { Search } from 'lucide-react';
import {
  useCallback,
  useContext,
  useDeferredValue,
  useMemo,
  useState,
  type JSX,
  type RefObject,
} from 'react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { NativeSelect } from '@/components/ui/select';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@/components/ui/toggle-group';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { GameStorage } from '@/ipc/types';
import { formatDecimalSize } from '@/lib/format';
import { counted, filterGames, sortGames } from '@/lib/storage';
import { useMyLibraryStore } from '@/stores/myLibraryStore';
import { useStorageStore } from '@/stores/storageStore';

import { GamesTable } from './GamesTable';
import { SystemsTable } from './SystemsTable';

const NONE: readonly GameStorage[] = [];

/** What each game or system takes: search, filters, order, and the games
 * picked with what they add up to. */
export function GamesSection({
  scroller,
  onMove,
  onShow,
}: {
  /** The element that scrolls the page. */
  scroller: RefObject<HTMLElement | null>;
  /** Null: there is nowhere to move games to. */
  onMove: ((ids: string[]) => void) | null;
  onShow(game: GameStorage): void;
}): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const view = useStorageStore((s) => s.view);
  const query = useStorageStore((s) => s.query);
  const system = useStorageStore((s) => s.system);
  const location = useStorageStore((s) => s.location);
  const sort = useStorageStore((s) => s.sort);
  const selected = useStorageStore((s) => s.selected);
  const names = useMyLibraryStore((s) => s.systemNames);
  const store = useStorageStore.getState;
  const [by, setBy] = useState<'games' | 'systems'>('games');
  const words = useDeferredValue(query);

  const systemName = useCallback((id: string) => names[id] ?? id, [names]);
  const all = view?.games ?? NONE;
  const systems = useMemo(() => {
    const { compare } = new Intl.Collator(locale, { sensitivity: 'base' });
    return [...new Set(all.map((g) => g.system_id))].sort((a, b) =>
      compare(systemName(a), systemName(b)),
    );
  }, [all, systemName, locale]);
  const games = useMemo(() => {
    const labels = new Map(view?.locations.map((l) => [l.root.id, l.label]));
    return sortGames(
      filterGames(all, { query: words, system, location }),
      sort,
      { system: systemName, location: (id) => labels.get(id) ?? id },
      locale,
    );
  }, [all, view, words, system, location, sort, systemName, locale]);
  const picked = useMemo(
    () => all.filter((g) => selected.has(g.id)),
    [all, selected],
  );

  if (!view || all.length === 0) return null;

  function clearFilters() {
    store().setQuery('');
    store().setSystem(null);
    store().setLocation(null);
  }

  return (
    <section aria-labelledby="storage-games" className="storage-section">
      <div className="storage-tools">
        <h2 id="storage-games">{t('storage.games.heading')}</h2>
        <SegmentedControl
          aria-label={t('storage.games.show')}
          value={by}
          onValueChange={(v) => setBy(v as typeof by)}
        >
          <SegmentedControlItem value="games">
            {t('storage.games.title')}
          </SegmentedControlItem>
          <SegmentedControlItem value="systems">
            {t('storage.games.systems')}
          </SegmentedControlItem>
        </SegmentedControl>
        {view.locations.length > 1 && (
          <NativeSelect
            className="w-[12.5rem]"
            aria-label={t('storage.games.location')}
            value={location ?? ''}
            onChange={(e) => store().setLocation(e.target.value || null)}
          >
            <option value="">{t('storage.games.allLocations')}</option>
            {view.locations.map((l) => (
              <option key={l.root.id} value={l.root.id}>
                {l.label}
              </option>
            ))}
          </NativeSelect>
        )}
        {by === 'games' && (
          <>
            <NativeSelect
              className="w-[12.5rem]"
              aria-label={t('storage.games.system')}
              value={system ?? ''}
              onChange={(e) => store().setSystem(e.target.value || null)}
            >
              <option value="">{t('storage.games.allSystems')}</option>
              {systems.map((id) => (
                <option key={id} value={id}>
                  {systemName(id)}
                </option>
              ))}
            </NativeSelect>
            <span className="storage-tools__search">
              <Search aria-hidden />
              <Input
                type="search"
                aria-label={t('storage.games.search')}
                placeholder={t('storage.games.searchPlaceholder')}
                value={query}
                onChange={(e) => store().setQuery(e.target.value)}
              />
            </span>
          </>
        )}
      </div>
      {by === 'systems' ? (
        <SystemsTable
          systems={view.systems}
          location={location}
          systemName={systemName}
          onChoose={(id) => {
            store().setSystem(id);
            store().setQuery('');
            setBy('games');
          }}
        />
      ) : games.length === 0 ? (
        <div className="flex flex-wrap items-center gap-3 py-6 text-ui">
          <span>{t('storage.games.none')}</span>
          <Button variant="link" size="sm" onClick={clearFilters}>
            {t('storage.games.clearFilters')}
          </Button>
        </div>
      ) : (
        <GamesTable
          games={games}
          locations={view.locations}
          systemName={systemName}
          sort={sort}
          onSort={store().sortBy}
          selected={selected}
          onPick={store().pick}
          onShow={onShow}
          scroller={scroller}
        />
      )}
      <p className="m-0 text-ui text-cr-text-secondary">
        {t('storage.games.saves')}
      </p>
      {picked.length > 0 && (
        <section
          aria-label={t('storage.games.selection')}
          className="storage-selection"
        >
          <span aria-live="polite">
            {counted(t, 'storage.games.picked', picked.length, locale)}
            {', '}
            <strong>
              {formatDecimalSize(
                picked.reduce((n, g) => n + g.bytes, 0),
                locale,
              )}
            </strong>
          </span>
          <Button variant="ghost" onClick={store().clearPicked}>
            {t('storage.games.clear')}
          </Button>
          {onMove && (
            <Button
              variant="primary"
              onClick={() => onMove(picked.map((g) => g.id))}
            >
              {t('storage.games.move')}
            </Button>
          )}
        </section>
      )}
    </section>
  );
}
