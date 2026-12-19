/**
 * What tiles and rows show of collections (tanda 3.3 K18): the favourite
 * star and the «Oculto» mark, read through a context so every view gets
 * them without new props. No provider (folder mode, tests): no star.
 */
import { createContext, useContext } from 'react';

export interface CollectionMarks {
  isFavorite(entryId: number): boolean;
  isHidden(entryId: number): boolean;
  /** The drive's name when the game's location is not connected. */
  offlineOf(entryId: number): string | null;
  toggleFavorite(entryId: number): void;
}

export const CollectionMarksContext = createContext<CollectionMarks | null>(
  null,
);

export function useCollectionMarks(): CollectionMarks | null {
  return useContext(CollectionMarksContext);
}
