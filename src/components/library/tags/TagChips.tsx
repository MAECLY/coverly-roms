import { Plus, X } from 'lucide-react';
import {
  useId,
  useMemo,
  useRef,
  useState,
  type JSX,
  type KeyboardEvent,
} from 'react';

import { Input } from '@/components/ui/input';
import { useT } from '@/i18n/useT';
import type { TagView } from '@/ipc/playerTypes';
import { useCollectionsStore } from '@/stores/collectionsStore';
import { useTagsStore } from '@/stores/tagsStore';

import { byName, tagKey, useTagActions } from './useTagActions';

/** Suggestions offered under the input at most. */
const SUGGEST = 6;

const NO_TAGS: readonly string[] = [];

/**
 * A game's free tags (tanda C §8.1): chips with a remove button and, when
 * the game can be changed, an input where Enter adds the typed tag (an
 * existing one when the name matches, keeping its case) and Backspace on
 * an empty input removes the last. Matching tags are offered as you type.
 * Each change is saved at once; removing shows «Deshacer».
 */
export function TagChips({
  gameId,
  editable,
}: {
  gameId: string;
  editable: boolean;
}): JSX.Element {
  const t = useT();
  const id = useId();
  const actions = useTagActions();
  const byId = useTagsStore((s) => s.byId);
  const all = useTagsStore((s) => s.tags);
  const ids = useCollectionsStore((s) => s.facts[gameId]?.tags ?? NO_TAGS);
  const [text, setText] = useState('');
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const mine = useMemo(
    () =>
      ids
        .map((x) => byId.get(x))
        .filter((x): x is TagView => x !== undefined)
        .sort(byName),
    [ids, byId],
  );
  const q = tagKey(text);
  const offered = useMemo(() => {
    if (q === '') return [];
    const have = new Set(ids);
    return all
      .filter((x) => !have.has(x.id) && tagKey(x.name).includes(q))
      .slice(0, SUGGEST);
  }, [all, ids, q]);
  const exact =
    all.some((x) => tagKey(x.name) === q) ||
    mine.some((x) => tagKey(x.name) === q);

  async function add(name: string) {
    if (busy || tagKey(name) === '') return;
    setBusy(true);
    const done = await actions.run(() =>
      useTagsStore.getState().tagGames([gameId], [name.trim()], []),
    );
    setBusy(false);
    if (done) setText('');
    input.current?.focus();
  }
  async function remove(tag: TagView) {
    if (busy) return;
    setBusy(true);
    await actions.run(
      () => useTagsStore.getState().tagGames([gameId], [], [tag.id]),
      () => t('tags.removedOne', { name: tag.name }),
    );
    setBusy(false);
  }
  function onKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    // The library's shortcuts never see what is typed here.
    e.stopPropagation();
    if (e.key === 'Enter') {
      e.preventDefault();
      const match = all.find((x) => tagKey(x.name) === q);
      void add(match ? match.name : text);
    } else if (e.key === 'Backspace' && text === '' && mine.length > 0) {
      e.preventDefault();
      void remove(mine[mine.length - 1]!);
    } else if (e.key === 'Escape' && text !== '') {
      e.preventDefault();
      setText('');
    }
  }

  return (
    <div className="tag-chips" aria-busy={busy || undefined}>
      {mine.length > 0 && (
        <ul
          className="extras-tags tag-chips__list"
          aria-label={t('tags.title')}
        >
          {mine.map((tag) => (
            <li
              key={tag.id}
              className={
                editable
                  ? 'extras-tag extras-tag--edit tag-chip'
                  : 'extras-tag tag-chip'
              }
            >
              {tag.name}
              {editable && (
                <button
                  type="button"
                  className="extras-tag__x"
                  aria-label={t('tags.remove', { name: tag.name })}
                  disabled={busy}
                  onClick={() => void remove(tag)}
                >
                  <X aria-hidden />
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      {mine.length === 0 && !editable && (
        <p className="tag-chips__none">{t('tags.none')}</p>
      )}
      {editable && (
        <div className="tag-chips__add">
          <Input
            ref={input}
            size="sm"
            type="text"
            value={text}
            maxLength={40}
            aria-label={t('tags.add')}
            aria-describedby={offered.length > 0 ? `${id}-offer` : undefined}
            placeholder={t('tags.placeholder')}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={onKeyDown}
          />
          {q !== '' && (offered.length > 0 || !exact) && (
            <ul id={`${id}-offer`} className="extras-tags tag-chips__offer">
              {offered.map((tag) => (
                <li key={tag.id}>
                  <button
                    type="button"
                    className="extras-tag extras-tag--offer"
                    disabled={busy}
                    onClick={() => void add(tag.name)}
                  >
                    {tag.name}
                  </button>
                </li>
              ))}
              {!exact && (
                <li>
                  <button
                    type="button"
                    className="extras-tag extras-tag--offer tag-chips__create"
                    disabled={busy}
                    onClick={() => void add(text)}
                  >
                    <Plus aria-hidden />
                    {t('tags.create', { name: text.trim() })}
                  </button>
                </li>
              )}
            </ul>
          )}
        </div>
      )}
    </div>
  );
}
