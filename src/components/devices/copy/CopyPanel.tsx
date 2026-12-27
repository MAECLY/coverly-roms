/**
 * «Copiar a Mi Anbernic» (devices spec §11.4): the list, how the copy goes
 * and how it ended, in the place of the table. Closing it stops nothing.
 */
import {
  useContext,
  useEffect,
  useRef,
  useState,
  type JSX,
  type MouseEvent,
} from 'react';

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { toBackendError } from '@/ipc/errors';
import type { DeviceCard, DeviceCopyPlan } from '@/ipc/types';
import { profileName } from '@/lib/devices';
import { formatDecimalSize } from '@/lib/format';
import { counted } from '@/lib/storage';
import { useDeviceCopyStore, type JobAsk } from '@/stores/deviceCopyStore';
import { useDevicesStore } from '@/stores/devicesStore';

import { SpaceBar } from '../SpaceBar';
import { CopyCovers } from './CopyCovers';
import { CopyEnd, CopyRefusal, JobWaits } from './CopyEnd';
import { CopyList } from './CopyList';
import { CopyProgress } from './CopyProgress';
import { CopyQuestion } from './CopyQuestion';
import { copyText, picturesText } from './copyText';

const store = () => useDeviceCopyStore.getState();

export function CopyPanel({
  device,
  scroller,
}: {
  device: DeviceCard;
  scroller: HTMLElement | null;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const title = useRef<HTMLHeadingElement>(null);
  const plan = useDeviceCopyStore((s) => s.plan);
  const ask = useDeviceCopyStore((s) => s.ask);
  const busy = useDeviceCopyStore((s) => s.busy);
  const error = useDeviceCopyStore((s) => s.error);
  const view = useDeviceCopyStore((s) =>
    s.view?.id === device.id ? s.view : null,
  );
  const ejected = useDeviceCopyStore((s) => s.ejected === device.id);
  const going = view !== null && view.state !== 'ended';
  // A question comes before how the last one ended.
  const shown = ask && !going ? 'ask' : view ? 'view' : plan ? 'plan' : 'none';
  const phase = `${shown}${shown === 'view' ? going : ''}`;

  // What had the focus is gone, and none of the answers is to have it.
  useEffect(() => {
    title.current?.focus({ preventScroll: true });
    scroller?.scrollTo({ top: 0 });
  }, [phase, scroller]);
  // Nor is the button that was pressed always there after its answer.
  const said = useDeviceCopyStore((s) => s.saidYes);
  const token = ask?.question?.token;
  useEffect(() => {
    if (busy) return;
    const at = document.activeElement;
    if (at === null || at === document.body)
      title.current?.focus({ preventScroll: true });
  }, [busy, said, ejected, token]);

  const heading = t('devices.copy.title', { name: device.nickname });
  return (
    <section
      aria-label={heading}
      aria-busy={busy || undefined}
      className="choice-panel copy-panel"
    >
      <h2 ref={title} tabIndex={-1}>
        {heading}
      </h2>
      {/* Always there, so that how it ends is said aloud. */}
      <p role="status" className="copy-panel__says">
        {shown === 'view'
          ? copyText(t, view!, locale, { boxed: true, ejected })
          : shown === 'none' && busy
            ? t('devices.copy.loading')
            : ''}
      </p>
      {shown === 'ask' && <Ask ask={ask!} device={device} />}
      {shown === 'view' &&
        (going ? (
          <CopyProgress view={view!} />
        ) : (
          <CopyEnd view={view!} device={device} />
        ))}
      {shown === 'plan' && <Preview plan={plan!} device={device} />}
      {shown === 'none' && !busy && device.job && <JobWaits device={device} />}
      {error && !(shown === 'view' && view?.end) && (
        <CopyRefusal error={error} />
      )}
      {shown === 'view' && view?.error && (
        <CopyRefusal error={toBackendError(view.error)} />
      )}
    </section>
  );
}

/** Which card it is, for a job that goes on or is undone. */
function Ask({
  ask,
  device,
}: {
  ask: JobAsk;
  device: DeviceCard;
}): JSX.Element | null {
  const t = useT();
  const busy = useDeviceCopyStore((s) => s.busy);
  const n = new Intl.NumberFormat(useContext(LocaleContext));
  if (ask.question)
    return (
      <CopyQuestion
        ask={ask.question.ask}
        busy={busy}
        onYes={() => void store().goSure()}
        onNo={() => itIsNot(device, ask.question?.ask.sure)}
      />
    );
  if (!ask.notHere) return null;
  const { there, of } = ask.notHere;
  return (
    <div role="alert" className="device-question">
      <p>
        {t('devices.copy.notHere', {
          there: n.format(there),
          of: n.format(of),
        })}
      </p>
      <div className="device-question__answers">
        <Button size="sm" onClick={() => store().close()}>
          {t('devices.copy.seeFiles')}
        </Button>
        {there > 0 && (
          <Button
            size="sm"
            disabled={busy}
            onClick={() => void store().go(device.id, 'back', ask.job, true)}
          >
            {t('devices.copy.onlyMatches')}
          </Button>
        )}
        <Button
          size="sm"
          disabled={busy}
          onClick={() => void store().finishJob(ask.job)}
        >
          {t('devices.copy.close')}
        </Button>
      </div>
      <p className="device-note">{t('devices.copy.closeHint')}</p>
    </div>
  );
}

/** «No»: the card is let go, and an answer that said it was is taken back;
 * unless the card says which one it is, and the «No» is to an undo. */
function itIsNot(device: DeviceCard, sure = false): void {
  store().close();
  if (device.answered && !sure)
    void useDevicesStore.getState().answer(device.id, 'it-was-not');
}

function Preview({
  plan,
  device,
}: {
  plan: DeviceCopyPlan;
  device: DeviceCard;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const changed = useDeviceCopyStore((s) => s.changed);
  const said = useDeviceCopyStore((s) => s.saidYes);
  const busy = useDeviceCopyStore((s) => s.busy);
  const { games, space, art, lists } = plan.plan;
  const name = device.nickname;
  const say = (key: string, vars = {}) => t(`devices.copy.${key}`, vars);
  const size = (n: number) => formatDecimalSize(n, locale);
  const pictures = art.covers + art.others;
  const none = games.length + pictures === 0;
  return (
    <>
      {changed && (
        <Alert variant="warning" role="alert">
          {say('expired', { name })}{' '}
          {changed.removed > 0 &&
            counted(t, 'devices.copy.removed', changed.removed, locale)}
        </Alert>
      )}
      {plan.question && !none && (
        <CopyQuestion
          ask={plan.question}
          said={said}
          busy={busy}
          onYes={() => store().sayYes()}
          onNo={() => itIsNot(device)}
        />
      )}
      {!plan.tried && !none && (
        <Alert variant="info">
          {say('untried', { profile: profileName(t, device.profile_id) })}
        </Alert>
      )}
      <div className="copy-panel__sum">
        <p>
          {none
            ? say('sumNone')
            : games.length === 0
              ? say('sumOnly', { what: picturesText(t, art, locale) })
              : counted(t, 'devices.copy.sum', games.length, locale, {
                  size: size(space.adds),
                })}{' '}
          {!none &&
            space.free !== null &&
            space.short_by === 0 &&
            say('left', {
              size: size(Math.max(0, space.free - space.adds - space.art)),
            })}
        </p>
        {!none && <p>{say(lists.length > 0 ? 'safeLists' : 'safe')}</p>}
      </div>
      <CopyCovers plan={plan.plan} alone={games.length === 0} />
      <CopyList plan={plan} />
    </>
  );
}

/** The second click of a double click on «Ver y copiar» falls on what took
 * its place. */
const closeOnce = (e: MouseEvent) => {
  if (e.detail < 2) store().close();
};

/** The bar of the card, and the only main button. */
export function CopyPanelFoot({
  device,
  onChange,
}: {
  device: DeviceCard;
  /** «Cambiar qué se lleva». */
  onChange(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const plan = useDeviceCopyStore((s) => s.plan);
  const ask = useDeviceCopyStore((s) => s.ask);
  const said = useDeviceCopyStore((s) => s.saidYes);
  const busy = useDeviceCopyStore((s) => s.busy);
  const view = useDeviceCopyStore((s) => s.view?.id === device.id);
  const [large, setLarge] = useState(false);
  const say = (key: string, vars = {}) => t(`devices.copy.${key}`, vars);
  if (!plan || view || ask)
    return (
      <div className="device-foot">
        <Button className="ml-auto" onClick={closeOnce}>
          {say('closePanel')}
        </Button>
      </div>
    );
  const { games, space, art } = plan.plan;
  const none = games.length + art.covers + art.others === 0;
  const short = space.short_by > 0;
  const unsaid = plan.question !== null && !said;
  const size = formatDecimalSize(space.adds, locale);
  return (
    <div className="device-foot choice-foot">
      <SpaceBar space={space} device={device} chosen={1} />
      <div className="choice-foot__buttons">
        {unsaid && !none && !short && (
          <span id="copy-first" className="device-note self-center">
            {say('ask.first')}
          </span>
        )}
        <Button onClick={closeOnce}>{say('cancel')}</Button>
        {short || none ? (
          <Button
            onClick={(e) => {
              if (e.detail > 1) return;
              store().close();
              onChange();
            }}
          >
            {say('change')}
          </Button>
        ) : (
          <Button
            variant="primary"
            disabled={busy || unsaid}
            aria-describedby={unsaid ? 'copy-first' : undefined}
            onClick={() =>
              plan.large ? setLarge(true) : void store().apply(false)
            }
          >
            {games.length > 0
              ? counted(t, 'devices.copy.copy', games.length, locale)
              : say('copyPics', { what: picturesText(t, art, locale) })}
          </Button>
        )}
      </div>
      {large && (
        <AlertDialog open onOpenChange={setLarge}>
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>
                {say('large.title', { size })}
              </AlertDialogTitle>
              <AlertDialogDescription>
                {counted(t, 'devices.copy.large.body', games.length, locale, {
                  name: device.nickname,
                })}
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>{say('cancel')}</AlertDialogCancel>
              <AlertDialogAction onClick={() => void store().apply(true)}>
                {say('large.confirm', { size })}
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      )}
    </div>
  );
}
