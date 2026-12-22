import type { TFunction } from '@/i18n/useT';
import { KNOWN_SOURCES } from '@/lib/settingsRules';

/** An art source by name; one this version does not know, by its id. */
export function sourceName(t: TFunction, id: string): string {
  return (KNOWN_SOURCES as readonly string[]).includes(id)
    ? t(`settings.sources.name.${id}`)
    : id;
}
