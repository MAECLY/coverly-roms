import { useContext, useRef, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { canDo, noCovers, tickCount, withEach } from '@/lib/deviceChoice';
import { counted } from '@/lib/storage';
import { useDevicesStore, type OpenRows } from '@/stores/devicesStore';

/** What can be done with the ticked rows, and what was just done. It only
 * chooses: nothing is copied from here. */
export function ChoiceFoot({
  name,
  rows,
}: {
  name: string;
  rows: OpenRows;
}): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const ticks = useDevicesStore((s) => s.ticks);
  const taking = useDevicesStore((s) => s.taking);
  const taken = useDevicesStore((s) => s.taken);
  const { take, tickAll } = useDevicesStore.getState();
  const foot = useRef<HTMLDivElement>(null);
  const count = (key: string, n: number) =>
    counted(t, `devices.choice.${key}`, n, locale, { name });

  const n = tickCount(ticks);
  if (n === 0 && !taken) return null;
  const can = canDo(ticks, rows);
  const covers = noCovers(t, rows);
  const said = !taken
    ? ''
    : [
        count(taken.take ? 'taken' : 'stopped', taken.games),
        taken.kept_own > 0 ? count('keptOwn', taken.kept_own) : '',
      ].join(' ');
  /** The buttons go when it is done: the keys stay here. */
  const choose = (on: boolean) => {
    foot.current?.focus({ preventScroll: true });
    void take(on);
  };
  return (
    <div
      ref={foot}
      role="group"
      tabIndex={-1}
      aria-label={t('devices.choice.foot')}
      className="device-foot device-choice"
    >
      <div className="device-choice__line">
        <span role="status" className="tabular-nums">
          {n === 0
            ? said
            : count(ticks.all && ticks.ids.size === 0 ? 'all' : 'picked', n)}
        </span>
        {n > 0 && (
          <>
            <Button size="sm" variant="ghost" onClick={() => tickAll(false)}>
              {t('devices.choice.clear')}
            </Button>
            <span className="ml-auto flex flex-wrap justify-end gap-2">
              {can.stop && (
                <Button
                  size="sm"
                  disabled={taking}
                  onClick={() => choose(false)}
                >
                  {t(`devices.choice.${n === 1 ? 'stopOne' : 'stop'}`)}
                </Button>
              )}
              {can.take && (
                <Button
                  size="sm"
                  variant="primary"
                  disabled={taking}
                  onClick={() => choose(true)}
                >
                  {count('take', n)}
                </Button>
              )}
            </span>
          </>
        )}
      </div>
      {n > 0 && can.take && (
        <p className="device-choice__with">
          <span>{withEach(t, rows, locale)}</span>
          {covers && <span>{covers}</span>}
        </p>
      )}
    </div>
  );
}
