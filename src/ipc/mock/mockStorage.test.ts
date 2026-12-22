import { describe, expect, it } from 'vitest';

import type { BackendError } from '../errors';
import type { MovePreview, OrganizeJobView, StorageView } from '../types';
import { createMockBackend } from './mockBackend';
import type { MockLibraryScenario } from './mockLibraryDb';

const NOW = 1_766_052_000;

const backend = (library: MockLibraryScenario) =>
  createMockBackend({ delayMs: 0, now: NOW, storage: null, library });
type B = ReturnType<typeof backend>;

/** Runs `start` and answers the end of its job. */
async function ended(b: B, start: () => Promise<OrganizeJobView>) {
  let off = () => {};
  const end = new Promise<OrganizeJobView>((r) => {
    void b.onOrganizeChanged(r).then((f) => (off = f));
  });
  await start();
  const view = await end;
  off();
  return view;
}

const idOf = (v: StorageView, title: string) =>
  v.games.find((g) => g.title === title)!.id;
const place = (v: StorageView, title: string) =>
  v.games.find((g) => g.title === title)!.root_id;
const confirmOf = (p: MovePreview) =>
  p.large && {
    bytes: p.large.bytes,
    items: p.large.huge.map((h) => h.item),
  };
async function rejection(p: Promise<unknown>): Promise<BackendError> {
  try {
    await p;
  } catch (e) {
    return e as BackendError;
  }
  throw new Error('expected a rejection');
}

describe('mock storage', () => {
  it('adds up: games, other files and free space', async () => {
    const v = await backend('two-locations').libraryStorage();
    expect(v.locations.map((l) => l.label)).toEqual([
      'Macintosh HD',
      'TinyExt',
    ]);
    for (const l of v.locations) {
      const games = v.games.filter((g) => g.root_id === l.root.id);
      expect(l.games).toBe(games.length);
      expect(l.games_bytes).toBe(games.reduce((n, g) => n + g.bytes, 0));
      expect(l.games_bytes + l.other_bytes! + l.disk!.free).toBe(l.disk!.total);
    }
  });

  it('move_updates_sizes_and_undo_restores', async () => {
    const b = backend('two-locations');
    const before = await b.libraryStorage();
    const [main, tiny] = before.locations;
    const p = await b.planMove([idOf(before, 'Aurora Tales')], tiny!.root.id);
    expect(p.refused).toEqual([]);
    expect(p.enough).toBe(true);
    // 10 GB or more asks first.
    const err = await rejection(b.applyMove(p.plan_id));
    expect(err.code).toBe('large-transfer');
    const end = await ended(b, () => b.applyMove(p.plan_id, confirmOf(p)));
    expect(end.state).toBe('done');
    const after = await b.libraryStorage();
    expect(place(after, 'Aurora Tales')).toBe(tiny!.root.id);
    expect(after.locations[0]!.games_bytes).toBe(main!.games_bytes - p.bytes);
    expect(after.locations[1]!.disk!.free).toBe(tiny!.disk!.free - p.bytes);
    const [job] = await b.jobHistory();
    expect(job!.moved).toEqual({
      from: 'Macintosh HD',
      to: 'TinyExt',
      games: 1,
    });
    await b.organizeUndo(job!.job, false);
    expect(await b.libraryStorage()).toEqual(before);
    expect((await b.jobHistory())[0]!.undone).toBe(true);
  });

  it('says why a game stays', async () => {
    const b = backend('two-locations');
    const v = await b.libraryStorage();
    const p = await b.planMove(
      [
        idOf(v, 'Night Harbor'),
        idOf(v, 'Paper Lanterns'),
        idOf(v, 'Copper Valley'),
      ],
      v.locations[1]!.root.id,
    );
    expect(p.refused.map((r) => r.reason)).toEqual([
      'licence',
      'taken',
      'same-location',
    ]);
    expect(p.legs).toEqual([]);
  });

  it('a paused move goes on with the rest', async () => {
    const b = backend('pause-on-move');
    const v = await b.libraryStorage();
    const p = await b.planMove(
      [idOf(v, 'Aurora Tales'), idOf(v, 'Bright Circuit')],
      v.locations[1]!.root.id,
    );
    const paused = await ended(b, () => b.applyMove(p.plan_id, confirmOf(p)));
    expect(paused.state).toBe('paused');
    expect(paused.report!.resumable_items).toHaveLength(1);
    const end = await ended(b, () => b.organizeResume(paused.job!));
    expect(end.state).toBe('done');
    const after = await b.libraryStorage();
    expect(place(after, 'Bright Circuit')).toBe(v.locations[1]!.root.id);
  });

  it('two locations of one disk give a notice until it is dismissed', async () => {
    const b = backend('one-disk-two-locations');
    const v = await b.libraryStorage();
    expect(v.notices).toHaveLength(1);
    expect(v.locations[0]!.shares_disk_with).toEqual([v.locations[1]!.root.id]);
    const after = await b.dismissDiskNotice(v.notices[0]!.volume_id);
    expect(after.notices).toEqual([]);
  });

  it('a rule names the games that are elsewhere', async () => {
    const b = backend('two-locations');
    const v = await b.libraryStorage();
    const after = await b.setLocationRule('switch', v.locations[1]!.root.id);
    expect(after.misplaced.map((m) => m.system_id)).toEqual(['switch']);
    expect((await b.clearLocationRule('switch')).misplaced).toEqual([]);
  });

  it('offline locations keep their games and take nothing', async () => {
    const b = backend('two-roots');
    const v = await b.libraryStorage();
    const tiny = v.locations[1]!;
    expect(tiny.root.state).toBe('offline');
    expect(tiny.games).toBeGreaterThan(0);
    expect(tiny.disk_seen_at).not.toBeNull();
    const err = await rejection(
      b.planMove([idOf(v, 'Aurora Tales')], tiny.root.id),
    );
    expect(err.code).toBe('location-offline');
  });

  it('old updates and demos can go and come back', async () => {
    const b = backend('two-locations');
    const before = await b.libraryStorage();
    const items = await b.reclaimSuggestions();
    expect(new Set(items.map((i) => i.kind))).toEqual(
      new Set(['old-update', 'demo']),
    );
    const end = await ended(b, () =>
      b.applyReclaim(
        items.map((i) => i.id),
        true,
      ),
    );
    expect(await b.reclaimSuggestions()).toEqual([]);
    await b.organizeUndo(end.job!, false);
    expect(await b.reclaimSuggestions()).toEqual(items);
    expect(await b.libraryStorage()).toEqual(before);
  });

  it('removing a location with games needs the confirmation', async () => {
    const b = backend('two-locations');
    const v = await b.libraryStorage();
    const tiny = v.locations[1]!.root.id;
    const err = await rejection(b.removeLibraryLocation(tiny, false));
    expect(err.code).toBe('root-has-games');
    const home = await b.removeLibraryLocation(tiny, true);
    expect(home.roots.map((r) => r.id)).not.toContain(tiny);
    expect((await b.libraryStorage()).locations).toHaveLength(1);
  });

  it('a second folder of a used disk is refused with its location', async () => {
    const b = backend('two-locations');
    const err = await rejection(b.addLibraryLocation('/Volumes/TinyExt/More'));
    expect(err.code).toBe('disk-has-location');
    expect(err.detail).toBe('TinyExt');
    expect(err.locationId).toBe('root-arcade');
    expect(err.locationPath).toBe('/Volumes/TinyExt/Arcade');
  });

  it('twelve thousand games', async () => {
    const v = await backend('twelve-thousand').libraryStorage();
    expect(v.games.length).toBeGreaterThanOrEqual(12_000);
  });

  it('before the next scan there is no breakdown', async () => {
    const v = await backend('unmeasured').libraryStorage();
    expect(v.locations[0]!.unmeasured).toBe(v.locations[0]!.games);
    expect(v.games.every((g) => !g.measured && g.parts.length === 0)).toBe(
      true,
    );
  });

  it('one duplicates plan names the location of each copy', async () => {
    const plan = await backend('two-locations').dedupePlan(null);
    expect(plan.locations!.map((l) => l.label)).toEqual([
      'Macintosh HD',
      'TinyExt',
    ]);
    const paths = plan.groups.flatMap((g) =>
      g.members.map((m) => m.unit.primary),
    );
    expect(paths.some((p) => p.startsWith('/Volumes/TinyExt/'))).toBe(true);
    expect(paths.some((p) => p.startsWith('/Users/demo/'))).toBe(true);
    const one = await backend('two-locations').dedupePlan('/Users/demo/X');
    expect(one.locations).toBeUndefined();
  });
});
