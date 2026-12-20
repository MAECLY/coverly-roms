/**
 * Whether «Importar tiempo de juego» is open (tanda C §8.5): the sheet's
 * «Importar tiempo…» and the library menu open the same dialog.
 */
import { create } from 'zustand';

interface PlayImportUi {
  isOpen: boolean;
  open(): void;
  close(): void;
}

export const usePlayImportStore = create<PlayImportUi>((set) => ({
  isOpen: false,
  open: () => set({ isOpen: true }),
  close: () => set({ isOpen: false }),
}));
