import { ChevronDown, Search } from 'lucide-react';
import {
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type JSX,
} from 'react';

import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { NativeSelect } from '@/components/ui/select';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceStatus, DeviceTodo } from '@/ipc/types';
import { cn } from '@/lib/utils';
import { useDevicesStore, type OpenRows } from '@/stores/devicesStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

const FIRST: readonly DeviceStatus[] = [
  'only-library',
  'only-device',
  'same',
  'other-version',
];
/** What there is to do; the other filters are what each game is. */
const TODO = [
  'to-copy',
  'to-update',
  'to-decide',
  'held',
] as const satisfies readonly DeviceTodo[];
const MORE: readonly DeviceStatus[] = [
  'changed',
  'other-format',
  'unsure',
  'incomplete',
  'unchecked',
];
/** Typing waits this long before it asks, in ms. */
const PAUSE = 200;

/** One state at a time, each with its count; choosing it again shows every
 * game. */
export function CompareFilters({
  name,
  rows,
}: {
  name: string;
  rows: OpenRows;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const query = useDevicesStore((s) => s.query);
  const names = useMyLibraryStore((s) => s.systemNames);
  const { setQuery } = useDevicesStore.getState();
  const [text, setText] = useState(query.text);
  const asked = useRef(query.text);
  const n = new Intl.NumberFormat(locale);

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
    return rows.systems
      .map(([id]) => ({ id, name: names[id] ?? id }))
      .sort((a, b) => compare(a.name, b.name));
  }, [rows.systems, names, locale]);

  const label = (s: DeviceStatus) => t(`devices.filter.${s}`, { name });
  const count = (s: DeviceStatus) => (
    <span className="font-mono text-caption">
      {n.format(rows.counts[s] ?? 0)}
    </span>
  );
  const choose = (s: string) => {
    const todo = TODO.find((v) => v === s) ?? null;
    void setQuery({
      todo,
      status: s === '' || todo ? null : (s as DeviceStatus),
    });
  };
  const toDo = {
    'to-copy': rows.to_copy,
    'to-update': rows.to_update,
    'to-decide': rows.to_decide,
    held: rows.held,
  };
  /** These two are shown only when there is one. */
  const isShown = (s: (typeof TODO)[number]) =>
    !query.there &&
    ((s !== 'to-decide' && s !== 'held') || toDo[s] > 0 || query.todo === s);
  const more =
    query.status && MORE.includes(query.status) ? query.status : null;

  return (
    <div className="device-filters">
      <ToggleGroup
        type="single"
        variant="outline"
        aria-label={t('devices.filter.label')}
        className="flex-wrap"
        value={query.todo ?? query.status ?? ''}
        onValueChange={choose}
      >
        {TODO.filter(isShown).map((s) => (
          <ToggleGroupItem key={s} value={s}>
            {t(`devices.filter.${s}`)}{' '}
            <span className="font-mono text-caption">{n.format(toDo[s])}</span>
          </ToggleGroupItem>
        ))}
        {FIRST.filter((s) => !query.there || s !== 'only-library').map((s) => (
          <ToggleGroupItem key={s} value={s}>
            {label(s)} {count(s)}
          </ToggleGroupItem>
        ))}
      </ToggleGroup>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button
            variant="ghost"
            className={cn(
              more && 'bg-cr-primary-subtle text-cr-primary-subtle-fg',
            )}
          >
            {more ? (
              <>
                {label(more)} {count(more)}
              </>
            ) : (
              t('devices.filter.more')
            )}
            <ChevronDown aria-hidden />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start">
          <DropdownMenuRadioGroup value={more ?? ''}>
            {MORE.map((s) => (
              <DropdownMenuRadioItem
                key={s}
                value={s}
                onSelect={() => choose(s === more ? '' : s)}
              >
                <span className="flex-1">{label(s)}</span> {count(s)}
              </DropdownMenuRadioItem>
            ))}
          </DropdownMenuRadioGroup>
        </DropdownMenuContent>
      </DropdownMenu>
      <div className="device-filters__find">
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
      </div>
    </div>
  );
}
