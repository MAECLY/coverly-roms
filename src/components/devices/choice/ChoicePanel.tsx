/**
 * What goes with each game, for all or one by one (devices spec V48 and
 * §11.5.1). It takes the place of the table, and nothing is stored until
 * its button.
 */
import { useContext, useEffect, useRef, type JSX } from 'react';

import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { errorKey } from '@/ipc/errors';
import type { DeviceCard } from '@/ipc/types';
import {
  applyOver,
  nextChanges,
  ownGames,
  takenGames,
  type Panel,
} from '@/lib/choicePanel';
import { bringNotes, staysOf } from '@/lib/deviceChoice';
import { counted } from '@/lib/storage';
import { useDeviceChoiceStore } from '@/stores/deviceChoiceStore';
import type { OpenRows } from '@/stores/devicesStore';

import { CheckLine } from '../CheckLine';
import { SpaceBar } from '../SpaceBar';
import { ForAll } from './ForAll';
import { OneByOne } from './OneByOne';

export function ChoicePanel({
  panel,
  device,
  scroller,
}: {
  panel: Panel;
  device: DeviceCard;
  scroller: HTMLElement | null;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const { change, show } = useDeviceChoiceStore.getState();
  const title = useRef<HTMLHeadingElement>(null);
  const name = device.nickname;
  const say = (key: string, vars = {}) => t(`devices.panel.${key}`, vars);
  const count = (key: string, n: number) =>
    counted(t, `devices.panel.${key}`, n, locale, { name });

  // The table it replaces had the focus, and the top is what is new.
  useEffect(() => {
    title.current?.focus({ preventScroll: true });
    scroller?.scrollTo({ top: 0 });
  }, [scroller]);

  const taken = takenGames(panel);
  const own = ownGames(panel);
  const others = useDeviceChoiceStore((s) =>
    s.counting ? null : (s.space?.others ?? null),
  );
  const next = nextChanges(panel);
  // What they lack is of each one, and says nothing of the next ones.
  const mayFollow = panel.kind !== 'lacking' && next.length > 0;
  const bySystem = panel.choice.systems.some(([, says]) =>
    says.some(([part]) => next.some(([p]) => p === part)),
  );
  const heading = count(
    `title.${panel.kind}`,
    panel.kind === 'take' ? taken.length : panel.choice.games.length,
  );
  return (
    <section aria-label={heading} className="choice-panel">
      <h2 ref={title} tabIndex={-1}>
        {heading}
      </h2>
      {panel.choice.off > 0 && (
        <p className="device-note">{count('off', panel.choice.off)}</p>
      )}
      <ForAll panel={panel} onChange={change} />
      {bringNotes(t, staysOf(panel.choice.games), locale).map((note) => (
        <p key={note} className="device-note">
          {note}
        </p>
      ))}
      {own.length > 0 && (
        <p className="choice-panel__own">
          <span>{count('own', own.length)}</span>
          <Button
            size="sm"
            variant="link"
            onClick={() => show({ filter: 'own' })}
          >
            {say(own.length === 1 ? 'seeOne' : 'see')}
          </Button>
          <Button
            size="sm"
            variant="link"
            onClick={() => {
              // It goes with what it does.
              title.current?.focus({ preventScroll: true });
              change(applyOver);
            }}
          >
            {count('over', own.length)}
          </Button>
        </p>
      )}
      {mayFollow && (
        <CheckLine
          label={say('next', { name })}
          checked={panel.next}
          onChange={(on) => change((p) => ({ ...p, next: on }))}
          hint={[
            say('nextSays', {
              name,
              what: new Intl.ListFormat(locale).format(
                next.map(([part, take]) => say(`nextWhat.${part}-${take}`)),
              ),
            }),
            ...(bySystem ? [say('nextBut')] : []),
            others === null
              ? say('nextOthersMaybe')
              : others === 0
                ? say('nextOthersNone')
                : count('nextOthers', others),
          ].join(' ')}
        />
      )}
      <OneByOne panel={panel} scroller={scroller} onChange={change} />
    </section>
  );
}

/** The bar of the draft and its two buttons, always in sight. */
export function ChoicePanelFoot({
  panel,
  device,
  rows,
}: {
  panel: Panel;
  device: DeviceCard;
  /** null: the table could not be read. */
  rows: OpenRows | null;
}): JSX.Element {
  const t = useT();
  const space = useDeviceChoiceStore((s) => s.space);
  const counting = useDeviceChoiceStore((s) => s.counting);
  const saving = useDeviceChoiceStore((s) => s.saving);
  const error = useDeviceChoiceStore((s) => s.error);
  const { add, close } = useDeviceChoiceStore.getState();
  const shown = space ?? rows?.space;
  const going = panel.kind === 'news' || panel.kind === 'change';
  return (
    <div className="device-foot choice-foot">
      {error && (
        <Alert variant="danger">
          {t(errorKey(error.code), { detail: error.detail ?? '' })}
        </Alert>
      )}
      {shown && (
        <SpaceBar
          space={shown}
          device={device}
          // The panel says by itself how to choose.
          chosen={Math.max(1, rows?.chosen ?? 1)}
          followed={rows?.followed ?? []}
          busy={counting}
        />
      )}
      <div className="choice-foot__buttons">
        <Button disabled={saving} onClick={close}>
          {t('devices.panel.cancel')}
        </Button>
        <Button
          variant="primary"
          disabled={saving || takenGames(panel).length === 0}
          onClick={() => void add()}
        >
          {t(`devices.panel.${going ? 'save' : 'add'}`)}
        </Button>
      </div>
    </div>
  );
}
