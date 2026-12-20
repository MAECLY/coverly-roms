import { ArrowDownWideNarrow, ArrowUpNarrowWide, Download } from 'lucide-react';
import { useContext, useId, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { NativeSelect } from '@/components/ui/select';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { CollectionView, RuleClause } from '@/ipc/collectionTypes';
import type { LibraryView } from '@/ipc/types';
import { collectionName } from '@/lib/collectionName';
import { systemIdOf } from '@/lib/collectionRule';
import type { Game } from '@/lib/games';
import type { SortKey } from '@/lib/sort';
import { useCollectionsUiStore } from '@/stores/collectionsUiStore';
import { COLLECTION_SORT_KEYS } from '@/stores/useCollectionSort';
import { useViewStore } from '@/stores/viewStore';

import { CollectionGlyph } from './CollectionGlyph';
import { CollectionRowMenu } from './CollectionRowMenu';

/** One clause in words: «Sistema es SNES, GBA». */
function useClauseText(view: LibraryView) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const list = new Intl.ListFormat(locale, {
    type: 'disjunction',
    style: 'short',
  });
  const systems = new Map(
    view.systems.map((s) => [systemIdOf(view, s.index), s.name]),
  );
  const locations = new Map(view.locations.map((l) => [l.id, l.label]));
  const label = (field: string, v: string): string => {
    switch (field) {
      case 'system':
        return systems.get(v) ?? v;
      case 'region':
        return t(`regions.${v}`);
      case 'art':
        return t(`filters.artOptions.${v}`);
      case 'location':
        return locations.get(v) ?? v;
      case 'ext':
        return `.${v}`;
      default:
        return v;
    }
  };
  return (c: RuleClause): string => {
    const field = t(`rules.field.${c.field}`);
    if (c.field === 'favorite')
      return `${field}: ${t(c.is ? 'rules.yes' : 'rules.no')}`;
    const op = t(c.not ? 'rules.isNot' : 'rules.is');
    if ('in' in c)
      return `${field} ${op} ${list.format(c.in.map((v) => label(c.field, v)))}`;
    if (c.field === 'year')
      return `${field} ${op} ${c.from ?? '…'}–${c.to ?? '…'}`;
    if (c.field === 'played')
      return `${field} ${op} ${t('rules.withinDays', { days: c.withinDays }).toLowerCase()}`;
    if (c.field === 'rating')
      return `${field} ${op} ${t('rules.atLeastStars', { count: c.atLeast }).toLowerCase()}`;
    return `${field} ${op} ${t('rules.atLeast').toLowerCase()} ${c.atLeast}`;
  };
}

export interface CollectionHeaderProps {
  collection: CollectionView;
  view: LibraryView;
  count: number;
  /** Its games now («Convertir en manual» keeps them). */
  games: readonly Game[];
}

/**
 * Above an open collection (§9.4): its glyph, name and count, the sort it
 * keeps («Manual» only for manual ones), Exportar and its «⋯» menu; a
 * smart one lists its rules with «Editar reglas».
 */
export function CollectionHeader({
  collection: c,
  view,
  count,
  games,
}: CollectionHeaderProps): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const sort = useViewStore((s) => s.sort);
  const setSort = useViewStore((s) => s.setSort);
  const open = useCollectionsUiStore((s) => s.open);
  const clauseText = useClauseText(view);
  const smart = c.kind === 'smart';
  const tipId = `${id}-tip`;
  const key: SortKey = (COLLECTION_SORT_KEYS as readonly string[]).includes(
    sort.key,
  )
    ? sort.key
    : 'name';
  return (
    <header className="collection-header">
      <div className="collection-header__row">
        <h2 className="collection-header__title">
          <CollectionGlyph collection={c} className="size-5" />
          <span className="truncate">{collectionName(c, t)}</span>
        </h2>
        <span className="collection-header__count">
          {count === 1
            ? t('collections.countOne')
            : t('collections.count', {
                count: new Intl.NumberFormat(locale).format(count),
              })}
        </span>
        <div className="collection-header__actions">
          <label className="flex items-center gap-1.5 text-ui text-cr-text-secondary">
            {t('collections.sortLabel')}
            <NativeSelect
              size="sm"
              className="w-auto"
              value={key}
              aria-describedby={smart ? tipId : undefined}
              onChange={(ev) =>
                setSort({ key: ev.target.value as SortKey, dir: sort.dir })
              }
            >
              {COLLECTION_SORT_KEYS.map((k) => (
                <option
                  key={k}
                  value={k}
                  disabled={k === 'manual' && c.kind !== 'manual'}
                  title={
                    k === 'manual' && smart
                      ? t('collections.manualSortOff')
                      : undefined
                  }
                >
                  {t(`collections.sort.${k}`)}
                </option>
              ))}
            </NativeSelect>
          </label>
          {smart && (
            <span id={tipId} className="sr-only">
              {t('collections.manualSortOff')}
            </span>
          )}
          {key !== 'manual' && (
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={t('collections.dir.desc')}
              aria-pressed={sort.dir === 'desc'}
              onClick={() =>
                setSort({ key, dir: sort.dir === 'desc' ? 'asc' : 'desc' })
              }
            >
              {sort.dir === 'desc' ? (
                <ArrowDownWideNarrow aria-hidden />
              ) : (
                <ArrowUpNarrowWide aria-hidden />
              )}
            </Button>
          )}
          <Button
            variant="ghost"
            size="sm"
            onClick={() => open({ kind: 'export', collections: [c] })}
          >
            <Download aria-hidden />
            {t('collections.export')}
          </Button>
          <CollectionRowMenu collection={c} members={games} />
        </div>
      </div>
      {smart && (
        <div className="collection-header__rules">
          <span className="text-cr-text-secondary">
            {t('collections.rulesLabel')}
          </span>
          {c.rule_unreadable ? (
            <span>{t('collections.unreadableRule')}</span>
          ) : (
            <ul className="collection-header__clauses">
              {(c.rule?.all ?? []).length === 0 ? (
                <li>{t('rules.empty')}</li>
              ) : (
                c.rule!.all.map((cl, i) => <li key={i}>{clauseText(cl)}</li>)
              )}
            </ul>
          )}
          <Button
            variant="link"
            size="sm"
            className="ml-auto"
            onClick={() => open({ kind: 'rules', collection: c })}
          >
            {t('collections.editRules')}
          </Button>
        </div>
      )}
    </header>
  );
}
