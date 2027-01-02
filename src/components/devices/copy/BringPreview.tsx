/**
 * What bringing games of a device to the library would do (devices spec §9):
 * what comes and where, what stays on the device and why. Nothing is written
 * until the button of the foot.
 */
import { useContext, useEffect, useRef, type JSX } from 'react';

import { CheckLine } from '@/components/devices/CheckLine';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type {
  BringGame,
  BringList,
  BringPlace,
  DeviceCard,
  NotBroughtGame,
} from '@/ipc/types';
import { isShort } from '@/lib/deviceCopy';
import { formatDecimalSize } from '@/lib/format';
import { counted } from '@/lib/storage';
import { useDeviceCopyStore, type OutList } from '@/stores/deviceCopyStore';
import { useDevicesStore } from '@/stores/devicesStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { Games, Listed } from './Listed';

type BringOut = Extract<OutList, { task: 'bring' }>;

function useSay() {
  const t = useT();
  const locale = useContext(LocaleContext);
  return {
    t,
    say: (key: string, vars = {}) => t(`devices.bring.${key}`, vars),
    count: (key: string, n: number, vars = {}) =>
      counted(t, `devices.bring.${key}`, n, locale, vars),
    size: (n: number) => formatDecimalSize(n, locale),
  };
}

export function BringPreview({
  out,
  device,
}: {
  out: BringOut;
  device: DeviceCard;
}): JSX.Element {
  const { say, count, size } = useSay();
  const { plan } = out.view;
  const { games, left, bytes } = plan;
  // These two are for the user to say, and stay where they are when said.
  const cut = [
    ...games.filter((g) => g.incomplete),
    ...left.filter((l) => l.why.kind === 'incomplete'),
  ];
  const taken = [
    ...games.filter((g) => g.other_name),
    ...left.filter((l) => l.why.kind === 'name-taken'),
  ];
  const others = left.filter(
    (l) => l.why.kind !== 'incomplete' && l.why.kind !== 'name-taken',
  );
  return (
    <>
      <div className="copy-panel__sum">
        <p>
          {games.length === 0
            ? say('sumNone')
            : count('sum', games.length, { size: size(bytes) })}
        </p>
        {games.length > 0 && <p>{say('safe', { name: device.nickname })}</p>}
      </div>
      <BringPlaces places={plan.places} />
      <BringGames games={games} />
      <ToSay
        how="also_incomplete"
        title={say('cut.title')}
        hint={say('cut.hint', { name: device.nickname })}
        out={out}
        games={cut}
      />
      <ToSay
        how="other_name"
        title={say('taken.title')}
        hint={say('taken.hint')}
        out={out}
        games={taken}
      />
      <BringNot left={others} device={device} />
      <BringStays plan={plan} name={device.nickname} />
    </>
  );
}

/** A game may be read whole from here: the list is another one after it. */
function useLookAgain(id: string) {
  const reading = useDevicesStore((s) => s.reading[id] !== undefined);
  const was = useRef(false);
  useEffect(() => {
    if (was.current && !reading) void useDeviceCopyStore.getState().lookAgain();
    was.current = reading;
  }, [reading]);
}

/** The disks that they go to, and whether they fit. */
export function BringPlaces({
  places,
}: {
  places: readonly BringPlace[];
}): JSX.Element | null {
  const { say, size } = useSay();
  if (places.length === 0) return null;
  return (
    <div className="copy-panel__sum">
      {places.map((p) => {
        const { label, needed, free } = p;
        return isShort(p) ? (
          <p key={p.root_id} role="alert" className="text-cr-danger">
            {say('short', { label, needs: size(needed), free: size(free!) })}
          </p>
        ) : (
          <p key={p.root_id} title={p.path}>
            {free === null
              ? say('placeUnknown', { label })
              : say('place', { label, size: size(free - needed) })}
          </p>
        );
      })}
    </div>
  );
}

interface Group {
  system: string;
  games: BringGame[];
  bytes: number;
}

/** What comes, by system: the ones that take the most go first. */
function groupsOf(games: readonly BringGame[]): Group[] {
  const of = new Map<string, Group>();
  for (const g of games) {
    const group = of.get(g.system) ?? { system: g.system, games: [], bytes: 0 };
    of.set(g.system, group);
    group.games.push(g);
    group.bytes += g.bytes;
  }
  return [...of.values()].sort((a, b) => b.bytes - a.bytes);
}

const nameOf = (path: string) => path.split('/').at(-1)!;
const folderOf = (path: string) => path.split('/').slice(0, -1).join('/');

export function BringGames({
  games,
}: {
  games: readonly BringGame[];
}): JSX.Element | null {
  const { t, say, size } = useSay();
  const locale = useContext(LocaleContext);
  const names = useMyLibraryStore((s) => s.systemNames);
  const added = useDeviceCopyStore((s) => s.changed?.added);
  if (games.length === 0) return null;
  return (
    <div>
      {groupsOf(games).map((g) => {
        const title = counted(t, 'devices.copy.group', g.games.length, locale, {
          system: names[g.system] ?? g.system,
        });
        const folders = new Set(g.games.map((b) => folderOf(b.to)));
        const folder = folders.size === 1 ? [...folders][0] : '';
        return (
          <Listed
            key={g.system}
            title={
              <>
                <strong>{title}</strong>{' '}
                {folder && (
                  <span className="copy-list__why">
                    {t('devices.copy.to', { folder })}
                  </span>
                )}
              </>
            }
            aside={<span className="copy-list__size">{size(g.bytes)}</span>}
            label={title}
            items={g.games}
            row={(b) => (
              <>
                <span className="truncate" title={b.to}>
                  {b.title}
                  {added?.has(b.id) && (
                    <Badge variant="tag" className="ml-2">
                      {t('devices.copy.new')}
                    </Badge>
                  )}
                  {(b.other_name || b.is_parts) && (
                    <span className="copy-list__why ml-2">
                      {b.other_name
                        ? say('named', { name: nameOf(b.to) })
                        : say('parts')}
                    </span>
                  )}
                </span>
                <span className="copy-list__size">{size(b.bytes)}</span>
              </>
            )}
          />
        );
      })}
    </div>
  );
}

/** Games that only come if the user says so, one by one. */
function ToSay({
  how,
  title,
  hint,
  out,
  games,
}: {
  how: 'also_incomplete' | 'other_name';
  title: string;
  hint: string;
  out: BringOut;
  games: readonly (BringGame | NotBroughtGame)[];
}): JSX.Element | null {
  const { say } = useSay();
  const locale = useContext(LocaleContext);
  if (games.length === 0) return null;
  const { compare } = new Intl.Collator(locale, { sensitivity: 'base' });
  const sorted = [...games].sort(
    (a, b) => compare(a.title, b.title) || a.id.localeCompare(b.id),
  );
  const said = new Set(out.of[how]);
  return (
    <section aria-label={title}>
      <h3>{title}</h3>
      <p className="device-note">{hint}</p>
      <Games
        label={title}
        items={sorted}
        row={(g) => (
          <CheckLine
            label={g.title}
            hint={
              how === 'other_name' && 'to' in g
                ? say('named', { name: nameOf(g.to) })
                : null
            }
            checked={said.has(g.id)}
            onChange={(on) =>
              void useDeviceCopyStore.getState().bringToo(how, g.id, on)
            }
          />
        )}
      />
    </section>
  );
}

/** The file that it is about. */
const about = ({ why }: NotBroughtGame) => why.file ?? why.path ?? '';

/** What stays on the device, by why. */
export function BringNot({
  left,
  device,
}: {
  left: readonly NotBroughtGame[];
  device: DeviceCard;
}): JSX.Element | null {
  const { t, say, count } = useSay();
  useLookAgain(device.id);
  if (left.length === 0) return null;
  const groups = new Map<string, NotBroughtGame[]>();
  // The ones that the library has are no failure, and go last.
  const has = ({ why }: NotBroughtGame) =>
    why.kind === 'in-library' || why.kind === 'other-format';
  for (const l of [...left.filter((l) => !has(l)), ...left.filter(has)]) {
    const group = groups.get(l.why.kind);
    if (group) group.push(l);
    else groups.set(l.why.kind, [l]);
  }
  const title = count('left', left.length);
  return (
    <section aria-label={title}>
      <h3>{title}</h3>
      {[...groups].map(([kind, of]) => (
        <Listed
          key={kind}
          title={say(`why.${kind}`)}
          aside={<span className="copy-list__size">{of.length}</span>}
          label={say(`why.${kind}`)}
          open={of.length === 1}
          items={of}
          row={(l) => (
            <>
              <span className="truncate">{l.title}</span>
              {kind === 'may-be-there' ? (
                <Button
                  variant="link"
                  size="sm"
                  disabled={device.state !== 'connected'}
                  aria-label={say('checkOf', { title: l.title })}
                  onClick={() =>
                    void useDevicesStore.getState().check(device.id, l.id)
                  }
                >
                  {t('devices.detail.check')}
                </Button>
              ) : (
                <span className="copy-list__why truncate" title={about(l)}>
                  {about(l)}
                </span>
              )}
            </>
          )}
        />
      ))}
    </section>
  );
}

/** The saves and the rest that nobody brings. */
export function BringStays({
  plan: { games, stays },
  name,
}: {
  plan: BringList;
  name: string;
}): JSX.Element | null {
  const { t, say, count } = useSay();
  const locale = useContext(LocaleContext);
  const need = games.filter((g) => g.may_need > 0);
  const rest = (['licences', 'bios'] as const)
    .filter((k) => stays[k] > 0)
    .map((k) => counted(t, `devices.copy.${k}`, stays[k], locale));
  if (stays.saves + rest.length + need.length === 0) return null;
  return (
    <div>
      {stays.saves > 0 && (
        <p className="device-note">
          {/* «Su partida» is of the only game there is. */}
          {stays.saves === 1 && games.length > 1
            ? say('savesAloneOne', { name })
            : count('saves', stays.saves, { name })}
        </p>
      )}
      {rest.length > 0 && (
        <p className="device-note">
          {say('stays', {
            name,
            what: new Intl.ListFormat(locale).format(rest),
          })}
        </p>
      )}
      {need.length > 0 && (
        <Listed
          title={count('mayNeed', need.length, { name })}
          label={count('mayNeed', need.length, { name })}
          open={need.length <= 3}
          items={need}
          row={(g) => (
            <>
              <span className="truncate">{g.title}</span>
              <span className="copy-list__why">
                {count('filesStay', g.may_need)}
              </span>
            </>
          )}
        />
      )}
    </div>
  );
}
