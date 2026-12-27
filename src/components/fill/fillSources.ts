import { useContext, useMemo } from 'react';

import { sourceName } from '@/components/library/sourceName';
import { LocaleContext } from '@/i18n/core';
import type { TFunction } from '@/i18n/useT';
import type { JobView } from '@/ipc/types';
import { CATALOGUES } from '@/lib/fillOutcome';
import { stampOf, useCredentialsStore } from '@/stores/credentialsStore';
import { useJobStore } from '@/stores/jobStore';
import { useSettingsStore } from '@/stores/settingsStore';

/** A source as a sentence names it: «libretro», not its catalogue name. */
export function spokenSource(t: TFunction, id: string): string {
  if (id === CATALOGUES) return t('fill.catalogueServer');
  return id === 'libretro' ? id : sourceName(t, id);
}

/** Whether the sources or a credential changed since `job` searched. */
export function useSourcesChanged(job: JobView | null): boolean {
  const last = useJobStore((s) => s.last);
  const settings = useSettingsStore((s) => s.settings);
  const changes = useCredentialsStore((s) => s.changes);
  return (
    job !== null &&
    last?.job === job.id &&
    last.stamp !== stampOf(settings, changes)
  );
}

/** Whether the fill of `job` can be asked again as it was. */
export function useCanRepeat(job: JobView | null, generation: number): boolean {
  const last = useJobStore((s) => s.last);
  return job !== null && last?.job === job.id && last.generation === generation;
}

export function useClock(): (unix: number) => string {
  const locale = useContext(LocaleContext);
  return useMemo(() => {
    const f = new Intl.DateTimeFormat(locale, { timeStyle: 'short' });
    return (unix) => f.format(new Date(unix * 1000));
  }, [locale]);
}
