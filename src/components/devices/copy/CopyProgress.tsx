import { useContext, type JSX } from 'react';

import { WorkReadout } from '@/components/progress/WorkReadout';
import { Button } from '@/components/ui/button';
import { useRate } from '@/hooks/useRate';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceCopyView } from '@/ipc/types';
import { formatDecimalSize } from '@/lib/format';
import { etaKey, etaSeconds, formatRate } from '@/lib/rate';
import { useDeviceCopyStore } from '@/stores/deviceCopyStore';

/** How the copy goes. The sentence of the panel is what is said aloud. */
export function CopyProgress({ view }: { view: DeviceCopyView }): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const stopping = useDeviceCopyStore((s) => s.stopping);
  const stop = () => void useDeviceCopyStore.getState().stop();
  const say = (key: string, vars = {}) => t(`devices.copy.${key}`, vars);
  const size = (n: number) => formatDecimalSize(n, locale);
  const running = view.state === 'running';
  // An undo reads, and one that removes goes game by game.
  const sized =
    view.kind === 'copy' && view.task !== 'remove' && view.total > 0;
  const rate = useRate(running && sized ? view.id : null, view.bytes);
  const left = etaSeconds(view.total - view.bytes, rate);
  const eta = left === null ? null : etaKey(left);
  const amount = t('organize.progress.amount', {
    done: size(view.bytes),
    total: size(view.total),
  });
  const n = new Intl.NumberFormat(locale);
  return (
    <div className="copy-progress">
      {running && view.title !== '' && (
        <p className="copy-progress__title">{view.title}</p>
      )}
      <WorkReadout
        label={say('progress')}
        bar={
          !running || (!sized && view.games < 2)
            ? { value: null, max: 1 }
            : sized
              ? { value: view.bytes, max: view.total }
              : { value: Math.max(0, view.game - 1), max: view.games }
        }
        {...(running && sized
          ? {
              amount,
              amountText: amount,
              rate:
                rate === null
                  ? undefined
                  : t('organize.progress.rate', {
                      rate: formatRate(locale, rate),
                    }),
              eta: eta && t(eta.key, eta.vars),
            }
          : {})}
        counters={
          running && view.game > 0
            ? [
                say('count', {
                  n: n.format(view.game),
                  total: n.format(view.games),
                }),
              ]
            : []
        }
      />
      <p className="copy-progress__foot">
        <span>
          {/* What came leaves the library: the card is only read. */}
          {(view.task !== 'bring' || view.kind === 'copy') && say('keep')}
        </span>
        {running && (
          <Button size="sm" disabled={stopping} onClick={stop}>
            {say(stopping ? 'stopping' : 'stop')}
          </Button>
        )}
      </p>
    </div>
  );
}
