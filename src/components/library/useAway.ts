import { useMemo } from 'react';

import type { EntryView } from '@/ipc/types';
import { useLibraryStore } from '@/stores/libraryStore';

/**
 * The drive an entry's location lives on when that drive is not
 * connected (library A.2 §9.1), else `null`. Every view greys such a
 * game and names the drive with [`AwayBadge`].
 */
export function useAwayLabel(
  entry: Pick<EntryView, 'location'>,
): string | null {
  return useLibraryStore((s) => {
    const loc = s.view?.locations[entry.location ?? 0];
    return loc && loc.state !== 'online' ? loc.label : null;
  });
}

/**
 * For views that draw many rows: the away drive of each location index
 * (`null` when connected), so a row looks its entry's up without a hook.
 */
export function useAwayByLocation(): readonly (string | null)[] {
  const locations = useLibraryStore((s) => s.view?.locations);
  return useMemo(
    () => (locations ?? []).map((l) => (l.state !== 'online' ? l.label : null)),
    [locations],
  );
}

/** The away drive of `entry` from [`useAwayByLocation`]'s list. */
export function awayOf(
  away: readonly (string | null)[],
  entry: Pick<EntryView, 'location'>,
): string | null {
  return away[entry.location ?? 0] ?? null;
}
