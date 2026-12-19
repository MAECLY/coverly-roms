import { useId, useState, type FormEvent, type JSX } from 'react';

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
  FieldError,
  FieldLabel,
} from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import {
  COLLECTION_COLORS,
  COLLECTION_ICONS,
  type CollectionView,
} from '@/ipc/collectionTypes';
import { errorKey, toBackendError } from '@/ipc/errors';
import type { Game } from '@/lib/games';
import { cn } from '@/lib/utils';

import { CollectionIcon } from './CollectionGlyph';
import { useCollectionActions } from './useCollectionActions';

export type CollectionDialogMode = 'create' | 'rename' | 'style';

export interface CollectionDialogProps {
  mode: CollectionDialogMode;
  /** The collection renamed or restyled. */
  collection?: CollectionView;
  /** Create: the games the new collection starts with. */
  games?: readonly Game[];
  onClose(): void;
  /** Create: the collection made. */
  onCreated?(c: CollectionView): void;
}

/**
 * Create, rename or restyle a collection (§9.2): a name, an icon from
 * the eight offered and an optional colour (radio groups, named for
 * screen readers). «Ya hay una colección con ese nombre» shows inline.
 */
export function CollectionDialog({
  mode,
  collection,
  games,
  onClose,
  onCreated,
}: CollectionDialogProps): JSX.Element {
  const t = useT();
  const id = useId();
  const actions = useCollectionActions();
  const [name, setName] = useState(collection?.name ?? '');
  const [icon, setIcon] = useState<string>(collection?.icon ?? 'folder');
  const [color, setColor] = useState<string | null>(collection?.color ?? null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const title =
    mode === 'create'
      ? t('collections.new')
      : mode === 'rename'
        ? t('collections.renameTitle')
        : t('collections.styleTitle');

  async function submit(ev: FormEvent) {
    ev.preventDefault();
    if (busy) return;
    setError(null);
    if (mode !== 'style' && name.trim() === '') {
      setError(t('errors.bad-collection-name'));
      return;
    }
    setBusy(true);
    try {
      const backend = await getBackend();
      if (mode === 'create') {
        const ids = (games ?? []).flatMap((g) =>
          g.entry.game_id ? [g.entry.game_id] : [],
        );
        const change = await backend.createCollection({
          name: name.trim(),
          kind: 'manual',
          icon,
          ...(color ? { color } : {}),
          ...(ids.length > 0 ? { games: ids } : {}),
        });
        const norm = name.trim().normalize('NFC').toLowerCase();
        const made = change.view.collections.find(
          (c) =>
            c.kind !== 'system' &&
            c.name.normalize('NFC').toLowerCase() === norm,
        );
        if (made) onCreated?.(made);
        await actions.run(
          () => Promise.resolve(change),
          t('collections.created', { name: name.trim() }),
        );
      } else if (collection) {
        const patch =
          mode === 'rename' ? { name: name.trim() } : { icon, color };
        const change = await backend.updateCollection(collection.id, patch);
        await actions.run(() => Promise.resolve(change));
      }
      onClose();
    } catch (e) {
      const err = toBackendError(e);
      setError(t(errorKey(err.code), { detail: err.detail ?? '' }));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent size="sm" aria-describedby={undefined}>
        <form onSubmit={(ev) => void submit(ev)} className="grid gap-4">
          <DialogHeader>
            <DialogTitle>{title}</DialogTitle>
          </DialogHeader>
          <DialogBody className="grid gap-4">
            {mode !== 'style' && (
              <Field invalid={error !== null}>
                <FieldLabel>{t('collections.nameLabel')}</FieldLabel>
                <FieldControl>
                  <Input
                    value={name}
                    maxLength={64}
                    onChange={(ev) => {
                      setName(ev.target.value);
                      setError(null);
                    }}
                  />
                </FieldControl>
                {error && <FieldError>{error}</FieldError>}
              </Field>
            )}
            {mode !== 'rename' && (
              <>
                <fieldset className="grid gap-1.5">
                  <legend className="mb-1.5 text-ui font-medium">
                    {t('collections.iconLabel')}
                  </legend>
                  <div
                    role="radiogroup"
                    aria-label={t('collections.iconLabel')}
                    className="flex flex-wrap gap-1.5"
                  >
                    {COLLECTION_ICONS.map((name) => {
                      return (
                        <label
                          key={name}
                          className="collection-choice"
                          title={t(`collections.icon.${name}`)}
                        >
                          <input
                            type="radio"
                            name={`${id}-icon`}
                            value={name}
                            checked={icon === name}
                            onChange={() => setIcon(name)}
                            className="sr-only"
                            aria-label={t(`collections.icon.${name}`)}
                          />
                          <CollectionIcon name={name} />
                        </label>
                      );
                    })}
                  </div>
                </fieldset>
                <fieldset className="grid gap-1.5">
                  <legend className="mb-1.5 text-ui font-medium">
                    {t('collections.colorLabel')}
                  </legend>
                  <div
                    role="radiogroup"
                    aria-label={t('collections.colorLabel')}
                    className="flex flex-wrap gap-1.5"
                  >
                    {[null, ...COLLECTION_COLORS].map((c) => (
                      <label
                        key={c ?? 'none'}
                        className={cn(
                          'collection-choice',
                          c === null && 'collection-choice--none',
                        )}
                        title={
                          c
                            ? t(`collections.color.${c}`)
                            : t('collections.noColor')
                        }
                      >
                        <input
                          type="radio"
                          name={`${id}-color`}
                          value={c ?? ''}
                          checked={color === c}
                          onChange={() => setColor(c)}
                          className="sr-only"
                          aria-label={
                            c
                              ? t(`collections.color.${c}`)
                              : t('collections.noColor')
                          }
                        />
                        <span
                          aria-hidden
                          className="collection-choice__swatch"
                          style={c ? { background: `var(--${c})` } : undefined}
                        />
                      </label>
                    ))}
                  </div>
                </fieldset>
                {mode === 'style' && error && (
                  <p role="alert" className="text-ui text-cr-danger">
                    {error}
                  </p>
                )}
              </>
            )}
          </DialogBody>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              {t('collections.cancel')}
            </Button>
            <Button type="submit" variant="primary" disabled={busy}>
              {mode === 'create'
                ? t('collections.create')
                : t('collections.save')}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
