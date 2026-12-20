import { ArrowDown, ArrowUp, MoreHorizontal, Plus, Trash2 } from 'lucide-react';
import { useContext, useMemo, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useArtUrl } from '@/hooks/useArtUrl';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import type {
  CollectionSort,
  CollectionView,
  ShelfView,
} from '@/ipc/collectionTypes';
import type { EntryView } from '@/ipc/types';
import { collectionName } from '@/lib/collectionName';
import { formatRelative } from '@/lib/format';
import {
  BUILTIN,
  buildShelves,
  heroOf,
  inputs,
  present,
  type Builtin,
} from '@/lib/showcase';
import { titleWithoutRegions } from '@/lib/tileLabel';
import { useReducedMotion } from '@/lib/useReducedMotion';
import { NO_MEMBERSHIP, useCollectionsStore } from '@/stores/collectionsStore';
import { useLibraryStore } from '@/stores/libraryStore';
import { useSettingsStore } from '@/stores/settingsStore';
import { useViewStore } from '@/stores/viewStore';

import { useCollectionActions } from '../collections/useCollectionActions';
import { HeroImage } from '../HeroImage';
import { playedAgo } from '@/lib/playTime';

import { ShelvesView, type ShelfExtras } from './ShelvesView';
import type { ViewProps } from './types';

const DEFAULT_SORT: Record<Builtin | 'collection', CollectionSort> = {
  continue: { field: 'last-played', dir: 'desc' },
  recent: { field: 'added', dir: 'desc' },
  favorites: { field: 'name', dir: 'asc' },
  'missing-cover': { field: 'name', dir: 'asc' },
  collection: { field: 'name', dir: 'asc' },
};

/**
 * The Vitrina (tanda 3.3 K14, §9.7): the newest game of the first shelf
 * that has a background as a hero, then the shelves, each an Estantes
 * row with its own menu. Library mode only.
 */
export function ShowcaseView(props: ViewProps): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const view = useLibraryStore((s) => s.view);
  const shelves = useCollectionsStore((s) => s.shelves);
  const collections = useCollectionsStore((s) => s.collections);
  const facts = useCollectionsStore((s) => s.facts);
  const actions = useCollectionActions();
  const membership = props.content?.membership ?? NO_MEMBERSHIP;
  // Without a clock nothing is recent.
  const now = props.content?.now ?? 0;

  const label = useMemo(
    () => (sh: ShelfView, c: CollectionView | undefined) =>
      sh.key === 'continue'
        ? t('showcase.continue')
        : sh.key === 'recent'
          ? t('showcase.recent')
          : sh.key === 'missing-cover'
            ? t('showcase.missingCover')
            : c
              ? collectionName(c, t)
              : sh.key,
    [t],
  );
  const built = useMemo(
    () =>
      view
        ? buildShelves(
            shelves,
            collections,
            props.entries,
            view,
            membership,
            now,
            (e) => (e.game_id ? facts[e.game_id]?.year : undefined),
            label,
            (e) => (e.game_id ? facts[e.game_id]?.play : undefined),
          )
        : [],
    [shelves, collections, props.entries, view, membership, now, facts, label],
  );
  const entries = useMemo(() => built.flatMap((b) => b.entries), [built]);
  const sections = useMemo(() => built.map((b) => b.section), [built]);

  // The hero: the newest game of the first shelf with a background.
  const hero = useMemo(() => heroOf(built), [built]);

  const save = (next: ShelfView[], text?: string) =>
    void actions.run(
      async () => (await getBackend()).setShowcaseShelves(inputs(next)),
      text,
    );
  const ordered = [...shelves].sort((a, b) => a.position - b.position);
  const move = (key: string, dir: -1 | 1) => {
    const i = ordered.findIndex((s) => s.key === key);
    const j = i + dir;
    if (i < 0 || j < 0 || j >= ordered.length) return;
    const next = [...ordered];
    [next[i], next[j]] = [next[j]!, next[i]!];
    save(next);
  };
  const remove = (key: string, name: string) =>
    save(
      ordered.filter((s) => s.key !== key),
      t('showcase.removed', { name }),
    );

  const shown = new Set(shelves.map((s) => s.key));
  const addable: { key: string; label: string; collection?: CollectionView }[] =
    [
      ...BUILTIN.filter((k) => !shown.has(k)).map((k) => ({
        key: k,
        label:
          k === 'continue'
            ? t('showcase.continue')
            : k === 'recent'
              ? t('showcase.recent')
              : k === 'missing-cover'
                ? t('showcase.missingCover')
                : t('collections.favorites'),
      })),
      ...collections
        .filter((c) => c.kind !== 'system' && !shown.has(`c:${c.id}`))
        .sort((a, b) => a.position - b.position)
        .map((c) => ({ key: `c:${c.id}`, label: c.name, collection: c })),
    ];
  const add = (key: string, c: CollectionView | undefined) =>
    save([
      ...ordered,
      {
        key,
        ...(c ? { collection_id: c.id } : {}),
        sort: c
          ? c.sort
          : (DEFAULT_SORT[key as Builtin] ?? DEFAULT_SORT.collection),
        position: ordered.length,
      },
    ]);

  const extras: ShelfExtras = {
    label: t('layouts.announce', { view: t('showcase.name') }),
    // «Seguir jugando»: how long ago each game was last played (C18).
    caption: (section, entry) => {
      if (section.key !== 'continue' || !entry.game_id) return undefined;
      const at = facts[entry.game_id]?.play?.last_played;
      return at === undefined
        ? undefined
        : t('showcase.playedAgo', {
            when: playedAgo(at, now, locale),
          });
    },
    empty: (section) => {
      const b = built.find((x) => x.section.key === section.key);
      return b?.shelf.key === 'continue'
        ? t('showcase.emptyContinue')
        : b?.shelf.key === 'recent'
          ? t('showcase.emptyRecent')
          : b?.shelf.key === 'favorites'
            ? t('showcase.emptyFavorites')
            : t('collections.dropHere');
    },
    header: (section, index) => {
      const b = built[index];
      if (!b) return null;
      const name = section.label;
      const pinned = b.shelf.key.startsWith('c:');
      const pos = ordered.findIndex((s) => s.key === b.shelf.key);
      return (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon-sm"
              className="shelf__menu"
              aria-label={t('showcase.shelfMenu', { name })}
              onKeyDown={(ev) => {
                if (!ev.altKey || ev.metaKey || ev.ctrlKey) return;
                if (ev.key !== 'ArrowUp' && ev.key !== 'ArrowDown') return;
                ev.preventDefault();
                ev.stopPropagation();
                move(b.shelf.key, ev.key === 'ArrowUp' ? -1 : 1);
              }}
            >
              <MoreHorizontal aria-hidden />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem
              disabled={pos <= 0}
              onSelect={() => move(b.shelf.key, -1)}
            >
              <ArrowUp aria-hidden />
              {t('showcase.moveUp')}
            </DropdownMenuItem>
            <DropdownMenuItem
              disabled={pos >= ordered.length - 1}
              onSelect={() => move(b.shelf.key, 1)}
            >
              <ArrowDown aria-hidden />
              {t('showcase.moveDown')}
            </DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuItem
              variant="destructive"
              onSelect={() => remove(b.shelf.key, name)}
            >
              <Trash2 aria-hidden />
              {pinned ? t('showcase.removePinned') : t('showcase.removeShelf')}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      );
    },
    onMove: (index, dir) => {
      const b = built[index];
      if (b) move(b.shelf.key, dir);
    },
  };

  return (
    <div className="showcase">
      {hero && view && (
        <ShowcaseHero
          entry={hero}
          generation={view.generation}
          addedAgo={
            hero.added !== undefined
              ? t('showcase.addedAgo', {
                  when: formatRelative(hero.added * 1000, locale, now * 1000),
                })
              : null
          }
        />
      )}
      {built.length === 0 ? (
        <p className="showcase__empty">{t('showcase.empty')}</p>
      ) : (
        <div className="showcase__shelves">
          <ShelvesView
            {...props}
            entries={entries}
            sections={sections}
            shelfExtras={extras}
          />
        </div>
      )}
      <div className="showcase__add">
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="sm" disabled={addable.length === 0}>
              <Plus aria-hidden />
              {t('showcase.addShelf')}
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start">
            <DropdownMenuLabel>{t('showcase.addShelf')}</DropdownMenuLabel>
            {addable.map((a) => (
              <DropdownMenuItem
                key={a.key}
                onSelect={() => add(a.key, a.collection)}
              >
                {a.label}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
    </div>
  );
}

/** The newest game's background bleeding edge to edge, with its logo,
 * name, when it was added and «Ver ficha». */
function ShowcaseHero({
  entry,
  generation,
  addedAgo,
}: {
  entry: EntryView;
  generation: number;
  addedAgo: string | null;
}): JSX.Element {
  const t = useT();
  const openFullSheet = useViewStore((s) => s.openFullSheet);
  const animatedOn = useSettingsStore(
    (s) => s.settings?.sources.steamgriddb.animated ?? false,
  );
  const reduce = useReducedMotion();
  const still = !animatedOn || reduce;
  const hasLogo = present(entry, 'logo');
  const background = useArtUrl(generation, entry.id, 'background', true, still);
  const logo = useArtUrl(generation, entry.id, 'logo', hasLogo, still);
  return (
    <section className="showcase-hero" aria-label={entry.name}>
      <HeroImage
        background={background}
        logo={logo}
        hasLogo={hasLogo}
        crop
        still={still}
        variant="sheet"
      />
      <div className="showcase-hero__row">
        <h2 className="showcase-hero__title">
          {titleWithoutRegions(entry.name)}
        </h2>
        {addedAgo && <span className="showcase-hero__meta">{addedAgo}</span>}
        <Button
          variant="outline"
          size="sm"
          className="showcase-hero__open"
          onClick={() => openFullSheet(generation, entry.id)}
        >
          {t('showcase.openSheet')}
        </Button>
      </div>
    </section>
  );
}
