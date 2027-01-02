/**
 * «Copiar a Mi Anbernic» (devices spec §11.4), and «Quitar 5 juegos de Mi
 * Anbernic» and the change of a version (§11.6): the list, how the copy goes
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
import {
  outIds,
  useDeviceCopyStore,
  type JobAsk,
  type OutList,
} from '@/stores/deviceCopyStore';
import { useDevicesStore } from '@/stores/devicesStore';

import { SpaceBar } from '../SpaceBar';
import { CopyCovers } from './CopyCovers';
import { CopyEnd, CopyRefusal, JobWaits } from './CopyEnd';
import { CopyList } from './CopyList';
import { CopyProgress } from './CopyProgress';
import { CopyQuestion } from './CopyQuestion';
import { OutPreview } from './OutPreview';
import { closeHint, copyText, outTitle, picturesText } from './copyText';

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
  const out = useDeviceCopyStore((s) => s.out);
  const asked = useDeviceCopyStore((s) => s.task);
  const ask = useDeviceCopyStore((s) => s.ask);
  const busy = useDeviceCopyStore((s) => s.busy);
  const error = useDeviceCopyStore((s) => s.error);
  const view = useDeviceCopyStore((s) =>
    s.view?.id === device.id ? s.view : null,
  );
  const ejected = useDeviceCopyStore((s) => s.ejected === device.id);
  const going = view !== null && view.state !== 'ended';
  // A question comes before how the last one ended.
  const shown =
    ask && !going ? 'ask' : view ? 'view' : plan || out ? 'plan' : 'none';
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

  const waits = shown === 'none' && !busy ? device.job?.task : null;
  const task =
    view?.task ??
    ask?.question?.ask.task ??
    out?.task ??
    (waits === 'bring' ? null : waits) ??
    asked;
  const heading =
    task === 'copy'
      ? t('devices.copy.title', { name: device.nickname })
      : outTitle(t, task, device.nickname, locale, {
          back: shown === 'ask' ? ask!.goes === 'back' : view?.kind === 'undo',
          n: shown === 'plan' ? outIds(out!).length : 0,
        });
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
            ? t(`devices.${task === 'copy' ? 'copy' : 'out'}.loading`)
            : ''}
      </p>
      {shown === 'ask' && <Ask ask={ask!} device={device} />}
      {shown === 'view' &&
        (going ? (
          <CopyProgress view={view!} />
        ) : (
          <CopyEnd view={view!} device={device} />
        ))}
      {shown === 'plan' &&
        (plan ? (
          <Preview plan={plan} device={device} />
        ) : (
          <Out out={out!} device={device} />
        ))}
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
            onClick={() =>
              void store().go(device.id, 'back', ask.job, {
                onlyWhatMatches: true,
                task: store().task,
              })
            }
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
      <p className="device-note">{closeHint(t, store().task)}</p>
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

/** The list changed since it was shown, and how. */
function Changed({ name }: { name: string }): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const changed = useDeviceCopyStore((s) => s.changed);
  if (!changed) return null;
  return (
    <Alert variant="warning" role="alert">
      {t('devices.copy.expired', { name })}{' '}
      {changed.removed > 0 &&
        counted(t, 'devices.copy.removed', changed.removed, locale)}
    </Alert>
  );
}

/** What would leave the card, or change, once it is known which card it is. */
function Out({
  out,
  device,
}: {
  out: OutList;
  device: DeviceCard;
}): JSX.Element {
  const said = useDeviceCopyStore((s) => s.saidYes);
  const busy = useDeviceCopyStore((s) => s.busy);
  const { question } = out.view;
  return (
    <>
      <Changed name={device.nickname} />
      {question && outIds(out).length > 0 && (
        <CopyQuestion
          ask={question}
          said={said}
          busy={busy}
          onYes={() => store().sayYes()}
          onNo={() => itIsNot(device)}
        />
      )}
      <OutPreview out={out} />
    </>
  );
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
      <Changed name={name} />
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
  const out = useDeviceCopyStore((s) => s.out);
  const ask = useDeviceCopyStore((s) => s.ask);
  const said = useDeviceCopyStore((s) => s.saidYes);
  const busy = useDeviceCopyStore((s) => s.busy);
  const view = useDeviceCopyStore((s) => s.view?.id === device.id);
  const [large, setLarge] = useState(false);
  const say = (key: string, vars = {}) => t(`devices.copy.${key}`, vars);
  if (out && !view && !ask) return <OutFoot out={out} />;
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

/** «Cancelar» and the button that removes or changes them. */
function OutFoot({ out }: { out: OutList }): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const said = useDeviceCopyStore((s) => s.saidYes);
  const busy = useDeviceCopyStore((s) => s.busy);
  const n = outIds(out).length;
  const unsaid = out.view.question !== null && !said;
  return (
    <div className="device-foot">
      <div className="choice-foot__buttons ml-auto flex-wrap justify-end">
        {unsaid && n > 0 && (
          <span id="out-first" className="device-note self-center">
            {t('devices.copy.ask.first')}
          </span>
        )}
        {/* Once it was sent, nothing here would stop it. */}
        <Button disabled={busy} onClick={closeOnce}>
          {t(`devices.copy.${n > 0 ? 'cancel' : 'closePanel'}`)}
        </Button>
        {n > 0 && (
          <Button
            variant={out.task === 'remove' ? 'destructive' : 'primary'}
            disabled={busy || unsaid}
            aria-describedby={unsaid ? 'out-first' : undefined}
            // The second click of the one that opened the list falls here.
            onClick={(e) => {
              if (e.detail < 2) void store().apply(false);
            }}
          >
            {counted(t, `devices.out.do.${out.task}`, n, locale)}
          </Button>
        )}
      </div>
    </div>
  );
}
