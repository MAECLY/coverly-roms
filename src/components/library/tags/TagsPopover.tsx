import { Check, Minus, Plus, Settings2 } from 'lucide-react';
import { useId, useMemo, useState, type JSX, type KeyboardEvent } from 'react';

import { Input } from '@/components/ui/input';
import {
  Popover,
  PopoverAnchor,
  PopoverContent,
} from '@/components/ui/popover';
import { useT } from '@/i18n/useT';
import type { TagView } from '@/ipc/playerTypes';
import type { Game } from '@/lib/games';
import { cn } from '@/lib/utils';
import { useCollectionsStore } from '@/stores/collectionsStore';
import { useTagsStore } from '@/stores/tagsStore';

import type { MenuAnchor } from '../collections/GameMenu';
import { byName, tagKey, tagState, useTagActions } from './useTagActions';

/**
 * «Etiquetar…» (tanda C §8.1): the library's tags, ticked when every
 * selected game has one and mixed when some do. A click (or Enter on the
 * highlighted row) adds the tag to all of them, or takes it off all when
 * they all had it; «Crear «{name}»» makes the typed tag and adds it. Each
 * change is one undoable step with a toast.
 */
export function TagsPopover({
  games,
  anchor,
  onClose,
}: {
  games: readonly Game[];
  anchor: HTMLElement | MenuAnchor | null;
  onClose(): void;
}): JSX.Element | null {
  const t = useT();
  const id = useId();
  const actions = useTagActions();
  const tags = useTagsStore((s) => s.tags);
  const facts = useCollectionsStore((s) => s.facts);
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const [busy, setBusy] = useState(false);
  const ids = useMemo(
    () => games.flatMap((g) => (g.entry.game_id ? [g.entry.game_id] : [])),
    [games],
  );
  const sorted = useMemo(() => [...tags].sort(byName), [tags]);
  const q = tagKey(query);
  const shown = q ? sorted.filter((x) => tagKey(x.name).includes(q)) : sorted;
  const canCreate = q !== '' && !sorted.some((x) => tagKey(x.name) === q);
  const rows = shown.length + (canCreate ? 1 : 0);
  if (anchor === null) return null;
  const tagsOf = (game: string) => facts[game]?.tags;
  const n = ids.length;

  async function toggle(tag: TagView) {
    if (busy) return;
    setBusy(true);
    const state = tagState(tag.id, ids, tagsOf);
    if (state === 'all')
      await actions.run(
        () => useTagsStore.getState().tagGames(ids, [], [tag.id]),
        () =>
          n === 1
            ? t('tags.removedOne', { name: tag.name })
            : t('tags.removed', { name: tag.name, count: n }),
      );
    else
      await actions.run(
        () => useTagsStore.getState().tagGames(ids, [tag.name], []),
        () =>
          n === 1
            ? t('tags.addedOne', { name: tag.name })
            : t('tags.added', { name: tag.name, count: n }),
      );
    setBusy(false);
  }
  async function create() {
    const name = query.trim();
    if (busy || name === '') return;
    setBusy(true);
    const done = await actions.run(
      () => useTagsStore.getState().tagGames(ids, [name], []),
      () =>
        n === 1
          ? t('tags.addedOne', { name })
          : t('tags.added', { name, count: n }),
    );
    setBusy(false);
    if (done) setQuery('');
  }
  function pick(index: number) {
    const tag = shown[index];
    if (tag) void toggle(tag);
    else if (canCreate) void create();
  }
  function onKeyDown(ev: KeyboardEvent<HTMLInputElement>) {
    ev.stopPropagation();
    if (ev.key === 'ArrowDown') {
      ev.preventDefault();
      setActive((a) => Math.min(rows - 1, a + 1));
    } else if (ev.key === 'ArrowUp') {
      ev.preventDefault();
      setActive((a) => Math.max(0, a - 1));
    } else if (ev.key === 'Enter') {
      ev.preventDefault();
      if (rows > 0) pick(Math.min(active, rows - 1));
    } else if (ev.key === 'Escape') {
      ev.preventDefault();
      onClose();
    }
  }
  const optionId = (i: number) => `${id}-opt-${String(i)}`;
  const at = 'x' in anchor ? anchor : null;
  const title =
    n === 1 ? t('tags.bulkTitleOne') : t('tags.bulkTitle', { count: n });
  return (
    <Popover open onOpenChange={(open) => !open && onClose()}>
      {at ? (
        <PopoverAnchor asChild>
          <span
            aria-hidden
            className="pointer-events-none fixed size-0"
            style={{ left: at.x, top: at.y }}
          />
        </PopoverAnchor>
      ) : (
        <PopoverAnchor virtualRef={{ current: anchor as HTMLElement }} />
      )}
      <PopoverContent
        align="start"
        className="w-80 p-2"
        aria-label={title}
        onCloseAutoFocus={(ev) => {
          ev.preventDefault();
          document
            .querySelector<HTMLElement>('.library-content [data-view-root]')
            ?.focus();
        }}
      >
        <p className="tags-pop__h">{title}</p>
        <Input
          size="sm"
          value={query}
          maxLength={40}
          placeholder={t('tags.placeholder')}
          aria-label={t('tags.placeholder')}
          role="combobox"
          aria-expanded
          aria-controls={`${id}-list`}
          aria-activedescendant={
            rows > 0 ? optionId(Math.min(active, rows - 1)) : undefined
          }
          onChange={(ev) => {
            setQuery(ev.target.value);
            setActive(0);
          }}
          onKeyDown={onKeyDown}
        />
        <ul
          id={`${id}-list`}
          role="listbox"
          aria-multiselectable
          aria-label={title}
          aria-busy={busy || undefined}
          className="add-to__list"
        >
          {shown.map((tag, i) => {
            const state = tagState(tag.id, ids, tagsOf);
            return (
              // Keys go through the combobox input (aria-activedescendant).
              // eslint-disable-next-line jsx-a11y/click-events-have-key-events
              <li
                key={tag.id}
                id={optionId(i)}
                role="option"
                aria-selected={state === 'all'}
                aria-checked={state === 'some' ? 'mixed' : state === 'all'}
                title={state === 'some' ? t('tags.mixed') : undefined}
                data-active={i === active ? '' : undefined}
                className="add-to__row"
                onMouseEnter={() => setActive(i)}
                onMouseDown={(ev) => ev.preventDefault()}
                onClick={() => pick(i)}
              >
                <span
                  className={cn(
                    'add-to__box',
                    state !== 'none' && 'add-to__box--on',
                  )}
                  aria-hidden
                >
                  {state === 'all' && (
                    <Check className="size-3.5" strokeWidth={2.5} />
                  )}
                  {state === 'some' && (
                    <Minus className="size-3.5" strokeWidth={2.5} />
                  )}
                </span>
                <span className="add-to__name">{tag.name}</span>
              </li>
            );
          })}
          {shown.length === 0 && !canCreate && (
            <li className="add-to__empty">{t('tags.empty')}</li>
          )}
          {canCreate && (
            // eslint-disable-next-line jsx-a11y/click-events-have-key-events
            <li
              id={optionId(shown.length)}
              role="option"
              aria-selected={false}
              data-active={active === shown.length ? '' : undefined}
              className="add-to__row add-to__row--new"
              onMouseEnter={() => setActive(shown.length)}
              onMouseDown={(ev) => ev.preventDefault()}
              onClick={() => pick(shown.length)}
            >
              <Plus aria-hidden className="size-4" />
              <span className="add-to__name">
                {t('tags.create', { name: query.trim() })}
              </span>
            </li>
          )}
        </ul>
        <button
          type="button"
          className="tags-pop__manage"
          onClick={() => {
            onClose();
            useTagsStore.getState().openManager();
          }}
        >
          <Settings2 aria-hidden className="size-4" />
          {t('tags.manage')}
        </button>
      </PopoverContent>
    </Popover>
  );
}
