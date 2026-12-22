import { Archive } from 'lucide-react';
import { useContext, useEffect, useState, type JSX } from 'react';

import { hintText, sectionTitle } from '@/components/settings/Field';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError } from '@/ipc/errors';
import type { LibraryExportView } from '@/ipc/libraryDTypes';
import { formatSize } from '@/lib/format';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { ImportLibraryButton } from './ImportLibraryDialog';

/**
 * «Copia de la biblioteca» in Ajustes → Biblioteca (tanda D §8.6): what
 * goes in the file and what never does, whether the chosen art goes too
 * (with its size), «Exportar biblioteca…» and «Importar biblioteca…».
 */
export function LibraryBackupGroup(): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const home = useMyLibraryStore((s) => s.home);
  const status = useMyLibraryStore((s) => s.status);
  const library = home?.library?.id ?? null;
  const [withArt, setWithArt] = useState(true);
  const [artBytes, setArtBytes] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<LibraryExportView | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Settings can open before Inicio read the library.
  useEffect(() => {
    if (useMyLibraryStore.getState().status === 'idle')
      void useMyLibraryStore.getState().load();
  }, []);
  useEffect(() => {
    if (library === null) return;
    let live = true;
    void (async () => {
      try {
        const b = await getBackend();
        const [all, plain] = await Promise.all([
          b.libraryExportSize(true),
          b.libraryExportSize(false),
        ]);
        if (live) setArtBytes(Math.max(0, all - plain));
      } catch {
        // The size is only a help; the export itself says what fails.
      }
    })();
    return () => {
      live = false;
    };
  }, [library]);

  async function save() {
    setBusy(true);
    setDone(null);
    setError(null);
    try {
      setDone(await (await getBackend()).exportLibrary(withArt));
    } catch (e) {
      const err = toBackendError(e);
      setError(t(errorKey(err.code), { detail: err.detail ?? '' }));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section
      id="setting-library-backup"
      className="grid gap-3"
      aria-labelledby="library-backup-title"
    >
      <h2 id="library-backup-title" className={sectionTitle}>
        {t('backup.title')}
      </h2>
      <p className={hintText}>{t('backup.body')}</p>
      <label className="flex items-center gap-2 text-ui">
        <Checkbox
          checked={withArt}
          disabled={library === null}
          onCheckedChange={(on) => setWithArt(on === true)}
        />
        {artBytes === null
          ? t('backup.withArtOnly')
          : t('backup.withArt', { size: formatSize(artBytes, locale) })}
      </label>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="outline"
          disabled={library === null || busy}
          loading={busy}
          onClick={() => void save()}
        >
          <Archive aria-hidden />
          {t('backup.export')}
        </Button>
        <ImportLibraryButton
          onNotEmpty={library === null ? undefined : () => void save()}
        />
      </div>
      {status === 'ready' && library === null && (
        <p className={hintText}>{t('backup.noLibrary')}</p>
      )}
      {done && (
        <div role="status" className="grid min-w-0 gap-0.5 text-ui">
          <p className="m-0">
            {t('backup.exported', { size: formatSize(done.bytes, locale) })}
          </p>
          <p className="m-0 break-all font-mono text-caption text-cr-text-secondary">
            {done.path}
          </p>
        </div>
      )}
      {error && (
        <p role="alert" className="ra-block__error">
          {error}
        </p>
      )}
    </section>
  );
}
