import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState } from 'react';
import { expect, it } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import {
  choiceOf,
  noRules,
  setPart,
  setSystemPart,
} from '@/ipc/mock/mockDeviceRules';
import type { DeviceItem, DeviceRow, DeviceTake } from '@/ipc/types';
import { startPanel } from '@/lib/choicePanel';

import { ForAll } from './ForAll';

const update = (rel: string, newest: boolean): DeviceItem => ({
  part: 'updates',
  rel,
  bytes: 1,
  version: null,
  newest,
  fit: { kind: 'goes' },
  on_device: false,
});
const row = (id: string) =>
  ({
    library: { id, title: id, bytes: 1 },
    device: null,
    system_id: id,
    goes: 'no',
    stays: [],
  }) as unknown as DeviceRow;

function show(device: DeviceTake, gba: DeviceTake, systems: string[]) {
  const rules = noRules((game) => game);
  setPart(rules, null, 'updates', device);
  setSystemPart(rules, 'gba', 'updates', gba);
  const items = [update('U/2', true), update('U/1', false)];
  const choice = choiceOf(rules, systems.map(row), () => items, 'card', 0);
  function Lines() {
    const [panel, change] = useState(() => startPanel(choice, 'take'));
    return <ForAll panel={panel} onChange={change} />;
  }
  render(
    <I18nProvider locale="es">
      <Lines />
    </I18nProvider>,
  );
}
const list = () => screen.queryByRole('combobox');
const line = () => list()!.closest('.choice-all__line');

it('the list of updates says what the system says', async () => {
  show('latest', 'all', ['gba']);
  expect(list()).toHaveDisplayValue('Todas');
  expect(line()).toHaveTextContent('2 de 2');
  await userEvent.selectOptions(list()!, 'La última');
  expect(list()).toHaveDisplayValue('La última');
  expect(line()).toHaveTextContent('1 de 1');
});

it('a system that takes no updates has no list', () => {
  show('latest', 'no', ['gba']);
  expect(list()).toBeNull();
});

it('systems with different answers say so, until one is chosen', async () => {
  show('latest', 'all', ['gba', 'snes']);
  expect(list()).toHaveDisplayValue('Por sistema');
  await userEvent.selectOptions(list()!, 'Todas');
  expect(list()).toHaveDisplayValue('Todas');
  expect(line()).toHaveTextContent('4 de 4');
});
