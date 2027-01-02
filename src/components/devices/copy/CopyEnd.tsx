import { useContext, useState, type JSX, type ReactNode } from 'react';

import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { errorKey, type BackendError } from '@/ipc/errors';
import type {
  CopyWhy,
  DeviceCard,
  DeviceCopyView,
  DeviceJob,
} from '@/ipc/types';
import { counted } from '@/lib/storage';
import { useDeviceCopyStore } from '@/stores/deviceCopyStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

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
  return (
    <div className="device-question__answers">
      {!job.undoing && job.of > 0 && (
        <Button
          size="sm"
          variant={primary ? 'primary' : 'outline'}
          disabled={!can}
          onClick={() => void store().go(device.id, 'on', job.job)}
        >
          {say('resume')}
        </Button>
      )}
      <Button
        size="sm"
        variant={primary && job.undoing ? 'primary' : 'outline'}
        disabled={!can}
        onClick={() => void store().go(device.id, 'back', job.job)}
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
  const job = device.job!;
  const left = job.pictures_left;
  return (
    <div className="device-question">
      <p>
        {job.of === 0
          ? t('devices.copy.waitingUnread')
          : left > 0
            ? counted(t, 'devices.copy.waitingLeft', left, locale)
            : t(
                `devices.copy.${job.undoing ? 'waitingUndo' : 'waiting'}${job.pictures ? 'Pictures' : ''}`,
                {
                  done: n(job.done),
                  of: n(job.of),
                },
              )}{' '}
        {device.path === null && t('devices.copy.next.card')}
      </p>
      <JobButtons device={device} job={job} />
      <p className="device-note">{t('devices.copy.closeHint')}</p>
    </div>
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
export function CopyEnd({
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
  if (!end) return null;
  const undoing = view.kind === 'undo';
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
  };
  const any = end.done.length + end.pictures > 0;
  // What changed, or is the only copy, would stay the same.
  const again =
    [...end.waiting, ...end.in_use, ...end.partly].length > 0 ||
    end.lists_kept.some((l) => l.why === 'unsaved-list');
  const step = ['anbernic-stock', 'knulli'].find(
    (p) => p === device.profile_id,
  );
  let buttons: ReactNode;
  if (kind)
    buttons = (
      <>
        <JobButtons device={device} job={job} primary />
        <p className="device-note">{say('closeHint')}</p>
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
          <Button
            variant="primary"
            disabled={busy || !there}
            onClick={() => void store().go(device.id, 'back', end.job)}
          >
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
          <Button
            disabled={busy || !there}
            onClick={() => void store().go(device.id, 'back', end.job)}
          >
            {say('undo')}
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
        <p className="m-0">{say(`next.${kind}`)}</p>
      )}
      {end.not_kept && <NotKept games={end.not_kept_games} />}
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
          title={<strong>{say('lists.failed')}</strong>}
          label={say('lists.failed')}
          open
          items={end.lists_failed}
          row={(f) => (
            <>
              <span className="truncate">{names[f.title] ?? f.title}</span>
              <span className="copy-list__why">
                {say(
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
          title={<strong>{say('lists.kept')}</strong>}
          label={say('lists.kept')}
          open
          items={end.lists_kept}
          row={(f) => (
            <>
              <span className="truncate">{names[f.title] ?? f.title}</span>
              <span className="copy-list__why">
                {say(KEPT[f.why] ? `lists.${KEPT[f.why]}` : `failed.${f.why}`)}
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
        end.done.length > 0 && <p className="m-0">{say(`console.${step}`)}</p>
      )}
      {error && <CopyRefusal error={error} />}
      {buttons}
      {details && (
        <Games
          label={say('copied')}
          items={end.done}
          row={(g) => <span className="truncate">{g}</span>}
        />
      )}
    </>
  );
}
