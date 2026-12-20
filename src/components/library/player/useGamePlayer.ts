/**
 * One game's player state and variant labels (tanda C §8.2, §8.3): read
 * from Rust when the game changes, written one field at a time. Every
 * write refreshes the library facts (filters, rules and the Vitrina read
 * them) and toasts a refusal.
 */
import { useCallback, useEffect, useState } from 'react';

import { toast } from '@/components/ui/toaster';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError } from '@/ipc/errors';
import type {
  PlayerField,
  PlayerFieldMode,
  PlayerView,
  VariantKey,
  VariantsView,
} from '@/ipc/playerTypes';
import { useCollectionsStore } from '@/stores/collectionsStore';

export interface GamePlayer {
  player: PlayerView | null;
  variants: VariantsView | null;
  busy: boolean;
  setField(
    field: PlayerField,
    value: unknown,
    mode?: PlayerFieldMode,
  ): Promise<boolean>;
  setVariants(variants: VariantKey[] | null): Promise<boolean>;
}

export function useGamePlayer(gameId: string | null): GamePlayer {
  const t = useT();
  // Kept with the game they belong to: another game's never shows.
  const [loaded, setLoaded] = useState<{
    game: string;
    player: PlayerView | null;
    variants: VariantsView | null;
  } | null>(null);
  const player = loaded?.game === gameId ? loaded.player : null;
  const variants = loaded?.game === gameId ? loaded.variants : null;
  const [busy, setBusy] = useState(false);
  // Imports and bulk marks change the facts: read again after them.
  const version = useCollectionsStore((s) => s.facts);

  useEffect(() => {
    if (gameId === null) return;
    let live = true;
    void (async () => {
      try {
        const backend = await getBackend();
        const [p, v] = await Promise.all([
          backend.gamePlayer(gameId),
          backend.gameVariants(gameId),
        ]);
        if (live) setLoaded({ game: gameId, player: p, variants: v });
      } catch {
        if (live) setLoaded({ game: gameId, player: null, variants: null });
      }
    })();
    return () => {
      live = false;
    };
  }, [gameId, version]);

  const fail = useCallback(
    (e: unknown) => {
      const err = toBackendError(e);
      toast.error(t(errorKey(err.code), { detail: err.detail ?? '' }));
    },
    [t],
  );

  const setField = useCallback(
    async (
      field: PlayerField,
      value: unknown,
      mode: PlayerFieldMode = 'set',
    ) => {
      if (gameId === null) return false;
      setBusy(true);
      try {
        const view = await (
          await getBackend()
        ).setPlayerField(gameId, field, mode === 'set' ? value : null, mode);
        setLoaded((l) => (l && l.game === gameId ? { ...l, player: view } : l));
        await useCollectionsStore.getState().reloadFacts();
        return true;
      } catch (e) {
        fail(e);
        return false;
      } finally {
        setBusy(false);
      }
    },
    [gameId, fail],
  );

  const setVariantsOf = useCallback(
    async (next: VariantKey[] | null) => {
      if (gameId === null) return false;
      setBusy(true);
      try {
        const view = await (await getBackend()).setGameVariants(gameId, next);
        setLoaded((l) =>
          l && l.game === gameId ? { ...l, variants: view } : l,
        );
        await useCollectionsStore.getState().reloadFacts();
        return true;
      } catch (e) {
        fail(e);
        return false;
      } finally {
        setBusy(false);
      }
    },
    [gameId, fail],
  );

  return { player, variants, busy, setField, setVariants: setVariantsOf };
}
