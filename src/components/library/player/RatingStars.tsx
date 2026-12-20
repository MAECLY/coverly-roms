import { Star } from 'lucide-react';
import { useRef, type JSX, type KeyboardEvent } from 'react';

import { useT } from '@/i18n/useT';

/**
 * «Valoración» (tanda C §8.2): five stars as a radio group. Click a star
 * to set it; ←/→ step, 1–5 set, 0 or Delete clear. Only the chosen star
 * (or the first) is in the tab order.
 */
export function RatingStars({
  value,
  disabled,
  onChange,
  labelledBy,
}: {
  value: number | null;
  disabled: boolean;
  /** `null` clears the rating. */
  onChange(next: number | null): void;
  labelledBy: string;
}): JSX.Element {
  const t = useT();
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const current = value ?? 0;
  const label = (n: number) =>
    n === 1
      ? t('player.ratingValueOne')
      : t('player.ratingValue', { count: n });

  function move(n: number) {
    onChange(n === 0 ? null : n);
    refs.current[Math.max(0, n - 1)]?.focus();
  }
  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    if (disabled) return;
    let next: number | null = null;
    if (e.key === 'ArrowRight' || e.key === 'ArrowUp')
      next = Math.min(5, current + 1);
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown')
      next = Math.max(1, current - 1);
    else if (/^[1-5]$/.test(e.key)) next = Number(e.key);
    else if (e.key === '0' || e.key === 'Delete' || e.key === 'Backspace')
      next = 0;
    if (next === null) return;
    e.preventDefault();
    e.stopPropagation();
    move(next);
  }

  return (
    <div
      role="radiogroup"
      tabIndex={-1}
      aria-labelledby={labelledBy}
      aria-disabled={disabled || undefined}
      className="rating-stars"
      onKeyDown={onKeyDown}
    >
      {[1, 2, 3, 4, 5].map((n) => (
        <button
          key={n}
          ref={(el) => {
            refs.current[n - 1] = el;
          }}
          type="button"
          role="radio"
          aria-checked={current === n}
          aria-label={label(n)}
          tabIndex={(current === 0 ? n === 1 : current === n) ? 0 : -1}
          disabled={disabled}
          className="rating-stars__star"
          data-on={n <= current ? '' : undefined}
          onClick={() => onChange(n)}
        >
          <Star aria-hidden fill={n <= current ? 'currentColor' : 'none'} />
        </button>
      ))}
    </div>
  );
}
