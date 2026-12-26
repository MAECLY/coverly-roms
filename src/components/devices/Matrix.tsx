/**
 * What goes with the games of a device, and of each of its systems (devices
 * spec §11.5). What a system says by itself has a box; what it takes from the
 * device is only its text. The line under the table says where the value of
 * a cell comes from, and goes back.
 */
import {
  useContext,
  useRef,
  useState,
  type JSX,
  type KeyboardEvent,
} from 'react';

import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { NativeSelect } from '@/components/ui/select';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type {
  DeviceAnswers,
  DeviceCard,
  DeviceSystemAnswers,
  DeviceTake,
} from '@/ipc/types';
import { MATRIX_PARTS, partText } from '@/lib/deviceChoice';
import { formatDecimalSize } from '@/lib/format';
import { useDeviceAnswersStore } from '@/stores/deviceAnswersStore';
import type { OpenRows } from '@/stores/devicesStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

type Part = (typeof MATRIX_PARTS)[number];
const COLUMNS = ['goes', ...MATRIX_PARTS] as const;
type Column = (typeof COLUMNS)[number];

/** A cell, as it is drawn and said. */
interface Cell {
  /** null: the device; else a system. */
  system: string | null;
  column: Column;
  /** What it says, whole. */
  name: string;
  value: string;
  on: boolean;
  own: boolean;
  /** null: it cannot be changed. */
  take: DeviceTake | null;
}

/** The row of the device is before the ones of its systems. */
const DEVICE = '';

export function Matrix({
  device,
  answers,
  rows,
}: {
  device: DeviceCard;
  answers: DeviceAnswers;
  rows: OpenRows | null;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const names = useMyLibraryStore((s) => s.systemNames);
  const saving = useDeviceAnswersStore((s) => s.saving);
  const store = useDeviceAnswersStore.getState;
  const table = useRef<HTMLTableElement>(null);
  const [at, setAt] = useState<string | null>(null);
  const say = (key: string, vars = {}) => t(`devices.goes.${key}`, vars);
  const name = device.nickname;
  const place = rows?.space.art_place ?? 'card';
  // Where the covers go is not known: the note says it, once.
  const columns = COLUMNS.filter((c) => c !== 'art' || place === 'card');
  const nameOf = (id: string) => names[id] ?? id;
  const systems = [...answers.systems].sort((a, b) =>
    nameOf(a.system_id).localeCompare(nameOf(b.system_id), locale),
  );

  const valueOf = (part: Part, take: DeviceTake) =>
    say(`take.${part === 'updates' && take === 'all' ? 'every' : take}`);

  function ofDevice(part: Part): Cell | null {
    const says = answers.parts.find(([p]) => p === part)?.[1];
    if (!says) return null;
    const own = says.from === 'device';
    const value = valueOf(part, says.take);
    return {
      system: null,
      column: part,
      name: say('name', {
        part: partText(t, part),
        value,
        from: say(own ? 'from.device' : 'from.normal'),
      }),
      value,
      on: says.take !== 'no',
      own,
      take: says.take,
    };
  }

  function ofSystem(s: DeviceSystemAnswers, column: Column): Cell | null {
    const system = nameOf(s.system_id);
    const from = (own: boolean) =>
      own ? say('from.device') : say('from.over', { name });
    if (column === 'goes') {
      const value = say(`take.${s.goes ? 'all' : 'no'}`);
      return {
        system: s.system_id,
        column,
        name: say(
          !s.goes
            ? 'matrix.goesNot'
            : answers.take_all
              ? 'matrix.goes'
              : 'matrix.goesChosen',
          { system, name },
        ),
        value,
        on: s.goes,
        own: !s.goes,
        take: s.goes ? 'all' : 'no',
      };
    }
    const says = s.parts.find((p) => p.part === column);
    if (!says) return null;
    const own = says.from === 'system';
    // Nothing to say of what no game has, unless it was said already.
    if (says.games === 0 && !own) return null;
    const part = partText(t, column);
    if (says.why !== null && !own)
      return {
        system: s.system_id,
        column,
        name: say('matrix.stays', {
          part,
          system,
          why: t(`devices.choice.stays.${says.why}`),
        }),
        value: '–',
        on: false,
        own: false,
        take: null,
      };
    const value = valueOf(column, says.take);
    return {
      system: s.system_id,
      column,
      name: say('matrix.name', { part, system, value, from: from(own) }),
      value,
      on: says.take !== 'no',
      own,
      take: says.take,
    };
  }

  const lines: { id: string; title: string; cells: (Cell | null)[] }[] = [
    {
      id: DEVICE,
      title: name,
      cells: columns.map((c) => (c === 'goes' ? null : ofDevice(c))),
    },
    ...systems.map((s) => ({
      id: s.system_id,
      title: nameOf(s.system_id),
      cells: columns.map((c) => ofSystem(s, c)),
    })),
  ];
  const keyOf = (c: Cell) => `${c.system ?? DEVICE}|${c.column}`;
  const all = lines.flatMap((l) => l.cells).filter((c) => c !== null);
  const current = all.find((c) => keyOf(c) === at) ?? null;
  // Only one is reached with Tab; the arrows go through the rest.
  const stop = current ?? all[0] ?? null;

  function answer(cell: Cell, take: DeviceTake | null) {
    const { system, column } = cell;
    if (column === 'goes')
      void store().sayGoes(system!, take === null || take !== 'no');
    else if (system === null) void store().say(column, take);
    else void store().sayOf(system, column, take);
  }
  const press = (cell: Cell) =>
    answer(cell, cell.on ? 'no' : cell.column === 'updates' ? 'latest' : 'all');

  const focus = (key: string) =>
    table.current
      ?.querySelector<HTMLElement>(`[data-cell="${CSS.escape(key)}"]`)
      ?.focus();

  function onKeyDown(e: KeyboardEvent) {
    if (!stop) return;
    const row = lines.findIndex((l) => l.id === (stop.system ?? DEVICE));
    const column = columns.indexOf(stop.column);
    const along = (cells: (Cell | null)[]) => cells.find((c) => c !== null);
    const next = {
      ArrowRight: () => along(lines[row]!.cells.slice(column + 1)),
      ArrowLeft: () => along(lines[row]!.cells.slice(0, column).reverse()),
      ArrowDown: () => along(lines.slice(row + 1).map((l) => l.cells[column]!)),
      ArrowUp: () =>
        along(
          lines
            .slice(0, row)
            .reverse()
            .map((l) => l.cells[column]!),
        ),
      Home: () => along(lines[row]!.cells),
      End: () => along([...lines[row]!.cells].reverse()),
    }[e.key];
    if (!next) return;
    e.preventDefault();
    const to = next();
    if (to) focus(keyOf(to));
  }

  const draw = (cell: Cell) => {
    const key = keyOf(cell);
    const props = {
      'data-cell': key,
      'aria-label': cell.name,
      tabIndex: stop && keyOf(stop) === key ? 0 : -1,
      onFocus: () => setAt(key),
    };
    // The whole cell is pressed, as the label of its box.
    const Box = cell.take === null ? 'span' : 'label';
    return (
      <Box
        className="matrix__cell"
        data-own={cell.own || undefined}
        data-at={at === key || undefined}
      >
        {cell.take === null ? (
          <button
            type="button"
            className="matrix__dash"
            {...props}
            // WebKit does not give the focus to a button that is pressed.
            onClick={(e) => e.currentTarget.focus()}
          >
            <span aria-hidden>{cell.value}</span>
          </button>
        ) : (
          <>
            <Checkbox
              {...props}
              checked={cell.on}
              onClick={(e) => e.currentTarget.focus()}
              onCheckedChange={() => press(cell)}
            />
            <span aria-hidden>{cell.value}</span>
          </>
        )}
      </Box>
    );
  };

  const space = rows?.space;
  const bytesOf = (id: string): number =>
    id === DEVICE
      ? (space?.adds ?? 0) + (space?.art ?? 0)
      : (space?.systems.find(([s]) => s === id)?.[1] ?? 0);

  return (
    <div>
      <div className="matrix">
        <table
          ref={table}
          role="grid"
          aria-label={say('matrix.title')}
          onKeyDown={onKeyDown}
        >
          <thead>
            <tr>
              <th scope="col">{say('matrix.system')}</th>
              {columns.map((c) => (
                <th key={c} scope="col">
                  {c === 'goes' ? say('matrix.go') : partText(t, c)}
                </th>
              ))}
              <th scope="col" className="is-end">
                {say('matrix.toCopy')}
              </th>
            </tr>
          </thead>
          <tbody>
            {lines.map((l) => (
              <tr key={l.id} data-device={l.id === DEVICE || undefined}>
                <th scope="row">
                  <span className="truncate" title={l.title}>
                    {l.title}
                  </span>
                </th>
                {l.cells.map((c, i) => (
                  <td key={columns[i]}>{c && draw(c)}</td>
                ))}
                <td className="is-end" aria-busy={saving || undefined}>
                  {rows && bytesOf(l.id) > 0
                    ? formatDecimalSize(bytesOf(l.id), locale)
                    : ''}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        <div className="matrix__at">
          {current ? (
            <>
              <span>
                {current.name}
                {current.column === 'goes' && !current.on
                  ? ` ${say('matrix.butPicked')}`
                  : ''}
              </span>
              {current.column === 'updates' && current.on && (
                <NativeSelect
                  size="sm"
                  className="w-[8.5rem]"
                  aria-label={t('devices.panel.whichUpdates')}
                  value={current.take!}
                  onChange={(e) =>
                    answer(current, e.target.value as DeviceTake)
                  }
                >
                  <option value="latest">
                    {t('devices.panel.take.latest')}
                  </option>
                  <option value="all">{t('devices.panel.take.all')}</option>
                </NativeSelect>
              )}
              {current.own && (
                <Button
                  variant="link"
                  size="sm"
                  aria-label={
                    current.system === null
                      ? say('backOf', { part: partText(t, current.column) })
                      : undefined
                  }
                  onClick={() => {
                    // It goes when it is stored.
                    focus(keyOf(current));
                    answer(current, null);
                  }}
                >
                  {current.system === null
                    ? say('back')
                    : say('asDevice', { name })}
                </Button>
              )}
            </>
          ) : (
            <span>{say('matrix.hint', { name })}</span>
          )}
        </div>
      </div>
      {place !== 'card' && (
        <p className="device-note">
          {t(
            `devices.choice.covers.${place === 'internal' ? 'internal' : 'unknown'}`,
          )}
        </p>
      )}
    </div>
  );
}
