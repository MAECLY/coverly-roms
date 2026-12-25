import { ChevronRight } from 'lucide-react';
import { useContext, useId, useMemo, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from '@/components/ui/collapsible';
import { NativeSelect } from '@/components/ui/select';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceSystem } from '@/ipc/types';
import { counted } from '@/lib/storage';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

/** Folders of games of no known system: the user can say which each is.
 * A system has one folder, so one that was given is not offered again. */
export function UnknownFolders({
  folders,
  value,
  onChange,
  defaultOpen = false,
}: {
  folders: readonly string[];
  value: readonly DeviceSystem[];
  onChange(systems: DeviceSystem[]): void;
  defaultOpen?: boolean;
}): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const names = useMyLibraryStore((s) => s.systemNames);
  const systems = useMemo(() => {
    const { compare } = new Intl.Collator(locale, { sensitivity: 'base' });
    return Object.entries(names).sort(([, a], [, b]) => compare(a, b));
  }, [names, locale]);
  if (folders.length === 0) return null;

  const told = (folder: string) => value.find((s) => s.folder === folder);
  const left = folders.filter((f) => !told(f)).length;
  function tell(folder: string, system: string) {
    const rest = value.filter(
      (s) => s.folder !== folder && s.system_id !== system,
    );
    // Its emulator is another answer, and stays.
    const before = value.find((s) => s.system_id === system);
    const emulator = before?.emulator ?? null;
    onChange(
      system
        ? [...rest, { system_id: system, accepted: null, emulator, folder }]
        : rest,
    );
  }

  return (
    <Collapsible defaultOpen={defaultOpen} className="grid gap-1">
      <div className="flex flex-wrap items-center gap-x-2">
        {left > 0 && (
          <span>{counted(t, 'devices.unknown.title', left, locale)}</span>
        )}
        <CollapsibleTrigger asChild>
          <Button variant="link" size="sm" className="group">
            <ChevronRight
              aria-hidden
              className="transition-transform group-data-[state=open]:rotate-90 motion-reduce:transition-none"
            />
            {t('devices.unknown.tell')}
          </Button>
        </CollapsibleTrigger>
      </div>
      <CollapsibleContent>
        <ul className="device-rows">
          {folders.map((folder, i) => (
            <li key={folder}>
              <label
                htmlFor={`${id}-${i}`}
                className="truncate font-mono text-caption"
                title={folder}
              >
                {folder}
              </label>
              <NativeSelect
                id={`${id}-${i}`}
                size="sm"
                aria-label={t('devices.unknown.systemOf', { folder })}
                value={told(folder)?.system_id ?? ''}
                onChange={(e) => tell(folder, e.target.value)}
              >
                <option value="">{t('devices.unknown.skip')}</option>
                {systems.map(([sys, name]) => (
                  <option
                    key={sys}
                    value={sys}
                    disabled={value.some(
                      (s) =>
                        s.system_id === sys &&
                        s.folder !== null &&
                        s.folder !== folder,
                    )}
                  >
                    {name}
                  </option>
                ))}
              </NativeSelect>
            </li>
          ))}
        </ul>
      </CollapsibleContent>
    </Collapsible>
  );
}
