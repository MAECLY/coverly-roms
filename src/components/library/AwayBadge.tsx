import { Unplug } from 'lucide-react';

import { useT } from '@/i18n/useT';
import { cn } from '@/lib/utils';

/**
 * A quiet manila chip naming the drive to connect. The full phrase is in
 * the title and for screen readers; the chip shows the drive's name.
 */
export function AwayBadge({
  volume,
  className,
}: {
  volume: string;
  className?: string | undefined;
}) {
  const t = useT();
  const phrase = t('library.awayEntry', { volume });
  return (
    <span className={cn('away-badge', className)} title={phrase}>
      <Unplug aria-hidden className="away-badge__icon" />
      <span aria-hidden className="away-badge__name">
        {volume}
      </span>
      <span className="sr-only">{phrase}</span>
    </span>
  );
}

/** [`AwayBadge`] when `name` is a drive that is away, else nothing. */
export function AwayName({
  name,
  className,
}: {
  name: string | null;
  className?: string | undefined;
}) {
  return name === null ? null : (
    <AwayBadge volume={name} className={className} />
  );
}
