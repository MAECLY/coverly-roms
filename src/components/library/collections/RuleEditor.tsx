import { Plus, X } from 'lucide-react';
import {
  useContext,
  useEffect,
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
import {
  Field,
  FieldControl,
  FieldError,
  FieldLabel,
} from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { NativeSelect } from '@/components/ui/select';
import { Switch } from '@/components/ui/switch';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import {
  MAX_WITHIN_DAYS,
  RULE_ACHIEVEMENT_VALUES,
  RULE_ART_VALUES,
  RULE_FIELDS,
  RULE_INTEGRITY_VALUES,
  type CollectionRule,
  type CollectionView,
  type GameFactsView,
  type RuleClause,
  type RuleField,
  type RuleListField,
} from '@/ipc/collectionTypes';
import { errorKey, toBackendError } from '@/ipc/errors';
import { PLAY_STATUSES, VARIANTS, type TagView } from '@/ipc/playerTypes';
import type { LibraryView } from '@/ipc/types';
import { collectionName } from '@/lib/collectionName';
import {
  isListField,
  MAX_CLAUSES,
  ruleProblem,
  ruleUsesSheet,
  systemIdOf,
  YEAR_MAX,
  YEAR_MIN,
  type DroppedPart,
} from '@/lib/collectionRule';
import { artFilterMedia } from '@/lib/filters';
import type { Game } from '@/lib/games';
import { ruleGames, useCollectionsStore } from '@/stores/collectionsStore';
import { useTagsStore } from '@/stores/tagsStore';

import { useShownArt } from '../useShownArt';
import { useCollectionActions } from './useCollectionActions';

/** How long the count waits for the editing to settle. */
export const RULE_COUNT_DEBOUNCE_MS = 150;

interface Option {
  value: string;
  label: string;
}

/** A clause being edited; list clauses may still have no values. */
type Draft = RuleClause & { key: number };

const NONE: readonly string[] = [];

let nextKey = 1;
const keyed = (c: RuleClause): Draft => ({ ...c, key: nextKey++ });

function blank(field: RuleField): RuleClause {
  if (field === 'year') return { field, from: YEAR_MIN };
  if (field === 'players') return { field, atLeast: 2 };
  if (field === 'rating') return { field, atLeast: 4 };
  if (field === 'played') return { field, withinDays: 30 };
  if (field === 'favorite') return { field, is: true };
  return { field: field as RuleListField, in: [] };
}

/** The clauses that can be evaluated now (list ones need a value). */
function complete(drafts: readonly Draft[]): RuleClause[] {
  return drafts
    .filter((d) => !('in' in d) || d.in.length > 0)
    .map(({ key: _key, ...c }) => c as RuleClause);
}

/** The values each list field offers: what this library has. */
function useOptions(
  view: LibraryView,
  facts: Readonly<Record<string, GameFactsView>>,
  locale: string,
  tags: readonly TagView[],
  /** The art values the rule already has: always offered. */
  used: readonly string[],
): Record<RuleListField, Option[]> {
  const t = useT();
  const shown = useShownArt(view);
  return useMemo(() => {
    const sorted = (xs: Iterable<string>) =>
      [...new Set(xs)].filter(Boolean).sort((a, b) => a.localeCompare(b));
    const langName = (() => {
      try {
        return new Intl.DisplayNames([locale], { type: 'language' });
      } catch {
        return null;
      }
    })();
    const facts_ = Object.values(facts);
    const systems = new Map<string, string>();
    for (const s of view.systems)
      if (s.roms > 0) systems.set(systemIdOf(view, s.index), s.name);
    return {
      system: [...systems]
        .map(([value, label]) => ({ value, label }))
        .sort((a, b) => a.label.localeCompare(b.label)),
      region: sorted(view.entries.flatMap((e) => e.regions)).map((r) => ({
        value: r,
        label: t(`regions.${r}`),
      })),
      language: sorted(facts_.flatMap((f) => f.languages ?? [])).map((l) => ({
        value: l,
        label: langName?.of(l) ?? l,
      })),
      genre: sorted(facts_.flatMap((f) => f.genres ?? [])).map((g) => ({
        value: g,
        label: g,
      })),
      location: view.locations.flatMap((l) =>
        l.id ? [{ value: l.id, label: l.label }] : [],
      ),
      art: RULE_ART_VALUES.filter((a) => {
        const media = artFilterMedia(a);
        return media === null || shown.includes(media) || used.includes(a);
      }).map((a) => ({
        value: a,
        label: t(`filters.artOptions.${a}`),
      })),
      ext: sorted(
        view.entries.map((e) => e.ext.replace(/^\./, '').toLowerCase()),
      ).map((x) => ({ value: x, label: `.${x}` })),
      tag: tags.map((tag) => ({ value: tag.id, label: tag.name })),
      variant: VARIANTS.map((v) => ({ value: v, label: t(`variants.${v}`) })),
      status: PLAY_STATUSES.map((st) => ({
        value: st,
        label: t(`player.statusOptions.${st}`),
      })),
      achievements: RULE_ACHIEVEMENT_VALUES.map((v) => ({
        value: v,
        label: t(`filters.ach.${v}`),
      })),
      integrity: RULE_INTEGRITY_VALUES.map((v) => ({
        value: v,
        label: t(`filters.int.${v}`),
      })),
    };
  }, [view, facts, locale, t, tags, shown, used]);
}

export interface RuleEditorProps {
  /** Absent: a new smart collection. */
  collection?: CollectionView;
  /** Prefilled rule («Guardar este filtro como colección»). */
  rule?: CollectionRule;
  /** What the filter had that a rule cannot hold. */
  dropped?: readonly DroppedPart[];
  view: LibraryView;
  /** The games counted: hidden ones left out unless «Mostrar ocultos». */
  games: readonly Game[];
  onClose(): void;
}

/**
 * The smart collection rule editor (§9.5): a name and the conditions all
 * games must meet, values chosen from what the library has; the count of
 * games that match updates as you edit and is announced politely. A
 * rule from a newer Coverly is shown read-only.
 */
export function RuleEditor({
  collection,
  rule,
  dropped = [],
  view,
  games,
  onClose,
}: RuleEditorProps): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const actions = useCollectionActions();
  const facts = useCollectionsStore((s) => s.facts);
  const collections = useCollectionsStore((s) => s.collections);
  const tags = useTagsStore((s) => s.tags);
  const [usedArt] = useState(() =>
    (rule ?? collection?.rule)?.all.flatMap((c) =>
      c.field === 'art' ? c.in : [],
    ),
  );
  const options = useOptions(view, facts, locale, tags, usedArt ?? NONE);
  const readOnly = collection?.rule_unreadable === true;
  const [name, setName] = useState(collection?.name ?? '');
  const [drafts, setDrafts] = useState<Draft[]>(() =>
    (rule ?? collection?.rule ?? { v: 1, all: [] }).all.map(keyed),
  );
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // The live count, settled 150 ms after the last change.
  const [settled, setSettled] = useState<RuleClause[]>(() => complete(drafts));
  useEffect(() => {
    const timer = setTimeout(
      () => setSettled(complete(drafts)),
      RULE_COUNT_DEBOUNCE_MS,
    );
    return () => clearTimeout(timer);
  }, [drafts]);
  const favoriteIds = useMemo(
    () =>
      new Set(
        collections.find((c) => c.system_key === 'favorites')?.members ?? [],
      ),
    [collections],
  );
  const count = useMemo(
    () =>
      readOnly
        ? null
        : ruleGames({ v: 1, all: settled }, games, view, facts, favoriteIds)
            .length,
    [readOnly, settled, games, view, facts, favoriteIds],
  );
  const withFacts = useMemo(
    () => games.filter((g) => g.entry.game_id && facts[g.entry.game_id]).length,
    [games, facts],
  );
  const usesSheet = ruleUsesSheet({ v: 1, all: settled });
  const nf = useMemo(() => new Intl.NumberFormat(locale), [locale]);
  const droppedText = useMemo(() => {
    if (dropped.length === 0) return null;
    const parts = dropped.map((p) => t(`rules.droppedPart.${p}`));
    return new Intl.ListFormat(locale, { type: 'conjunction' }).format(parts);
  }, [dropped, locale, t]);

  const update = (key: number, next: RuleClause) =>
    setDrafts((ds) => ds.map((d) => (d.key === key ? { ...next, key } : d)));
  const removeClause = (key: number) =>
    setDrafts((ds) => ds.filter((d) => d.key !== key));

  async function submit(ev: FormEvent) {
    ev.preventDefault();
    if (busy || readOnly) return;
    setError(null);
    if (name.trim() === '') {
      setError(t('errors.bad-collection-name'));
      return;
    }
    const next: CollectionRule = { v: 1, all: complete(drafts) };
    if (ruleProblem(next) !== null) {
      setError(t('errors.bad-rule', { detail: '' }));
      return;
    }
    setBusy(true);
    try {
      const backend = await getBackend();
      if (collection) {
        const change = await backend.updateCollection(collection.id, {
          rule: next,
          ...(name.trim() !== collection.name ? { name: name.trim() } : {}),
        });
        await actions.run(() => Promise.resolve(change));
      } else {
        const change = await backend.createCollection({
          name: name.trim(),
          kind: 'smart',
          rule: next,
        });
        await actions.run(
          () => Promise.resolve(change),
          t('collections.created', { name: name.trim() }),
        );
      }
      onClose();
    } catch (e) {
      const err = toBackendError(e);
      setError(t(errorKey(err.code), { detail: err.detail ?? '' }));
    } finally {
      setBusy(false);
    }
  }

  const title = collection
    ? t('rules.editTitle', { name: collectionName(collection, t) })
    : t('rules.newTitle');
  const countText =
    count === null
      ? ''
      : count === 1
        ? t('rules.matchesOne')
        : t('rules.matches', { count: nf.format(count) });

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent size="lg" aria-describedby={undefined}>
        <form onSubmit={(ev) => void submit(ev)} className="grid gap-4">
          <DialogHeader>
            <DialogTitle>{title}</DialogTitle>
          </DialogHeader>
          <DialogBody className="grid gap-4">
            <Field invalid={error !== null && name.trim() === ''}>
              <FieldLabel>{t('collections.nameLabel')}</FieldLabel>
              <FieldControl>
                <Input
                  value={name}
                  maxLength={64}
                  readOnly={readOnly}
                  onChange={(ev) => {
                    setName(ev.target.value);
                    setError(null);
                  }}
                />
              </FieldControl>
            </Field>
            {readOnly ? (
              <p className="m-0 rounded-md bg-cr-surface-sunken px-3 py-2 text-ui text-cr-text-secondary">
                {t('collections.unreadableRule')}
              </p>
            ) : (
              <fieldset className="grid gap-2">
                <legend className="mb-2 text-ui font-medium">
                  {t('rules.title')}
                </legend>
                {drafts.length === 0 && (
                  <p className="m-0 text-ui text-cr-text-secondary">
                    {t('rules.empty')}
                  </p>
                )}
                <ul className="m-0 grid list-none gap-2 p-0">
                  {drafts.map((d, i) => (
                    <li key={d.key}>
                      <ClauseRow
                        draft={d}
                        index={i}
                        idBase={id}
                        options={options}
                        onChange={(c) => update(d.key, c)}
                        onRemove={() => removeClause(d.key)}
                      />
                    </li>
                  ))}
                </ul>
                <div>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    disabled={drafts.length >= MAX_CLAUSES}
                    onClick={() =>
                      setDrafts((ds) => [...ds, keyed(blank('system'))])
                    }
                  >
                    <Plus aria-hidden />
                    {t('rules.add')}
                  </Button>
                </div>
              </fieldset>
            )}
            <div className="grid gap-1 border-t border-cr-border pt-3">
              <p
                aria-live="polite"
                data-rule-count=""
                className="m-0 text-ui font-semibold tabular-nums"
              >
                {countText}
              </p>
              {usesSheet && (
                <p className="m-0 text-caption text-cr-text-secondary">
                  {t('rules.sheetNote', {
                    with: nf.format(withFacts),
                    total: nf.format(games.length),
                  })}
                </p>
              )}
              {droppedText && (
                <p className="m-0 text-caption text-cr-text-secondary">
                  {t('rules.dropped', { parts: droppedText })}
                </p>
              )}
              {error && name.trim() !== '' && (
                <FieldError className="m-0">{error}</FieldError>
              )}
            </div>
          </DialogBody>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              {t('collections.cancel')}
            </Button>
            {!readOnly && (
              <Button type="submit" variant="primary" disabled={busy}>
                {collection ? t('collections.save') : t('collections.create')}
              </Button>
            )}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

interface ClauseRowProps {
  draft: Draft;
  index: number;
  idBase: string;
  options: Record<RuleListField, Option[]>;
  onChange(c: RuleClause): void;
  onRemove(): void;
}

/** One condition: field, «es / no es», its values, and remove. */
function ClauseRow({
  draft,
  index,
  idBase,
  options,
  onChange,
  onRemove,
}: ClauseRowProps): JSX.Element {
  const t = useT();
  const field = draft.field;
  const fieldLabel = t(`rules.field.${field}`);
  const rowId = `${idBase}-c${index}`;
  const negatable = field !== 'favorite';
  const not = 'not' in draft && draft.not === true;
  const { key: _key, ...clause } = draft;
  const setNot = (v: boolean) => {
    const { not: _old, ...rest } = clause as RuleClause & { not?: boolean };
    onChange((v ? { ...rest, not: true } : rest) as RuleClause);
  };
  const number = (raw: string): number | undefined => {
    const n = Number.parseInt(raw, 10);
    return Number.isFinite(n) ? n : undefined;
  };

  let values: JSX.Element;
  if (isListField(field) && 'in' in draft) {
    const list = clause as RuleClause & { field: RuleListField; in: string[] };
    const opts = options[field as RuleListField];
    const labelOf = (v: string) => opts.find((o) => o.value === v)?.label ?? v;
    const left = opts.filter((o) => !draft.in.includes(o.value));
    values = (
      <div className="flex min-w-0 flex-wrap items-center gap-1.5">
        {draft.in.map((v) => (
          <span key={v} className="rule-chip">
            {labelOf(v)}
            <button
              type="button"
              className="rule-chip__remove"
              aria-label={t('rules.removeValue', { value: labelOf(v) })}
              onClick={() =>
                onChange({ ...list, in: draft.in.filter((x) => x !== v) })
              }
            >
              <X aria-hidden className="size-3" />
            </button>
          </span>
        ))}
        {left.length > 0 && (
          <NativeSelect
            size="sm"
            className="w-auto max-w-48"
            aria-label={t('rules.pickFor', { field: fieldLabel })}
            value=""
            onChange={(ev) => {
              const v = ev.target.value;
              if (!v) return;
              onChange({ ...list, in: [...draft.in, v] });
            }}
          >
            <option value="">{t('rules.pick')}</option>
            {left.map((o) => (
              <option key={o.value} value={o.value}>
                {o.label}
              </option>
            ))}
          </NativeSelect>
        )}
      </div>
    );
  } else if (draft.field === 'year') {
    const d = draft;
    values = (
      <div className="flex items-center gap-2">
        <label className="flex items-center gap-1.5 text-ui">
          {t('rules.from')}
          <Input
            type="number"
            className="w-24"
            min={YEAR_MIN}
            max={YEAR_MAX}
            value={d.from ?? ''}
            onChange={(ev) => {
              const { from: _f, ...rest } = clause as typeof d;
              const n = number(ev.target.value);
              onChange(n === undefined ? rest : { ...rest, from: n });
            }}
          />
        </label>
        <label className="flex items-center gap-1.5 text-ui">
          {t('rules.to')}
          <Input
            type="number"
            className="w-24"
            min={YEAR_MIN}
            max={YEAR_MAX}
            value={d.to ?? ''}
            onChange={(ev) => {
              const { to: _t, ...rest } = clause as typeof d;
              const n = number(ev.target.value);
              onChange(n === undefined ? rest : { ...rest, to: n });
            }}
          />
        </label>
      </div>
    );
  } else if (draft.field === 'players') {
    const d = draft;
    values = (
      <label className="flex items-center gap-1.5 text-ui">
        {t('rules.atLeast')}
        <Input
          type="number"
          className="w-20"
          min={1}
          max={64}
          value={d.atLeast}
          onChange={(ev) =>
            onChange({
              ...(clause as typeof d),
              atLeast: number(ev.target.value) ?? 1,
            })
          }
        />
      </label>
    );
  } else if (draft.field === 'rating' || draft.field === 'played') {
    // «Al menos [4] estrellas», «En los últimos [30] días»: the number
    // sits where the sentence puts it, in either language.
    const rating = draft.field === 'rating';
    const [before = '', after = ''] = t(
      rating ? 'rules.atLeastStars' : 'rules.withinDays',
    ).split(rating ? '{count}' : '{days}');
    const value = 'atLeast' in draft ? draft.atLeast : draft.withinDays;
    values = (
      <label className="flex items-center gap-1.5 text-ui">
        {before.trim()}
        <Input
          type="number"
          className="w-20"
          min={1}
          max={rating ? 5 : MAX_WITHIN_DAYS}
          aria-label={t(rating ? 'rules.stars' : 'rules.days')}
          value={value}
          onChange={(ev) => {
            const n = number(ev.target.value) ?? 1;
            onChange(
              rating
                ? {
                    ...(clause as RuleClause & { field: 'rating' }),
                    atLeast: n,
                  }
                : {
                    ...(clause as RuleClause & { field: 'played' }),
                    withinDays: n,
                  },
            );
          }}
        />
        {after.trim()}
      </label>
    );
  } else {
    const d = draft as Draft & { field: 'favorite'; is: boolean };
    values = (
      <label className="flex items-center gap-2 text-ui">
        <Switch
          checked={d.is}
          onCheckedChange={(is) => onChange({ field: 'favorite', is })}
        />
        {d.is ? t('rules.yes') : t('rules.no')}
      </label>
    );
  }

  return (
    <div
      className="rule-row"
      role="group"
      aria-label={t('rules.clause', { n: index + 1, field: fieldLabel })}
      id={rowId}
    >
      <NativeSelect
        size="sm"
        aria-label={t('rules.fieldLabel')}
        value={field}
        onChange={(ev) => onChange(blank(ev.target.value as RuleField))}
      >
        {RULE_FIELDS.map((f) => (
          <option key={f} value={f}>
            {t(`rules.field.${f}`)}
          </option>
        ))}
      </NativeSelect>
      {negatable ? (
        <NativeSelect
          size="sm"
          aria-label={t('rules.operator')}
          value={not ? 'not' : 'is'}
          onChange={(ev) => setNot(ev.target.value === 'not')}
        >
          <option value="is">{t('rules.is')}</option>
          <option value="not">{t('rules.isNot')}</option>
        </NativeSelect>
      ) : (
        <span aria-hidden />
      )}
      {values}
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        className="text-cr-text-secondary"
        aria-label={t('rules.remove')}
        onClick={onRemove}
      >
        <X aria-hidden />
      </Button>
    </div>
  );
}
