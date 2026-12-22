import { describe, expect, it } from 'vitest';

import { MEDIA, type LibraryView, type Media } from '@/ipc/types';

import { shownArtTypes } from './artGroups';

const view = (media: Media[]) => ({ profile: { media } }) as LibraryView;

describe('shownArtTypes (N18)', () => {
  it('is the three every view knows, plus the active ones the layout stores', () => {
    expect(shownArtTypes(view([...MEDIA]), ['cover', 'bezel', 'background']))
      // In display order, whatever the order in the settings.
      .toEqual(['cover', 'screenshot', 'title', 'background', 'bezel']);
  });

  it('adds nothing the layout cannot store, nor anything off', () => {
    expect(shownArtTypes(view(['cover']), ['cover', 'background'])).toEqual([
      'cover',
      'screenshot',
      'title',
    ]);
    expect(shownArtTypes(view([...MEDIA]), [])).toEqual([
      'cover',
      'screenshot',
      'title',
    ]);
  });
});
