/**
 * What removing games from a card, or changing their version, would do
 * (devices spec §11.6): what goes, what this computer keeps, what stays and
 * why. Nothing is written until the button of the foot.
 */
import { useContext, type JSX } from 'react';

import { CheckLine } from '@/components/devices/CheckLine';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type {
  CopyWhy,
  DeviceChangePlan,
  DeviceRemovalPlan,
  NotChanged,
  NotOut,
  OutStays,
  PlannedChange,
  PlannedOut,
} from '@/ipc/types';
import { gameBytes } from '@/lib/deviceCopy';
import { formatDecimalSize } from '@/lib/format';
import { counted } from '@/lib/storage';
import { useDeviceCopyStore, type OutList } from '@/stores/deviceCopyStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { Listed } from './Listed';

type OutOf = Exclude<OutList, { task: 'bring' }>;

export function OutPreview({ out }: { out: OutOf }): JSX.Element {
  return out.task === 'remove' ? (
    <Removal plan={out.view.plan} onlyKnown={out.of.only_known === true} />
  ) : (
    <Change plan={out.view.plan} />
  );
}

const bytesOf = (g: PlannedOut) =>
  [...g.files, ...g.pictures].reduce((n, f) => n + f.size, 0);

function useSay() {
  const t = useT();
  const locale = useContext(LocaleContext);
  return {
    t,
    say: (key: string, vars = {}) => t(`devices.out.${key}`, vars),
    count: (key: string, n: number, vars = {}) =>
      counted(t, `devices.out.${key}`, n, locale, vars),
    size: (n: number) => formatDecimalSize(n, locale),
  };
}

function Removal({
  plan,
  onlyKnown,
}: {
  plan: DeviceRemovalPlan;
  onlyKnown: boolean;
}): JSX.Element {
  const { say, count, size } = useSay();
  const busy = useDeviceCopyStore((s) => s.busy);
  const { games, counts, left } = plan;
  const of = (kind: PlannedOut['sure']['kind']) =>
    games.filter((g) => g.sure.kind === kind);
  const keep = of('keep');
  const game = (g: PlannedOut) => (
    <>
      <span className="truncate">{g.title}</span>
      {g.sure.kind === 'keep' ? (
        <span className="copy-list__why">{say(`why.${g.sure.why}`)}</span>
      ) : (
        <span className="copy-list__size">{size(bytesOf(g))}</span>
      )}
    </>
  );
  const unknown = left.filter((l) => l.why.kind === 'unknown-files');
  return (
    <>
      <div className="copy-panel__sum">
        <p>
          {games.length === 0
            ? say('noneRemove')
            : say('frees', { size: size(plan.frees) })}
        </p>
        {games.length > 0 && <p>{say('stay')}</p>}
      </div>
      {games.length > 0 && (
        <div>
          {counts.same > 0 && (
            <Listed
              title={count('same', counts.same)}
              label={count('same', counts.same)}
              items={of('same')}
              row={game}
            />
          )}
          {counts.keep > 0 && (
            <Listed
              title={
                <>
                  {count('keep', counts.keep, { size: size(plan.keeps) })}
                  {counts.only > 0 && (
                    <strong className="block">
                      {count('only', counts.only)}
                    </strong>
                  )}
                </>
              }
              label={count('keep', counts.keep, { size: size(plan.keeps) })}
              items={keep}
              row={game}
            />
          )}
          {counts.compare > 0 && (
            <Listed
              title={count('compare', counts.compare, {
                size: size(plan.may_keep),
              })}
              label={count('compare', counts.compare, {
                size: size(plan.may_keep),
              })}
              items={of('compare')}
              row={game}
            />
          )}
          <Stays files={games.flatMap((g) => g.stays)} />
        </div>
      )}
      <Lists of={plan.lists_stay} />
      <Left task="remove" left={left} />
      {(unknown.length > 0 || onlyKnown) && (
        <CheckLine
          label={say('onlyKnown')}
          hint={say('onlyKnownHint')}
          checked={onlyKnown}
          disabled={busy}
          onChange={(on) => void useDeviceCopyStore.getState().onlyKnown(on)}
        />
      )}
    </>
  );
}

function Change({ plan }: { plan: DeviceChangePlan }): JSX.Element {
  const { say } = useSay();
  return (
    <>
      {plan.changes.length === 0 && <p className="m-0">{say('noneChange')}</p>}
      {plan.changes.map((c) => (
        <Version key={c.out.id} change={c} />
      ))}
      <Lists of={plan.lists_stay} />
      <Left task="change" left={plan.left} />
    </>
  );
}

const nameOf = (rel: string) => rel.split('/').at(-1)!;

/** What a console names the save after: the file, without its extension. */
const saveNameOf = (rel: string) => nameOf(rel).replace(/\.[^. ]{1,5}$/, '');

/** One game: what is there, what will be, and in which order. */
function Version({ change: c }: { change: PlannedChange }): JSX.Element {
  const { say, size } = useSay();
  const { order, out } = c;
  const to = c.new.new_folder ?? c.new.files.at(-1)?.to ?? c.new.title;
  const hasSave = out.stays.some((s) => s.kind === 'save');
  const renamed = saveNameOf(to) !== saveNameOf(out.rel);
  const line = (label: string, file: string, bytes: number) => (
    <>
      <dt>{label}</dt>
      <dd>
        <span className="device-detail__path">{nameOf(file)}</span>
        <span className="copy-list__size">{size(bytes)}</span>
      </dd>
    </>
  );
  return (
    <section aria-label={out.title} className="out-version">
      <h3>{out.title}</h3>
      <dl>
        {line(say('now'), out.rel, bytesOf(out))}
        {line(say('new'), to, gameBytes(c.new))}
      </dl>
      <p>{say(`order.${order.kind === 'both' ? 'both' : order.why}`)}</p>
      <p>{say(`old.${out.sure.kind}`, { size: size(bytesOf(out)) })}</p>
      {c.other_format ? (
        <p>{say('otherFormat')}</p>
      ) : (
        hasSave && <p>{say(renamed ? 'otherName' : 'savesStay')}</p>
      )}
      <Stays files={out.stays} />
    </section>
  );
}

/** The files beside the games that nobody touches: the saves, above all. */
function Stays({ files }: { files: readonly OutStays[] }): JSX.Element | null {
  const { say, count } = useSay();
  if (files.length === 0) return null;
  return (
    <Listed
      title={count('stays', files.length)}
      label={count('stays', files.length)}
      // A save that stays is worth seeing at once.
      open={files.length <= 3}
      items={files}
      row={(f) => (
        <>
          <span className="truncate" title={f.rel}>
            {nameOf(f.rel)}
          </span>
          <span className="copy-list__why">
            {say(`beside.${f.kind}`, { title: f.title ?? '' })}
          </span>
        </>
      )}
    />
  );
}

const LIST_WHYS: readonly CopyWhy[] = ['bad-list', 'changed', 'unsaved-list'];

/** The lists of games of the console that will not change. */
function Lists({
  of,
}: {
  of: readonly [string, CopyWhy][];
}): JSX.Element | null {
  const { say } = useSay();
  const names = useMyLibraryStore((s) => s.systemNames);
  if (of.length === 0) return null;
  return (
    <>
      {of.map(([system, why]) => (
        <p key={system} className="device-note">
          {say('lists', {
            system: names[system] ?? system,
            why: say(`listWhy.${LIST_WHYS.includes(why) ? why : 'bad-list'}`),
          })}
        </p>
      ))}
    </>
  );
}

interface LeftOne {
  id: string;
  title: string;
  why: NotOut | NotChanged;
}

/** What stays as it is, by why. */
function Left({
  task,
  left,
}: {
  task: OutOf['task'];
  left: readonly LeftOne[];
}): JSX.Element | null {
  const { t, say, count, size } = useSay();
  const locale = useContext(LocaleContext);
  if (left.length === 0) return null;
  const textOf = (why: LeftOne['why']): string => {
    if (why.kind === 'out') return textOf(why.why);
    if (why.kind === 'new') return t(`devices.copy.why.${why.why.kind}`);
    if (why.kind === 'no-room')
      return say('not.no-room', {
        needs: size(why.needs),
        free: size(why.free),
      });
    return say(`not.${why.kind}`);
  };
  const groups = new Map<string, LeftOne[]>();
  for (const l of left) {
    const text = textOf(l.why);
    groups.set(text, [...(groups.get(text) ?? []), l]);
  }
  /** The files that nobody knows, by their names. */
  const about = ({ why }: LeftOne) => {
    const of = why.kind === 'out' ? why.why : why;
    return of.kind === 'unknown-files'
      ? count('unknown', of.count, {
          names: new Intl.ListFormat(locale).format(of.names),
        })
      : of.kind === 'no-room-to-keep'
        ? size(of.bytes)
        : '';
  };
  const title = count(`left.${task}`, left.length);
  return (
    <section aria-label={title}>
      <h3>{title}</h3>
      {[...groups].map(([text, of]) => (
        <Listed
          key={text}
          title={text}
          aside={<span className="copy-list__size">{of.length}</span>}
          label={text}
          open={of.length === 1}
          items={of}
          row={(l) => (
            <>
              <span className="truncate">{l.title}</span>
              <span className="copy-list__why truncate" title={about(l)}>
                {about(l)}
              </span>
            </>
          )}
        />
      ))}
    </section>
  );
}
