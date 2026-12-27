import { sourceName } from '@/components/library/sourceName';
import { Alert } from '@/components/ui/alert';
import { useT } from '@/i18n/useT';
import type { SourceTrouble } from '@/ipc/types';

const COPY: Partial<Record<SourceTrouble['kind'], string>> = {
  'not-responding': 'fill.sourceDown',
  'not-in-build': 'fill.sourceNotInBuild',
};

/** Says which art sources could not be used during a fill and are nobody's
 * key: without it, a game they do have would read as one without art. */
export function SourcesDown({
  troubles,
}: {
  troubles: readonly SourceTrouble[] | undefined;
}) {
  const t = useT();
  const said = new Map<string, string>();
  for (const x of troubles ?? []) {
    const copy = COPY[x.kind];
    if (copy) said.set(x.source, copy);
  }
  return [...said].map(([id, copy]) => (
    <Alert key={id} variant="warning">
      {t(copy, { source: sourceName(t, id) })}
    </Alert>
  ));
}
