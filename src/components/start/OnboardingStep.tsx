import { useEffect, useRef } from 'react';

import { useT } from '@/i18n/useT';
import { cn } from '@/lib/utils';

/** The steps of the first-run guide (library A.2 D50). */
export const ONBOARDING_STEPS = 3;

/**
 * A step's heading: «Paso {n} de 3» as plain text, then the title in
 * Archivo. Focus moves to it when the step appears, so a screen reader
 * starts reading there (§24.3).
 */
export function StepHeading({
  step,
  title,
  mono = false,
}: {
  /** No step line when absent (the tour). */
  step?: number;
  title: string;
  /** A path as the title (the summary): mono, not Archivo. */
  mono?: boolean;
}) {
  const t = useT();
  const ref = useRef<HTMLHeadingElement | null>(null);
  useEffect(() => {
    ref.current?.focus();
  }, []);
  return (
    <div className="flex flex-col gap-1">
      {step !== undefined && (
        <p className="m-0 text-caption text-cr-text-secondary tabular-nums">
          {t('onboard.step', { n: step, total: ONBOARDING_STEPS })}
        </p>
      )}
      <h3
        ref={ref}
        tabIndex={-1}
        className={cn(
          'm-0 text-cr-text outline-none',
          mono
            ? 'truncate font-mono text-dense font-semibold'
            : 'font-display text-title font-semibold',
        )}
        title={mono ? title : undefined}
      >
        {title}
      </h3>
    </div>
  );
}
