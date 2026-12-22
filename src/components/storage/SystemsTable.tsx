import { useContext, useMemo, useState, type JSX } from 'react';

import { SystemLabel } from '@/components/system/SystemLabel';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { PartSize, SystemStorage } from '@/ipc/types';
import { formatDecimalSize } from '@/lib/format';

import { PartsStrip } from './PartsBreakdown';
import { SortHead } from './SortHead';

interface Row {
  id: string;
  games: number;
  bytes: number;
  parts: PartSize[];
}

/** Each system's total: its files counted once in every location. */
export function SystemsTable({
  systems,
  location,
  systemName,
  onChoose,
  onClearFilters,
}: {
  systems: readonly SystemStorage[];
  location: string | null;
  systemName(id: string): string;
  onChoose(id: string): void;
  onClearFilters(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [sort, setSort] = useState<{
    key: 'name' | 'games' | 'size';
    asc: boolean;
  }>({ key: 'size', asc: false });
  const n = new Intl.NumberFormat(locale);

  const rows = useMemo(() => {
    const by = new Map<string, Row>();
    for (const s of systems) {
      if (location !== null && s.root_id !== location) continue;
      const row = by.get(s.system_id) ?? {
        id: s.system_id,
        games: 0,
        bytes: 0,
        parts: [],
      };
      row.games += s.games;
      row.bytes += s.bytes;
      row.parts.push(...s.parts);
      by.set(s.system_id, row);
    }
    const { compare } = new Intl.Collator(locale, { sensitivity: 'base' });
    const names = (a: Row, b: Row) =>
      compare(systemName(a.id), systemName(b.id));
    const sign = sort.asc ? 1 : -1;
    return [...by.values()].sort((a, b) =>
      sort.key === 'name'
        ? sign * names(a, b)
        : sign *
            (sort.key === 'games' ? a.games - b.games : a.bytes - b.bytes) ||
          names(a, b),
    );
  }, [systems, location, systemName, sort, locale]);

  const head = (key: typeof sort.key, label: string, end = false) => (
    <SortHead
      as="th"
      end={end}
      label={label}
      dir={sort.key === key ? (sort.asc ? 'asc' : 'desc') : null}
      onSort={() =>
        setSort((s) => ({
          key,
          asc: s.key === key ? !s.asc : key === 'name',
        }))
      }
    />
  );

  // Only the location filters this table.
  if (rows.length === 0)
    return (
      <div className="flex flex-wrap items-center gap-3 py-6 text-ui">
        <span>{t('storage.games.noneHere')}</span>
        <Button variant="link" size="sm" onClick={onClearFilters}>
          {t('storage.games.clearFilters')}
        </Button>
      </div>
    );
  return (
    <table className="systems-table" aria-label={t('storage.games.systems')}>
      <thead>
        <tr>
          {head('name', t('storage.games.system'))}
          {head('games', t('storage.games.count'), true)}
          {head('size', t('storage.games.size'), true)}
          <th scope="col" className="storage-wide">
            {t('storage.games.parts')}
          </th>
        </tr>
      </thead>
      <tbody>
        {rows.map((r) => (
          <tr key={r.id}>
            <th scope="row">
              <button
                type="button"
                className="systems-table__open"
                onClick={() => onChoose(r.id)}
              >
                <SystemLabel systemId={r.id} name={systemName(r.id)} />
              </button>
            </th>
            <td className="is-end">{n.format(r.games)}</td>
            <td className="is-end is-size">
              {formatDecimalSize(r.bytes, locale)}
            </td>
            <td className="storage-wide">
              <PartsStrip parts={r.parts} />
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
