import { ArrowDown, ArrowUp } from 'lucide-react';
import type { JSX } from 'react';

import { cn } from '@/lib/utils';

/** A column head that sorts: the arrow shows only on the sorted one. */
export function SortHead({
  as,
  label,
  dir,
  end = false,
  onSort,
}: {
  as: 'th' | 'div';
  label: string;
  dir: 'asc' | 'desc' | null;
  end?: boolean;
  onSort(): void;
}): JSX.Element {
  const Tag = as;
  const Arrow = dir === 'asc' ? ArrowUp : ArrowDown;
  return (
    <Tag
      {...(as === 'th' ? { scope: 'col' } : { role: 'columnheader' })}
      aria-sort={
        dir === null ? 'none' : dir === 'asc' ? 'ascending' : 'descending'
      }
      className={cn(end && 'is-end')}
    >
      <button type="button" className="sort-head" onClick={onSort}>
        {!end && label}
        <Arrow aria-hidden className={cn('size-3.5', !dir && 'invisible')} />
        {end && label}
      </button>
    </Tag>
  );
}
