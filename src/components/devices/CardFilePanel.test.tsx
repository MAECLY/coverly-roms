import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { createMockBackend } from '@/ipc/mock/mockBackend';
import type { MockDevicesScenario } from '@/ipc/mock/mockDevices';
import type { CardFile } from '@/ipc/types';
import { resetDevicesStore, useDevicesStore } from '@/stores/devicesStore';

import { CardFileNotice, CardFilePanel } from './CardFilePanel';

afterEach(() => {
  act(resetDevicesStore);
  setBackend(null);
});

function Host({ notice, reading }: { notice: boolean; reading: boolean }) {
  const device = useDevicesStore((s) => s.view?.devices[0]);
  if (!device) return null;
  return notice ? (
    <CardFileNotice device={device} reading={reading} />
  ) : (
    <CardFilePanel device={device} reading={reading} onClose={() => {}} />
  );
}

async function open(
  devices: MockDevicesScenario,
  { file = {} as Partial<CardFile>, notice = false, reading = false } = {},
) {
  const b = createMockBackend({ delayMs: 0, storage: null, devices });
  const list = b.listDevices.bind(b);
  b.listDevices = async () => {
    const v = await list();
    const [d, ...rest] = v.devices;
    return {
      ...v,
      devices: [{ ...d!, card_file: { ...d!.card_file, ...file } }, ...rest],
    };
  };
  setBackend(b);
  await useDevicesStore.getState().load();
  render(
    <I18nProvider locale="es">
      <Host notice={notice} reading={reading} />
    </I18nProvider>,
  );
  return {
    act: vi.spyOn(b, 'deviceCardFile'),
    answer: vi.spyOn(b, 'answerDevice'),
  };
}
const names = () =>
  within(screen.getByRole('dialog'))
    .getAllByRole('button')
    .map((x) => x.textContent || x.getAttribute('aria-label'));
const press = (name: string) =>
  userEvent.click(screen.getByRole('button', { name }));

describe('«Ficha de la tarjeta»', () => {
  it.each([
    ['ok', /^Actualizada .+\. Ocupa 1,6 MB\.$/, 'Actualizar', true],
    [
      'damaged',
      'La ficha está dañada. Al actualizarla se arregla.',
      'Actualizar',
      true,
    ],
    ['absent', 'Esta tarjeta no tiene ficha.', 'Guardarla', false],
    ['gone', 'La ficha ya no está en la tarjeta.', 'Crearla otra vez', false],
    [
      'newer',
      'Esta tarjeta la preparó una versión más nueva de Coverly.',
      null,
      false,
    ],
    [
      'foreign',
      'La tarjeta ya tiene algo llamado .coverly que no es de Coverly. No lo tocaremos.',
      null,
      false,
    ],
    [null, 'Conecta Mi Anbernic para ver su ficha.', null, false],
  ] as const)('%s', async (state, text, write, deletes) => {
    await open('two', { file: { state } });
    expect(screen.getByText(text)).toBeInTheDocument();
    expect(names().includes('Borrar la ficha')).toBe(deletes);
    for (const n of ['Actualizar', 'Guardarla', 'Crearla otra vez'])
      expect(names().includes(n)).toBe(n === write);
  });

  it.each([
    [
      'full',
      'La tarjeta está llena. La ficha no se pudo actualizar; tus juegos están bien.',
    ],
    [
      'read-only',
      'No se puede escribir en la tarjeta. Mira su pestaña de bloqueo, si sus archivos son de otro usuario, o si está dañada y hay que repararla.',
    ],
    [
      'failed',
      'La ficha de la tarjeta no se pudo actualizar. Tus juegos están bien.',
    ],
  ] as const)('%s is said here and in the screen', async (problem, text) => {
    await open('two', { file: { problem } });
    expect(screen.getByText(text)).toBeInTheDocument();
  });

  it('a problem is a notice too', async () => {
    await open('file-full', { notice: true });
    expect(screen.getByText(/^La tarjeta está llena\./)).toBeInTheDocument();
  });

  it('deleting asks nothing', async () => {
    const { act } = await open('two');
    await press('Borrar la ficha');
    expect(act).toHaveBeenCalledWith('dev-1', 'delete');
    expect(
      await screen.findByText('Esta tarjeta no tiene ficha.'),
    ).toBeInTheDocument();
  });

  it('it can be updated, and not used', async () => {
    const { act } = await open('two');
    await press('Actualizar');
    expect(act).toHaveBeenLastCalledWith('dev-1', 'update');
    await press('No usar ficha en esta tarjeta');
    expect(act).toHaveBeenLastCalledWith('dev-1', 'off');
  });

  it('while it reads nothing that writes can be pressed', async () => {
    await open('two', { reading: true });
    for (const name of ['Actualizar', 'Borrar la ficha'])
      expect(screen.getByRole('button', { name })).toBeDisabled();
  });

  it.each([false, true])(
    'after an answer it names the card and three games before writing (notice: %s)',
    async (notice) => {
      const { act, answer } = await open('file-answered', { notice });
      await press('Guardarla');
      expect(act).not.toHaveBeenCalled();
      const ask = within(
        screen.getByRole('group', {
          name: 'Vas a escribir en esta tarjeta. ¿Es Mi Anbernic?',
        }),
      );
      expect(
        ask.getByText(
          /^\d+ GB\. Tiene Aurora Circuit, Bright Garden y Copper Harbor\.$/,
        ),
      ).toBeInTheDocument();
      await press('No');
      expect(act).not.toHaveBeenCalled();
      expect(answer).not.toHaveBeenCalled();

      await press('Guardarla');
      await press('Sí, es esta');
      await waitFor(() => expect(act).toHaveBeenCalledWith('dev-1', 'create'));
      expect(answer).toHaveBeenCalledWith('dev-1', 'confirm');
      expect(answer.mock.invocationCallOrder[0]).toBeLessThan(
        act.mock.invocationCallOrder[0]!,
      );
    },
  );

  it('and before deleting: it is the same door', async () => {
    const { act } = await open('file-answered', { file: { state: 'ok' } });
    await press('Borrar la ficha');
    expect(act).not.toHaveBeenCalled();
    await press('Sí, es esta');
    await waitFor(() => expect(act).toHaveBeenCalledWith('dev-1', 'delete'));
  });

  it('if the answer is refused nothing is written, and it is said', async () => {
    const { act, answer } = await open('file-answered');
    answer.mockRejectedValue(
      Object.assign(new Error('x'), { code: 'device-changed' }),
    );
    await press('Guardarla');
    await press('Sí, es esta');
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(act).not.toHaveBeenCalled();
  });
});
