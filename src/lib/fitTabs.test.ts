import { describe, expect, it } from 'vitest';

import { fitTabs } from './fitTabs';

const ids = ['folders', 'systems', 'date', 'locations', 'all'] as const;
// Spanish widths at 12px: Carpetas, Sistemas, Fecha, Ubicaciones, Todo.
const widths = [58, 58, 40, 76, 34];

describe('fitTabs', () => {
  it('shows_every_tab_when_they_fit', () => {
    expect(fitTabs(ids, widths, 280, 56, 'folders')).toEqual({
      shown: [...ids],
      more: [],
    });
  });

  it('moves_the_last_tabs_into_more_when_they_do_not_fit', () => {
    expect(fitTabs(ids, widths, 232, 56, 'folders')).toEqual({
      shown: ['folders', 'systems', 'date'],
      more: ['locations', 'all'],
    });
  });

  it('keeps_the_active_tab_in_the_row_and_in_order', () => {
    expect(fitTabs(ids, widths, 232, 56, 'all')).toEqual({
      shown: ['folders', 'systems', 'all'],
      more: ['date', 'locations'],
    });
  });

  it('shows_everything_before_it_is_measured', () => {
    expect(fitTabs(ids, [0, 0, 0, 0, 0], 0, 0, 'date')).toEqual({
      shown: [...ids],
      more: [],
    });
  });

  it('never_hides_the_active_tab_even_when_nothing_else_fits', () => {
    expect(fitTabs(ids, widths, 60, 56, 'locations')).toEqual({
      shown: ['locations'],
      more: ['folders', 'systems', 'date', 'all'],
    });
  });
});
