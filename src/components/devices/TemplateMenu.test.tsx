import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import { resetDeviceAnswersStore } from '@/stores/deviceAnswersStore';
import { resetDevicesStore, useDevicesStore } from '@/stores/devicesStore';
import { resetLibraryStore } from '@/stores/libraryStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import { stubLayout } from '@/test/layout';

let unstub: () => void;
let b: MockBackend;
const user = userEvent.setup();

function reset() {
  resetNavStore();
  resetDevicesStore();
  resetDeviceAnswersStore();
  resetMyLibraryStore();
  resetLibraryStore();
}
beforeEach(() => {
  unstub = stubLayout(1200, 800);
  reset();
});
afterEach(() => {
  act(reset);
  unstub();
  vi.restoreAllMocks();
  setBackend(null);
});

async function open(before?: () => Promise<unknown>) {
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    devices: 'two',
    library: 'two-roots',
  });
  setBackend(b);
  await before?.();
  useNavStore.getState().openDevice('dev-1');
  render(
    <I18nProvider locale="es">
      <App />
    </I18nProvider>,
  );
  await waitFor(() => expect(useDevicesStore.getState().rows).not.toBeNull());
  await user.click(screen.getByRole('button', { name: 'Qué se lleva' }));
  await waitFor(() => expect(menu()).toBeEnabled());
}
const menu = () => screen.getByRole('button', { name: 'Plantilla' });
async function choose(name: string) {
  await user.click(menu());
  await user.click(await screen.findByRole('menuitem', { name }));
  return screen.findByRole('dialog');
}
const press = (inside: HTMLElement, name: string) =>
  user.click(within(inside).getByRole('button', { name }));
const said = async (part: string) =>
  (await b.deviceAnswers('dev-1')).parts.find(([p]) => p === part)![1].take;
const closed = () =>
  waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());

describe('the templates of what goes', () => {
  it('shows what changes before it changes', async () => {
    await open();
    const seen = await choose('Poca tarjeta');
    const changes = within(seen).getByRole('group', { name: /^Qué cambia/ });
    const lines = within(changes).getAllByRole('listitem');
    expect(lines.map((l) => l.textContent)).toEqual(['DLCantes sí, ahora no']);
    expect(seen).toHaveTextContent('no solo la carátula');
    expect(seen).toHaveTextContent('Los juegos que elegiste son los mismos');
    expect(seen).not.toHaveTextContent('Las demos');
    expect(await said('dlc')).toBe('all');
    await press(seen, 'Aplicar');
    await closed();
    expect(await said('dlc')).toBe('no');
    expect(menu()).toHaveFocus();
    // The panel says it, and there is nothing left to apply.
    await screen.findByRole('checkbox', { name: 'DLC: no, elegido aquí' });
    const again = await choose('Poca tarjeta');
    expect(again).toHaveTextContent('ya dice lo mismo');
    expect(
      within(again).getByRole('button', { name: 'Aplicar' }),
    ).toBeDisabled();
  });

  it('keeps the exceptions unless it is told', async () => {
    await open(() => b.setDeviceSystemRule('dev-1', 'gba', 'art', 'no'));
    const system = async () =>
      (await b.deviceAnswers('dev-1')).systems.find(
        (s) => s.system_id === 'gba',
      )!.own;
    let seen = await choose('Completo');
    expect(seen).toHaveTextContent(
      'Con su propia elección: 1 sistema. Se queda como está.',
    );
    await press(seen, 'Aplicar');
    await closed();
    expect(await system()).toEqual([['art', 'no']]);
    // Nothing else changes now, and the exceptions still may go.
    seen = await choose('Completo');
    const apply = within(seen).getByRole('button', { name: 'Aplicar' });
    expect(apply).toBeDisabled();
    await user.click(
      within(seen).getByRole('checkbox', {
        name: /^Quitar también las excepciones/,
      }),
    );
    expect(seen).toHaveTextContent('Esa elección se quita.');
    await user.click(apply);
    await closed();
    expect(await system()).toEqual([]);
  });

  it('one that is saved is offered, and deleted after a question', async () => {
    await open(() => b.setDeviceRule('dev-1', null, 'updates', 'all'));
    let seen = await choose('Guardar como plantilla…');
    const name = within(seen).getByRole('textbox', { name: 'Nombre' });
    await waitFor(() => expect(name).toHaveFocus());
    await user.type(name, 'full{Enter}');
    expect(await within(seen).findByRole('alert')).toHaveTextContent(
      'Ya hay una plantilla con ese nombre',
    );
    // The window says it, and the panel behind does not.
    expect(
      screen.getAllByText('Ya hay una plantilla con ese nombre'),
    ).toHaveLength(1);
    await user.clear(name);
    await user.type(name, 'Para el tren{Enter}');
    await closed();
    seen = await choose('Mínimo');
    expect(seen).toHaveTextContent('antes todas, ahora no');
    await press(seen, 'Cancelar');
    await closed();
    expect(await said('updates')).toBe('all');
    seen = await choose('Para el tren');
    await press(seen, 'Eliminar plantilla');
    expect(seen).toHaveTextContent('¿Eliminar «Para el tren»?');
    await press(seen, 'Cancelar');
    await press(seen, 'Eliminar plantilla');
    await press(seen, 'Eliminar plantilla');
    await closed();
    await user.click(menu());
    await screen.findByRole('menuitem', { name: 'Completo' });
    expect(screen.queryByRole('menuitem', { name: 'Para el tren' })).toBeNull();
  });

  it('says that the demos go, or stop going, with their game', async () => {
    await open();
    let seen = await choose('Completo');
    expect(seen).toHaveTextContent('Las demos irán con su juego.');
    await press(seen, 'Aplicar');
    await closed();
    seen = await choose('Mínimo');
    expect(seen).toHaveTextContent('Las demos dejarán de ir con su juego.');
  });

  it('the names of the menu are not for another one', async () => {
    await open();
    const seen = await choose('Guardar como plantilla…');
    const name = within(seen).getByRole('textbox', { name: 'Nombre' });
    for (const taken of ['mínimo', 'POCA tarjeta', 'Completo']) {
      await user.clear(name);
      await user.type(name, `${taken}{Enter}`);
      expect(await within(seen).findByRole('alert')).toBeVisible();
    }
    expect((await b.deviceTemplates('dev-1')).templates).toHaveLength(3);
  });

  it('says what went wrong and stays', async () => {
    await open();
    const seen = await choose('Mínimo');
    vi.spyOn(b, 'applyDeviceTemplate').mockRejectedValue(new Error('no'));
    await press(seen, 'Aplicar');
    expect(await within(seen).findByRole('alert')).toBeVisible();
    expect(await said('dlc')).toBe('all');
  });
});
