/**
 * What a device and the library do not agree on (devices spec §9.2), by kind:
 * one game with all its answers, the same for the others, or each one on its
 * own. All of it starts at the answer that changes nothing.
 */
import { memo, useContext, useId, useMemo, type JSX } from 'react';

import { CheckLine } from '@/components/devices/CheckLine';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { NativeSelect } from '@/components/ui/select';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { CONFLICTS } from '@/ipc/deviceBringTypes';
import type {
  ConflictAnswer,
  ConflictKind,
  DeviceBothWays,
  DeviceConflict,
} from '@/ipc/types';
import { counted } from '@/lib/storage';
import {
  answerOf,
  NOTHING_SAID,
  useDeviceAnswers,
} from '@/stores/deviceAnswers';
import { useDeviceCopyStore } from '@/stores/deviceCopyStore';

import { Listed } from './Listed';

/** The name that each game will have in the library. */
type Names = ReadonlyMap<string, string>;

export function Conflicts({
  view: { conflicts, bring },
  device,
}: {
  view: DeviceBothWays;
  device: { id: string; nickname: string };
}): JSX.Element {
  const names = useMemo<Names>(
    () =>
      new Map(
        bring.games
          .filter((g) => g.other_name)
          .map((g) => [g.id, g.to.split('/').at(-1)!]),
      ),
    [bring],
  );
  const kinds = useMemo(
    () =>
      CONFLICTS.map((kind) => {
        const of = conflicts.filter((c) => c.conflict === kind);
        // The one that has the most answers speaks for the others.
        const most = Math.max(0, ...of.map((c) => c.offers.length));
        const first = of.find((c) => c.offers.length === most);
        return { kind, first, others: of.filter((c) => c !== first) };
      }),
    [conflicts],
  );
  return (
    <>
      {kinds.map(
        ({ kind, first, others }) =>
          first && (
            <OneKind
              key={kind}
              kind={kind}
              first={first}
              others={others}
              names={names}
              device={device}
            />
          ),
      )}
    </>
  );
}

function useAnswerText(kind: ConflictKind) {
  const t = useT();
  return (answer: ConflictAnswer) =>
    answer === 'bring-other-name' && kind !== 'name-taken'
      ? t('devices.both.answer.keep-too')
      : t(`devices.both.answer.${answer}`);
}

const store = () => useDeviceAnswers.getState();
const plan = () => void useDeviceCopyStore.getState().answeredBoth();

const OneKind = memo(function OneKind({
  kind,
  first,
  others,
  names,
  device: { id: device, nickname: name },
}: {
  kind: ConflictKind;
  first: DeviceConflict;
  others: readonly DeviceConflict[];
  names: Names;
  device: { id: string; nickname: string };
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const said = useDeviceAnswers((s) => s.said[device] ?? NOTHING_SAID);
  const text = useAnswerText(kind);
  const say = (key: string) => t(`devices.both.${key}.${kind}`, { name });
  const answer = answerOf(said, first);
  const forAll = said.kinds[kind] !== undefined;
  // One with an answer of its own keeps it.
  const same = others.filter(
    (c) =>
      !said.games[c.id] &&
      c.offers.includes(answer) &&
      (said.kinds[kind]?.seen.has(c.id) ?? true),
  ).length;
  const all = () => new Set([first.id, ...others.map((c) => c.id)]);
  const choose = (now: ConflictAnswer) => {
    if (forAll) {
      store().unsay(device, first.id);
      store().sayOfKind(device, kind, now, all());
    } else store().sayOf(device, first.id, now);
    plan();
  };
  const sameForAll = (on: boolean) => {
    if (on) {
      store().unsay(device, first.id);
      store().sayOfKind(device, kind, answer, all());
    } else {
      store().sayOfKind(device, kind, null, new Set());
      store().sayOf(device, first.id, answer);
    }
    plan();
  };
  const rest = counted(t, 'devices.both.others', others.length, locale);
  return (
    <section aria-labelledby={id} className="conflict">
      <h4 id={id}>
        {say('kind')}{' '}
        <span className="copy-list__size">
          {new Intl.NumberFormat(locale).format(others.length + 1)}
        </span>
      </h4>
      <p className="device-note">{say('why')}</p>
      <p className="conflict__game">
        {first.title} <Note of={first} names={names} />
      </p>
      <RadioGroup
        orientation="horizontal"
        aria-label={first.title}
        className="conflict__answers"
        value={answer}
        onValueChange={(v) => choose(v as ConflictAnswer)}
      >
        {first.offers.map((a) => (
          <span key={a}>
            <RadioGroupItem id={`${id}-${a}`} value={a} />
            <label htmlFor={`${id}-${a}`}>{text(a)}</label>
          </span>
        ))}
      </RadioGroup>
      {others.length > 0 && (
        <>
          <CheckLine
            label={
              same === 0
                ? t('devices.both.sameNone')
                : counted(t, 'devices.both.same', same, locale)
            }
            checked={forAll}
            disabled={same === 0 && !forAll}
            onChange={sameForAll}
          />
          <Listed
            title={rest}
            label={`${rest}, ${say('kind')}`}
            items={others}
            row={(c) => <Other of={c} names={names} device={device} />}
          />
        </>
      )}
    </section>
  );
});

/** One of the others, that may have its own answer. */
function Other({
  of,
  names,
  device,
}: {
  of: DeviceConflict;
  names: Names;
  device: string;
}): JSX.Element {
  const text = useAnswerText(of.conflict);
  const answer = useDeviceAnswers((s) =>
    answerOf(s.said[device] ?? NOTHING_SAID, of),
  );
  return (
    <>
      <span className="truncate">
        {of.title} <Note of={of} names={names} />
      </span>
      {of.offers.length > 1 && (
        <NativeSelect
          size="sm"
          aria-label={of.title}
          value={answer}
          onChange={(e) => {
            store().sayOf(device, of.id, e.target.value as ConflictAnswer);
            plan();
          }}
        >
          {of.offers.map((a) => (
            <option key={a} value={a}>
              {text(a)}
            </option>
          ))}
        </NativeSelect>
      )}
    </>
  );
}

/** The name it will have, or why it cannot come. */
function Note({
  of: { id, conflict, not_brought: why },
  names,
}: {
  of: DeviceConflict;
  names: Names;
}): JSX.Element | null {
  const t = useT();
  const name = names.get(id);
  // Of another format it is the kind itself that says it.
  const says = name
    ? t('devices.bring.named', { name })
    : why && conflict !== 'other-format'
      ? t(`devices.bring.why.${why.kind}`)
      : null;
  return says ? <span className="copy-list__why">{says}</span> : null;
}
