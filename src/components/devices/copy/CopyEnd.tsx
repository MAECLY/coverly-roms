import { useContext, useState, type JSX, type ReactNode } from 'react';

import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT, type TFunction } from '@/i18n/useT';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import type {
  BackWhy,
  BringEnd,
  ChangeWhy,
  CopyWhy,
  DeviceCard,
  DeviceCopyView,
  DeviceJob,
  CardTask,
} from '@/ipc/types';
import { counted } from '@/lib/storage';
import {
  leftToFollow,
  NOTHING_SAID,
  useDeviceAnswers,
} from '@/stores/deviceAnswers';
import { useDeviceCopyStore, type JobGoes } from '@/stores/deviceCopyStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';
import { useNavStore } from '@/stores/navStore';

import { BringLeft, UndoBrought } from './BringEnd';
import { bringNext, closeHint, notBegunText } from './copyText';
import { Follow } from './Follow';
import { Games, Listed } from './Listed';

const store = () => useDeviceCopyStore.getState();

/** What an eject was refused for, by the word that the backend gives. */
const STAYS = ['library', 'system', 'unknown'];

/** Of an eject, the program that has the card open when it is known, or what
 * else is on its disk. */
export function CopyRefusal({ error }: { error: BackendError }): JSX.Element {
  const t = useT();
  const { code, detail } = error;
  let text = t(errorKey(code), { detail: detail ?? '' });
  if (code === 'device-in-use' && detail)
    text = t('devices.copy.inUse', { by: detail });
  if (code === 'device-disk-stays' && STAYS.includes(detail ?? ''))
    text = t(`devices.copy.diskStays.${detail}`);
  return <Alert variant="danger">{text}</Alert>;
}

function Titles({
  title,
  games,
}: {
  title: string;
  games: readonly string[];
}): JSX.Element | null {
  if (games.length === 0) return null;
  return (
    <Listed
      title={title}
      label={title}
      items={games}
      row={(g) => <span className="truncate">{g}</span>}
    />
  );
}

/** The games that a card did not keep: they are not to be deleted from the
 * library. */
export function NotKept({ games }: { games: readonly string[] }): JSX.Element {
  const t = useT();
  const [listed, setListed] = useState(false);
  return (
    <Alert variant="danger">
      <p className="m-0">{t('devices.copy.notKept')}</p>
      {listed && (
        <Games
          label={t('devices.copy.notKeptSee')}
          items={games}
          row={(g) => g}
        />
      )}
      {games.length > 0 && (
        <Button
          size="sm"
          variant="outline"
          className="mt-1.5 justify-self-start"
          aria-expanded={listed}
          onClick={() => setListed((v) => !v)}
        >
          {t(`devices.copy.${listed ? 'hide' : 'notKeptSee'}`)}
        </Button>
      )}
    </Alert>
  );
}

/** «Continuar», «Deshacer» and «Darlo por terminado», of a job that waits.
 * An undo that stopped goes on, and nothing more is copied by it. */
export function JobButtons({
  device,
  job,
  primary = false,
}: {
  device: DeviceCard;
  job: DeviceJob;
  primary?: boolean;
}): JSX.Element {
  const t = useT();
  const busy = useDeviceCopyStore((s) => s.busy);
  const say = (key: string) => t(`devices.copy.${key}`);
  const can = device.state === 'connected' && !busy;
  // What came is undone without the device too.
  const canBack = job.task === 'bring' ? !busy : can;
  const go = (goes: JobGoes) =>
    void store().go(device.id, goes, job.job, { task: job.task });
  return (
    <div className="device-question__answers">
      {!job.undoing && job.of > 0 && (
        <Button
          size="sm"
          variant={primary ? 'primary' : 'outline'}
          disabled={!can}
          onClick={() => go('on')}
        >
          {say('resume')}
        </Button>
      )}
      <Button
        size="sm"
        variant={primary && job.undoing ? 'primary' : 'outline'}
        disabled={!canBack}
        onClick={() => go('back')}
      >
        {say(job.undoing ? 'undoRest' : 'undo')}
      </Button>
      <Button
        size="sm"
        disabled={busy}
        onClick={() => void store().finishJob(job.job)}
      >
        {say('close')}
      </Button>
    </div>
  );
}

/** A copy, or an undo, that was left halfway, said on the device's own screen. */
export function JobWaits({ device }: { device: DeviceCard }): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = (v: number) => new Intl.NumberFormat(locale).format(v);
  const { task, ...job } = device.job!;
  const left = job.pictures_left;
  const far = { done: n(job.done), of: n(job.of) };
  const key = job.undoing ? 'waitingUndo' : 'waiting';
  // Not one of the jobs that write on the card.
  if (task === 'bring')
    return (
      <div className="device-question">
        <p>
          {t(`devices.bring.${key}${job.of === 0 ? 'Unread' : ''}`, far)}{' '}
          {device.path === null && !job.undoing && t('devices.copy.next.card')}
        </p>
        {job.not_begun > 0 && (
          <p className="device-note">
            {notBegunText(t, job.not_begun, locale)}
          </p>
        )}
        <JobButtons device={device} job={{ ...job, task }} />
        <p className="device-note">{closeHint(t, task)}</p>
      </div>
    );
  const out = task === 'copy' ? null : task;
  return (
    <div className="device-question">
      <p>
        {job.of === 0
          ? t(`devices.${out ? 'out' : 'copy'}.waitingUnread`)
          : out
            ? t(`devices.out.${key}${job.undoing ? '' : `.${out}`}`, far)
            : left > 0
              ? counted(t, 'devices.copy.waitingLeft', left, locale)
              : t(
                  `devices.copy.${key}${job.pictures ? 'Pictures' : ''}`,
                  far,
                )}{' '}
        {device.path === null && t('devices.copy.next.card')}
      </p>
      <JobButtons device={device} job={{ ...job, task }} />
      <p className="device-note">{closeHint(t, task)}</p>
    </div>
  );
}

/** Why one was not removed or changed, by its text. */
const notTaken = (t: TFunction, why: ChangeWhy) =>
  why.kind === 'copy'
    ? t(`devices.copy.failed.${why.why}`)
    : t(`devices.out.outWhy.${why.kind === 'out' ? why.why : why.kind}`);

const backWord = (why: BackWhy) =>
  why.kind === 'new-stays' ? why.why : why.kind;

/** What is told of a job that removed games or changed them. */
function OutEnd({
  view,
  task,
}: {
  view: DeviceCopyView;
  task: Exclude<CardTask, 'copy'>;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const end = view.end!;
  const say = (key: string) => t(`devices.out.${key}`);
  const count = (key: string, n: number) =>
    counted(t, `devices.out.${key}`, n, locale);
  return (
    <>
      {end.kept > 0 && (
        <p className="out-kept">
          {count('kept', end.kept)}{' '}
          <Button
            variant="link"
            size="sm"
            onClick={() =>
              useNavStore
                .getState()
                .openSettings('safety', { focus: 'setting-safety-kept' })
            }
          >
            {say('seeKept')}
          </Button>
        </p>
      )}
      {end.not_taken.length > 0 && (
        <Listed
          title={<strong>{say(`notTaken.${task}`)}</strong>}
          label={say(`notTaken.${task}`)}
          open
          items={end.not_taken}
          row={(f) => (
            <>
              <span className="truncate">{f.title}</span>
              <span className="copy-list__why">{notTaken(t, f.why)}</span>
            </>
          )}
        />
      )}
      {end.not_back.length > 0 && (
        <Listed
          title={<strong>{say('notBack')}</strong>}
          label={say('notBack')}
          open
          items={end.not_back}
          row={(f) => (
            <>
              <span className="truncate">{f.title}</span>
              <span className="copy-list__why">
                {say(`backWhy.${backWord(f.why)}`)}
              </span>
            </>
          )}
        />
      )}
      {end.change_pictures_failed > 0 && (
        <p className="m-0">{count('pictures', end.change_pictures_failed)}</p>
      )}
      <Titles title={say('stayed')} games={end.stayed} />
    </>
  );
}

/** Why a list keeps lines of what was taken out, by its text. */
const KEPT: Partial<Record<CopyWhy, string>> = {
  'bad-list': 'bad-list',
  changed: 'keptWritten',
  'unsaved-list': 'keptUnsaved',
  'no-backup': 'keptNoBackup',
};

/** How it ended, and what can be done now. Its sentence is the panel's. */
export function CopyEnd(props: {
  view: DeviceCopyView;
  device: DeviceCard;
}): JSX.Element | null {
  const { end } = props.view;
  const t = useT();
  const after = useDeviceAnswers((s) => s.after[props.device.id]);
  const said = useDeviceAnswers((s) => s.said[props.device.id] ?? NOTHING_SAID);
  const follow = after && props.view.kind !== 'undo' && (
    <Follow
      device={props.device}
      of={leftToFollow(said)}
      // The job that stopped is to be ended first.
      wait={Boolean(end?.paused ?? end?.bring?.paused)}
    />
  );
  if (end?.task === 'bring')
    return (
      end.bring && (
        <>
          <BroughtEnd {...props} end={end.bring} />
          {follow}
        </>
      )
    );
  return (
    <>
      <CardEnd {...props} />
      {end?.bring && !end.bring.not_started && (
        <section
          aria-label={t('devices.both.broughtPart')}
          className="both-part"
        >
          <h3>{t('devices.both.broughtPart')}</h3>
          <BroughtEnd {...props} end={end.bring} second />
        </section>
      )}
      {follow}
    </>
  );
}

/** The same, when all there is came to the library or left it. */
function BroughtEnd({
  view,
  device,
  end,
  second = false,
}: {
  view: DeviceCopyView;
  device: DeviceCard;
  end: BringEnd;
  /** What was copied before it is told above, with its own buttons. */
  second?: boolean;
}): JSX.Element {
  const t = useT();
  const busy = useDeviceCopyStore((s) => s.busy);
  const ejected = useDeviceCopyStore((s) => s.ejected === view.id);
  const error = useDeviceCopyStore((s) => s.error);
  const [details, setDetails] = useState(false);
  const say = (key: string) => t(`devices.copy.${key}`);
  const next = bringNext(end);
  const undoing = view.kind === 'undo';
  const there = device.state === 'connected';
  const job = end.jobs.at(-1);
  // A disk, or the device, was away: when it is back, the rest can go.
  const again =
    undoing && (end.paused !== null || (end.back?.waits.length ?? 0) > 0);
  return (
    <>
      {next && <p className="m-0">{t(next)}</p>}
      <BringLeft end={end} device={device} />
      {end.error && <CopyRefusal error={toBackendError(end.error)} />}
      {ejected && !second && <Alert variant="success">{say('ejected')}</Alert>}
      {error && !second && <CopyRefusal error={error} />}
      {end.paused && job && !undoing ? (
        <>
          <JobButtons
            device={device}
            primary
            job={{
              job,
              task: 'bring',
              done: end.done.length,
              of: end.of,
              undoing: false,
              pictures: false,
              pictures_left: 0,
              not_begun: end.not_begun,
            }}
          />
          <p className="device-note">{closeHint(t, 'bring')}</p>
        </>
      ) : (
        <div className="device-question__answers">
          {again && job && (
            <Button
              variant={end.paused ? 'primary' : 'outline'}
              disabled={busy}
              onClick={() =>
                void store().go(device.id, 'back', job, { task: 'bring' })
              }
            >
              {say(end.paused ? 'undoRest' : 'undoAgain')}
            </Button>
          )}
          {!second &&
            !ejected &&
            !undoing &&
            error?.code !== 'device-disk-stays' && (
              <Button
                variant="primary"
                disabled={busy || !there}
                onClick={() => void store().eject(device.id)}
              >
                {say(busy ? 'ejecting' : 'eject')}
              </Button>
            )}
          <UndoBrought
            device={device}
            end={end}
            label={second ? t('devices.both.undoBring') : say('undo')}
          />
          {end.done.length > 0 && (
            <Button
              variant="ghost"
              aria-expanded={details}
              onClick={() => setDetails((v) => !v)}
            >
              {say(details ? 'hide' : 'details')}
            </Button>
          )}
        </div>
      )}
      {details && (
        <Games
          label={t('devices.bring.list')}
          items={end.done}
          row={(g) => <span className="truncate">{g}</span>}
        />
      )}
    </>
  );
}

function CardEnd({
  view,
  device,
}: {
  view: DeviceCopyView;
  device: DeviceCard;
}): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const busy = useDeviceCopyStore((s) => s.busy);
  const ejected = useDeviceCopyStore((s) => s.ejected === view.id);
  const error = useDeviceCopyStore((s) => s.error);
  // Asked again, the answer would be the same.
  const stays = error?.code === 'device-disk-stays';
  const [details, setDetails] = useState(false);
  const names = useMyLibraryStore((s) => s.systemNames);
  const { end } = view;
  if (!end || end.task === 'bring') return null;
  const undoing = view.kind === 'undo';
  const out = end.task === 'copy' ? null : end.task;
  const say = (key: string, vars = {}) => t(`devices.copy.${key}`, vars);
  const count = (key: string, games: readonly string[]) =>
    counted(t, `devices.copy.${key}`, games.length, locale);
  const kind = end.paused?.kind;
  const there = device.state === 'connected';
  const job = {
    job: end.job,
    task: end.task,
    done: end.done.length,
    of: end.of,
    undoing,
    pictures: end.only_pictures,
    pictures_left: end.pictures_left,
    not_begun: 0,
  };
  const any = end.done.length + end.pictures > 0;
  // What changed, or is the only copy, would stay the same.
  const again =
    end.not_back.some(({ why }) =>
      why.kind === 'new-stays'
        ? why.why === 'waiting' || why.why === 'in-use'
        : why.kind !== 'nowhere',
    ) ||
    [...end.waiting, ...end.in_use, ...end.partly].length > 0 ||
    end.lists_kept.some((l) => l.why === 'unsaved-list');
  const back = () =>
    void store().go(device.id, 'back', end.job, { task: end.task });
  const step = ['anbernic-stock', 'knulli'].find(
    (p) => p === device.profile_id,
  );
  const listsFailed = out ? t('devices.out.listsKept') : say('lists.failed');
  const listsKept = out ? t('devices.out.listsKept') : say('lists.kept');
  let buttons: ReactNode;
  if (kind)
    buttons = (
      <>
        <JobButtons device={device} job={job} primary />
        <p className="device-note">{closeHint(t, end.task)}</p>
      </>
    );
  else
    buttons = (
      <div className="device-question__answers">
        {end.failed.length > 0 && (
          <Button
            variant="primary"
            disabled={busy || !there}
            onClick={() => void store().open(device.id)}
          >
            {say('retry')}
          </Button>
        )}
        {undoing && again && !ejected && (
          <Button variant="primary" disabled={busy || !there} onClick={back}>
            {say('undoAgain')}
          </Button>
        )}
        {!ejected && !stays && (
          <Button
            variant={
              end.failed.length > 0 || undoing || end.not_kept
                ? 'outline'
                : 'primary'
            }
            disabled={busy || !there}
            onClick={() => void store().eject(device.id)}
          >
            {say(busy ? 'ejecting' : 'eject')}
          </Button>
        )}
        {!undoing && !ejected && any && (
          <Button disabled={busy || !there} onClick={back}>
            {view.both ? t('devices.both.undoCopy') : say('undo')}
          </Button>
        )}
        {end.done.length > 0 && !undoing && (
          <Button
            variant="ghost"
            aria-expanded={details}
            onClick={() => setDetails((v) => !v)}
          >
            {say(details ? 'hide' : 'details')}
          </Button>
        )}
      </div>
    );
  return (
    <>
      {kind && kind !== 'stopped' && (
        <p className="m-0">
          {out && kind === 'full'
            ? t(`devices.out.${undoing ? 'nextFullUndo' : 'nextFull'}`)
            : say(`next.${kind}`)}
        </p>
      )}
      {end.not_kept && <NotKept games={end.not_kept_games} />}
      {out && <OutEnd view={view} task={out} />}
      {end.failed.length > 0 && (
        <Listed
          title={<strong>{say('failedTitle')}</strong>}
          label={say('failedTitle')}
          open
          items={end.failed}
          row={(f) => (
            <>
              <span className="truncate">{f.title}</span>
              <span className="copy-list__why">{say(`failed.${f.why}`)}</span>
            </>
          )}
        />
      )}
      {end.pictures_failed.length > 0 && (
        <Listed
          title={
            <strong>
              {say(`covers.failed${end.only_covers ? '' : 'Images'}`)}
            </strong>
          }
          label={say(`covers.failed${end.only_covers ? '' : 'Images'}`)}
          open
          items={end.pictures_failed}
          row={(f) => (
            <>
              <span className="truncate">{f.title}</span>
              <span className="copy-list__why">
                {say(
                  f.why === 'name-taken' ? 'covers.isTaken' : `failed.${f.why}`,
                )}
              </span>
            </>
          )}
        />
      )}
      {end.lists_failed.length > 0 && (
        <Listed
          title={<strong>{listsFailed}</strong>}
          label={listsFailed}
          open
          items={end.lists_failed}
          row={(f) => (
            <>
              <span className="truncate">{names[f.title] ?? f.title}</span>
              <span className="copy-list__why">
                {out && f.why === 'unsaved-list'
                  ? say('failed.unsaved-list')
                  : say(
                      ['bad-list', 'changed', 'unsaved-list'].includes(f.why)
                        ? `lists.${f.why}`
                        : `failed.${f.why}`,
                    )}
              </span>
            </>
          )}
        />
      )}
      {end.lists_kept.length > 0 && (
        <Listed
          title={<strong>{listsKept}</strong>}
          label={listsKept}
          open
          items={end.lists_kept}
          row={(f) => (
            <>
              <span className="truncate">{names[f.title] ?? f.title}</span>
              <span className="copy-list__why">
                {out && f.why === 'changed'
                  ? say('lists.changed')
                  : say(
                      KEPT[f.why] ? `lists.${KEPT[f.why]}` : `failed.${f.why}`,
                    )}
              </span>
            </>
          )}
        />
      )}
      <Titles
        title={count(undoing ? 'undoneGone' : 'gone', end.gone)}
        games={end.gone}
      />
      <Titles title={count('undoneChanged', end.changed)} games={end.changed} />
      <Titles
        title={count('undoneOnlyCopy', end.only_copy)}
        games={end.only_copy}
      />
      <Titles title={count('undoneWaiting', end.waiting)} games={end.waiting} />
      <Titles title={count('undoneInUse', end.in_use)} games={end.in_use} />
      <Titles title={count('undoneHalf', end.partly)} games={end.partly} />
      <Titles
        title={count('covers.kept', end.pictures_kept)}
        games={end.pictures_kept}
      />
      {ejected ? (
        <Alert variant="success">{say('ejected')}</Alert>
      ) : (
        step &&
        !undoing &&
        end.task !== 'remove' &&
        end.done.length > 0 && <p className="m-0">{say(`console.${step}`)}</p>
      )}
      {error && <CopyRefusal error={error} />}
      {buttons}
      {details && (
        <Games
          label={out ? t(`devices.out.list.${out}`) : say('copied')}
          items={end.done}
          row={(g) => <span className="truncate">{g}</span>}
        />
      )}
    </>
  );
}
