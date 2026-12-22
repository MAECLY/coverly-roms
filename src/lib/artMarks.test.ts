import { describe, expect, it } from 'vitest';

import { LEGACY_MEDIA, MEDIA } from '@/ipc/types';

import { artMark } from './artMarks';

describe('artMark', () => {
  const art = {
    cover: 'present',
    screenshot: 'missing',
    title: 'unsupported',
  } as const;
  it('reads the legacy three as sent', () => {
    expect(artMark({ art }, 'cover')).toBe('present');
    expect(artMark({ art }, 'screenshot')).toBe('missing');
  });
  it('treats a missing key as unsupported', () => {
    expect(artMark({ art }, 'logo')).toBe('unsupported');
    expect(artMark({ art: { ...art, logo: 'kept' } }, 'logo')).toBe('kept');
  });
  it('lists every slot in display order and keeps the legacy three apart', () => {
    expect(MEDIA).toEqual([
      'cover',
      'cover-wide',
      'cover-square',
      'background',
      'logo',
      'icon',
      'screenshot',
      'title',
      'marquee',
      'box-back',
      'box-spine',
      'box-3d',
      'physical',
      'bezel',
    ]);
    expect(LEGACY_MEDIA).toEqual(['cover', 'screenshot', 'title']);
  });
});
