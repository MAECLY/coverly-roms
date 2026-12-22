import { useId, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { useT } from '@/i18n/useT';

/**
 * Two locations on one disk, from before the rule (S23): said once, with
 * the move that joins them. Both keep working either way.
 */
export function DiskNotice({
  keep,
  other,
  onMove,
  onRemove,
  onDismiss,
}: {
  keep: string;
  other: string;
  /** Null when there is nothing to move, or no way to now. */
  onMove: (() => void) | null;
  /** Set once the other one is empty. */
  onRemove: (() => void) | null;
  onDismiss(): void;
}): JSX.Element {
  const t = useT();
  const id = useId();
  const names = { a: keep, b: other };
  return (
    <section aria-labelledby={id} className="storage-notice">
      <div className="grid gap-1">
        <h2 id={id} className="m-0 text-dense font-semibold">
          {t('storage.notice.title', names)}
        </h2>
        <p className="m-0 max-w-[70ch] text-ui">
          {t(onRemove ? 'storage.notice.empty' : 'storage.notice.body', names)}
        </p>
      </div>
      <div className="flex flex-wrap gap-2">
        {onMove && (
          <Button size="sm" onClick={onMove}>
            {t('storage.notice.move', names)}
          </Button>
        )}
        {onRemove && (
          <Button size="sm" onClick={onRemove}>
            {t('storage.notice.remove', names)}
          </Button>
        )}
        <Button size="sm" variant="ghost" onClick={onDismiss}>
          {t('storage.notice.dismiss')}
        </Button>
      </div>
    </section>
  );
}
