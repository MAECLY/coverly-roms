/**
 * Which tabs fit on one row (library sidebar, A.2 follow-up): every tab
 * when they all fit in `available`; else the leading tabs that fit next to
 * a «More» button `moreWidth` wide, the active tab always among them (in
 * its own place), and the rest listed under «More» in their order. Before
 * the row is measured (`available` 0) every tab is shown.
 */
export function fitTabs<T extends string>(
  ids: readonly T[],
  widths: readonly number[],
  available: number,
  moreWidth: number,
  active: T,
): { shown: T[]; more: T[] } {
  const all = { shown: [...ids], more: [] as T[] };
  if (available <= 0) return all;
  const total = widths.reduce((a, b) => a + b, 0);
  if (total <= available) return all;
  const at = ids.indexOf(active);
  let used = moreWidth + (at >= 0 ? (widths[at] ?? 0) : 0);
  const keep = new Set<T>(at >= 0 ? [active] : []);
  for (const [i, id] of ids.entries()) {
    if (id === active) continue;
    const w = widths[i] ?? 0;
    if (used + w > available) break;
    used += w;
    keep.add(id);
  }
  return {
    shown: ids.filter((id) => keep.has(id)),
    more: ids.filter((id) => !keep.has(id)),
  };
}
