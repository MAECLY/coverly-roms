import { useState, type ReactNode } from 'react';

import { DiskTakenDialog } from '@/components/storage/DiskTakenDialog';
import { getBackend } from '@/ipc/backend';
import type { LibraryRoot } from '@/ipc/types';
import { useMyLibraryStore } from '@/stores/myLibraryStore';
import { openImport } from '@/stores/openImport';

import { UpdatePathDialog } from './UpdatePathDialog';

interface PathOf {
  id: string;
  label: string;
  path: string;
}

/**
 * «Añadir ubicación…» and «Actualizar ruta…», wherever they are asked
 * for: the native picker, then the answer. A folder that is an offline
 * location's (A.2 D49) opens its path update instead of a second one, and
 * one on a disk that already has a location offers an import (S22).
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

  const [taken, setTaken] = useState<{
    root: LibraryRoot;
    folder: string;
  } | null>(null);
  const pathOf = (r: LibraryRoot): PathOf => ({
    id: r.id,
    label: r.label ?? r.path,
    path: r.path,
  });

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
        if (refused?.code === 'disk-has-location') {
          const own = store().home?.roots.find(
            (r) => r.id === refused.locationId,
          );
          if (!own) return;
          store().clearError();
          setTaken({ root: own, folder: path });
          return;
        }
        if (refused?.code !== 'location-matches') return;
        const root = store().home?.roots.find(
          (r) => r.state !== 'online' && (r.label ?? r.path) === refused.detail,
        );
        if (!root) return;
        store().clearError();
        setUpdating({ of: pathOf(root), path });
      }),
    updatePath: (of) =>
      void withFolder(async (path) => setUpdating({ of, path })),
    dialogs: (
      <>
        {taken && (
          <DiskTakenDialog
            name={taken.root.label ?? taken.root.path}
            location={taken.root.path}
            folder={taken.folder}
            onImport={
              taken.root.state === 'online' && taken.root.writable
                ? () => {
                    const library = store().home?.library;
                    setTaken(null);
                    if (library) openImport(taken.folder, taken.root, library);
                  }
                : null
            }
            onUpdatePath={
              taken.root.state === 'online'
                ? null
                : () => {
                    setTaken(null);
                    setUpdating({ of: pathOf(taken.root), path: taken.folder });
                  }
            }
            onClose={() => setTaken(null)}
          />
        )}
        {updating && (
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
        )}
      </>
    ),
  };
}
