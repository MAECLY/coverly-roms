/**
 * What this computer keeps of the games that were removed from a device
 * (devices spec §11.6 and V33): to see it, to put it back and to delete it.
 * What has no other copy is only deleted if it is ticked apart.
 */
import {
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type JSX,
} from 'react';

import { CheckLine } from '@/components/devices/CheckLine';
import { Listed } from '@/components/devices/copy/Listed';
import { Alert } from '@/components/ui/alert';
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
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import type { KeptCard } from '@/ipc/types';
import { someNames } from '@/lib/devices';
import { formatDate, formatDecimalSize } from '@/lib/format';
import { counted } from '@/lib/storage';
import { useDeviceCopyStore } from '@/stores/deviceCopyStore';
import { useDevicesStore } from '@/stores/devicesStore';
import { useNavStore } from '@/stores/navStore';

import '@/components/devices/devices.css';

const sum = (of: readonly KeptCard[], what: 'bytes' | 'only_bytes') =>
  of.reduce((n, k) => n + k[what], 0);

export function KeptFiles(): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [kept, setKept] = useState<KeptCard[] | null>(null);
  const [error, setError] = useState<BackendError | null>(null);
  const [asking, setAsking] = useState<KeptCard[] | null>(null);
  const [emptied, setEmptied] = useState<number | null>(null);
  const box = useRef<HTMLElement>(null);
  const devices = useDevicesStore((s) => s.view?.devices);
  const running = useDeviceCopyStore(
    (s) => s.busy || (s.view !== null && s.view.state !== 'ended'),
  );
  const say = (key: string, vars = {}) => t(`devices.kept.${key}`, vars);
  const size = (n: number) => formatDecimalSize(n, locale);

  const load = useCallback(
    () =>
      getBackend()
        .then((b) => b.keptFiles())
        .then((got) => {
          setKept(got);
          setError(null);
        })
        .catch((e: unknown) => setError(toBackendError(e))),
    [],
  );
  // Also when a job that was going on ends.
  useEffect(() => {
    void load();
  }, [load, running]);
  useEffect(() => {
    void useDevicesStore.getState().load();
  }, []);

  const empty = async (also: boolean) => {
    const jobs = asking!.map((k) => k.job);
    setAsking(null);
    setEmptied(null);
    try {
      const gone = await (await getBackend()).emptyKeptFiles(jobs, also);
      setEmptied(gone.bytes);
      await load();
    } catch (e) {
      setError(toBackendError(e));
    }
  };

  /** By the device that they left. */
  const groups = new Map<string, KeptCard[]>();
  for (const k of kept ?? []) {
    const key = k.device ?? `|${k.nickname ?? ''}`;
    groups.set(key, [...(groups.get(key) ?? []), k]);
  }
  const may = (kept ?? []).filter((k) => !k.paused);
  return (
    <section
      ref={box}
      id="setting-safety-kept"
      tabIndex={-1}
      aria-labelledby="kept-title"
      data-setting-row=""
      className="kept"
    >
      <div>
        <h3 id="kept-title">{say('title')}</h3>
        <p className="device-note">{say('hint')}</p>
      </div>
      <p role="status" className="m-0 empty:hidden">
        {emptied !== null && say('emptied', { size: size(emptied) })}
      </p>
      {error && (
        <Alert variant="danger">
          {t(errorKey(error.code), { detail: error.detail ?? '' })}
        </Alert>
      )}
      {kept?.length === 0 && !error && <p className="m-0">{say('none')}</p>}
      {[...groups].map(([key, cards]) => {
        const device = devices?.find((d) => d.id === cards[0]!.device);
        const nickname = device?.nickname ?? cards[0]!.nickname;
        const name = nickname ?? say('noName');
        return (
          <div key={key} role="group" aria-label={name}>
            <h4>
              {cards[0]!.device === null && nickname !== null
                ? say('forgotten', { name })
                : name}
            </h4>
            {cards.map((k) => (
              <Kept
                key={k.job}
                card={k}
                name={name}
                there={device?.state === 'connected'}
                running={running}
                onEmpty={() => setAsking([k])}
              />
            ))}
          </div>
        );
      })}
      {kept !== null && kept.length > 0 && (
        <p className="kept__foot">
          <span>{say('total', { size: size(sum(kept, 'bytes')) })}</span>
          {kept.length > 1 && (
            <Button
              size="sm"
              disabled={running || may.length === 0}
              onClick={() => setAsking(may)}
            >
              {say('emptyAll')}
            </Button>
          )}
          {running && <span className="device-note">{say('running')}</span>}
        </p>
      )}
      {asking && (
        <AskEmpty
          cards={asking}
          onClose={() => setAsking(null)}
          onEmpty={(also) => void empty(also)}
          // What opened it may be gone.
          onCloseFocus={() => box.current?.focus()}
        />
      )}
    </section>
  );
}

const isoDate = (at: string, locale: string) =>
  formatDate(Date.parse(at) / 1000, locale);

/** What one job left here. */
function Kept({
  card: k,
  name,
  there,
  running,
  onEmpty,
}: {
  card: KeptCard;
  name: string;
  /** Its card is connected. */
  there: boolean;
  running: boolean;
  onEmpty(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const say = (key: string, vars = {}) => t(`devices.kept.${key}`, vars);
  const count = (key: string, n: number, vars = {}) =>
    counted(t, `devices.kept.${key}`, n, locale, vars);
  const size = (n: number) => formatDecimalSize(n, locale);
  const date = k.created_at ? isoDate(k.created_at, locale) : say('onUnknown');
  const only = k.games.filter((g) => g.only_copy).length;
  const what =
    k.games.length > 0
      ? count('games', k.games.length, { size: size(k.bytes) })
      : count('filesOnly', k.unnamed, { size: size(k.bytes) });
  const notes = [
    only > 0 && count('only', only),
    k.undone && say('undone', { name }),
    k.paused && say('paused', { name }),
    k.lost > 0 && count('lost', k.lost),
    k.unnamed > 0 && k.games.length > 0 && count('unnamed', k.unnamed),
    !k.undone &&
      !k.paused &&
      !there &&
      (k.device !== null
        ? say('connect', { name })
        : k.nickname !== null && say('add', { name })),
  ].filter((n) => typeof n === 'string');
  return (
    <div className="kept__job">
      <Listed
        title={
          <>
            {what}{' '}
            <span className="copy-list__why">
              {k.created_at ? say('on', { date }) : date}
            </span>
          </>
        }
        label={`${what}, ${date}`}
        items={k.games}
        row={(g) => (
          <>
            <span className="truncate">
              {g.title}
              {g.only_copy && (
                <Badge variant="tag" className="ml-2">
                  {say('isOnly')}
                </Badge>
              )}
            </span>
            <span className="copy-list__size">{size(g.bytes)}</span>
          </>
        )}
      />
      {notes.length > 0 && <p className="device-note">{notes.join(' ')}</p>}
      {!k.paused && (
        <div className="flex flex-wrap gap-2">
          {!k.undone && k.device !== null && (
            <Button
              size="sm"
              disabled={!there || running}
              aria-label={say('backOf', { name, date })}
              onClick={() => {
                useNavStore.getState().openDevice(k.device!);
                void useDeviceCopyStore
                  .getState()
                  .go(k.device!, 'back', k.job, { task: 'remove' });
              }}
            >
              {say('back')}
            </Button>
          )}
          <Button
            size="sm"
            variant="ghost"
            disabled={running}
            aria-label={say('emptyOf', { name, date })}
            onClick={onEmpty}
          >
            {say('empty')}
          </Button>
        </div>
      )}
    </div>
  );
}

function AskEmpty({
  cards,
  onClose,
  onEmpty,
  onCloseFocus,
}: {
  cards: readonly KeptCard[];
  onClose(): void;
  onEmpty(alsoOnlyCopies: boolean): void;
  onCloseFocus(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [also, setAlso] = useState(false);
  const say = (key: string, vars = {}) => t(`devices.kept.ask.${key}`, vars);
  const count = (key: string, n: number, vars = {}) =>
    counted(t, `devices.kept.ask.${key}`, n, locale, vars);
  const size = (n: number) => formatDecimalSize(n, locale);
  const games = cards.flatMap((k) => k.games);
  const only = games.filter((g) => g.only_copy);
  const onlyBytes = sum(cards, 'only_bytes');
  const bytes = sum(cards, 'bytes') - onlyBytes;
  const others = games.length - only.length;
  return (
    <AlertDialog open onOpenChange={(open) => !open && onClose()}>
      <AlertDialogContent
        onCloseAutoFocus={(e) => {
          e.preventDefault();
          onCloseFocus();
        }}
      >
        <AlertDialogHeader>
          <AlertDialogTitle>{say('title')}</AlertDialogTitle>
          <AlertDialogDescription>
            {bytes === 0
              ? say('bodyNone')
              : others > 0
                ? count('body', others, { size: size(bytes) })
                : say('bodyFiles', { size: size(bytes) })}
          </AlertDialogDescription>
        </AlertDialogHeader>
        {onlyBytes > 0 && (
          <CheckLine
            label={
              only.length > 0
                ? count('also', only.length, { size: size(onlyBytes) })
                : say('alsoFiles', { size: size(onlyBytes) })
            }
            hint={
              only.length > 0
                ? say('alsoHint', {
                    names: someNames(
                      t,
                      only.map((g) => g.title),
                      locale,
                    ),
                  })
                : say('alsoHintFiles')
            }
            checked={also}
            onChange={setAlso}
          />
        )}
        <AlertDialogFooter>
          <AlertDialogCancel>{say('cancel')}</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            disabled={bytes === 0 && !also}
            onClick={() => onEmpty(also)}
          >
            {say('confirm')}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
