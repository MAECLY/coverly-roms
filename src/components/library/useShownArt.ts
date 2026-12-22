import { useMemo } from 'react';

import { LEGACY_MEDIA, type LibraryView, type Media } from '@/ipc/types';
import { shownArtTypes } from '@/lib/artGroups';
import { useSettingsStore } from '@/stores/settingsStore';

/** `shownArtTypes` with the types on in Ajustes › Arte right now. */
export function useShownArt(view: Pick<LibraryView, 'profile'>): Media[] {
  const active = useSettingsStore(
    (s) => s.settings?.art.media ?? (LEGACY_MEDIA as readonly Media[]),
  );
  return useMemo(() => shownArtTypes(view, active), [view, active]);
}
