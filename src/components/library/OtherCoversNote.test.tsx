import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import type { LocationView } from '@/ipc/types';
import { COVERS_NOTE_KEY } from '@/lib/coversNote';
import { useLibraryStore } from '@/stores/libraryStore';
import { twoLocationView } from '@/test/twoLocations';

import { OtherCoversNote } from './OtherCoversNote';

const covers = { layout: 'anbernic-stock', name: 'Anbernic', games: 1200 };

function locations(patch: Partial<LocationView> = {}): LocationView[] {
  const [main, tiny] = twoLocationView().locations;
  return [{ ...main!, other_covers: covers, ...patch }, tiny!];
}

const show = (list: LocationView[]) =>
  render(
    <I18nProvider locale="es">
      <OtherCoversNote locations={list} />
    </I18nProvider>,
  );

describe('OtherCoversNote', () => {
  beforeEach(() => localStorage.removeItem(COVERS_NOTE_KEY));
  afterEach(() => vi.restoreAllMocks());

  it('says which covers the library does not show, and why', () => {
    show(locations());
    expect(screen.getByRole('status')).toHaveTextContent(
      /Portadas de Macintosh HD guardadas con el formato Anbernic: 1.?200\. La biblioteca no lee ese formato/,
    );
  });

  it('opens that folder with the layout that finds them', async () => {
    const open = vi.fn().mockResolvedValue(undefined);
    const real = useLibraryStore.getState().open;
    useLibraryStore.setState({ open });
    show(locations());
    await userEvent.click(
      screen.getByRole('button', { name: 'Abrir la carpeta con sus portadas' }),
    );
    expect(open).toHaveBeenCalledWith('/Users/me/ROMS', 'anbernic-stock');
    useLibraryStore.setState({ open: real });
  });

  it('stays closed for that location, not for another one', async () => {
    const first = show(locations());
    await userEvent.click(screen.getByRole('button', { name: 'Descartar' }));
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
    first.unmount();
    const again = show(locations());
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
    again.unmount();
    show(locations({ id: 'loc-new' }));
    expect(screen.getByRole('status')).toBeInTheDocument();
  });

  it('says nothing without such covers or with the drive away', () => {
    const one = show(twoLocationView().locations);
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
    one.unmount();
    show(locations({ state: 'offline' }));
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
  });
});
