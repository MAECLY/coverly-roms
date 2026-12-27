import {
  CircleCheck,
  CircleDashed,
  CircleSlash,
  KeyRound,
  TriangleAlert,
} from 'lucide-react';
import type { ReactNode } from 'react';

import { cn } from '@/lib/utils';

const ICONS = {
  warn: TriangleAlert,
  key: KeyRound,
  idle: CircleDashed,
  ok: CircleCheck,
  off: CircleSlash,
};

export type SourceTone = keyof typeof ICONS;

/** The bordered list of art sources with the state of each. */
export function SourceList({
  label,
  labelledBy,
  children,
}: {
  label?: string;
  labelledBy?: string;
  children: ReactNode;
}) {
  return (
    <ul
      aria-label={label}
      aria-labelledby={labelledBy}
      className="m-0 list-none divide-y divide-cr-border rounded-lg border border-cr-border p-0"
    >
      {children}
    </ul>
  );
}

/** One source: its name, its state in a word, and why. */
export function SourceRow({
  tone,
  name,
  state,
  children,
}: {
  tone: SourceTone;
  name: string;
  state: string;
  children: ReactNode;
}) {
  const Icon = ICONS[tone];
  return (
    <li className="grid grid-cols-[auto_1fr] gap-x-2.5 gap-y-0.5 px-3 py-2.5 text-ui sm:grid-cols-[auto_8rem_1fr]">
      <Icon
        aria-hidden
        className={cn(
          'mt-0.5 size-4',
          tone === 'warn'
            ? 'text-cr-warning'
            : tone === 'ok'
              ? 'text-cr-success'
              : 'text-cr-text-secondary',
        )}
      />
      <span className="font-semibold text-cr-text">{name}</span>
      <div className="col-start-2 grid min-w-0 gap-0.5 sm:col-start-3">
        <span className="text-cr-text">{state}</span>
        <p className="m-0 text-pretty text-cr-text-secondary">{children}</p>
      </div>
    </li>
  );
}
