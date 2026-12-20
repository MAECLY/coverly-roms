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
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { toast } from '@/components/ui/toaster';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError } from '@/ipc/errors';
import {
  PLAY_IMPORT_KINDS,
  type PlayImportKind,
  type PlayItemView,
  type PlayPreviewView,
} from '@/ipc/playerTypes';
import { formatDate } from '@/lib/format';
import { formatPlayTime, utcOffsetMinutes } from '@/lib/playTime';
import { useCollectionsStore } from '@/stores/collectionsStore';

import { COLLECTION_TOAST_MS } from '../collections/useCollectionActions';

/** What each kind reads: a folder (logs, ES-DE's gamelists) or a file. */
const PICK: Record<PlayImportKind, { folder: boolean; ext: string[] }> = {
  'retroarch-logs': { folder: true, ext: [] },
  'retroarch-history': { folder: false, ext: ['lpl'] },
  esde: { folder: true, ext: ['xml'] },
};

function offsetText(minutes: number): string {
  const sign = minutes < 0 ? '−' : '+';
  const m = Math.abs(minutes);
  return `UTC${sign}${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`;
}

/**
 * «Importar tiempo de juego» (tanda C §8.5): where from, the folder or
 * file, then a preview of what each game would get and how it was found;
 * games found only by name start unticked. Nothing is written before
 * «Importar N», and the toast offers «Deshacer». Coverly only reads the
 * chosen files.
 */
export function PlayImportDialog({
  onClose,
}: {
  onClose(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const nf = new Intl.NumberFormat(locale);
  const [kind, setKind] = useState<PlayImportKind>('retroarch-logs');
  const [preview, setPreview] = useState<PlayPreviewView | null>(null);
  const [ticked, setTicked] = useState<ReadonlySet<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function pick() {
    setError(null);
    setBusy(true);
    try {
      const backend = await getBackend();
      const how = PICK[kind];
      const path = how.folder
        ? await backend.pickFolder()
        : await backend.pickFile(how.ext);
      if (!path) return;
      const p = await backend.previewPlayImport(kind, path, utcOffsetMinutes());
      setPreview(p);
      setTicked(
        new Set(
          p.items.flatMap((i) =>
            i.game_id && i.ticked && !i.offline ? [i.game_id] : [],
          ),
        ),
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
    const found = preview.items.filter((i) => i.game_id && !i.offline);
    // What the person changed from Rust's default ticks.
    const exclude = found.flatMap((i) =>
      i.ticked && !ticked.has(i.game_id!) ? [i.game_id!] : [],
    );
    const include = found.flatMap((i) =>
      !i.ticked && ticked.has(i.game_id!) ? [i.game_id!] : [],
    );
    try {
      const backend = await getBackend();
      const done = await backend.applyPlayImport(
        preview.token,
        exclude,
        include,
      );
      await useCollectionsStore.getState().reloadFacts();
      const undo = done.undo;
      toast(
        done.applied === 1
          ? t('playImport.doneOne')
          : t('playImport.done', { count: nf.format(done.applied) }),
        {
          duration: COLLECTION_TOAST_MS,
          ...(undo > 0
            ? {
                action: {
                  label: t('collections.undo'),
                  onClick: () => {
                    void (async () => {
                      try {
                        await (await getBackend()).undoPlayImport(undo);
                        await useCollectionsStore.getState().reloadFacts();
                        toast(t('collections.undone'));
                      } catch (e) {
                        const err = toBackendError(e);
                        toast.error(
                          t(errorKey(err.code), { detail: err.detail ?? '' }),
                        );
                      }
                    })();
                  },
                },
              }
            : {}),
        },
      );
      onClose();
    } catch (e) {
      const err = toBackendError(e);
      setError(t(errorKey(err.code), { detail: err.detail ?? '' }));
    } finally {
      setBusy(false);
    }
  }

  const found = preview?.items.filter((i) => i.game_id && !i.offline) ?? [];
  const offline = preview?.items.filter((i) => i.game_id && i.offline) ?? [];
  const missing = preview?.items.filter((i) => !i.game_id) ?? [];
  const count = ticked.size;

  const facts = (i: PlayItemView) => {
    const parts: string[] = [];
    if (i.play_time !== undefined)
      parts.push(t('player.hours', { time: formatPlayTime(i.play_time) }));
    if (i.last_played !== undefined)
      parts.push(formatDate(i.last_played, locale));
    if (i.play_count !== undefined)
      parts.push(
        i.play_count === 1
          ? t('playImport.timesOne')
          : t('playImport.times', { count: nf.format(i.play_count) }),
      );
    if (i.history_rank !== undefined)
      parts.push(t('playImport.history', { n: i.history_rank + 1 }));
    return parts.join(', ');
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent size="lg" aria-describedby={`${id}-ro`}>
        <DialogHeader>
          <DialogTitle>{t('playImport.title')}</DialogTitle>
        </DialogHeader>
        <DialogBody className="grid gap-4">
          <fieldset className="grid gap-2">
            <legend className="mb-1 text-ui font-medium">
              {t('playImport.from')}
            </legend>
            <RadioGroup
              value={kind}
              onValueChange={(v) => {
                setKind(v as PlayImportKind);
                setPreview(null);
              }}
              className="grid gap-1.5"
            >
              {PLAY_IMPORT_KINDS.map((k) => (
                <label key={k} className="flex items-center gap-2 text-ui">
                  <RadioGroupItem value={k} />
                  {t(`playImport.kind.${k}`)}
                </label>
              ))}
            </RadioGroup>
          </fieldset>
          <div className="flex flex-wrap items-center gap-3">
            <Button
              variant="outline"
              disabled={busy}
              onClick={() => void pick()}
            >
              {PICK[kind].folder
                ? t('playImport.pickFolder')
                : t('playImport.pickFile')}
            </Button>
            <p
              id={`${id}-ro`}
              className="m-0 text-caption text-cr-text-secondary"
            >
              {t('playImport.readOnly')}
            </p>
          </div>
          {busy && !preview && (
            <p role="status" className="m-0 text-ui text-cr-text-secondary">
              {t('playImport.reading')}
            </p>
          )}
          {preview && preview.items.length === 0 && (
            <p className="m-0 text-ui text-cr-text-secondary">
              {t('playImport.nothing')}
            </p>
          )}
          {preview && preview.items.length > 0 && (
            <div className="grid max-h-[50vh] gap-3 overflow-auto pr-1">
              {preview.local_time_note && (
                <p className="m-0 text-caption text-cr-text-secondary">
                  {t('playImport.localTimeAt', {
                    offset: offsetText(utcOffsetMinutes()),
                  })}
                </p>
              )}
              {found.length > 0 && (
                <section
                  className="import-list"
                  aria-labelledby={`${id}-found`}
                >
                  <h3
                    id={`${id}-found`}
                    className="m-0 text-caption font-medium text-cr-text-secondary"
                  >
                    {t('playImport.found', { count: nf.format(found.length) })}
                  </h3>
                  <ul className="import-list__items">
                    {found.map((item) => (
                      <li key={item.game_id}>
                        <label className="import-item play-item">
                          <Checkbox
                            checked={ticked.has(item.game_id!)}
                            onCheckedChange={(on) =>
                              setTicked((s) => {
                                const next = new Set(s);
                                if (on === true) next.add(item.game_id!);
                                else next.delete(item.game_id!);
                                return next;
                              })
                            }
                          />
                          <span className="min-w-0 truncate" title={item.path}>
                            {item.title ?? item.label}
                          </span>
                          <span className="play-item__facts">
                            {facts(item)}
                          </span>
                          {item.method && (
                            <span
                              className="import-item__method"
                              data-method={item.method}
                            >
                              {t(`playImport.byMethod.${item.method}`)}
                            </span>
                          )}
                        </label>
                      </li>
                    ))}
                  </ul>
                </section>
              )}
              {offline.length > 0 && (
                <section className="import-list">
                  <h3 className="m-0 text-caption font-medium text-cr-text-secondary">
                    {t('playImport.offline', {
                      count: nf.format(offline.length),
                    })}
                  </h3>
                  <ul className="import-list__items import-list__items--missing">
                    {offline.map((item) => (
                      <li key={item.game_id} title={item.path}>
                        {item.title ?? item.label}
                      </li>
                    ))}
                  </ul>
                </section>
              )}
              {missing.length > 0 && (
                <section className="import-list">
                  <h3 className="m-0 text-caption font-medium text-cr-text-secondary">
                    {t('playImport.unmatched', {
                      count: nf.format(missing.length),
                    })}
                  </h3>
                  <ul className="import-list__items import-list__items--missing">
                    {missing.map((item, i) => (
                      <li key={`${item.label}-${String(i)}`} title={item.path}>
                        {item.label}
                      </li>
                    ))}
                  </ul>
                </section>
              )}
              {preview.skipped > 0 && (
                <p className="m-0 text-caption text-cr-text-secondary">
                  {t('playImport.skipped', {
                    count: nf.format(preview.skipped),
                  })}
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
            {t('playImport.cancel')}
          </Button>
          <Button
            variant="primary"
            disabled={busy || !preview || count === 0}
            onClick={() => void apply()}
          >
            {count === 1
              ? t('playImport.applyOne')
              : t('playImport.apply', { count: nf.format(count) })}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
