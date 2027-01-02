import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type { MockDevicesScenario } from '@/ipc/mock/mockDevices';
import type { DeviceRow } from '@/ipc/types';

import { useOnDevicesStore } from '@/stores/onDevicesStore';

import { DevicesBlock } from './DevicesBlock';

let b: MockBackend;
const user = userEvent.setup();

afterEach(() => {
  setBackend(null);
  vi.restoreAllMocks();
});

function start(scenario: MockDevicesScenario) {
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    devices: scenario,
  });
  setBackend(b);
}
const find = async (which: (r: DeviceRow) => boolean) => {
  const { rows } = await b.deviceComparison('dev-1', {
    status: null,
    todo: null,
    chosen: false,
    there: false,
    system: null,
    text: '',
    by_size: false,
    offset: 0,
    limit: 500,
  });
  return rows.find((r) => r.library !== null && !r.alone && which(r))!.library!
    .id;
};
const show = (id: string) =>
  render(
    <I18nProvider locale="es">
      <DevicesBlock gameId={id} />
    </I18nProvider>,
  );
const block = async (name = 'En Mi Anbernic') =>
  within(await screen.findByRole('region', { name }));

describe('the devices of a game, in its sheet', () => {
  it('it says which collection takes it', async () => {
    start('followed');
    show(await find((r) => r.goes === 'collection'));
    const on = await block();
    expect(
      on.getByText('Sí, por la colección «Para la Anbernic».'),
    ).toBeVisible();
    expect(on.getByText('Todavía no se ha copiado.')).toBeVisible();
    // «No llevarlo» stays said, and there is a way back.
    await user.click(on.getByRole('button', { name: 'No llevarlo' }));
    expect(await on.findByText('No. Dijiste que no se lleve.')).toBeVisible();
    await user.click(
      on.getByRole('button', { name: 'Volver a lo de Mi Anbernic' }),
    );
    expect(await on.findByText(/^Sí, por la colección/)).toBeVisible();
  });

  it('a game removed there says so, and can be copied again', async () => {
    start('chosen');
    const { rows } = await b.deviceComparison('dev-1', {
      status: null,
      todo: 'held',
      chosen: false,
      there: false,
      system: null,
      text: '',
      by_size: false,
      offset: 0,
      limit: 500,
    });
    show(rows[0]!.library!.id);
    const on = await block();
    expect(on.getByText(/^Lo quitaste de Mi Anbernic\./)).toBeVisible();
    expect(on.getByRole('button', { name: 'No llevarlo más' })).toBeEnabled();
    await user.click(on.getByRole('button', { name: 'Volver a copiarlo' }));
    expect(await on.findByText(/Todavía no se ha copiado\./)).toBeVisible();
  });

  it('the keys stay in the sheet after each button', async () => {
    start('chosen');
    show(await find((r) => r.will === 'held' && r.goes === 'no'));
    const on = await block();
    const title = on.getByRole('heading', { name: 'En Mi Anbernic' });
    const press = (name: string) =>
      user.click(on.getByRole('button', { name }));
    await press('Volver a copiarlo');
    await on.findByText(/Todavía no se ha copiado\./);
    expect(title).toHaveFocus();
    act(() => title.blur());
    await press('No llevarlo');
    await on.findByRole('button', { name: 'Llevarlo' });
    expect(title).toHaveFocus();
    act(() => title.blur());
    await press('Llevarlo');
    await on.findByRole('button', { name: 'No llevarlo' });
    expect(title).toHaveFocus();
  });

  it('one DLC is unticked and the line says 2 de 3', async () => {
    start('chosen');
    const id = await find(
      (r) => r.status === 'only-library' && r.brings.dlc === 2,
    );
    await b.pickDeviceGames('dev-1', { games: [id], take: true });
    // With three, as a real one may have.
    const real = b.gameOnDevices.bind(b);
    b.gameOnDevices = async (game) => {
      const all = await real(game);
      const dlc = all[0]!.items.find((i) => i.part === 'dlc')!;
      all[0]!.items.push({ ...dlc, rel: 'DLC/Third.nsp', take: true });
      return all;
    };
    const set = vi.spyOn(b, 'setDeviceItem');
    show(id);
    const on = await block();
    expect(on.getByText('3 de 3, como en Mi Anbernic')).toBeVisible();
    await user.click(on.getByRole('checkbox', { name: 'DLC: Extra Stages' }));
    expect(set).toHaveBeenCalledWith(
      'dev-1',
      id,
      'DLC/Extra Stages.nsp',
      false,
    );
    expect(await on.findByText('2 de 3, elegido aquí')).toBeVisible();
    expect(
      on.getByRole('checkbox', { name: 'DLC: Extra Stages' }),
    ).not.toBeChecked();
    await user.click(
      on.getByRole('button', { name: 'Volver a lo de Mi Anbernic' }),
    );
    expect(await on.findByText('3 de 3, como en Mi Anbernic')).toBeVisible();
  });

  it('an item that left the library is said', async () => {
    start('chosen');
    const id = await find((r) => r.will === 'copy');
    await b.setDeviceItem('dev-1', id, 'DLC/Lost.nsp', false);
    show(id);
    const on = await block();
    expect(
      on.getByText('Dijiste algo de «Lost», que ya no está en la biblioteca.'),
    ).toBeVisible();
  });

  it('without devices nothing is drawn', async () => {
    start('none');
    const ask = vi.spyOn(b, 'gameOnDevices');
    const { container } = show('l-1');
    await waitFor(() => expect(ask).toHaveBeenCalled());
    await Promise.resolve();
    expect(container).toBeEmptyDOMElement();
  });

  it('what is there stays as it is until more is asked', async () => {
    start('two');
    const id = await find((r) => r.goes === 'as-is' && r.missing.length > 0);
    show(id);
    const on = await block();
    expect(on.getByText('Ya está, y se queda como está.')).toBeVisible();
    // Its parts are not asked: nothing of it would be copied.
    expect(on.queryByRole('checkbox')).toBeNull();
    await user.click(
      on.getByRole('button', { name: 'Añadir lo que le falta' }),
    );
    expect(await on.findByText('Sí, lo elegiste.')).toBeVisible();
    expect(on.getAllByRole('checkbox').length).toBeGreaterThan(0);
    // Each device has its own block.
    expect(
      screen.getByRole('region', { name: 'En Mi Ayaneo' }),
    ).toBeInTheDocument();
  });

  it('what is not known yet is not a no', async () => {
    start('followed');
    const id = await find((r) => r.goes === 'no');
    show(id);
    const on = await block();
    expect(on.getByText(/^Todavía no se sabe/)).toBeVisible();
    expect(on.queryByText('No se lleva.')).toBeNull();
    // On the other device no collection is followed.
    expect(
      (await block('En Mi Ayaneo')).queryByText(/^Todavía no se sabe/),
    ).toBeNull();
  });

  it('it says that the other version was removed there', async () => {
    start('chosen');
    const real = b.gameOnDevices.bind(b);
    b.gameOnDevices = async (game) =>
      (await real(game)).map((o) => ({
        ...o,
        instead: 'Star (Rev 1)',
        held_since: FIXTURE_NOW,
      }));
    show(await find((r) => r.status === 'only-library' && r.goes === 'no'));
    const on = await block();
    expect(
      on.getByText(/^Quitaste Star \(Rev 1\) de Mi Anbernic, así que/),
    ).toBeVisible();
    // Here there is a button for it.
    expect(on.getByRole('button', { name: 'Llevarlo' })).toBeEnabled();
    expect(on.getByText(/Si la quieres, elígela\.$/)).toBeVisible();
  });

  it('without a button for it, it says where it is chosen', async () => {
    start('followed');
    const real = b.gameOnDevices.bind(b);
    b.gameOnDevices = async (game) =>
      (await real(game)).map((o) => ({
        ...o,
        will: 'nothing' as const,
        instead: 'Star (Rev 1)',
        held_since: FIXTURE_NOW,
      }));
    show(await find((r) => r.goes === 'collection'));
    const on = await block();
    expect(on.queryByRole('button', { name: 'Llevarlo' })).toBeNull();
    expect(
      on.getByText(/Si la quieres, elígela en la tabla de Mi Anbernic\.$/),
    ).toBeVisible();
  });

  it('another version that goes instead is said', async () => {
    start('chosen');
    const id = await find((r) => r.goes === 'no');
    const real = b.gameOnDevices.bind(b);
    b.gameOnDevices = async (game) =>
      (await real(game)).map((o) => ({ ...o, instead: 'Star (Rev 1)' }));
    show(id);
    expect(
      (await block()).getByText(/otra versión: Star \(Rev 1\)\.$/),
    ).toBeVisible();
  });

  it('nothing is offered when all that it lacks does not go', async () => {
    start('two');
    const id = await find((r) => r.goes === 'as-is' && r.missing.length > 0);
    for (const part of ['updates', 'dlc'])
      await b.setDeviceRule('dev-1', null, part, 'no');
    show(id);
    const on = await block();
    expect(on.getByText('Ya está, y se queda como está.')).toBeVisible();
    expect(on.queryByRole('button', { name: /Añadir lo que/ })).toBeNull();
  });

  it('a «no» wins, and going back keeps the keys there', async () => {
    start('chosen');
    const id = await find((r) => r.will === 'copy' && r.brings.dlc > 1);
    show(id);
    const on = await block();
    const [first] = on.getAllByRole('checkbox', { name: /^DLC:/ });
    await user.click(first!);
    expect(await on.findByText('1 de 2, elegido aquí')).toBeVisible();
    await user.click(first!);
    expect(await on.findByText('2 de 2, como en Mi Anbernic')).toBeVisible();
    expect(on.queryByRole('button', { name: /^Volver a lo de/ })).toBeNull();
    await user.selectOptions(
      on.getByRole('combobox', { name: 'DLC en Mi Anbernic' }),
      'No',
    );
    expect(await on.findByText('0 de 2, elegido aquí')).toBeVisible();
    await user.click(on.getByRole('button', { name: /^Volver a lo de/ }));
    expect(await on.findByText('2 de 2, como en Mi Anbernic')).toBeVisible();
    expect(on.getByRole('heading', { name: 'En Mi Anbernic' })).toHaveFocus();
  });

  it('the part of a game is changed there', async () => {
    start('chosen');
    const id = await find((r) => r.will === 'copy' && r.brings.dlc > 0);
    show(id);
    const on = await block();
    await user.selectOptions(
      on.getByRole('combobox', { name: 'DLC en Mi Anbernic' }),
      'No',
    );
    expect(await on.findByText('0 de 2, elegido aquí')).toBeVisible();
  });

  it('it says what its system says, and goes back to it', async () => {
    start('chosen');
    const id = await find((r) => r.will === 'copy' && r.brings.dlc > 1);
    const system = (await b.gameOnDevices(id))[0]!.system_id;
    await b.setDeviceSystemRule('dev-1', system, 'dlc', 'no');
    show(id);
    const on = await block();
    expect(on.getByText(`0 de 2, como en ${system}`)).toBeVisible();
    await user.click(on.getAllByRole('checkbox', { name: /^DLC:/ })[0]!);
    expect(await on.findByText('1 de 2, elegido aquí')).toBeVisible();
    await user.click(
      on.getByRole('button', { name: `Volver a lo de ${system}` }),
    );
    expect(await on.findByText(`0 de 2, como en ${system}`)).toBeVisible();
  });

  it('a game of a system that does not go can still be taken', async () => {
    start('chosen');
    const id = await find((r) => r.goes === 'no' && r.will === 'nothing');
    const system = (await b.gameOnDevices(id))[0]!.system_id;
    await b.setDeviceSystemGoes('dev-1', system, false);
    show(id);
    const on = await block();
    expect(on.getByText(`No, como en ${system}.`)).toBeVisible();
    await user.click(on.getByRole('button', { name: 'Llevarlo' }));
    expect(await on.findByText('Sí, lo elegiste.')).toBeVisible();
  });

  describe('its mods', () => {
    const snes = (goes: DeviceRow['goes']) => (r: DeviceRow) =>
      r.system_id === 'snes' && r.goes === goes && r.held_since === null;

    it('none goes until it is ticked, and only one patch does', async () => {
      start('chosen');
      const id = await find(
        (r) => snes('no')(r) && r.status === 'only-library',
      );
      await b.pickDeviceGames('dev-1', { games: [id], take: true });
      show(id);
      const on = await block();
      const one = () =>
        on.getByRole('checkbox', { name: 'Mod: Hard Mode.ips' });
      const two = () =>
        on.getByRole('checkbox', {
          name: 'Mod: Spanish Translation (v1.1).bps',
        });
      expect(one()).not.toBeChecked();
      expect(two()).not.toBeChecked();
      expect(on.getByText(/ya no arrancará el original/)).toBeVisible();
      expect(
        on.getByText(
          'Widescreen (Europe).bps: se queda en la biblioteca. Es para otra versión del juego.',
        ),
      ).toBeVisible();
      await user.click(one());
      await waitFor(() => expect(one()).toBeChecked());
      await user.click(two());
      await waitFor(() => expect(two()).toBeChecked());
      expect(one()).not.toBeChecked();
      // The device says nothing of them, so there is nothing to go back to.
      expect(on.queryByRole('button', { name: /^Volver a lo de/ })).toBeNull();
      await user.click(two());
      await waitFor(() => expect(two()).not.toBeChecked());
    });

    it('a game that stays as it was gets one, and nothing else', async () => {
      start('chosen');
      show(await find((r) => snes('as-is')(r) && r.status === 'same'));
      const on = await block();
      await user.click(
        on.getByRole('checkbox', { name: 'Mod: Hard Mode.ips' }),
      );
      expect(await on.findByText('Todavía le falta algo.')).toBeVisible();
      expect(
        on.getByText(
          'Con lo elegido se añadirán 280 kB de actualizaciones, DLC y mods.',
        ),
      ).toBeVisible();
      expect(on.queryByText('Actualizaciones')).toBeNull();
    });

    it('one that does not go shows none', async () => {
      start('chosen');
      show(await find((r) => snes('no')(r) && r.status === 'only-library'));
      const on = await block();
      expect(on.queryByRole('checkbox', { name: /^Mod:/ })).toBeNull();
    });

    it('says that their disk is not connected', async () => {
      start('chosen');
      const real = b.gameOnDevices.bind(b);
      b.gameOnDevices = async (game) =>
        (await real(game)).map((on) => ({
          ...on,
          mods_away: true,
          items: on.items.filter((i) => i.part !== 'mods'),
        }));
      show(await find(snes('as-is')));
      expect((await block()).getByText(/no está conectada/)).toBeVisible();
    });
  });
});

describe('the devices that have it', () => {
  const where = (...names: string[]) =>
    useOnDevicesStore.setState({
      devices: names.map((nickname, i) => ({
        id: `dev-${i}`,
        nickname,
        icon: '',
        read: true,
        on: new Set(['g']),
        maybe: new Set<string>(),
        skipped_links: [],
        unknown_folders: [],
      })),
    });
  const line = (locale: 'es' | 'en') =>
    render(
      <I18nProvider locale={locale}>
        <DevicesBlock gameId="g" />
      </I18nProvider>,
    );
  afterEach(() => act(() => useOnDevicesStore.getState().reset()));

  it.each([
    ['es', ['Uno'], 'Está en Uno.'],
    ['es', ['Uno', 'Dos'], 'Está en Uno y Dos.'],
    ['es', ['Uno', 'Dos', 'Tres'], 'Está en Uno, Dos y Tres.'],
    ['en', ['One'], 'It is on One.'],
    ['en', ['One', 'Two'], 'It is on One and Two.'],
    ['en', ['One', 'Two', 'Three'], 'It is on One, Two, and Three.'],
  ] as const)('%s: %j', async (locale, names, text) => {
    start('two');
    where(...names);
    line(locale);
    expect(await screen.findByText(text)).toBeInTheDocument();
  });

  it.each([
    ['es', 'Está en Uno.', 'Otra versión está en Dos.'],
    ['en', 'It is on Uno.', 'Another version is on Dos.'],
  ] as const)(
    '%s: another revision has its own line',
    async (locale, is, other) => {
      start('two');
      where('Uno', 'Dos', 'Tres');
      const [uno, dos, tres] = useOnDevicesStore.getState().devices;
      useOnDevicesStore.setState({
        devices: [
          { ...uno!, on: new Set(['g', 'rev 1']) },
          { ...dos!, on: new Set(['rev 1']) },
          { ...tres!, on: new Set(['another game']) },
        ],
      });
      render(
        <I18nProvider locale={locale}>
          <DevicesBlock gameId="g" others={['rev 1']} />
        </I18nProvider>,
      );
      expect(await screen.findByText(is)).toBeInTheDocument();
      expect(screen.getByText(other)).toBeInTheDocument();
    },
  );

  it('without any there is no line', async () => {
    start('two');
    where();
    line('es');
    await screen.findByRole('region', { name: 'En Mi Anbernic' });
    expect(screen.queryByText(/^Está en /)).toBeNull();
  });
});
