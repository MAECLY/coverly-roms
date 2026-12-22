import { useState, type ReactNode } from 'react';

import { getBackend } from '@/ipc/backend';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { UpdatePathDialog } from './UpdatePathDialog';

interface PathOf {
  id: string;
  label: string;
  path: string;
}

/**
 * «Añadir ubicación…» and «Actualizar ruta…», wherever they are asked
 * for: the native picker, then the answer. A folder that is an offline
 * location's (A.2 D49) opens its path update instead of a second one.
 */
export function useAddLocation(onChanged?: () => void): {
  add(): void;
  updatePath(of: PathOf): void;
  dialogs: ReactNode;
} {
  const store = useMyLibraryStore.getState;
  const [updating, setUpdating] = useState<{ of: PathOf; path: string } | null>(
    null,
  );

  async function withFolder(then: (path: string) => Promise<unknown>) {
    let path: string | null;
    try {
      path = await (await getBackend()).pickFolder();
    } catch {
      return;
    }
    if (path) await then(path);
  }

  return {
    add: () =>
      void withFolder(async (path) => {
        if (await store().addLocation(path)) {
          onChanged?.();
          return;
        }
        const refused = store().error;
        if (refused?.code !== 'location-matches') return;
        const root = store().home?.roots.find(
          (r) => r.state !== 'online' && (r.label ?? r.path) === refused.detail,
        );
        if (!root) return;
        store().clearError();
        setUpdating({
          of: { id: root.id, label: root.label ?? root.path, path: root.path },
          path,
        });
      }),
    updatePath: (of) =>
      void withFolder(async (path) => setUpdating({ of, path })),
    dialogs: updating && (
      <UpdatePathDialog
        open
        location={updating.of}
        initialPath={updating.path}
        onOpenChange={(open) => {
          if (open) return;
          setUpdating(null);
          onChanged?.();
        }}
      />
    ),
  };
}
