import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { TooltipProvider } from '@/components/ui/tooltip';
import { I18nProvider } from '@/i18n/I18nProvider';
import type { LocationStorage } from '@/ipc/types';

import { DiskBar } from './DiskBar';

const GB = 1_000_000_000;
const location = (over: Partial<LocationStorage> = {}): LocationStorage => ({
  root: {
    id: 'a',
    position: 0,
    main: true,
    state: 'online',
    path: '/Volumes/A/ROMs',
    last_path: '/Volumes/A/ROMs',
    label: 'A',
    volume_id: 'v',
    weak: false,
    candidates: [],
    games: 3,
    bytes: 84 * GB,
    last_scan_at: null,
  },
  label: 'A',
  games: 3,
  games_bytes: 84 * GB,
  other_bytes: 610 * GB,
  disk: { total: 994 * GB, free: 300 * GB },
  disk_seen_at: null,
  shares_disk_with: [],
  parts: [],
  unmeasured: 0,
  writable: true,
  ...over,
});

const show = (l: LocationStorage) =>
  render(
    <I18nProvider locale="es">
      <TooltipProvider>
        <DiskBar location={l} />
      </TooltipProvider>
    </I18nProvider>,
  );

describe('DiskBar', () => {
  it('bar_has_a_text_alternative', () => {
    show(location());
    expect(screen.getByRole('img')).toHaveAccessibleName(
      '84 GB de tus juegos, 610 GB de otros archivos, 300 GB libres de 994 GB',
    );
  });

  it('draws each part by its share and keeps the free part empty', () => {
    show(location());
    const parts = [...screen.getByRole('img').children] as HTMLElement[];
    expect(parts.map((p) => p.dataset.part)).toEqual(['games', 'other']);
    expect(parts[0]!.style.width).toBe(`${((84 / 994) * 100).toFixed(3)}%`);
  });

  it('a disk of unknown size shows the figure without a bar', () => {
    show(location({ disk: null, other_bytes: null }));
    expect(screen.queryByRole('img')).toBeNull();
    expect(screen.getByText('84 GB')).toBeInTheDocument();
    expect(screen.getByText(/No se sabe cuánto espacio/)).toBeInTheDocument();
  });
});
