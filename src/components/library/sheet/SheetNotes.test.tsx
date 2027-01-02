import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import type { GameSheetView } from '@/ipc/types';

import { SheetNotes } from './SheetNotes';

function notes(sheet: Partial<GameSheetView>) {
  render(
    <I18nProvider locale="en">
      <SheetNotes
        sheet={{ notes: {}, ...sheet } as GameSheetView}
        editable
        refreshing={false}
        onRefresh={vi.fn()}
      />
    </I18nProvider>,
  );
}

describe('SheetNotes', () => {
  it('before a refresh, network sources say nothing under «local data only»', () => {
    notes({ notes: { gametdb: 'ok', screenscraper: 'ok', igdb: 'off' } });
    expect(screen.getByRole('status')).toHaveTextContent('Local data only');
    const list = screen.getByRole('list');
    expect(list).toHaveTextContent('GameTDB');
    expect(list).not.toHaveTextContent('ScreenScraper');
    expect(list).not.toHaveTextContent('IGDB');
  });

  it('after a refresh every source note shows', () => {
    notes({
      refreshed_at: 1_700_000_000,
      notes: { gametdb: 'ok', screenscraper: 'ok' },
    });
    expect(screen.getByRole('list')).toHaveTextContent('ScreenScraper');
  });

  it('what the file itself says is no source, and has no line', () => {
    notes({ notes: { gametdb: 'ok', scan: 'ok', user: 'ok' } });
    const lines = screen.getAllByRole('listitem').map((l) => l.textContent);
    expect(lines).toEqual(['GameTDB: done']);
  });
});
