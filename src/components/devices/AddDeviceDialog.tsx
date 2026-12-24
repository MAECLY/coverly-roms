import {
  useContext,
  useEffect,
  useState,
  type JSX,
  type ReactNode,
} from 'react';

import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Spinner } from '@/components/ui/spinner';
import { useReturnFocus } from '@/components/ui/useReturnFocus';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import type { DevicePlace, DeviceProbe, DeviceSystem } from '@/ipc/types';
import {
  gamesText,
  HANDHELD,
  inside,
  profileName,
  proposedName,
  romsOf,
} from '@/lib/devices';
import { counted } from '@/lib/storage';
import { answerQuestion } from '@/stores/answerQuestion';
import { useDevicesStore } from '@/stores/devicesStore';

import { CheckLine } from './CheckLine';
import { FolderField, NameFields, UsesField } from './DeviceForm';
import { UnknownFolders } from './UnknownFolders';

/** What the user chose about the folder; another folder starts again. */
interface Choice {
  /** Undefined: what was recognised; null: asked and not answered. */
  profile?: string | null;
  roms: DevicePlace | null;
  systems: DeviceSystem[];
  /** «Es una copia», «Es otra» and «Es otra carpeta». */
  copy: boolean;
  otherCard: boolean;
  otherFolder: boolean;
}
const NOTHING: Choice = {
  roms: null,
  systems: [],
  copy: false,
  otherCard: false,
  otherFolder: false,
};

/**
 * «Añadir dispositivo» (devices spec §11.2): one window with everything
 * that was recognised, to look at and correct. On the card only Coverly's
 * own file is written, and only with its tick.
 */
export function AddDeviceDialog({
  path: initial,
  onClose,
  onOpen,
}: {
  /** The card; null: the first that is connected, or none yet. */
  path: string | null;
  onClose(): void;
  /** One that was just added, or already was. */
  onOpen(id: string): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const onCloseAutoFocus = useReturnFocus();
  const view = useDevicesStore((s) => s.view);
  const refused = useDevicesStore((s) => s.error);
  const store = useDevicesStore.getState;
  const [path, setPath] = useState(
    () => initial ?? view?.volumes.find((v) => !v.boot)?.path ?? null,
  );
  /** Null until the user writes one. */
  const [name, setName] = useState<string | null>(null);
  const [icon, setIcon] = useState(HANDHELD);
  const [choice, setChoice] = useState<Choice>(NOTHING);
  const [outside, setOutside] = useState(false);
  /** The tick of the card's own file. */
  const [keep, setKeep] = useState(true);
  const [sending, setSending] = useState(false);
  const [answer, setAnswer] = useState<{
    key: string;
    path: string;
    probe: DeviceProbe | null;
    error: BackendError | null;
  } | null>(null);

  const { roms, systems } = choice;
  const asked = choice.profile ?? null;
  const key = JSON.stringify([path, asked, roms, systems]);
  useEffect(() => {
    if (path === null) return;
    let live = true;
    const say = (probe: DeviceProbe | null, error: BackendError | null) =>
      live && setAnswer({ key, path, probe, error });
    void (async () => {
      try {
        const b = await getBackend();
        say(
          await b.probeDevice(path, {
            profileId: asked,
            places: roms ? [roms] : [],
            systems,
          }),
          null,
        );
      } catch (e) {
        say(null, toBackendError(e));
      }
    })();
    return () => {
      live = false;
    };
    // `key` is all of them.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  useEffect(() => () => store().clearError(), [store]);

  // The last answer stays while the next one comes, if it is of this card.
  const shown = answer?.path === path ? answer : null;
  const probe = shown?.probe ?? null;
  const looking = path !== null && answer?.key !== key;
  const guessed = probe?.profile_ids ?? [];
  const profile =
    choice.profile !== undefined
      ? choice.profile
      : guessed.length === 1
        ? guessed[0]!
        : null;
  const nickname =
    name ?? proposedName(t, profile, profile ? (probe?.same_profile ?? 0) : 0);
  const same = view?.devices.find((d) => d.id === probe?.same_as);
  const list = (names: string[]) =>
    new Intl.ListFormat(locale, { type: 'disjunction' }).format(names);
  const patch = (p: Partial<Choice>) => setChoice((c) => ({ ...c, ...p }));

  async function pick(from: 'card' | 'games') {
    let picked: string | null;
    try {
      picked = await (await getBackend()).pickFolder();
    } catch {
      return;
    }
    if (picked === null) return;
    if (from === 'card') {
      setOutside(false);
      setChoice(NOTHING);
      setPath(picked);
      return;
    }
    const rel = inside(path!, picked);
    setOutside(rel === null);
    if (rel !== null)
      patch({ roms: { role: 'roms', emulator: '', rel_path: rel } });
  }

  async function itIsThat() {
    if (!same) return;
    if (same.question) await answerQuestion(same.question, same.id);
    onOpen(same.id);
  }

  async function add() {
    if (!probe || !profile || path === null) return;
    setSending(true);
    const before = new Set(store().view?.devices.map((d) => d.id));
    const ok = await store().add({
      path,
      nickname: nickname.trim(),
      icon,
      profile_id: profile,
      places: probe.places,
      systems,
      is_copy: choice.copy,
      other_folder: choice.otherFolder,
      other_card: choice.otherCard,
      card_file: keep && barred === null,
    });
    if (!ok) {
      setSending(false);
      return;
    }
    const added = store().view?.devices.find((d) => !before.has(d.id));
    if (added) onOpen(added.id);
    else onClose();
  }

  /** What has to be answered, or why it cannot be added. */
  let stop: ReactNode = null;
  if (probe?.refused === 'library') stop = <p>{t('devices.form.library')}</p>;
  else if (probe?.refused === 'added')
    stop = (
      <Ask text={t('devices.form.added', { name: same?.nickname ?? '' })}>
        {same && (
          <Button size="sm" onClick={() => onOpen(same.id)}>
            {t('devices.form.openIt')}
          </Button>
        )}
      </Ask>
    );
  else if (probe?.refused === 'same-id' && !choice.copy)
    stop = (
      <Ask
        text={t('devices.form.copyQuestion', { name: same?.nickname ?? '' })}
      >
        <Button size="sm" onClick={() => void itIsThat()}>
          {t('devices.form.isSame')}
        </Button>
        <Button size="sm" onClick={() => patch({ copy: true })}>
          {t('devices.form.isCopy')}
        </Button>
      </Ask>
    );
  else if (probe?.refused && probe.refused !== 'same-id')
    stop = (
      <p>
        {t('devices.form.refused')} {t(`devices.form.why.${probe.refused}`)}
      </p>
    );
  else if (probe?.boot) stop = <p>{t('devices.form.boot')}</p>;
  else if (probe?.looks_like_library && !choice.otherFolder)
    stop = (
      <Ask text={t('devices.form.looksLibrary')}>
        <Button size="sm" onClick={() => patch({ otherFolder: true })}>
          {t('devices.form.otherFolder')}
        </Button>
      </Ask>
    );
  else if (probe?.same_as && !choice.copy && !choice.otherCard)
    stop = (
      <Ask text={t('devices.form.sameGames', { name: same?.nickname ?? '' })}>
        <Button size="sm" onClick={() => patch({ otherCard: true })}>
          {t('devices.form.isOther')}
        </Button>
        <Button size="sm" onClick={() => void itIsThat()}>
          {t('devices.form.isOf', { name: same?.nickname ?? '' })}
        </Button>
      </Ask>
    );
  const final =
    probe !== null &&
    (probe.boot || (probe.refused !== null && probe.refused !== 'same-id'));
  const error = refused ?? shown?.error ?? null;
  /** Why it cannot have a file of ours. */
  const barred = !probe
    ? null
    : probe.card_file === 'newer' || probe.card_file === 'foreign'
      ? probe.card_file
      : probe.read_only
        ? 'locked'
        : null;
  const saves = probe?.places.filter((p) => p.role === 'saves') ?? [];
  const romsPath = probe ? romsOf(probe.places)?.rel_path : undefined;
  const untried =
    profile !== null &&
    probe?.choices.some((c) => c.id === profile && c.tried === null);
  const folders = [
    ...new Set([
      ...(probe?.unknown_folders ?? []),
      ...systems.flatMap((s) => s.folder ?? []),
    ]),
  ].sort((a, b) => a.localeCompare(b, locale));

  return (
    <Dialog open onOpenChange={(open) => !open && !sending && onClose()}>
      <DialogContent
        size="lg"
        onCloseAutoFocus={onCloseAutoFocus}
        aria-describedby={undefined}
      >
        <DialogHeader>
          <DialogTitle className="pr-8">{t('devices.form.title')}</DialogTitle>
        </DialogHeader>
        <DialogBody className="device-form">
          <FolderField
            label={t('devices.form.where')}
            path={path ?? t('devices.form.noFolder')}
            change={t(
              path === null ? 'devices.form.pick' : 'devices.form.change',
            )}
            changeLabel={t(
              path === null
                ? 'devices.form.pickWhere'
                : 'devices.form.changeWhere',
            )}
            onChange={() => void pick('card')}
          />
          {stop && (
            <div role="status" className="device-question">
              {stop}
            </div>
          )}
          {probe && !final && (
            <>
              <NameFields
                name={nickname}
                icon={icon}
                onName={setName}
                onIcon={setIcon}
              />
              <UsesField
                key={path}
                value={profile}
                android={probe.android}
                onChange={(p) => patch({ profile: p })}
              >
                {choice.profile === undefined &&
                  (guessed.length === 0 ? (
                    <span>{t('devices.form.unknownProfile')}</span>
                  ) : (
                    <>
                      {guessed.length > 1 && (
                        <span>
                          {t('devices.form.several', {
                            names: list(guessed.map((p) => profileName(t, p))),
                          })}
                        </span>
                      )}
                      {probe.because.map((why) => (
                        <span key={why}>{t(`devices.because.${why}`)}</span>
                      ))}
                    </>
                  ))}
                {untried && (
                  <span>
                    {t('devices.form.untried', {
                      profile: profileName(t, profile),
                    })}
                  </span>
                )}
              </UsesField>
              {profile !== null && probe.same_profile > 0 && (
                <p className="device-note">{t('devices.form.separate')}</p>
              )}
              <FolderField
                label={t('devices.form.roms')}
                path={romsPath || t('devices.form.root')}
                change={t('devices.form.change')}
                changeLabel={t('devices.form.changeRoms')}
                onChange={() => void pick('games')}
                error={outside ? t('devices.form.outside') : null}
              />
              {saves.map((p) => (
                <FolderField
                  key={`${p.emulator}/${p.rel_path}`}
                  label={t('devices.form.saves')}
                  path={p.rel_path}
                  note={t('devices.form.savesHint')}
                />
              ))}
              <UnknownFolders
                folders={folders}
                value={systems}
                onChange={(next) => patch({ systems: next })}
              />
              <CheckLine
                label={t('devices.cardFile.keep')}
                hint={t(
                  barred !== null
                    ? `devices.cardFile.${barred}`
                    : !keep
                      ? 'devices.form.nothingWritten'
                      : probe.card_file === 'ok' && !choice.copy
                        ? 'devices.cardFile.there'
                        : 'devices.cardFile.keepHint',
                )}
                checked={keep && barred === null}
                disabled={barred !== null}
                onChange={setKeep}
              />
            </>
          )}
          {path !== null && !final && !shown?.error && (
            <p role="status" className="m-0 flex min-h-5 items-center gap-2.5">
              {looking ? (
                <>
                  <Spinner size="sm" decorative />
                  {t('devices.form.looking')}
                </>
              ) : (
                probe && found()
              )}
            </p>
          )}
          {error && (
            <Alert variant="danger">
              {t(errorKey(error.code), { detail: error.detail ?? '' })}
            </Alert>
          )}
        </DialogBody>
        <DialogFooter>
          <Button disabled={sending} onClick={onClose}>
            {t('devices.form.cancel')}
          </Button>
          {!final && (
            <Button
              variant="primary"
              loading={sending}
              disabled={
                sending ||
                looking ||
                !probe ||
                stop !== null ||
                profile === null ||
                nickname.trim() === ''
              }
              onClick={() => void add()}
            >
              {t('devices.form.submit')}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );

  function found(): string {
    const left = probe!.unknown_folders.length;
    if (probe!.games === 0 && left === 0) return t('devices.form.noGames');
    return t(left > 0 ? 'devices.form.foundLeft' : 'devices.form.found', {
      games: gamesText(t, probe!.games, locale),
      systems: counted(t, 'devices.form.systems', probe!.systems, locale),
      folders: counted(t, 'devices.form.folders', left, locale),
    });
  }
}

/** A sentence and the buttons that answer it. */
function Ask({ text, children }: { text: string; children: ReactNode }) {
  return (
    <>
      <p>{text}</p>
      <div className="device-question__answers">{children}</div>
    </>
  );
}
