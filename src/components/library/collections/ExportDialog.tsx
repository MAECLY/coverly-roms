import { useContext, useId, useState, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import {
  Field,
  FieldControl,
  FieldDescription,
  FieldLabel,
} from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import {
  COLLECTION_EXPORT_FORMATS,
  type CollectionExportFormat,
  type CollectionView,
  type ExportReportView,
} from '@/ipc/collectionTypes';
import { errorKey, toBackendError } from '@/ipc/errors';
import { collectionName } from '@/lib/collectionName';

export interface ExportDialogProps {
  collections: readonly CollectionView[];
  onClose(): void;
}

/**
 * «Exportar…» (K20): Coverly JSON, an ES-DE custom collection or a
 * RetroArch playlist, written into a folder the person picks. Frontend
 * formats take an optional ROM folder on the device; the report says
 * what was written and what was left out and why.
 */
export function ExportDialog({
  collections,
  onClose,
}: ExportDialogProps): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const [format, setFormat] = useState<CollectionExportFormat>('json');
  const [romPath, setRomPath] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [report, setReport] = useState<ExportReportView | null>(null);
  const nf = new Intl.NumberFormat(locale);
  const names = new Intl.ListFormat(locale, { type: 'conjunction' }).format(
    collections.map((c) => collectionName(c, t)),
  );

  async function run() {
    setError(null);
    setBusy(true);
    try {
      const backend = await getBackend();
      const dest = await backend.pickFolder();
      if (!dest) return;
      setReport(
        await backend.exportCollections(
          collections.map((c) => c.id),
          format,
          dest,
          format !== 'json' && romPath.trim() !== ''
            ? { rom_path: romPath.trim() }
            : undefined,
        ),
      );
    } catch (e) {
      const err = toBackendError(e);
      setError(t(errorKey(err.code), { detail: err.detail ?? '' }));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent size="md" aria-describedby={`${id}-what`}>
        <DialogHeader>
          <DialogTitle>{t('export.title')}</DialogTitle>
        </DialogHeader>
        <DialogBody className="grid gap-4">
          <p id={`${id}-what`} className="m-0 text-ui text-cr-text-secondary">
            {names}
          </p>
          {report ? (
            <div role="status" className="grid gap-1.5 text-ui">
              <p className="m-0 font-semibold">
                {report.games === 1
                  ? t('export.doneOne')
                  : t('export.done', { count: nf.format(report.games) })}
              </p>
              <ul className="m-0 grid list-none gap-0.5 p-0 font-mono text-caption text-cr-text-secondary">
                {report.files.map((f) => (
                  <li key={f} className="truncate" title={f}>
                    {f}
                  </li>
                ))}
              </ul>
              {report.skipped_offline > 0 && (
                <p className="m-0 text-cr-text-secondary">
                  {t('export.skipped', {
                    skipped: nf.format(report.skipped_offline),
                  })}
                </p>
              )}
              {report.renamed > 0 && (
                <p className="m-0 text-cr-text-secondary">
                  {t('export.renamed')}
                </p>
              )}
              {report.skipped_no_folder > 0 && (
                <p className="m-0 text-cr-text-secondary">
                  {t('export.noFolder', {
                    count: nf.format(report.skipped_no_folder),
                  })}
                </p>
              )}
              {report.skipped_bad_path > 0 && (
                <p className="m-0 text-cr-text-secondary">
                  {t('export.badPath', {
                    count: nf.format(report.skipped_bad_path),
                  })}
                </p>
              )}
            </div>
          ) : (
            <>
              <fieldset className="grid gap-2">
                <legend className="mb-2 text-ui font-medium">
                  {t('export.formatLabel')}
                </legend>
                <RadioGroup
                  value={format}
                  onValueChange={(v) => setFormat(v as CollectionExportFormat)}
                  className="grid gap-2"
                >
                  {COLLECTION_EXPORT_FORMATS.map((f) => (
                    <label
                      key={f}
                      className="flex cursor-pointer items-center gap-2 text-ui"
                    >
                      <RadioGroupItem value={f} />
                      {t(`export.format.${f}`)}
                    </label>
                  ))}
                </RadioGroup>
              </fieldset>
              {format !== 'json' && (
                <Field>
                  <FieldLabel>{t('export.romPath')}</FieldLabel>
                  <FieldControl>
                    <Input
                      value={romPath}
                      placeholder={
                        format === 'esde' ? '%ROMPATH%' : '/storage/roms'
                      }
                      onChange={(ev) => setRomPath(ev.target.value)}
                    />
                  </FieldControl>
                  <FieldDescription>
                    {t(`export.romPathHint.${format}`)}
                  </FieldDescription>
                </Field>
              )}
              {error && (
                <p role="alert" className="m-0 text-ui text-cr-danger">
                  {error}
                </p>
              )}
            </>
          )}
        </DialogBody>
        <DialogFooter>
          {report ? (
            <Button variant="primary" onClick={onClose}>
              {t('export.close')}
            </Button>
          ) : (
            <>
              <Button variant="outline" onClick={onClose}>
                {t('collections.cancel')}
              </Button>
              <Button
                variant="primary"
                disabled={busy}
                onClick={() => void run()}
              >
                {t('export.choose')}
              </Button>
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
