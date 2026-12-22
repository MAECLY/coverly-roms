import { createContext, useContext } from 'react';

import type { MemberView, PlanLocationView } from '@/ipc/dedupeTypes';

/** The locations of a plan over the library (storage spec S30). */
export const PlanLocationsContext = createContext<readonly PlanLocationView[]>(
  [],
);

const slash = (p: string) => p.replace(/\\/g, '/').replace(/\/+$/, '');

/** The location `path` is in: the deepest one that holds it. */
export function placeOf(
  locations: readonly PlanLocationView[],
  path: string,
): PlanLocationView | null {
  const at = slash(path);
  let best: PlanLocationView | null = null;
  for (const l of locations) {
    const root = slash(l.root);
    if (at !== root && !at.startsWith(`${root}/`)) continue;
    if (!best || root.length > slash(best.root).length) best = l;
  }
  return best;
}

/** Where a copy is: named only when there is more than one place. */
export function useMemberPlace(member: MemberView): {
  label: string | null;
  quarantine: string | null;
} {
  const locations = useContext(PlanLocationsContext);
  const at = placeOf(locations, member.unit.primary);
  return {
    label: locations.length > 1 ? (at?.label ?? null) : null,
    quarantine: at?.quarantine ?? null,
  };
}
