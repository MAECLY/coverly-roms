import {
  useCallback,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  type JSX,
  type ReactNode,
} from 'react';

import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { NativeSelect } from '@/components/ui/select';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend, type Backend } from '@/ipc/backend';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import type { DeviceChoiceItem, DeviceTake, GameOnDevice } from '@/ipc/types';
import { ASKED_PARTS, type AskedPart } from '@/lib/choicePanel';
import { collectionName, itemName, partText } from '@/lib/deviceChoice';
import { formatDecimalSize } from '@/lib/format';

import { useMyLibraryStore } from '@/stores/myLibraryStore';
import { useOnDevicesStore } from '@/stores/onDevicesStore';

import '@/components/devices/devices.css';

type Act = (what: (b: Backend) => Promise<unknown>) => void;

/**
 * A game's devices (devices spec §11.5), one block each: whether it goes
 * and why, and what goes with it. It is stored at once, and nothing is
 * copied. Without devices nothing is drawn.
 */
export function DevicesBlock({
  gameId,
  others = [],
}: {
  gameId: string;
  /** The other revisions of the game. */
  others?: readonly string[];
}): JSX.Element | null {
  const t = useT();
  const [all, setAll] = useState<GameOnDevice[]>([]);
  const [error, setError] = useState<BackendError | null>(null);
  const seq = useRef(0);

  const load = useCallback(async () => {
    const mine = (seq.current += 1);
    try {
      const now = await (await getBackend()).gameOnDevices(gameId);
      if (mine === seq.current) setAll(now);
    } catch (e) {
      if (mine === seq.current) setError(toBackendError(e));
    }
  }, [gameId]);
  useEffect(() => {
    const counter = seq;
    // eslint-disable-next-line react-hooks/set-state-in-effect -- it asks the backend, and answers later
    void load();
    return () => {
      counter.current += 1;
    };
  }, [load]);

  const act: Act = (what) => {
    setError(null);
    void (async () => {
      try {
        await what(await getBackend());
      } catch (e) {
        setError(toBackendError(e));
      }
      await load();
    })();
  };

  if (all.length === 0) return null;
  return (
    <>
      <OnLine gameId={gameId} others={others} />
      {error && (
        <Alert variant="danger">
          {t(errorKey(error.code), { detail: error.detail ?? '' })}
        </Alert>
      )}
      {all.map((on) => (
        <OnDevice key={on.device_id} gameId={gameId} on={on} act={act} />
      ))}
    </>
  );
}

/** «Está en Mi Anbernic y Mi Ayaneo», as they were last read; and where
 * there is only another revision. */
function OnLine({
  gameId,
  others,
}: {
  gameId: string;
  others: readonly string[];
}): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const devices = useOnDevicesStore((s) => s.devices);
  const on = devices.filter((d) => d.on.has(gameId));
  const other = devices.filter(
    (d) => !d.on.has(gameId) && others.some((id) => d.on.has(id)),
  );
  const list = new Intl.ListFormat(locale, { type: 'conjunction' });
  const line = (key: string, of: typeof devices) =>
    of.length > 0 && (
      <p className="m-0 mt-5 text-ui font-medium text-cr-text [&+p]:mt-1">
        {t(key, { names: list.format(of.map((d) => d.nickname)) })}
      </p>
    );
  return (
    <>
      {line('devices.sheet.isOn', on)}
      {line('devices.sheet.otherIsOn', other)}
    </>
  );
}

function OnDevice({
  gameId,
  on,
  act,
}: {
  gameId: string;
  on: GameOnDevice;
  act: Act;
}): JSX.Element {
  const t = useT();
  const id = useId();
  const title = useRef<HTMLHeadingElement>(null);
  const locale = useContext(LocaleContext);
  const { device_id, nickname: name, goes } = on;
  const system = useSystemName(on.system_id);
  const say = (key: string, vars = {}) =>
    t(`devices.sheet.${key}`, { name, system, ...vars });
  const wanted =
    goes === 'picked' || goes === 'collection' || goes === 'everything';
  const held = on.will === 'held';
  // What the device does not take would not be added.
  const lacks = on.items.some((i) => i.part !== 'mods' && goesNow(i) && i.take);
  // One that stays as it was gets only the mods that were ticked.
  const going = (i: DeviceChoiceItem) =>
    goesNow(i) && i.take && (goes !== 'as-is' || i.part === 'mods');
  // Only what will really be copied.
  const adds =
    on.will === 'copy' || on.will === 'complete'
      ? on.items.filter(going).reduce((n, i) => n + i.bytes, 0)
      : 0;
  /** The buttons change when it is stored: the keys stay here. */
  const stay = () => title.current?.focus({ preventScroll: true });
  const pick = (take: boolean) => {
    stay();
    act((b) => b.pickDeviceGames(device_id, { games: [gameId], take }));
  };

  const button =
    goes === null || goes === 'with-its-game' ? null : held ? (
      <span className="flex flex-wrap gap-2">
        <Button size="sm" onClick={() => pick(true)}>
          {t('devices.choice.again')}
        </Button>
        <Button size="sm" onClick={() => pick(false)}>
          {t('devices.choice.stopHeld')}
        </Button>
      </span>
    ) : wanted ? (
      <Button size="sm" onClick={() => pick(false)}>
        {t('devices.choice.stopOne')}
      </Button>
    ) : goes === 'as-is' ? (
      lacks && (
        <Button size="sm" onClick={() => pick(true)}>
          {say('addLacking')}
        </Button>
      )
    ) : (
      <Button size="sm" onClick={() => pick(true)}>
        {say('takeIt')}
      </Button>
    );

  return (
    <section aria-labelledby={id} className="on-device">
      <h3 id={id} ref={title} tabIndex={-1} className="game-sheet__h">
        {say('title')}
      </h3>
      <p className="on-device__line">
        <span className="on-device__what">
          {goes === null
            ? say('goes.off')
            : held
              ? say('will.held')
              : on.by && goes === 'collection'
                ? say('goes.collection', {
                    collection: collectionName(t, on.by),
                  })
                : say(`goes.${on.unsure ? 'unsure' : goes}`)}{' '}
          {(wanted || on.will === 'complete') && !held && <Will on={on} />}
        </span>
        {button}
      </p>
      {on.instead !== null && (
        <p className="device-note">
          {t(
            on.held_since === null
              ? 'devices.choice.detail.instead'
              : wanted
                ? 'devices.sheet.heldOther'
                : 'devices.choice.detail.heldOther',
            { name, title: on.instead },
          )}
        </p>
      )}
      {wanted && !on.alone && (
        <div className="on-device__parts">
          {ASKED_PARTS.map((part) => (
            <Part key={part} part={part} gameId={gameId} on={on} act={act} />
          ))}
        </div>
      )}
      {(wanted || goes === 'as-is') && !on.alone && (
        <Mods gameId={gameId} on={on} act={act} />
      )}
      {on.gone.map((rel) => (
        <p key={rel} className="device-note">
          {say('gone', {
            item: rel
              .split('/')
              .at(-1)!
              .replace(/\.[a-z0-9]{2,4}$/i, ''),
          })}
        </p>
      ))}
      {adds > 0 && (
        <p className="device-note">
          {say('adds', { size: formatDecimalSize(adds, locale) })}
        </p>
      )}
      {on.own && (
        <Button
          variant="link"
          size="sm"
          onClick={() => {
            stay();
            act((b) => b.forgetDeviceAnswers(device_id, gameId));
          }}
        >
          {t('devices.goes.asDevice', { name: on.system_says ? system : name })}
        </Button>
      )}
    </section>
  );
}

const useSystemName = (id: string) =>
  useMyLibraryStore((s) => s.systemNames[id] ?? id);

const goesNow = (i: DeviceChoiceItem) =>
  i.fit.kind === 'goes' && i.on_device === false;

function Will({ on }: { on: GameOnDevice }): JSX.Element {
  const t = useT();
  return (
    <span className="on-device__will">
      {t(`devices.sheet.will.${on.will}`)}
    </span>
  );
}

/** The mods of the game, that go only one by one. */
function Mods({
  gameId,
  on,
  act,
}: {
  gameId: string;
  on: GameOnDevice;
  act: Act;
}): JSX.Element | null {
  const t = useT();
  const id = useId();
  const mods = on.items.filter((i) => i.part === 'mods');
  if (mods.length === 0 && !on.mods_away) return null;
  return (
    <div role="group" aria-labelledby={id} className="on-device__mods">
      <h4 id={id}>{t('devices.sheet.mods')}</h4>
      {on.mods_away && (
        <p className="device-note">{t('devices.sheet.modsAway')}</p>
      )}
      {mods.some(goesNow) && (
        <p className="device-note">
          {t('devices.sheet.modsNote', { name: on.nickname })}
        </p>
      )}
      <Items items={mods} gameId={gameId} on={on} act={act} />
    </div>
  );
}

/** One part of the game, with its files under it. */
function Part({
  part,
  gameId,
  on,
  act,
}: {
  part: AskedPart;
  gameId: string;
  on: GameOnDevice;
  act: Act;
}): JSX.Element | null {
  const t = useT();
  const { device_id: device, nickname: name } = on;
  const system = useSystemName(on.system_id);
  const say = (key: string, vars = {}) =>
    t(`devices.sheet.${key}`, { name, system, ...vars });
  const says = on.parts.find(([p]) => p === part)?.[1];
  const mine = on.items.filter((i) => i.part === part);
  if (!says) return null;
  const title =
    part === 'art' ? t('devices.panel.item.art') : partText(t, part);
  const line = (what: ReactNode, control: ReactNode = null) => (
    <div className="on-device__part">
      <span>{title}</span>
      <span className="on-device__says">{what}</span>
      {control}
    </div>
  );

  // Covers go only with a game that is copied.
  if (part === 'art') {
    if (on.there) return null;
    if (on.art_place !== 'card')
      return line(
        t(
          `devices.choice.covers.${on.art_place === 'internal' ? 'internal' : 'unknown'}`,
        ),
      );
  } else if (mine.length === 0) return null;

  const may = mine.filter(goesNow);
  const apart =
    says.from === 'game' ||
    may.some(
      (i) =>
        i.take !==
        (says.take === 'all' || (says.take === 'latest' && i.newest)),
    );
  const from = say(
    `from.${apart ? 'game' : says.from === 'system' ? 'system' : 'device'}`,
  );
  const count = say('count', {
    chosen: may.filter((i) => i.take).length,
    total: may.length,
    from,
  });
  const options: DeviceTake[] =
    part === 'updates' ? ['latest', 'all', 'no'] : ['all', 'no'];
  const which = (
    <NativeSelect
      size="sm"
      className="w-[7.5rem]"
      aria-label={say('partOn', { part: title })}
      value={says.take}
      onChange={(e) => {
        const take = e.target.value as DeviceTake;
        act((b) => b.setDeviceRule(device, gameId, part, take));
      }}
    >
      {options.map((take) => (
        <option key={take} value={take}>
          {say(`take.${take === 'all' ? `all-${part}` : take}`)}
        </option>
      ))}
    </NativeSelect>
  );
  return (
    <>
      {may.length > 0 || part === 'art'
        ? line(part === 'art' ? from : count, which)
        : line('')}
      <Items items={mine} gameId={gameId} on={on} act={act} />
    </>
  );
}

/** Each file, with its tick or with why it has none. */
function Items({
  items,
  gameId,
  on,
  act,
}: {
  items: readonly DeviceChoiceItem[];
  gameId: string;
  on: GameOnDevice;
  act: Act;
}): JSX.Element {
  const t = useT();
  const say = (key: string, vars = {}) =>
    t(`devices.sheet.${key}`, { name: on.nickname, ...vars });
  // The mods have their own title, and their names say what they are.
  const name = (i: DeviceChoiceItem) =>
    i.part === 'mods' ? i.rel.split('/').at(-1)! : itemName(t, i);
  return (
    <>
      {items.map((i) =>
        goesNow(i) ? (
          <label key={i.rel} className="on-device__item">
            <Checkbox
              aria-label={itemName(t, i)}
              checked={i.take}
              onCheckedChange={(v) =>
                act((b) =>
                  b.setDeviceItem(on.device_id, gameId, i.rel, v === true),
                )
              }
            />
            <span>{name(i)}</span>
          </label>
        ) : (
          <p key={i.rel} className="on-device__item">
            <span aria-hidden>–</span>
            <span>
              {i.fit.kind === 'goes'
                ? say(i.on_device ? 'has' : 'maybeHas', {
                    item: name(i),
                  })
                : say('stays', {
                    item: name(i),
                    why: t(`devices.choice.stays.${i.fit.kind}`),
                  })}
            </span>
          </p>
        ),
      )}
    </>
  );
}
