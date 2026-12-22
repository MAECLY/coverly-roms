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
  const n = new Intl.NumberFormat(locale);
  const counts = running !== null && running.total > 0;
  const values = running && {
    // A catalogue is counted while it downloads, a game once it is read.
    done: n.format(
      running.phase === 'dats'
        ? Math.min(running.done + 1, running.total)
        : running.done,
    ),
    total: n.format(running.total),
  };
  const text =
    running?.phase === 'achievements'
      ? t('check.achievements')
      : !counts
        ? t('check.starting')
        : running.phase === 'dats'
          ? t('check.dats', values!)
          : t('check.progress', values!);
  // The bar measures the games; the catalogues and RetroAchievements take
  // the time the network takes.
  const measured = counts && running.phase !== 'dats';
  return (
    <span className="check-status" aria-live="off">
      {running && (
        <>
          <span className="check-status__text">{text}</span>
          <Progress
            size="sm"
            className="check-status__bar"
            aria-label={t('check.title')}
            value={
              measured ? Math.round((running.done / running.total) * 100) : null
            }
          />
        </>
      )}
      {/* One button that stays: the focus is not lost when a check starts
          or ends. */}
      <Button
        variant="link"
        size="sm"
        className="check-status__link aria-disabled:opacity-60"
        aria-disabled={running?.cancelling || undefined}
        onClick={() => {
          if (!running) open();
          else if (!running.cancelling) void cancel();
        }}
      >
        {running ? t('check.cancel') : t('check.menu')}
      </Button>
    </span>
  );
}
