import { useDeferredValue, useEffect, useMemo, useState } from 'react';

import { LEGACY_MEDIA, REGIONS, type EntryView } from '@/ipc/types';
import { shownArtTypes } from '@/lib/artGroups';
import {
  applyDeviceFilter,
  applyFilters,
  applyGameFilters,
  computeFacets,
  contentFacets,
  deviceFacets,
  type ContentKey,
  type DeviceFacets,
  type Facets,
} from '@/lib/filters';
import {
  buildGames,
  gameCounts,
  type Game,
  type GameCounts,
} from '@/lib/games';
import {
  artGroupOf,
  groupEntries,
  type ArtGroup,
  type Section,
} from '@/lib/grouping';
import { firstScanEnd, inScope, resolveScope } from '@/lib/scope';
import { sortEntries } from '@/lib/sort';

import {
  buildMembership,
  systemCollection,
  useCollectionsStore,
  type Membership,
} from './collectionsStore';
import { useFilterStore } from './filterStore';
import { useTagsStore } from './tagsStore';
import { useT } from '@/i18n/useT';
import { collectionName, COLLECTION_GROUP_VIEWS } from '@/lib/collectionName';
import { isRunning, useJobStore } from './jobStore';
import { useLibraryStore } from './libraryStore';
import { useOnDevicesStore, type DeviceOn } from './onDevicesStore';
import { useSettingsStore } from './settingsStore';
import { useViewStore } from './viewStore';
import { multiLocation, viewOffline } from '@/lib/locations';

export interface VisibleEntries {
  /** The representative entry of each game in `visibleGames`, in the
   * same order: what every view shows, in the order it shows it. */
  visible: readonly EntryView[];
  /** In scope, filtered, sorted and grouped (groups first): the games
   * every view shows (addon views D1). */
  visibleGames: readonly Game[];
  /** Index ranges of the groups in `visible` (one `all` section ungrouped). */
  sections: readonly Section[];
  /** Representative entries in scope, before filters. */
  scoped: EntryView[];
  /** Facet counts within the scope (filter panel), one per game. */
  facets: Facets;
  /** Games on each device, with every other filter; null: no device. */
  deviceCounts: DeviceFacets | null;
  /** How many games of the scope each content chip keeps (D14). */
  contentCounts: Readonly<Record<ContentKey, number>>;
  /** Every game of the library that is not an orphan, in library order;
   * hidden games left out unless «Mostrar ocultos» (tanda 3.3 K7). */
  games: readonly Game[];
  /** The same with hidden games, always. */
  allGames: readonly Game[];
  /** Who is in which collection (library mode). */
  membership: Membership;
  /** Updates and DLC whose game is not in their folder (D13). */
  orphans: readonly Game[];
  /** What the library holds (D4): games, demos, and inside them updates,
   * DLC and more revisions, which never count as games. */
  counts: GameCounts;
  /** The same counts for the shown games only (orphans: the library's). */
  shownCounts: GameCounts;
  /** Every entry id (each revision, each orphan) → its game. */
  byEntry: ReadonlyMap<number, Game>;
  /** Unix seconds the date buckets are relative to. */
  now: number;
}

const NO_ENTRIES: EntryView[] = [];
const NO_DEVICES: readonly DeviceOn[] = [];

interface FrozenArt {
  map: ReadonlyMap<number, ArtGroup>;
}

export function useVisibleEntries(): VisibleEntries {
  const view = useLibraryStore((s) => s.view);
  const keys = useLibraryStore((s) => s.keys);
  const revisionDefaults = useLibraryStore((s) => s.revisionDefaults);
  const stored = useDeferredValue(useFilterStore((s) => s.filters));
  // An offline root has no art to read (D20): its art filter is off, so
  // one left on from a connected root never empties the snapshot.
  const offline = Boolean(viewOffline(view));
  const filters = useMemo(
    () =>
      offline && stored.art !== 'all'
        ? { ...stored, art: 'all' as const }
        : stored,
    [offline, stored],
  );
  const storedScope = useViewStore((s) => s.scope);
  const setScope = useViewStore((s) => s.setScope);
  const sort = useViewStore((s) => s.sort);
  const storedGroupBy = useViewStore((s) => s.prefs.groupBy);
  const viewId = useViewStore((s) => s.prefs.view);
  // «Ubicación» needs two locations; otherwise it reads as no grouping.
  const groupBy =
    (storedGroupBy === 'location' && !multiLocation(view)) ||
    ((storedGroupBy === 'collection' || storedGroupBy === 'tag') &&
      (!view?.library || !COLLECTION_GROUP_VIEWS.has(viewId))) ||
    (storedGroupBy === 'status' && !view?.library)
      ? 'none'
      : storedGroupBy;
  const running = useJobStore((s) => isRunning(s.job));
  const [now] = useState(() => Math.floor(Date.now() / 1000));
  const entries = view?.entries ?? NO_ENTRIES;

  // Games are folded once per library change and revision choice, never
  // on a keystroke in the search box (10 000-game libraries, D1).
  const {
    games: allGames,
    orphans,
    byEntry,
  } = useMemo(
    () => buildGames(entries, revisionDefaults),
    [entries, revisionDefaults],
  );
  // Collections (tanda 3.3): members over this view; Ocultos leave every
  // list, count and facet unless «Mostrar ocultos» or Ocultos itself.
  const collections = useCollectionsStore((s) => s.collections);
  const facts = useCollectionsStore((s) => s.facts);
  const showHidden = useCollectionsStore((s) => s.showHidden);
  const membership = useMemo(
    () => buildMembership(collections, view, allGames, facts),
    [collections, view, allGames, facts],
  );
  const games = useMemo(() => {
    const hidden = membership.hiddenEntries;
    if (showHidden || hidden.size === 0) return allGames;
    return allGames.filter((g) => !hidden.has(g.entry.id));
  }, [allGames, membership, showHidden]);
  const counts = useMemo(() => gameCounts(games, orphans), [games, orphans]);

  // «Complementos sin juego base» once the last orphan is gone: all (D13).
  const scope = resolveScope(storedScope, orphans.length);
  useEffect(() => {
    if (scope !== storedScope) setScope(scope);
  }, [scope, storedScope, setScope]);

  // Tanda C: tags, variants and player state read the library's facts;
  // in folder mode there are none, so those filters do nothing.
  const library = useCollectionsStore((s) => s.library);
  const tagList = useTagsStore((s) => s.tags);
  const factsOf = useMemo(
    () =>
      library === null
        ? undefined
        : (e: EntryView) => (e.game_id ? facts[e.game_id] : undefined),
    [library, facts],
  );
  const playOf = useMemo(
    () => (e: EntryView) => (e.game_id ? facts[e.game_id]?.play : undefined),
    [facts],
  );
  const hiddenId = systemCollection(collections, 'hidden')?.id;
  const scopedGames = useMemo(() => {
    const pool =
      scope.kind === 'orphans'
        ? orphans
        : scope.kind === 'collection' && scope.id === hiddenId
          ? allGames
          : games;
    const members = (id: string) => membership.members.get(id);
    const firstScan =
      scope.kind === 'recent' ? firstScanEnd(view?.entries ?? []) : undefined;
    return pool.filter((g) =>
      inScope(g.entry, scope, now, members, firstScan, playOf),
    );
  }, [
    games,
    allGames,
    orphans,
    scope,
    now,
    membership,
    hiddenId,
    view,
    playOf,
  ]);
  const scoped = useMemo(() => scopedGames.map((g) => g.entry), [scopedGames]);
  const contentCounts = useMemo(
    () => contentFacets(scopedGames),
    [scopedGames],
  );
  // The content chips work on games (D14); the panel filters and the
  // search then run on what is left, so all of them combine with AND.
  // No title list yet (3.1): «missing» compares within the library only.
  // The orphans list shows no chips (they describe games), so a chip
  // pressed on the games never empties it; it holds again on the way back.
  const content = filters.content;
  const orphansScope = scope.kind === 'orphans';
  const contentGames = useMemo(
    () =>
      orphansScope ? scopedGames : applyGameFilters(scopedGames, { content }),
    [orphansScope, scopedGames, content],
  );
  // The devices too: a game is on one with any of its revisions. Without a
  // library there are none, and a filter that was left on does nothing. Nor
  // on the orphans: an update beside its game on a card is not compared.
  const onDevices = useOnDevicesStore((s) => s.devices);
  const devices = library === null ? NO_DEVICES : onDevices;
  const { devices: chosen, onNone } = filters;
  const contentPassed = useMemo(() => {
    const kept =
      orphansScope || devices.length === 0
        ? contentGames
        : applyDeviceFilter(contentGames, { devices: chosen, onNone }, devices);
    return kept === scopedGames ? scoped : kept.map((g) => g.entry);
  }, [
    orphansScope,
    contentGames,
    scopedGames,
    scoped,
    chosen,
    onNone,
    devices,
  ]);
  const deviceCounts = useMemo(() => {
    if (orphansScope || devices.length === 0) return null;
    const entries = contentGames.map((g) => g.entry);
    const kept = applyFilters(entries, keys, filters, factsOf);
    return deviceFacets(
      kept.map((e) => byEntry.get(e.id)!),
      devices,
    );
  }, [orphansScope, contentGames, keys, filters, factsOf, byEntry, devices]);
  const systemNames = useMemo(
    () => view?.systems.map((s) => s.name) ?? [],
    [view],
  );
  // Games sort by their representative entry; a game's updates and DLC
  // stay in the order Rust sent them.
  // «Año» reads the sheet; «Manual» the open collection's own order.
  const scopeCollection =
    scope.kind === 'collection'
      ? collections.find((c) => c.id === scope.id)
      : undefined;
  const manualOrder = useMemo(() => {
    if (
      scopeCollection?.kind !== 'manual' &&
      scopeCollection?.kind !== 'system'
    )
      return undefined;
    const order = new Map<number, number>();
    (membership.games.get(scopeCollection.id) ?? []).forEach((g, i) => {
      for (const r of g.revisions.length > 0 ? g.revisions : [g.entry])
        order.set(r.id, i);
    });
    return order;
  }, [scopeCollection, membership]);
  const sorted = useMemo(
    () =>
      sortEntries(
        applyFilters(contentPassed, keys, filters, factsOf),
        sort,
        systemNames,
        (e) => {
          const g = byEntry.get(e.id);
          return g
            ? g.children.length + g.revisions.length - 1 + g.demos.length
            : (e.children?.length ?? 0);
        },
        {
          yearOf: (e) => (e.game_id ? facts[e.game_id]?.year : undefined),
          playOf,
          ...(manualOrder ? { manualOrder } : {}),
        },
      ),
    [
      contentPassed,
      keys,
      filters,
      factsOf,
      playOf,
      sort,
      systemNames,
      byEntry,
      facts,
      manualOrder,
    ],
  );

  // Art groups stay as they were when a fill started, so applied art does
  // not move games under the cursor; they are recomputed when it ends.
  // The types that count are the ones «Huecos de arte» counts: on in
  // Ajustes › Arte and stored by this layout.
  const artOn = useSettingsStore((s) => s.settings?.art.media);
  const profile = view?.profile;
  const artMedia = useMemo(
    () =>
      profile &&
      shownArtTypes({ profile }, artOn ?? LEGACY_MEDIA).filter((m) =>
        profile.media.includes(m),
      ),
    [profile, artOn],
  );
  const freeze = running && groupBy === 'art';
  const [frozen, setFrozen] = useState<FrozenArt | null>(null);
  if (freeze && !frozen) {
    const media = artMedia ?? [];
    setFrozen({
      map: new Map(entries.map((e) => [e.id, artGroupOf(e, media)])),
    });
  } else if (!freeze && frozen) {
    setFrozen(null);
  }
  const frozenArt = freeze ? (frozen?.map ?? null) : null;

  const systems = view?.systems;
  const locations = view?.locations;
  // Group by collection: sidebar order, Ocultos never a group (K12).
  const t = useT();
  const groupCollections = useMemo(
    () =>
      groupBy !== 'collection'
        ? []
        : [...collections]
            .filter((c) => c.system_key !== 'hidden')
            .sort((a, b) => a.position - b.position)
            .map((c) => ({
              id: c.id,
              label: collectionName(c, t),
              members: membership.members.get(c.id) ?? new Set<number>(),
            })),
    [groupBy, collections, membership, t],
  );
  const grouped = useMemo(
    () =>
      groupEntries(sorted, groupBy, {
        systems: systems ?? [],
        regionOrder: REGIONS,
        artMedia: artMedia ?? [],
        frozenArt,
        locations: locations ?? [],
        collections: groupCollections,
        statusOf: (e) => playOf(e)?.status,
        tags: tagList.map((tag) => ({ id: tag.id, label: tag.name })),
        tagsOf: (e) => (e.game_id ? facts[e.game_id]?.tags : undefined),
      }),
    [
      sorted,
      groupBy,
      systems,
      artMedia,
      frozenArt,
      locations,
      groupCollections,
      playOf,
      tagList,
      facts,
    ],
  );
  // Grouped by collection, a game in two collections is laid out twice
  // (Q-K8); the counts and the «filtered» flag count it once.
  const visibleGames = useMemo(() => {
    const seen = new Set<number>();
    const out = [];
    for (const e of grouped.ordered) {
      if (seen.has(e.id)) continue;
      seen.add(e.id);
      out.push(byEntry.get(e.id)!);
    }
    return out;
  }, [grouped, byEntry]);
  const shownCounts = useMemo(() => {
    if (scope.kind === 'orphans') return gameCounts([], orphans);
    if (visibleGames.length === games.length) return counts;
    return gameCounts(visibleGames, orphans);
  }, [scope, visibleGames, games, orphans, counts]);
  const facets = useMemo(
    () => computeFacets(contentPassed, keys, filters, factsOf),
    [contentPassed, keys, filters, factsOf],
  );
  return {
    visible: grouped.ordered,
    visibleGames,
    sections: grouped.sections,
    scoped,
    facets,
    contentCounts,
    deviceCounts,
    games,
    allGames,
    membership,
    orphans,
    counts,
    shownCounts,
    byEntry,
    now,
  };
}
