import { Pencil, Trash2 } from 'lucide-react';
import {
  useContext,
  useId,
  useMemo,
  useState,
  type FormEvent,
  type JSX,
} from 'react';

import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { errorKey, toBackendError } from '@/ipc/errors';
import type { TagView } from '@/ipc/playerTypes';
import { useCollectionsStore } from '@/stores/collectionsStore';
import { useTagsStore } from '@/stores/tagsStore';

import { byName, tagKey, useTagActions } from './useTagActions';

/**
 * «Gestionar etiquetas…» (tanda C §8.1): every tag of the library with how
 * many games carry it; rename in place (a name another tag has says so
 * under the field) and delete with «Deshacer» in the toast.
 */
export function TagManager({ onClose }: { onClose(): void }): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const tags = useTagsStore((s) => s.tags);
  const facts = useCollectionsStore((s) => s.facts);
  const [query, setQuery] = useState('');
  const [editing, setEditing] = useState<string | null>(null);
  const nf = new Intl.NumberFormat(locale);
  const counts = useMemo(() => {
    const out = new Map<string, number>();
    for (const f of Object.values(facts))
      for (const tag of f.tags ?? []) out.set(tag, (out.get(tag) ?? 0) + 1);
    return out;
  }, [facts]);
  const q = tagKey(query);
  const shown = [...tags]
    .sort(byName)
    .filter((x) => q === '' || tagKey(x.name).includes(q));

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent size="md" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>{t('tags.managerTitle')}</DialogTitle>
        </DialogHeader>
        <DialogBody className="grid gap-3">
          {tags.length > 6 && (
            <Input
              size="sm"
              value={query}
              placeholder={t('tags.search')}
              aria-label={t('tags.search')}
              onChange={(e) => setQuery(e.target.value)}
            />
          )}
          {tags.length === 0 ? (
            <p className="m-0 text-ui text-cr-text-secondary">
              {t('tags.empty')}
            </p>
          ) : (
            <ul className="tag-manager" aria-label={t('tags.title')}>
              {shown.map((tag) => (
                <li key={tag.id} className="tag-manager__row">
                  {editing === tag.id ? (
                    <RenameRow tag={tag} onDone={() => setEditing(null)} />
                  ) : (
                    <ManagerRow
                      tag={tag}
                      count={counts.get(tag.id) ?? 0}
                      nf={nf}
                      onRename={() => setEditing(tag.id)}
                    />
                  )}
                </li>
              ))}
            </ul>
          )}
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {t('sheet.close')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function ManagerRow({
  tag,
  count,
  nf,
  onRename,
}: {
  tag: TagView;
  count: number;
  nf: Intl.NumberFormat;
  onRename(): void;
}) {
  const t = useT();
  const actions = useTagActions();
  return (
    <>
      <span className="tag-manager__name">{tag.name}</span>
      <span className="tag-manager__count">
        {count === 1
          ? t('tags.countOne')
          : t('tags.count', { count: nf.format(count) })}
      </span>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={`${t('tags.rename')}: ${tag.name}`}
        onClick={onRename}
      >
        <Pencil aria-hidden />
      </Button>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={`${t('tags.delete')}: ${tag.name}`}
        onClick={() =>
          void actions.run(
            () => useTagsStore.getState().remove(tag.id),
            () => t('tags.deleted', { name: tag.name }),
          )
        }
      >
        <Trash2 aria-hidden />
      </Button>
    </>
  );
}

function RenameRow({ tag, onDone }: { tag: TagView; onDone(): void }) {
  const t = useT();
  const id = useId();
  const actions = useTagActions();
  const [name, setName] = useState(tag.name);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (busy) return;
    if (name.trim() === tag.name) {
      onDone();
      return;
    }
    setBusy(true);
    try {
      const change = await useTagsStore.getState().rename(tag.id, name.trim());
      // The toast's «Deshacer» puts the old name back.
      void actions.run(
        () => Promise.resolve(change),
        () => t('tags.renamed', { name: name.trim() }),
      );
      onDone();
    } catch (err) {
      const e2 = toBackendError(err);
      setError(t(errorKey(e2.code), { detail: e2.detail ?? '' }));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form className="tag-manager__rename" onSubmit={(e) => void submit(e)}>
      <Input
        size="sm"
        // eslint-disable-next-line jsx-a11y/no-autofocus -- opened to type the name
        autoFocus
        value={name}
        maxLength={40}
        aria-label={t('tags.rename')}
        aria-invalid={error !== null || undefined}
        aria-describedby={error ? `${id}-err` : undefined}
        onChange={(e) => {
          setName(e.target.value);
          setError(null);
        }}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === 'Escape') {
            e.preventDefault();
            onDone();
          }
        }}
      />
      <Button type="submit" size="sm" variant="primary" disabled={busy}>
        {t('player.save')}
      </Button>
      <Button type="button" size="sm" variant="ghost" onClick={onDone}>
        {t('player.cancel')}
      </Button>
      {error && (
        <p
          id={`${id}-err`}
          role="alert"
          className="sheet-editor__error tag-manager__err"
        >
          {error}
        </p>
      )}
    </form>
  );
}
