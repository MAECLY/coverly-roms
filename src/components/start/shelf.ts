/** The shelf's geometry (library spec §8.1). */

/** Spines shown before the rest fold into «+N sistemas». */
export const SHELF_WIDE = 24;
/** The same in a container narrower than `NARROW_PX`. */
export const SHELF_NARROW = 12;
export const NARROW_PX = 1000;
/** No spine is thinner than this, however few games it holds. */
export const SPINE_MIN_PX = 8;
/** A spine this wide shows its system's icon. */
export const ICON_PX = 28;
/** The folded «+N sistemas» spine. */
export const MORE_PX = 96;
/** Space between spines. */
export const GAP_PX = 2;

/** Each spine's width in px: proportional to its games, at least
 * `SPINE_MIN_PX`, the whole row fitting `width`. */
export function spineWidths(games: readonly number[], width: number): number[] {
  if (games.length === 0 || width <= 0) return games.map(() => SPINE_MIN_PX);
  const room = Math.max(0, width - GAP_PX * (games.length - 1));
  const widths = games.map(() => 0);
  let free = room;
  let open = games.map((_, i) => i);
  // Spines that would fall under the minimum take it; the rest share
  // what is left in proportion.
  for (;;) {
    const total = open.reduce((n, i) => n + games[i]!, 0) || 1;
    const small = open.filter((i) => (games[i]! / total) * free < SPINE_MIN_PX);
    if (small.length === 0) {
      for (const i of open) widths[i] = (games[i]! / total) * free;
      return widths;
    }
    for (const i of small) widths[i] = SPINE_MIN_PX;
    free = Math.max(0, free - SPINE_MIN_PX * small.length);
    open = open.filter((i) => !small.includes(i));
    if (open.length === 0) return widths;
  }
}
