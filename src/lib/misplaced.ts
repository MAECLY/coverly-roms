// Locations with pictures their frontend does not see.
import type { LocationView, MisplacedCovers } from '@/ipc/types';

import { coversNoteClosed } from './coversNote';

export type MisplacedLocation = LocationView & { misplaced: MisplacedCovers };

/** What the closed note is remembered under, beside its folder. */
export const MISPLACED_NOTE = 'misplaced';

/** A folder outside the library has no id: its path tells it. */
export const noteKey = (l: LocationView): string => l.id ?? l.path;

/** The location the note is about (the first one not closed), and the one
 * the toolbar offers when there is no note. */
export function misplacedLocations(locations: readonly LocationView[]): {
  note: MisplacedLocation | null;
  action: MisplacedLocation | null;
} {
  const all = locations.filter(
    (l): l is MisplacedLocation =>
      l.state === 'online' && l.misplaced !== undefined,
  );
  const note =
    all.find((l) => !coversNoteClosed(noteKey(l), MISPLACED_NOTE)) ?? null;
  return { note, action: note ? null : (all[0] ?? null) };
}
