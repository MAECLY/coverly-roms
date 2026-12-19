import { Check, Minus, Plus } from 'lucide-react';
import { useId, useMemo, useState, type JSX, type KeyboardEvent } from 'react';

import { Input } from '@/components/ui/input';
import {
  Popover,
  PopoverAnchor,
  PopoverContent,
} from '@/components/ui/popover';
import { useT } from '@/i18n/useT';
import type { CollectionView } from '@/ipc/collectionTypes';
import type { Game } from '@/lib/games';
import { cn } from '@/lib/utils';
import type { Membership } from '@/stores/collectionsStore';

import { CollectionGlyph } from './CollectionGlyph';
import { triState } from './triState';
import type { MenuAnchor } from './GameMenu';
import type { CollectionActions } from './useCollectionActions';

export interface AddToCollectionProps {
  games: readonly Game[];
  collections: readonly CollectionView[];
  membership: Membership;
  actions: CollectionActions;
  /** Where it opens: a button, or the pointer. */
  anchor: HTMLElement | MenuAnchor | null;
  onClose(): void;
  /** «Nueva colección…» with nothing typed: the create dialog. */
  onNewCollection(): void;
}

/**
 * «Añadir a colección…» (§9.6): the manual collections, ticked when every
 * game is in one and mixed when some are; Enter toggles the highlighted
 * row; «Nueva colección…» creates one with the typed text and adds.
 * Every change applies at once with an undo toast.
 */
export function AddToCollection({
  games,
  collections,
  membership,
  actions,
  anchor,
  onClose,
  onNewCollection,
}: AddToCollectionProps): JSX.Element | null {
  const t = useT();
  const id = useId();
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const manual = useMemo(
    () =>
      collections
        .filter((c) => c.kind === 'manual')
        .sort((a, b) => a.position - b.position),
    [collections],
  );
  const q = query.trim().normalize('NFC').toLowerCase();
  const shown = q
    ? manual.filter((c) => c.name.normalize('NFC').toLowerCase().includes(q))
    : manual;
  const exact = manual.some((c) => c.name.normalize('NFC').toLowerCase() === q);
  const canCreate = q !== '' && !exact;
  const rows = shown.length + (canCreate || q === '' ? 1 : 0);
  if (anchor === null) return null;

  async function toggle(c: CollectionView) {
    const state = triState(membership, c.id, games);
    if (state === 'all') await actions.remove(c.id, games);
    else
      await actions.add(
        c.id,
        games.filter((g) => !membership.members.get(c.id)?.has(g.entry.id)),
      );
  }
  async function create() {
    const name = query.trim();
    if (!name) {
      onClose();
      onNewCollection();
      return;
    }
    const made = await actions.create({ name, kind: 'manual', games });
    if (made) onClose();
  }
  function pick(index: number) {
    const c = shown[index];
    if (c) void toggle(c);
    else void create();
  }
  function onKeyDown(ev: KeyboardEvent<HTMLInputElement>) {
    if (ev.key === 'ArrowDown') {
      ev.preventDefault();
      setActive((a) => Math.min(rows - 1, a + 1));
    } else if (ev.key === 'ArrowUp') {
      ev.preventDefault();
      setActive((a) => Math.max(0, a - 1));
    } else if (ev.key === 'Enter') {
      ev.preventDefault();
      pick(Math.min(active, rows - 1));
    }
  }
  const optionId = (i: number) => `${id}-opt-${i}`;
  const at = 'x' in anchor ? anchor : null;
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
        aria-label={t('collections.addTo')}
        onCloseAutoFocus={(ev) => {
          ev.preventDefault();
          document
            .querySelector<HTMLElement>('.library-content [data-view-root]')
            ?.focus();
        }}
      >
        <Input
          size="sm"
          value={query}
          placeholder={t('collections.search')}
          aria-label={t('collections.search')}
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
          aria-label={t('collections.addTo')}
          className="add-to__list"
        >
          {shown.map((c, i) => {
            const state = triState(membership, c.id, games);
            return (
              // Keys go through the combobox input (aria-activedescendant).
              // eslint-disable-next-line jsx-a11y/click-events-have-key-events
              <li
                key={c.id}
                id={optionId(i)}
                role="option"
                aria-selected={state === 'all'}
                aria-checked={state === 'some' ? 'mixed' : state === 'all'}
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
                <CollectionGlyph collection={c} />
                <span className="add-to__name">{c.name}</span>
              </li>
            );
          })}
          {shown.length === 0 && q !== '' && !canCreate && (
            <li className="add-to__empty">{t('collections.noResults')}</li>
          )}
          {(canCreate || q === '') && (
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
                {canCreate
                  ? t('collections.newNamed', { name: query.trim() })
                  : t('collections.newEllipsis')}
              </span>
            </li>
          )}
        </ul>
      </PopoverContent>
    </Popover>
  );
}
