/**
 * Tag changes from the interface (tanda C §8.1): each calls Rust through
 * the tags store, says what happened in a toast with «Deshacer», and
 * toasts the error message when it fails.
 */
import { useCallback, useMemo } from 'react';

import { toast } from '@/components/ui/toaster';
import { useT } from '@/i18n/useT';
import { errorKey, toBackendError } from '@/ipc/errors';
import type { TagChange } from '@/ipc/playerTypes';
import { useTagsStore } from '@/stores/tagsStore';

import { COLLECTION_TOAST_MS } from '../collections/useCollectionActions';

export interface TagActions {
  /** Runs a change; `text` (when given) is the toast with «Deshacer». */
  run(
    op: () => Promise<TagChange>,
    text?: (change: TagChange) => string,
  ): Promise<TagChange | null>;
  fail(e: unknown): void;
}

export function useTagActions(): TagActions {
  const t = useT();
  const fail = useCallback(
    (e: unknown) => {
      const err = toBackendError(e);
      toast.error(t(errorKey(err.code), { detail: err.detail ?? '' }));
    },
    [t],
  );
  const run = useCallback(
    async (
      op: () => Promise<TagChange>,
      text?: (change: TagChange) => string,
    ): Promise<TagChange | null> => {
      try {
        const change = await op();
        if (text) {
          const undo = change.undo;
          toast(text(change), {
            duration: COLLECTION_TOAST_MS,
            ...(undo > 0
              ? {
                  action: {
                    label: t('collections.undo'),
                    onClick: () => {
                      void useTagsStore
                        .getState()
                        .undo(undo)
                        .then(() => toast(t('collections.undone')), fail);
                    },
                  },
                }
              : {}),
          });
        }
        return change;
      } catch (e) {
        fail(e);
        return null;
      }
    },
    [t, fail],
  );
  return useMemo(() => ({ run, fail }), [run, fail]);
}

/** Tags by name, the way people read a list (accents and case folded). */
export function byName<T extends { name: string }>(a: T, b: T): number {
  return a.name.localeCompare(b.name, undefined, { sensitivity: 'base' });
}

/** The key two tag names are «the same» under (Rust folds the same way). */
export function tagKey(name: string): string {
  return name.trim().normalize('NFC').toLowerCase();
}

export type TagState = 'all' | 'some' | 'none';

/** Whether every, some or none of `ids` carry tag `tag`. */
export function tagState(
  tag: string,
  ids: readonly string[],
  tagsOf: (id: string) => readonly string[] | undefined,
): TagState {
  let n = 0;
  for (const id of ids) if (tagsOf(id)?.includes(tag)) n += 1;
  return n === 0 ? 'none' : n === ids.length ? 'all' : 'some';
}
