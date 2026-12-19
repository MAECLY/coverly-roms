import { useContext, useId, useState, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { NativeSelect } from '@/components/ui/select';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import {
  COLLECTION_IMPORT_FORMATS,
  type CollectionImportFormat,
  type CollectionView,
  type ImportListView,
  type ImportPreviewView,
} from '@/ipc/collectionTypes';
import { errorKey, toBackendError } from '@/ipc/errors';
import { collectionName } from '@/lib/collectionName';

import { useCollectionActions } from './useCollectionActions';

const FAVORITE_FORMATS: readonly CollectionImportFormat[] = [
  'retroarch-favorites',
  'esde-favorites',
];

/** The file types the picker offers for each format. */
const EXTENSIONS: Record<CollectionImportFormat, readonly string[]> = {
  json: ['json'],
  esde: ['cfg'],
  retroarch: ['lpl'],
  'retroarch-favorites': ['lpl'],
  'esde-favorites': ['xml'],
};

export interface ImportDialogProps {
  /** «Importar favoritos…»: only the favourites formats, into Favoritos. */
  favorites?: boolean;
  collections: readonly CollectionView[];
  onClose(): void;
}

interface ListChoice {
  /** `''`: a new collection (or Favoritos for a favourites list). */
  into: string;
  /** Game ids ticked. */
  ticked: Set<string>;
}

/**
 * «Importar…» (K21): pick a format and a file, see what matched and how,
 * untick what is wrong (name matches start unticked), choose where each
 * list goes, then import. Nothing is written before «Importar».
 */
export function ImportDialog({
  favorites = false,
  collections,
  onClose,
}: ImportDialogProps): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const actions = useCollectionActions();
  const formats = favorites ? FAVORITE_FORMATS : COLLECTION_IMPORT_FORMATS;
  const [format, setFormat] = useState<CollectionImportFormat>(formats[0]!);
  const [preview, setPreview] = useState<ImportPreviewView | null>(null);
  const [choices, setChoices] = useState<ListChoice[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const nf = new Intl.NumberFormat(locale);
  const manual = collections.filter(
    (c) => c.kind === 'manual' || c.system_key === 'favorites',
  );

  async function pick() {
    setError(null);
    setBusy(true);
    try {
      const backend = await getBackend();
      const path = await backend.pickFile(EXTENSIONS[format]);
      if (!path) return;
      const p = await backend.previewCollectionImport(path, format);
      setPreview(p);
      setChoices(
        p.collections.map((list) => ({
          into: '',
          ticked: new Set(
            list.items.flatMap((i) =>
              i.game_id && i.ticked ? [i.game_id] : [],
            ),
          ),
        })),
      );
    } catch (e) {
      const err = toBackendError(e);
      setError(t(errorKey(err.code), { detail: err.detail ?? '' }));
    } finally {
      setBusy(false);
    }
  }

  async function apply() {
    if (!preview) return;
    setError(null);
    setBusy(true);
    const count = choices.reduce((n, c) => n + c.ticked.size, 0);
    const targets = preview.collections.map((list, index) => {
      const choice = choices[index]!;
      return {
        index,
        ...(choice.into ? { into: choice.into } : {}),
        exclude: list.items.flatMap((i) =>
          i.game_id && !choice.ticked.has(i.game_id) ? [i.game_id] : [],
        ),
      };
    });
    try {
      const backend = await getBackend();
      // Applied first so an expired preview shows here, not as a toast.
      const change = await backend.applyCollectionImport(
        preview.token,
        targets,
      );
      await actions.run(
        () => Promise.resolve(change),
        count === 1
          ? t('import.doneOne')
          : t('import.done', { count: nf.format(count) }),
      );
      onClose();
    } catch (e) {
      const err = toBackendError(e);
      setError(t(errorKey(err.code), { detail: err.detail ?? '' }));
    } finally {
      setBusy(false);
    }
  }

  const toggle = (index: number, gameId: string, on: boolean) =>
    setChoices((cs) =>
      cs.map((c, i) => {
        if (i !== index) return c;
        const ticked = new Set(c.ticked);
        if (on) ticked.add(gameId);
        else ticked.delete(gameId);
        return { ...c, ticked };
      }),
    );

  const listView = (list: ImportListView, index: number) => {
    const found = list.items.filter((i) => i.game_id);
    const missing = list.items.filter((i) => !i.game_id);
    const choice = choices[index]!;
    const headId = `${id}-l${index}`;
    return (
      <section key={index} aria-labelledby={headId} className="import-list">
        <h3 id={headId} className="m-0 text-ui font-semibold">
          {list.system_key
            ? t(`collections.${list.system_key}`)
            : (list.final_name ?? list.name)}
        </h3>
        {list.final_name && list.final_name !== list.name && !choice.into && (
          <p className="m-0 text-caption text-cr-text-secondary">
            {t('import.renamed', { name: list.final_name })}
          </p>
        )}
        {!list.system_key && (
          <label className="flex items-center gap-2 text-ui">
            {t('import.into')}
            <NativeSelect
              size="sm"
              className="w-auto max-w-64"
              value={choice.into}
              onChange={(ev) =>
                setChoices((cs) =>
                  cs.map((c, i) =>
                    i === index ? { ...c, into: ev.target.value } : c,
                  ),
                )
              }
            >
              <option value="">{t('import.intoNew')}</option>
              {manual.map((c) => (
                <option key={c.id} value={c.id}>
                  {collectionName(c, t)}
                </option>
              ))}
            </NativeSelect>
          </label>
        )}
        <h4 className="m-0 mt-1 text-caption font-medium text-cr-text-secondary">
          {t('import.found', { count: nf.format(found.length) })}
        </h4>
        <ul className="import-list__items">
          {found.map((item) => (
            <li key={item.game_id}>
              <label className="import-item">
                <Checkbox
                  checked={choice.ticked.has(item.game_id!)}
                  onCheckedChange={(on) =>
                    toggle(index, item.game_id!, on === true)
                  }
                />
                <span className="min-w-0 truncate" title={item.path}>
                  {item.title ?? item.label}
                </span>
                {item.method && (
                  <span
                    className="import-item__method"
                    data-method={item.method}
                  >
                    {t(`import.method.${item.method}`)}
                  </span>
                )}
              </label>
            </li>
          ))}
        </ul>
        {missing.length > 0 && (
          <>
            <h4 className="m-0 mt-1 text-caption font-medium text-cr-text-secondary">
              {t('import.missing', { count: nf.format(missing.length) })}
            </h4>
            <ul className="import-list__items import-list__items--missing">
              {missing.map((item, i) => (
                <li key={`${item.label}-${i}`} title={item.path}>
                  {item.label}
                </li>
              ))}
            </ul>
          </>
        )}
        {list.skipped > 0 && (
          <p className="m-0 text-caption text-cr-text-secondary">
            {t('import.skipped', { count: nf.format(list.skipped) })}
          </p>
        )}
      </section>
    );
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent size="lg" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>
            {favorites ? t('import.favoritesTitle') : t('import.title')}
          </DialogTitle>
        </DialogHeader>
        <DialogBody className="grid gap-4">
          <div className="flex flex-wrap items-end gap-2">
            <label className="grid gap-1 text-ui">
              {t('import.formatLabel')}
              <NativeSelect
                value={format}
                onChange={(ev) => {
                  setFormat(ev.target.value as CollectionImportFormat);
                  setPreview(null);
                }}
              >
                {formats.map((f) => (
                  <option key={f} value={f}>
                    {t(`import.format.${f}`)}
                  </option>
                ))}
              </NativeSelect>
            </label>
            <Button
              variant="outline"
              disabled={busy}
              onClick={() => void pick()}
            >
              {t('import.pick')}
            </Button>
          </div>
          {preview && (
            <div className="grid max-h-[50vh] gap-4 overflow-auto pr-1">
              {preview.collections.map(listView)}
              {preview.skipped > 0 && (
                <p className="m-0 text-caption text-cr-text-secondary">
                  {t('import.skipped', { count: nf.format(preview.skipped) })}
                </p>
              )}
            </div>
          )}
          {error && (
            <p role="alert" className="m-0 text-ui text-cr-danger">
              {error}
            </p>
          )}
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {t('collections.cancel')}
          </Button>
          <Button
            variant="primary"
            disabled={busy || !preview}
            onClick={() => void apply()}
          >
            {t('import.apply')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
