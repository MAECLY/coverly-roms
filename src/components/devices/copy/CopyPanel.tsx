/**
 * «Copiar a Mi Anbernic» (devices spec §11.4), and «Quitar 5 juegos de Mi
 * Anbernic» and the change of a version (§11.6): the list, how the copy goes
 * and how it ended, in the place of the table; and the same of «Traer a la
 * biblioteca» (§9). Closing it stops nothing.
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
import { copiesAny, isShort } from '@/lib/deviceCopy';
import { profileName } from '@/lib/devices';
import { formatDecimalSize } from '@/lib/format';
import { counted } from '@/lib/storage';
import {
  keptCount,
  NOTHING_SAID,
  useDeviceAnswers,
} from '@/stores/deviceAnswers';
import {
  outIds,
  questionOf,
  useDeviceCopyStore,
  type BothList,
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
import { BackAsk } from './BackAsk';
import { BothPreview } from './BothPreview';
import { BringPreview } from './BringPreview';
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
  const both = useDeviceCopyStore((s) => s.both);
  const isBoth = useDeviceCopyStore((s) => s.isBoth);
  const stored = useDeviceCopyStore((s) => s.stored);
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
    ask && !going
      ? 'ask'
      : view
        ? 'view'
        : plan || out || both
          ? 'plan'
          : 'none';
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

  const task =
    (shown === 'ask' ? undefined : view?.task) ??
    ask?.question?.ask.task ??
    out?.task ??
    (shown === 'none' && !busy ? device.job?.task : null) ??
    asked;
  const heading =
    (view ? view.both : isBoth) && shown !== 'ask'
      ? t('devices.both.title', { name: device.nickname })
      : task === 'copy'
        ? t('devices.copy.title', { name: device.nickname })
        : outTitle(t, task, device.nickname, locale, {
            back:
              shown === 'ask' ? ask!.goes === 'back' : view?.kind === 'undo',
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
            : stored
              ? t('devices.both.stored')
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
        ) : both ? (
          <Both list={both} device={device} />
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
  if (ask.back)
    return (
      <BackAsk
        ask={ask.back.ask}
        busy={busy}
        onYes={() => void store().goSure()}
        onNo={() => store().close()}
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
      {changed.lost
        ? counted(t, 'devices.both.lost', changed.lost, locale)
        : changed.removed > 0 &&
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
  const question = questionOf(out);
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
      {out.task === 'bring' ? (
        <BringPreview out={out} device={device} />
      ) : (
        <OutPreview out={out} />
      )}
    </>
  );
}

/** Both directions, once it is known which card it is. */
function Both({
  list,
  device,
}: {
  list: BothList;
  device: DeviceCard;
}): JSX.Element {
  const t = useT();
  const said = useDeviceCopyStore((s) => s.saidYes);
  const busy = useDeviceCopyStore((s) => s.busy);
  const { question, tried, copy } = list.view;
  return (
    <>
      <Changed name={device.nickname} />
      {question && (
        <CopyQuestion
          ask={question}
          said={said}
          busy={busy}
          onYes={() => store().sayYes()}
          onNo={() => itIsNot(device)}
        />
      )}
      {!tried && copiesAny(copy) && (
        <Alert variant="info">
          {t('devices.copy.untried', {
            profile: profileName(t, device.profile_id),
          })}
        </Alert>
      )}
      <BothPreview list={list} device={device} />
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
      <CopyList plan={plan.plan} />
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
  const both = useDeviceCopyStore((s) => s.both);
  const ask = useDeviceCopyStore((s) => s.ask);
  const said = useDeviceCopyStore((s) => s.saidYes);
  const busy = useDeviceCopyStore((s) => s.busy);
  const view = useDeviceCopyStore((s) => s.view?.id === device.id);
  const [large, setLarge] = useState(false);
  const say = (key: string, vars = {}) => t(`devices.copy.${key}`, vars);
  if (both && !view && !ask) return <BothFoot list={both} device={device} />;
  if (out && !view && !ask) return <OutFoot out={out} device={device} />;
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
        <Large
          of="copy"
          n={games.length}
          bytes={space.adds}
          name={device.nickname}
          onOpenChange={setLarge}
        />
      )}
    </div>
  );
}

/** One button for all that runs: the two parts, or only what was said. */
function BothFoot({
  list: { said: answers, view },
  device,
}: {
  list: BothList;
  device: DeviceCard;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const said = useDeviceCopyStore((s) => s.saidYes);
  const busy = useDeviceCopyStore((s) => s.busy);
  const newer = useDeviceAnswers((s) => s.said[device.id] ?? NOTHING_SAID);
  const reading = useDevicesStore((d) => d.reading[device.id] !== undefined);
  const [large, setLarge] = useState(false);
  const { copy, bring, conflicts, question } = view;
  const { art, space } = copy;
  const n = new Intl.NumberFormat(locale);
  const copies = copy.games.length;
  const brings = bring.games.length;
  const writes = copiesAny(copy);
  const keeps = keptCount(answers, conflicts);
  const any = writes || brings + keeps > 0;
  const unsaid = question !== null && !said;
  const cannot =
    reading ||
    device.state !== 'connected' ||
    space.short_by > 0 ||
    bring.places.some(isShort);
  const label =
    writes && brings > 0
      ? copies > 0
        ? t('devices.both.do', { n: n.format(copies), m: n.format(brings) })
        : t('devices.both.doPics', {
            what: picturesText(t, art, locale),
            m: n.format(brings),
          })
      : copies > 0
        ? counted(t, 'devices.copy.copy', copies, locale)
        : brings > 0
          ? counted(t, 'devices.bring.do', brings, locale)
          : writes
            ? t('devices.copy.copyPics', {
                what: picturesText(t, art, locale),
              })
            : t('devices.both.store');
  return (
    <div className={`device-foot${writes ? ' choice-foot' : ''}`}>
      {writes && <SpaceBar space={space} device={device} chosen={1} />}
      <div className="choice-foot__buttons ml-auto flex-wrap justify-end">
        {unsaid && any && (
          <span id="both-first" className="device-note self-center">
            {t('devices.copy.ask.first')}
          </span>
        )}
        <Button onClick={closeOnce}>
          {t(`devices.copy.${any ? 'cancel' : 'closePanel'}`)}
        </Button>
        {any && (
          <Button
            variant="primary"
            disabled={busy || unsaid || cannot || newer !== answers}
            aria-describedby={unsaid ? 'both-first' : undefined}
            onClick={(e) => {
              if (e.detail > 1) return;
              if (view.large || bring.large) setLarge(true);
              else void store().apply(false);
            }}
          >
            {label}
          </Button>
        )}
      </div>
      {large && (
        <Large
          of={brings === 0 ? 'copy' : writes ? 'both' : 'bring'}
          n={copies + brings}
          bytes={space.adds + bring.bytes}
          name={device.nickname}
          onOpenChange={setLarge}
        />
      )}
    </div>
  );
}

/** So much that it is asked twice. */
function Large({
  of,
  n,
  bytes,
  name,
  onOpenChange,
}: {
  of: 'copy' | 'bring' | 'both';
  n: number;
  bytes: number;
  name: string;
  onOpenChange(open: boolean): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const key = `devices.${of}.large`;
  const size = formatDecimalSize(bytes, locale);
  return (
    <AlertDialog open onOpenChange={onOpenChange}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{t(`${key}.title`, { size })}</AlertDialogTitle>
          <AlertDialogDescription>
            {counted(t, `${key}.body`, n, locale, { name })}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>{t('devices.copy.cancel')}</AlertDialogCancel>
          <AlertDialogAction onClick={() => void store().apply(true)}>
            {t(`${key}.confirm`, { size })}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

/** «Cancelar» and the button that removes, changes or brings them. */
function OutFoot({
  out,
  device,
}: {
  out: OutList;
  device: DeviceCard;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const said = useDeviceCopyStore((s) => s.saidYes);
  const busy = useDeviceCopyStore((s) => s.busy);
  const n = outIds(out).length;
  const unsaid = questionOf(out) !== null && !said;
  const bring = out.task === 'bring' ? out.view.plan : null;
  const [large, setLarge] = useState(false);
  /** It is being read, it does not fit, or nothing of it can come. */
  const reading = useDevicesStore((d) => d.reading[device.id] !== undefined);
  const cannot =
    bring !== null &&
    (reading || device.state !== 'connected' || bring.places.some(isShort));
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
            disabled={busy || unsaid || cannot}
            aria-describedby={unsaid ? 'out-first' : undefined}
            // The second click of the one that opened the list falls here.
            onClick={(e) => {
              if (e.detail > 1) return;
              if (bring?.large) setLarge(true);
              else void store().apply(false);
            }}
          >
            {counted(
              t,
              bring ? 'devices.bring.do' : `devices.out.do.${out.task}`,
              n,
              locale,
            )}
          </Button>
        )}
      </div>
      {large && bring && (
        <Large
          of="bring"
          n={n}
          bytes={bring.bytes}
          name={device.nickname}
          onOpenChange={setLarge}
        />
      )}
    </div>
  );
}
