import type { Settings, SettingsPatch, SourceId } from '@/ipc/types';

type Sources = Settings['sources'];
type Metadata = Sources['metadata'];

/** The game sheet switch of a service with one of its own there. */
const METADATA: Record<string, keyof Metadata> = {
  gametdb: 'gametdb',
  wikidata: 'wikidata',
  x360db: 'x360db',
  igdb: 'igdb',
};

/** The patch that turns an art source on or off. GameTDB gives images and
 * facts: one switch, wherever it is, moves both (sources tanda 2 §4.4). */
export function sourcePatch(
  sources: Sources,
  id: SourceId,
  on: boolean,
): SettingsPatch {
  const key = METADATA[id];
  return {
    sources: {
      order: sources.order.map((x) =>
        x.id === id ? { ...x, enabled: on } : x,
      ),
      ...(key ? { metadata: { ...sources.metadata, [key]: on } } : {}),
    },
  };
}

/** The sheet switch of a service that is no art source, or null. */
export function sheetSwitch(id: string, source: SourceId | null) {
  return source === null ? (METADATA[id] ?? null) : null;
}
