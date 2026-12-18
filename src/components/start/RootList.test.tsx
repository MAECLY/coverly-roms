import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { TooltipProvider } from '@/components/ui/tooltip';
import { I18nProvider } from '@/i18n/I18nProvider';
import type { LibraryRoot } from '@/ipc/types';

import { RootList } from './RootList';

function root(over: Partial<LibraryRoot>): LibraryRoot {
  return {
    id: 'r1',
    path: '/Users/demo/Documents/ROMS',
    state: 'online',
    main: false,
    games: 10,
    bytes: 1,
    last_scan_at: 1,
    writable: true,
    ...over,
  };
}

function list(roots: LibraryRoot[]) {
  const on = { onLocate: vi.fn(), onPick: vi.fn(), onRemove: vi.fn() };
  render(
    <I18nProvider locale="es">
      <TooltipProvider>
        <RootList roots={roots} {...on} />
      </TooltipProvider>
    </I18nProvider>,
  );
  return on;
}

describe('RootList', () => {
  it('offline_root_row_shows_label_and_not_connected', () => {
    list([
      root({
        id: 'arcade',
        label: 'TinyExt',
        path: '/Volumes/TinyExt/Arcade',
        state: 'offline',
        games: 692,
      }),
    ]);
    const row = screen.getByText('TinyExt').closest('li')!;
    expect(within(row).getByText('No conectada')).toBeInTheDocument();
    expect(
      within(row).getByText('/Volumes/TinyExt/Arcade'),
    ).toBeInTheDocument();
    expect(within(row).getByText('692 juegos')).toBeInTheDocument();
  });

  it('missing_root_offers_locate', async () => {
    const on = list([root({ state: 'missing', path: '/Volumes/Old/ROMS' })]);
    expect(screen.getByText('No encontrada')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Localizar…' }));
    expect(on.onLocate).toHaveBeenCalledWith(
      expect.objectContaining({ id: 'r1' }),
    );
  });

  it('ambiguous_root_offers_both_paths', async () => {
    const on = list([
      root({
        state: 'ambiguous',
        path: '/Volumes/SD/ROMS',
        candidates: ['/Volumes/SD/ROMS', '/Volumes/SD 1/ROMS'],
      }),
    ]);
    expect(
      screen.getByText('Hay dos discos iguales: elige cuál'),
    ).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole('button', { name: 'Usar esta: /Volumes/SD 1/ROMS' }),
    );
    expect(on.onPick).toHaveBeenCalledWith(
      expect.objectContaining({ id: 'r1' }),
      '/Volumes/SD 1/ROMS',
    );
  });

  it('empty_root_removable_root_with_games_not', async () => {
    const on = list([
      root({ id: 'full', label: 'Full', games: 3 }),
      root({ id: 'empty', label: 'Empty', path: '/Volumes/E/ROMS', games: 0 }),
      root({
        id: 'main',
        label: 'Main',
        path: '/x/ROMS',
        games: 0,
        main: true,
      }),
    ]);
    const remove = screen.getAllByRole('button', {
      name: /^Quitar de la biblioteca/,
    });
    expect(remove).toHaveLength(1);
    await userEvent.click(remove[0]!);
    expect(on.onRemove).toHaveBeenCalledWith(
      expect.objectContaining({ id: 'empty' }),
    );
    expect(screen.getByText('Principal')).toBeInTheDocument();
  });
});
