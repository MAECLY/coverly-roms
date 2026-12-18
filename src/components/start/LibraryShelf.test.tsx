import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { TooltipProvider } from '@/components/ui/tooltip';
import { I18nProvider } from '@/i18n/I18nProvider';
import type { ShelfSystem } from '@/ipc/types';

import { LibraryShelf } from './LibraryShelf';
import { SHELF_NARROW, SHELF_WIDE, SPINE_MIN_PX, spineWidths } from './shelf';

const NAMES = { ps4: 'PS4', snes: 'Super Nintendo', gba: 'GBA' };

function shelf(
  systems: ShelfSystem[],
  width: number,
  onOpen = vi.fn(),
  locale: 'en' | 'es' = 'en',
) {
  render(
    <I18nProvider locale={locale}>
      <TooltipProvider>
        <LibraryShelf
          systems={systems}
          names={NAMES}
          onOpen={onOpen}
          width={width}
        />
      </TooltipProvider>
    </I18nProvider>,
  );
  return onOpen;
}

function many(count: number): ShelfSystem[] {
  return Array.from({ length: count }, (_, i) => ({
    id: `sys${i}`,
    games: 100 - i,
  }));
}

describe('LibraryShelf', () => {
  it('proportional_widths', () => {
    const widths = spineWidths([300, 100, 1], 404);
    expect(widths[2]).toBe(SPINE_MIN_PX);
    // 404 - 2 gaps of 2 px - the 8 px minimum = 392, shared 3:1.
    expect(widths[0]).toBeCloseTo(294);
    expect(widths[1]).toBeCloseTo(98);
    shelf(
      [
        { id: 'ps4', games: 300 },
        { id: 'snes', games: 100 },
        { id: 'gba', games: 1 },
      ],
      404,
    );
    const items = screen.getAllByRole('listitem');
    expect(items.map((li) => li.style.width)).toEqual(['294px', '98px', '8px']);
  });

  it('folds_beyond_limit_with_more_spine', async () => {
    const onOpen = shelf(many(30), 1200);
    const buttons = screen.getAllByRole('button');
    expect(buttons).toHaveLength(SHELF_WIDE);
    expect(buttons.at(-1)).toHaveAccessibleName('+7 systems');
    await userEvent.click(buttons.at(-1)!);
    expect(onOpen).toHaveBeenLastCalledWith(null);
  });

  it('folds earlier in a narrow container', () => {
    shelf(many(30), 820);
    expect(screen.getAllByRole('button')).toHaveLength(SHELF_NARROW);
    expect(screen.getAllByRole('button').at(-1)).toHaveAccessibleName(
      '+19 systems',
    );
  });

  it('arrow_keys_move_between_spines', async () => {
    const onOpen = shelf(
      [
        { id: 'ps4', games: 300 },
        { id: 'snes', games: 100 },
        { id: 'gba', games: 50 },
      ],
      600,
    );
    const [first, second, third] = screen.getAllByRole('button');
    // One Tab stop for the whole shelf.
    expect(first).toHaveAttribute('tabindex', '0');
    expect(second).toHaveAttribute('tabindex', '-1');
    await userEvent.tab();
    expect(first).toHaveFocus();
    await userEvent.keyboard('{ArrowRight}');
    expect(second).toHaveFocus();
    await userEvent.keyboard('{End}');
    expect(third).toHaveFocus();
    await userEvent.keyboard('{ArrowLeft}');
    expect(second).toHaveFocus();
    await userEvent.keyboard('{Enter}');
    expect(onOpen).toHaveBeenCalledWith('snes');
  });

  it('spine_label_has_count', () => {
    shelf([{ id: 'ps4', games: 1212 }], 600, vi.fn(), 'es');
    expect(
      screen.getByRole('button', { name: 'PS4: 1212 juegos' }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('list', { name: 'Sistemas de la biblioteca' }),
    ).toBeInTheDocument();
  });
});
