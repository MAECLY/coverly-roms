import { useContext, useRef, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceDecision } from '@/ipc/types';
import {
  bringNotes,
  canDo,
  decidedText,
  noCovers,
  takenText,
  tickCount,
  tickedBring,
  withEach,
} from '@/lib/deviceChoice';
import { counted } from '@/lib/storage';
import { useDeviceChoiceStore } from '@/stores/deviceChoiceStore';
import {
  tickedGames,
  useDevicesStore,
  type OpenRows,
} from '@/stores/devicesStore';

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
  const asking = useDeviceChoiceStore((s) => s.asking);
  const taking = useDevicesStore((s) => s.taking) || asking;
  const taken = useDevicesStore((s) => s.taken);
  const decided = useDevicesStore((s) => s.decided);
  const todo = useDevicesStore((s) => s.query.todo);
  const { take, decide, tickAll } = useDevicesStore.getState();
  const foot = useRef<HTMLDivElement>(null);
  const count = (key: string, n: number) =>
    counted(t, `devices.choice.${key}`, n, locale, { name });

  const n = tickCount(ticks);
  if (n === 0 && !taken && !decided) return null;
  const can = canDo(ticks, rows);
  const covers = noCovers(t, rows);
  const bring = tickedBring(ticks, rows);
  const notes =
    n > 0
      ? bringNotes(t, bring, locale)
      : taken?.take
        ? bringNotes(t, taken, locale)
        : [];
  const said = taken
    ? takenText(t, taken, name, locale)
    : decided && decidedText(t, decided, name, locale);
  /** The panel opens when there is something to choose with them. */
  const ask = async () => {
    // One that is ticked from now on was not asked for.
    const asked = useDevicesStore.getState();
    const got = await useDeviceChoiceStore
      .getState()
      .ask(rows.id, tickedGames(asked), 'take');
    if (got === 'open' || got === 'stale') return;
    // That they are not the ones that were ticked is said by it too.
    if (got === 'nothing' || got.code === 'device-choice-changed')
      await take(true, asked);
    else useDevicesStore.setState({ rowsError: got });
  };
  /** The buttons go when it is done: the keys stay here. */
  const choose = (on: boolean) => {
    foot.current?.focus({ preventScroll: true });
    void (on ? ask() : take(false));
  };
  const settle = (decision: DeviceDecision) => {
    foot.current?.focus({ preventScroll: true });
    void decide(decision);
  };
  const deciding = todo === 'to-decide';
  const held = todo === 'held';
  const stop = held
    ? n === 1
      ? 'stopHeld'
      : 'stopHeldAll'
    : n === 1
      ? 'stopOne'
      : 'stop';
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
          {n > 0 &&
            count(ticks.all && ticks.ids.size === 0 ? 'all' : 'picked', n)}{' '}
          {/* Of one row, with others still ticked. */}
          {n > 0 && said ? <span className="block">{said}</span> : said}
        </span>
        {n > 0 && (
          <>
            <Button size="sm" variant="ghost" onClick={() => tickAll(false)}>
              {t('devices.choice.clear')}
            </Button>
            <span className="ml-auto flex flex-wrap justify-end gap-2">
              {(can.stop || held) && (
                <Button
                  size="sm"
                  disabled={taking}
                  onClick={() => choose(false)}
                >
                  {t(`devices.choice.${stop}`)}
                </Button>
              )}
              {deciding && (
                <>
                  <Button
                    size="sm"
                    disabled={taking}
                    onClick={() => settle('both')}
                  >
                    {t('devices.choice.both')}
                  </Button>
                  <Button
                    size="sm"
                    variant="primary"
                    disabled={taking}
                    onClick={() => settle('keep-theirs')}
                  >
                    {t('devices.choice.keepTheirs')}
                  </Button>
                </>
              )}
              {can.take && !deciding && (
                <Button
                  size="sm"
                  variant="primary"
                  disabled={taking}
                  onClick={() => choose(true)}
                >
                  {count(held ? 'takeAgain' : 'take', n)}
                </Button>
              )}
            </span>
          </>
        )}
      </div>
      {(n > 0 ? can.take && !deciding : notes.length > 0) && (
        <p className="device-choice__with">
          {n > 0 && <span>{withEach(t, rows, bring.brings, locale)}</span>}
          {notes.map((note) => (
            <span key={note}>{note}</span>
          ))}
          {n > 0 && covers && <span>{covers}</span>}
        </p>
      )}
    </div>
  );
}
