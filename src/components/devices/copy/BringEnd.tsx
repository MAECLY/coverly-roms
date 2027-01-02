/** How the games of a device came to the library, or left it again. */
import { useContext, type JSX } from 'react';

import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { BringEnd, BroughtBack, DeviceCard } from '@/ipc/types';
import { counted } from '@/lib/storage';
import { useDeviceCopyStore } from '@/stores/deviceCopyStore';

import { broughtText, notBegunText } from './copyText';
import { Listed } from './Listed';

/** What an undo left in the library, and why. */
export function BroughtKept({ back }: { back: BroughtBack }): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const say = (key: string) => t(`devices.bring.${key}`);
  const count = (key: string, n: number) =>
    counted(t, `devices.bring.${key}`, n, locale, { name: back.nickname });
  const waits = count(back.away ? 'waits' : 'waitsDisk', back.waits.length);
  return (
    <>
      {back.kept.length > 0 && (
        <Listed
          title={<strong>{say('kept')}</strong>}
          label={say('kept')}
          open
          items={back.kept}
          row={(k) => (
            <>
              <span className="truncate">{k.title}</span>
              <span className="copy-list__why">{say(`keptWhy.${k.why}`)}</span>
            </>
          )}
        />
      )}
      {back.waits.length > 0 && (
        <Listed
          title={<strong>{waits}</strong>}
          label={waits}
          items={back.waits}
          row={(title) => <span className="truncate">{title}</span>}
        />
      )}
      {back.not_there > 0 && (
        <p className="device-note">{count('notThere', back.not_there)}</p>
      )}
      {back.unread && <Alert variant="warning">{say('unread')}</Alert>}
    </>
  );
}

/** How an undo went that took out games of a device, in a screen that is not
 * the one of the device. */
export function BroughtOut({ back }: { back: BroughtBack }): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const { gone, kept, waits } = back;
  const of = gone.length + kept.length + waits.length;
  return (
    <div className="grid gap-1.5">
      <Alert variant={gone.length === of ? 'success' : 'warning'}>
        {broughtText(t, { ...NOTHING, of, back }, back.nickname, locale)}
      </Alert>
      <BroughtKept back={back} />
    </div>
  );
}

const NOTHING: BringEnd = {
  jobs: [],
  of: 0,
  done: [],
  left: [],
  had: 0,
  only_copies: [],
  waiting: 0,
  not_begun: 0,
  paused: null,
  library: null,
  unread: false,
  not_started: null,
  error: null,
  back: null,
  later: 0,
};

/** What did not come, and what is to be looked at. */
export function BringLeft({
  end,
  device,
}: {
  end: BringEnd;
  device: DeviceCard;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const name = device.nickname;
  const say = (key: string, vars = {}) => t(`devices.bring.${key}`, vars);
  const count = (key: string, n: number) =>
    counted(t, `devices.bring.${key}`, n, locale);
  const only = say('onlyCopies', { name });
  return (
    <>
      {end.only_copies.length > 0 && (
        <Alert variant="warning">
          <Listed
            title={<strong>{only}</strong>}
            label={only}
            open
            items={end.only_copies}
            row={(o) => (
              <>
                <span className="truncate">{o.title}</span>
                <span className="copy-list__why truncate">
                  {o.files.join(', ')}
                </span>
              </>
            )}
          />
        </Alert>
      )}
      {end.left.length > 0 && (
        <Listed
          title={<strong>{say('leftTitle')}</strong>}
          label={say('leftTitle')}
          open
          items={end.left}
          row={(l) => (
            <>
              <span className="truncate">{l.title}</span>
              <span className="copy-list__why">{say(`why.${l.why.kind}`)}</span>
            </>
          )}
        />
      )}
      {end.not_begun > 0 && (
        <p className="m-0">{notBegunText(t, end.not_begun, locale)}</p>
      )}
      {end.had > 0 && <p className="device-note">{count('had', end.had)}</p>}
      {end.unread && <Alert variant="warning">{say('unread')}</Alert>}
      {end.later > 0 && end.back && (
        <p className="device-note">{count('laterDone', end.later)}</p>
      )}
      {end.back && <BroughtKept back={end.back} />}
    </>
  );
}

/** «Deshacer», of what came: it does not need the device. */
export function UndoBrought({
  device,
  end,
  label,
}: {
  device: DeviceCard;
  end: BringEnd;
  label: string;
}): JSX.Element | null {
  const busy = useDeviceCopyStore((s) => s.busy);
  const job = end.jobs.at(-1);
  if (!job || end.back || end.done.length === 0) return null;
  return (
    <Button
      disabled={busy}
      onClick={() =>
        void useDeviceCopyStore
          .getState()
          .go(device.id, 'back', job, { task: 'bring' })
      }
    >
      {label}
    </Button>
  );
}
