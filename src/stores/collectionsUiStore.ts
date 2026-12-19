/**
 * Which collection dialog is open (tanda 3.3 §9): one at a time, opened
 * from the sidebar, the grid, the header, the game menu or the filter
 * panel, and drawn by `CollectionsDialogs`. Also whether the collections
 * grid («Ver todas») covers the central area.
 */
import { create } from 'zustand';

import type { CollectionRule, CollectionView } from '@/ipc/collectionTypes';
import type { DroppedPart } from '@/lib/collectionRule';
import type { Game } from '@/lib/games';

export type CollectionDialogState =
  | { kind: 'create'; games?: readonly Game[] }
  | { kind: 'rename'; collection: CollectionView }
  | { kind: 'style'; collection: CollectionView }
  | {
      kind: 'rules';
      /** Absent: a new smart collection. */
      collection?: CollectionView;
      rule?: CollectionRule;
      dropped?: readonly DroppedPart[];
    }
  | { kind: 'export'; collections: readonly CollectionView[] }
  | { kind: 'import'; favorites?: boolean };

interface CollectionsUiState {
  dialog: CollectionDialogState | null;
  gridOpen: boolean;
  open(dialog: CollectionDialogState): void;
  close(): void;
  setGridOpen(open: boolean): void;
}

export const useCollectionsUiStore = create<CollectionsUiState>((set) => ({
  dialog: null,
  gridOpen: false,
  open: (dialog) => set({ dialog }),
  close: () => set({ dialog: null }),
  setGridOpen: (gridOpen) => set({ gridOpen }),
}));
