import { useEffect } from 'react';

import { useSheetStore } from '@/stores/sheetStore';

/** The sheet for `generation:id`, loaded when it changes. */
export function useGameSheet(generation: number, id: number) {
  const load = useSheetStore((s) => s.load);
  useEffect(() => {
    void load(generation, id);
  }, [generation, id, load]);
  const key = `${generation}:${id}`;
  const mine = useSheetStore((s) => s.key === key);
  const sheet = useSheetStore((s) => (s.key === key ? s.sheet : null));
  const loading = useSheetStore((s) => mine && s.loading);
  const busy = useSheetStore((s) => (mine ? s.busy : null));
  const error = useSheetStore((s) => (mine ? s.error : null));
  return { sheet, loading, busy, error };
}
