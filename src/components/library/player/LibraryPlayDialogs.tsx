import type { JSX } from 'react';

import { usePlayImportStore } from '@/stores/playImportStore';
import { useTagsStore } from '@/stores/tagsStore';

import { TagManager } from '../tags/TagManager';
import { PlayImportDialog } from './PlayImportDialog';

/** «Gestionar etiquetas…» and «Importar tiempo de juego», whoever opened
 * them (the sheet, the filter panel, the collections menu). */
export function LibraryPlayDialogs(): JSX.Element {
  const manager = useTagsStore((s) => s.managerOpen);
  const closeManager = useTagsStore((s) => s.closeManager);
  const importing = usePlayImportStore((s) => s.isOpen);
  const closeImport = usePlayImportStore((s) => s.close);
  return (
    <>
      {manager && <TagManager onClose={closeManager} />}
      {importing && <PlayImportDialog onClose={closeImport} />}
    </>
  );
}
