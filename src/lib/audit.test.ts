import { describe, expect, it } from 'vitest';

import { FIXTURE_NOW, generateLibrary } from '@/ipc/mock/fixture';

import { MEDIA } from '@/ipc/types';

import { auditSummary } from './audit';

describe('audit summary', () => {
  it('counts ROMs, missing art and complete ROMs per system', () => {
    const view = generateLibrary({
      seed: 7,
      count: 240,
      root: '/mock/a',
      generation: 1,
      now: FIXTURE_NOW,
    });
    const s = auditSummary(view, view.profile.media);
    expect(s.media).toEqual(view.profile.media);
    expect(s.total.roms).toBe(view.entries.length);
    expect(s.systems.reduce((n, r) => n + r.roms, 0)).toBe(view.entries.length);
    const sys = view.systems.findIndex((x) => x.roms > 0);
    const mine = view.entries.filter((e) => e.system === sys);
    const row = s.systems.find((r) => r.folder === view.systems[sys]!.folder)!;
    expect(row.roms).toBe(mine.length);
    expect(row.missing.cover).toBe(
      mine.filter((e) => e.art.cover === 'missing').length,
    );
    expect(row.complete).toBe(
      mine.filter((e) =>
        view.profile.media.every((m) => e.art[m] !== 'missing'),
      ).length,
    );
    expect(s.systems.every((r) => r.roms > 0)).toBe(true);
  });

  it('has a column for the types that are on, never one per folder of the layout', () => {
    const base = generateLibrary({
      seed: 7,
      count: 240,
      root: '/mock/a',
      generation: 1,
      now: FIXTURE_NOW,
    });
    const view = {
      ...base,
      profile: { ...base.profile, media: [...MEDIA] },
      entries: base.entries.map((e) => ({
        ...e,
        art: { ...e.art, background: 'missing', bezel: 'missing' } as const,
      })),
    };
    expect(auditSummary(view, ['cover', 'background']).media).toEqual([
      'cover',
      'screenshot',
      'title',
      'background',
    ]);
    const legacy = auditSummary(view, ['cover']);
    expect(legacy.media).toEqual(['cover', 'screenshot', 'title']);
    // A bezel nobody asked for never makes a game incomplete.
    expect(legacy.total.complete).toBeGreaterThan(0);
    expect(legacy.total.missing.bezel).toBeUndefined();
  });

  it('keys each row on the canonical system id, and the total on none', () => {
    const view = generateLibrary({
      seed: 7,
      count: 240,
      root: '/mock/a',
      generation: 1,
      now: FIXTURE_NOW,
    });
    const s = auditSummary(view, view.profile.media);
    for (const r of s.systems) {
      const sys = view.systems.find((x) => x.folder === r.folder)!;
      expect(r.system_id).toBe(sys.system_id);
    }
    expect(s.total.system_id).toBeNull();
  });
});
