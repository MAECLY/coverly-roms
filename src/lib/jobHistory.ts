// The jobs panel's history (library A.2 D55): the journals of one fill
// across locations are one job for the person, so they fold into one row.
import type { JobHistoryItem } from '@/ipc/types';

export interface HistoryRow extends JobHistoryItem {
  /** Journals folded into this row (1 for a job on one location). */
  locations: number;
}

/** Folds rows of one `group` into the first (newest) of them: entries
 * summed, complete and undone only when every part is. Order is kept. */
export function foldHistory(items: readonly JobHistoryItem[]): HistoryRow[] {
  const rows: HistoryRow[] = [];
  const byGroup = new Map<string, HistoryRow>();
  for (const h of items) {
    const into = h.group ? byGroup.get(h.group) : undefined;
    if (into) {
      into.entries += h.entries;
      into.complete &&= h.complete;
      into.undone &&= h.undone;
      into.undoable &&= h.undoable;
      if (into.location?.id !== h.location?.id) into.locations += 1;
      continue;
    }
    const row: HistoryRow = { ...h, locations: 1 };
    if (h.group) byGroup.set(h.group, row);
    rows.push(row);
  }
  return rows;
}
