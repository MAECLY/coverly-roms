import { create } from 'zustand';

import type {
  RuleAchievementValue,
  RuleIntegrityValue,
} from '@/ipc/collectionTypes';
import type { PlayStatus, VariantKey } from '@/ipc/playerTypes';
import type { Region } from '@/ipc/types';
import {
  EMPTY_FILTERS,
  NO_CONTENT,
  type ArtFilter,
  type ContentKey,
  type Filters,
} from '@/lib/filters';

function toggle<T>(list: readonly T[], value: T): T[] {
  return list.includes(value)
    ? list.filter((x) => x !== value)
    : [...list, value];
}

interface FilterState {
  filters: Filters;
  setQuery(query: string): void;
  setArt(art: ArtFilter): void;
  toggleSystem(index: number): void;
  toggleExt(ext: string): void;
  toggleRegion(region: Region): void;
  /** Library location `index` in or out of the facet (A.2 D46). */
  toggleLocation(index: number): void;
  /** Tanda C: a tag id, variant label or status in or out of its facet. */
  toggleTag(id: string): void;
  toggleVariant(v: VariantKey): void;
  setHideVariants(on: boolean): void;
  toggleStatus(s: PlayStatus): void;
  /** Tanda D: an achievement or integrity value in or out of its facet. */
  toggleAchievement(v: RuleAchievementValue): void;
  toggleIntegrity(v: RuleIntegrityValue): void;
  /** A device in or out of its facet; it takes «En ningún dispositivo» off. */
  toggleDevice(id: string): void;
  /** «En ningún dispositivo»; it takes the devices off. */
  setOnNone(on: boolean): void;
  /** Only these devices are left; without any that was read, no «En ningún
   * dispositivo» either. */
  keepDevices(ids: readonly string[], anyRead: boolean): void;
  setDates(from: number | null, to: number | null): void;
  setSizes(min: number | null, max: number | null): void;
  /** Presses or releases a «Mostrar juegos que» chip (D14). Kept in
   * memory like every other filter. */
  toggleContent(key: ContentKey): void;
  /** Releases every content chip, leaving the other filters as they are. */
  clearContent(): void;
  /** Clears every filter but keeps the search text. */
  clear(): void;
  /** Back to no filters and no search. */
  reset(): void;
}

export const useFilterStore = create<FilterState>()((set) => {
  const patch = (p: Partial<Filters>) =>
    set((s) => ({ filters: { ...s.filters, ...p } }));
  return {
    filters: EMPTY_FILTERS,
    setQuery: (query) => patch({ query }),
    setArt: (art) => patch({ art }),
    toggleSystem: (i) =>
      set((s) => ({
        filters: { ...s.filters, systems: toggle(s.filters.systems, i) },
      })),
    toggleExt: (e) =>
      set((s) => ({
        filters: { ...s.filters, exts: toggle(s.filters.exts, e) },
      })),
    toggleRegion: (r) =>
      set((s) => ({
        filters: { ...s.filters, regions: toggle(s.filters.regions, r) },
      })),
    toggleLocation: (i) =>
      set((s) => ({
        filters: {
          ...s.filters,
          locations: toggle(s.filters.locations ?? [], i),
        },
      })),
    toggleTag: (id) =>
      set((s) => ({
        filters: { ...s.filters, tags: toggle(s.filters.tags ?? [], id) },
      })),
    toggleVariant: (v) =>
      set((s) => ({
        filters: {
          ...s.filters,
          variants: toggle(s.filters.variants ?? [], v),
        },
      })),
    setHideVariants: (hideVariants) => patch({ hideVariants }),
    toggleStatus: (st) =>
      set((s) => ({
        filters: {
          ...s.filters,
          statuses: toggle(s.filters.statuses ?? [], st),
        },
      })),
    toggleAchievement: (v) =>
      set((s) => ({
        filters: {
          ...s.filters,
          achievements: toggle(s.filters.achievements ?? [], v),
        },
      })),
    toggleIntegrity: (v) =>
      set((s) => ({
        filters: {
          ...s.filters,
          integrity: toggle(s.filters.integrity ?? [], v),
        },
      })),
    toggleDevice: (id) =>
      set((s) => ({
        filters: {
          ...s.filters,
          devices: toggle(s.filters.devices, id),
          onNone: false,
        },
      })),
    setOnNone: (onNone) => patch({ onNone, devices: [] }),
    keepDevices: (ids, anyRead) =>
      set((s) => {
        const was = s.filters.devices;
        const devices = was.filter((d) => ids.includes(d));
        const onNone = s.filters.onNone && anyRead;
        return devices.length === was.length && onNone === s.filters.onNone
          ? s
          : { filters: { ...s.filters, devices, onNone } };
      }),
    setDates: (modifiedFrom, modifiedTo) => patch({ modifiedFrom, modifiedTo }),
    setSizes: (sizeMin, sizeMax) => patch({ sizeMin, sizeMax }),
    toggleContent: (key) =>
      set((s) => ({
        filters: {
          ...s.filters,
          content: { ...s.filters.content, [key]: !s.filters.content[key] },
        },
      })),
    clearContent: () => patch({ content: NO_CONTENT }),
    clear: () =>
      set((s) => ({ filters: { ...EMPTY_FILTERS, query: s.filters.query } })),
    reset: () => set({ filters: EMPTY_FILTERS }),
  };
});
