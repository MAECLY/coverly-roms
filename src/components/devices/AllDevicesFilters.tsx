import { Search } from 'lucide-react';
import {
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type JSX,
} from 'react';

import { Input } from '@/components/ui/input';
import { NativeSelect } from '@/components/ui/select';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { OverviewOnly, OverviewPage } from '@/ipc/types';
import { useAllDevicesStore } from '@/stores/allDevicesStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

/** Typing waits this long before it asks, in ms. */
const PAUSE = 150;
/** What the value of a device begins with. */
const IN = 'in:';

const valueOf = (only: OverviewOnly): string =>
  typeof only === 'object' ? IN + only.in : only;
const onlyOf = (value: string): OverviewOnly =>
  value.startsWith(IN)
    ? { in: value.slice(IN.length) }
    : (value as Exclude<OverviewOnly, object>);

/** Which games the table of all the devices shows. */
export function AllDevicesFilters({
  page,
}: {
  page: OverviewPage;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const names = useMyLibraryStore((s) => s.systemNames);
  const query = useAllDevicesStore((s) => s.query);
  const { setQuery } = useAllDevicesStore.getState();
  const [text, setText] = useState(query.text);
  const asked = useRef(query.text);

  // What is typed; and «Quitar filtros» empties it from outside.
  useEffect(() => {
    if (text === asked.current) return;
    const timer = setTimeout(() => {
      asked.current = text;
      void setQuery({ text });
    }, PAUSE);
    return () => clearTimeout(timer);
  }, [text, setQuery]);
  useEffect(() => {
    if (query.text === asked.current) return;
    asked.current = query.text;
    setText(query.text);
  }, [query.text]);

  const systems = useMemo(() => {
    const { compare } = new Intl.Collator(locale, { sensitivity: 'base' });
    const ids = new Set(page.systems.map(([id]) => id));
    // The chosen one stays, to take it off.
    if (query.system) ids.add(query.system);
    return [...ids]
      .map((id) => ({ id, name: names[id] ?? id }))
      .sort((a, b) => compare(a.name, b.name));
  }, [page.systems, query.system, names, locale]);

  const n = new Intl.NumberFormat(locale);
  return (
    <div className="all-filters">
      <span className="storage-tools__search">
        <Search aria-hidden />
        <Input
          type="search"
          aria-label={t('devices.filter.search')}
          placeholder={t('devices.filter.searchPlaceholder')}
          value={text}
          onChange={(e) => setText(e.target.value)}
        />
      </span>
      <NativeSelect
        className="w-[14rem]"
        aria-label={t('devices.filter.label')}
        value={valueOf(query.only)}
        onChange={(e) => void setQuery({ only: onlyOf(e.target.value) })}
      >
        <option value="all">{t('devices.all.only.all')}</option>
        {page.devices.map((d) => (
          <option key={d.id} value={IN + d.id}>
            {t('devices.all.only.in', { name: d.nickname })}
          </option>
        ))}
        <option value="nowhere">{t('devices.all.only.nowhere')}</option>
        <option value="only-on-devices">
          {t('devices.all.only.onlyOnDevices')}
        </option>
        <option value="different">{t('devices.all.only.different')}</option>
      </NativeSelect>
      <NativeSelect
        className="w-[11rem]"
        aria-label={t('devices.filter.system')}
        value={query.system ?? ''}
        onChange={(e) => void setQuery({ system: e.target.value || null })}
      >
        <option value="">{t('devices.filter.allSystems')}</option>
        {systems.map((s) => (
          <option key={s.id} value={s.id}>
            {s.name}
          </option>
        ))}
      </NativeSelect>
      <span role="status" className="all-filters__count">
        {t(page.total === 1 ? 'devices.gamesOne' : 'devices.games', {
          n: n.format(page.total),
        })}
      </span>
    </div>
  );
}
