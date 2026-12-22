import { sourceName } from '@/components/library/sourceName';
import { Alert } from '@/components/ui/alert';
import { useT } from '@/i18n/useT';
import type { SourceTrouble } from '@/ipc/types';

/** Says which art sources were down during a fill: without it, a game they
 * do have would read as one without art. */
export function SourcesDown({
  troubles,
}: {
  troubles: readonly SourceTrouble[] | undefined;
}) {
  const t = useT();
  const down = new Set(
    (troubles ?? [])
      .filter((x) => x.kind === 'not-responding')
      .map((x) => x.source),
  );
  return [...down].map((id) => (
    <Alert key={id} variant="warning">
      {t('fill.sourceDown', { source: sourceName(t, id) })}
    </Alert>
  ));
}
