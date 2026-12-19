import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import type { CandidateView } from '@/ipc/types';
import { isChosen } from '@/lib/sheet';

import { ArtGallery, type GalleryTiles } from './ArtGallery';

const cand = (
  index: number,
  over: Partial<CandidateView> = {},
): CandidateView => ({
  index,
  source: 'steamgriddb',
  name: `Logo ${index}`,
  regions: [],
  kind: 'title-exact',
  score: 1,
  confidence: 1,
  votes: null,
  origin: null,
  reason: null,
  size: [1600, 600],
  author: index === 1 ? 'lantern' : 'harbor',
  ...over,
});

const tiles = (over: Partial<GalleryTiles> = {}): GalleryTiles => ({
  pending: null,
  inUse: null,
  pressed: true,
  kept: true,
  disabled: false,
  candidateRef: () => undefined,
  replaceRef: { current: null },
  onPick: vi.fn(),
  onConfirm: vi.fn(),
  onCancel: vi.fn(),
  onConfirmKey: vi.fn(),
  ...over,
});

describe('gallery marks (tanda B §8.4)', () => {
  it('matches the kept choice by source, author and size', () => {
    const kept = {
      source: 'steamgriddb',
      author: 'lantern',
      size: [1600, 600] as [number, number],
    };
    expect(isChosen(cand(1), kept)).toBe(true);
    expect(isChosen(cand(2), kept)).toBe(false);
    expect(isChosen(cand(1, { size: [800, 300] }), kept)).toBe(false);
    expect(isChosen(cand(1, { source: 'libretro' }), kept)).toBe(false);
    // The SteamGridDB asset id wins when both name one.
    expect(
      isChosen(cand(2, { asset_id: 9 }), {
        source: 'steamgriddb',
        asset_id: 9,
      }),
    ).toBe(true);
    expect(isChosen(cand(1, { asset_id: 8 }), { ...kept, asset_id: 9 })).toBe(
      false,
    );
    // A choice with nothing to tell candidates apart marks none.
    expect(isChosen(cand(1), { source: 'steamgriddb' })).toBe(false);
    expect(isChosen(cand(1), null)).toBe(false);
  });

  it('chosen_tile_is_marked', () => {
    render(
      <I18nProvider locale="es">
        <ArtGallery
          label="Candidatas"
          kind="entry"
          generation={1}
          entryId={0}
          media="logo"
          items={[cand(1), cand(2)]}
          order={['steamgriddb']}
          tiles={tiles({
            chosen: {
              source: 'steamgriddb',
              author: 'lantern',
              size: [1600, 600],
            },
          })}
          sgdb={null}
        />
      </I18nProvider>,
    );
    const chosen = document.querySelectorAll('[data-chosen]');
    expect(chosen).toHaveLength(1);
    expect(chosen[0]).toHaveAccessibleName(/Logo 1/);
    expect(screen.getAllByText('Elegida')).toHaveLength(1);
  });
});
