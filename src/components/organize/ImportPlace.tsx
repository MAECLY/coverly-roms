import { useContext, useEffect, useId, type JSX } from 'react';

import { folderName } from '@/components/start/home';
import { Button } from '@/components/ui/button';
import { NativeSelect } from '@/components/ui/select';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { LibraryRoot } from '@/ipc/types';
import { counted, nameList } from '@/lib/storage';
import { useMyLibraryStore } from '@/stores/myLibraryStore';
import { useOrganizeStore } from '@/stores/organizeStore';

const labelOf = (r: LibraryRoot) => r.label ?? folderName(r.path);
const NONE: LibraryRoot[] = [];

function useRoots(): LibraryRoot[] {
  useEffect(() => {
    if (!useMyLibraryStore.getState().home)
      void useMyLibraryStore.getState().load();
  }, []);
  return useMyLibraryStore((s) => s.home?.roots) ?? NONE;
}

/**
 * The location an import goes to (S24): the main one, or another when
 * that one is away. Said only when there is more than one.
 */
export function ImportPlace({
  disabled,
}: {
  disabled: boolean;
}): JSX.Element | null {
  const t = useT();
  const id = useId();
  const roots = useRoots();
  const importing = useOrganizeStore((s) => s.importing);
  const rules = useOrganizeStore((s) => s.request?.import?.rules);
  const here = roots.find((r) => r.id === importing?.rootId);
  const main = roots.find((r) => r.main);
  if (!here || roots.length < 2) return null;
  return (
    <div className="grid gap-2 text-ui">
      {main && main.state !== 'online' && (
        <p className="m-0 text-cr-manila-text">
          {t('organize.import.place.mainAway', { name: labelOf(main) })}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <label htmlFor={id} className="font-semibold text-cr-text">
          {t('organize.import.place.label')}
        </label>
        <NativeSelect
          id={id}
          className="w-[16rem]"
          value={here.id}
          disabled={disabled}
          onChange={(e) => {
            const to = roots.find((r) => r.id === e.target.value);
            if (to) void useOrganizeStore.getState().importInto(to);
          }}
        >
          {roots.map((r) => (
            <option
              key={r.id}
              value={r.id}
              disabled={r.state !== 'online' || !r.writable}
            >
              {r.state === 'online'
                ? labelOf(r)
                : t('organize.import.place.away', { name: labelOf(r) })}
            </option>
          ))}
        </NativeSelect>
        {rules === 'only' && (
          <span className="text-cr-text-secondary">
            {t('organize.import.place.only', { name: labelOf(here) })}
          </span>
        )}
      </div>
    </div>
  );
}

/** What the rules keep out of this import (S25): there, or here anyway. */
export function ImportLegs({
  systemName,
  disabled = false,
  after = false,
}: {
  systemName(id: string): string;
  disabled?: boolean;
  /** The import is done: only the other location is offered. */
  after?: boolean;
}): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const roots = useRoots();
  const importing = useOrganizeStore((s) => s.importing);
  const legs = useOrganizeStore((s) => s.ruleLegs);
  const { importInto } = useOrganizeStore.getState();
  const here = roots.find((r) => r.id === importing?.rootId);
  if (!here || legs.length === 0) return null;
  return (
    <>
      {legs.map((leg) => {
        const to = roots.find((r) => r.id === leg.root_id);
        if (!to) return null;
        const name = labelOf(to);
        const open = to.state === 'online' && to.writable;
        return (
          <div
            key={leg.root_id}
            role="group"
            aria-labelledby={`${id}-${leg.root_id}`}
            className="grid gap-2 rounded-md border border-cr-border bg-cr-surface px-4 py-3 text-ui"
          >
            <p id={`${id}-${leg.root_id}`} className="m-0">
              {counted(t, 'organize.import.place.leg', leg.items, locale, {
                systems: nameList(leg.systems.map(systemName), locale),
                name,
              })}
            </p>
            {to.state !== 'online' && (
              <p className="m-0 text-cr-manila-text">
                {t('organize.import.place.offline', { name })}
              </p>
            )}
            <div className="flex flex-wrap gap-2">
              {open && (
                <Button
                  size="sm"
                  disabled={disabled}
                  onClick={() => void importInto(to, 'only')}
                >
                  {t(
                    leg.items === 1
                      ? 'organize.import.place.thereOne'
                      : 'organize.import.place.there',
                    { name },
                  )}
                </Button>
              )}
              {!after && (
                <Button
                  size="sm"
                  disabled={disabled}
                  onClick={() => void importInto(here, 'ignore')}
                >
                  {t('organize.import.place.here')}
                </Button>
              )}
            </div>
          </div>
        );
      })}
    </>
  );
}
