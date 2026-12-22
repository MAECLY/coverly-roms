import { useContext, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { Progress } from '@/components/ui/progress';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { useCheckStore } from '@/stores/checkStore';

/**
 * The library check's place in the status bar (tanda D §8.3): the way in
 * while none runs, then its progress and «Cancelar» in the same place.
 * Not a live region: the count would be read out on every step; the end
 * is said by its toast.
 */
export function CheckStatus(): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const running = useCheckStore((s) => s.running);
  const open = useCheckStore((s) => s.open);
  const cancel = useCheckStore((s) => s.cancel);
  if (!running)
    return (
      <span className="check-status" aria-live="off">
        <Button
          variant="link"
          size="sm"
          className="check-status__link"
          onClick={() => open()}
        >
          {t('check.menu')}
        </Button>
      </span>
    );
  const n = new Intl.NumberFormat(locale);
  const text = t('check.progress', {
    done: n.format(running.done),
    total: n.format(running.total),
  });
  return (
    <span className="check-status" aria-live="off">
      <span className="check-status__text">
        {running.total > 0 ? text : t('check.starting')}
      </span>
      <Progress
        size="sm"
        className="check-status__bar"
        aria-label={t('check.title')}
        value={
          running.total > 0
            ? Math.round((running.done / running.total) * 100)
            : null
        }
      />
      <Button
        variant="link"
        size="sm"
        className="check-status__link"
        disabled={running.cancelling}
        onClick={() => void cancel()}
      >
        {t('check.cancel')}
      </Button>
    </span>
  );
}
