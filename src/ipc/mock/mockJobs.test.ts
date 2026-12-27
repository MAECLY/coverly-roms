import { describe, expect, it } from 'vitest';

import { MemoryStorage } from '@/test/storage';

import type { FillRequest, JobState, JobView } from '../types';
import { FIXTURE_NOW } from './fixture';
import {
  createMockBackend,
  MOCK_LIBRARIES,
  type MockBackend,
  type MockOptions,
} from './mockBackend';
import {
  MOCK_PAUSE_DETAIL,
  MOCK_SGDB_REFUSED_WARNING,
  mockClass,
  mockFailure,
} from './mockJobs';

const SMALL = MOCK_LIBRARIES[1].path;
const REQUEST: FillRequest = {
  entry_ids: null,
  media: ['cover'],
  strategy: 'rom-region',
  regions: ['rom', 'world', 'usa', 'europe', 'japan'],
  overwrite: 'never',
};

async function opened(options: MockOptions = {}) {
  const b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    pauseAfter: null,
    ...options,
  });
  const view = await b.openLibrary(SMALL);
  return { b, view };
}

/** The next job view in `state` (register before the action). */
function next(b: MockBackend, state: JobState): Promise<JobView> {
  return new Promise((resolve) => {
    void b.onJobChanged((v) => {
      if (v.state === state) resolve(v);
    });
  });
}

async function planned(b: MockBackend, generation: number, request = REQUEST) {
  const done = next(b, 'planned');
  const job = await b.startFill(generation, request);
  expect(job.state).toBe('gathering');
  return done;
}

describe('mock fill jobs', () => {
  it('plans every missing cover with deterministic auto, review and none', async () => {
    const { b, view } = await opened();
    const progress: number[] = [];
    await b.onJobProgress((p) => progress.push(p.done));
    const v = await planned(b, view.generation);
    const missing = view.entries.filter((e) => e.art.cover === 'missing');
    const count = (c: string) =>
      missing.filter((e) => mockClass(e.id, 'cover') === c).length;
    expect(v.plan?.totals).toEqual({
      auto: count('auto'),
      review: count('review'),
      none: count('none'),
      not_searched: 0,
    });
    expect(progress[0]).toBe(0);
    const items = await b.fillJobItems(v.id, 'all');
    expect(items).toHaveLength(missing.length);
  });

  it('plans only the given entries', async () => {
    const { b, view } = await opened();
    const ids = view.entries
      .filter((e) => e.art.cover === 'missing')
      .slice(0, 3)
      .map((e) => e.id);
    const v = await planned(b, view.generation, {
      ...REQUEST,
      entry_ids: [...ids, ids[0]!, 99_999],
    });
    const items = await b.fillJobItems(v.id, 'all');
    expect(items.map((i) => i.entry_id)).toEqual(ids);
  });

  it('writes auto and decided review items, lists failures and updates the library', async () => {
    const { b, view } = await opened();
    const updated: number[] = [];
    await b.onEntriesUpdated((u) =>
      updated.push(...u.entries.map((e) => e.id)),
    );
    const v = await planned(b, view.generation);
    const review = await b.fillJobItems(v.id, 'review');
    expect(review.length).toBeGreaterThan(1);
    const picked = review[0]!;
    await b.decideFill(v.id, [
      { index: picked.index, choice: 'pick', candidate: 1 },
      { index: review[1]!.index, choice: 'skip' },
    ]);
    const done = next(b, 'done');
    await b.runFill(v.id);
    const result = (await done).result!;
    const autos = await b.fillJobItems(v.id, 'auto');
    const failing = autos.filter(
      (i) => mockFailure(i.entry_id!) !== null,
    ).length;
    expect(result.filled).toBe(autos.length - failing + 1);
    const none = await b
      .fillJobItems(v.id, 'all')
      .then((all) => all.filter((i) => i.action === 'none'));
    expect(result.no_art + result.failed).toBe(failing + none.length);
    expect(result.skipped).toBe(1);
    expect(result.covers).toEqual({
      games: v.plan!.totals.auto + v.plan!.totals.review + none.length,
      filled: result.filled,
    });
    expect(await b.fillJobItems(v.id, 'failed')).toHaveLength(failing);
    expect(updated).toContain(picked.entry_id);
    const art = await b.readArt(view.generation, picked.entry_id!, 'cover');
    expect(art.mime).toBe('image/svg+xml');
    const skipped = (await b.fillJobItems(v.id, 'review')).find(
      (i) => i.index === review[1]!.index,
    );
    expect(skipped?.outcome?.status).toBe('skipped');
  });

  /** libretro down, SteamGridDB with a key: covers have who to ask. */
  async function halfDown() {
    const { b, view } = await opened({ sources: 'down-once' });
    await b.setCredential('steamgriddb-api-key', 'good');
    const { sources } = (await b.getSettings()).settings;
    await b.updateSettings({
      sources: {
        order: sources.order.map((s) => ({
          ...s,
          enabled: s.id === 'libretro' || s.id === 'steamgriddb',
        })),
      },
    });
    const v = await planned(b, view.generation, {
      ...REQUEST,
      media: ['cover', 'screenshot'],
    });
    const done = next(b, 'done');
    await b.runFill(v.id);
    return { b, view, planned: v, done: await done };
  }
  const asked = (v: JobView) => {
    const { auto, review, none } = v.plan!.totals;
    return auto + review + none;
  };
  const counted = (v: JobView) => {
    const t = v.result!;
    const gaps = [...t.not_searched, ...t.not_searched_in];
    return (
      gaps.reduce((n, g) => n + g.count, 0) +
      t.filled +
      t.replaced +
      t.review +
      t.failed +
      t.no_art +
      t.not_offered +
      t.skipped +
      t.existing +
      t.not_done
    );
  };

  it('counts what was not searched, and searches only that', async () => {
    const { b, view, planned: p, done } = await halfDown();
    const t = done.result!;
    expect(t.from).toEqual(['steamgriddb']);
    expect(t.not_searched).toEqual([
      { sources: ['libretro'], count: expect.any(Number) },
    ]);
    expect(counted(done)).toBe(asked(p));
    expect(await b.checkFillSources(done.id, ['libretro'])).toEqual([
      { source: 'libretro', answers: true, asked_at: FIXTURE_NOW },
    ]);
    const waiting = [...t.not_searched, ...t.not_searched_in].reduce(
      (n, g) => n + g.count,
      0,
    );
    const again = await planned(b, view.generation, {
      ...REQUEST,
      media: ['cover', 'screenshot'],
      pending: { job: done.id, sources: ['libretro'] },
    });
    expect(asked(again)).toBe(waiting);
    await expect(
      b.startFill(view.generation, {
        ...REQUEST,
        pending: { job: done.id, sources: ['libretro'] },
      }),
    ).rejects.toMatchObject({ code: 'stale-job' });
  });

  it('writes what is reviewed after the job in a journal of its own', async () => {
    const { b, view } = await opened();
    const v = await planned(b, view.generation);
    let end = next(b, 'done');
    await b.runFill(v.id);
    const first = await end;
    const [item] = await b.fillJobItems(v.id, 'review');
    await expect(b.runFill(v.id)).rejects.toMatchObject({
      code: 'nothing-to-write',
    });
    const [auto] = await b.fillJobItems(v.id, 'auto');
    await expect(
      b.decideFill(v.id, [{ index: auto!.index, choice: 'accept' }]),
    ).rejects.toMatchObject({ code: 'bad-request' });
    const said = await b.decideFill(v.id, [
      { index: item!.index, choice: 'accept' },
    ]);
    expect(said.ready).toBe(1);
    end = next(b, 'done');
    await b.runFill(v.id);
    const last = await end;
    expect(last.ready).toBe(0);
    expect(last.result!.filled).toBe(first.result!.filled + 1);
    expect(last.result!.review).toBe(first.result!.review - 1);
    expect(last.journals).toHaveLength(2);
    expect((await b.undoLastJob(view.generation)).removed).toBe(1);
  });

  it('pauses once with a rate limit and resumes into the same journal', async () => {
    const { b, view } = await opened({ pauseAfter: 3 });
    const v = await planned(b, view.generation);
    const paused = next(b, 'paused');
    await b.runFill(v.id);
    const p = await paused;
    expect(p.paused).toEqual({
      phase: 'apply',
      kind: 'rate-limit',
      detail: MOCK_PAUSE_DETAIL,
    });
    expect(p.journals).toHaveLength(1);
    await expect(b.undoLastJob(view.generation)).rejects.toMatchObject({
      code: 'job-running',
    });
    const done = next(b, 'done');
    await b.resumeFill(v.id);
    expect((await done).journals).toEqual(p.journals);
    expect(await b.jobHistory()).toHaveLength(1);
  });

  it.each([
    ['the same root again', SMALL],
    ['another root', MOCK_LIBRARIES[0].path],
  ])(
    'a resumed job never writes into a library opened since (%s)',
    async (_name, path) => {
      const { b, view } = await opened({ pauseAfter: 3 });
      const v = await planned(b, view.generation);
      const paused = next(b, 'paused');
      await b.runFill(v.id);
      await paused;
      const other = await b.openLibrary(path);
      await b.exportAudit(other.generation, 'json');
      const updated: number[] = [];
      await b.onEntriesUpdated((u) => updated.push(u.generation));
      const done = next(b, 'done');
      await b.resumeFill(v.id);
      expect((await done).result!.filled).toBeGreaterThan(3);
      await b.exportAudit(other.generation, 'json');
      expect(b.exports[1]!.text).toBe(b.exports[0]!.text);
      expect(updated).toEqual([view.generation]);
    },
  );

  it('undo restores the marks and history shows it undone', async () => {
    const { b, view } = await opened();
    const v = await planned(b, view.generation);
    const done = next(b, 'done');
    await b.runFill(v.id);
    const result = (await done).result!;
    const undo = await b.undoLastJob(view.generation);
    expect(undo.removed).toBe(result.filled);
    expect(undo.entries.every((e) => e.art.cover === 'missing')).toBe(true);
    expect((await b.jobHistory())[0]?.undone).toBe(true);
    await expect(b.undoLastJob(view.generation)).rejects.toMatchObject({
      code: 'nothing-to-undo',
    });
  });

  it('refuses a second job while one runs, stale libraries and bad requests', async () => {
    const { b, view } = await opened();
    const done = next(b, 'planned');
    await b.startFill(view.generation, REQUEST);
    await expect(b.startFill(view.generation, REQUEST)).rejects.toMatchObject({
      code: 'job-running',
    });
    await expect(b.undoLastJob(view.generation)).rejects.toMatchObject({
      code: 'job-running',
    });
    const v = await done;
    await expect(
      b.startFill(view.generation + 1, REQUEST),
    ).rejects.toMatchObject({ code: 'stale-library' });
    await expect(
      b.startFill(view.generation, { ...REQUEST, regions: ['mars' as 'usa'] }),
    ).rejects.toMatchObject({ code: 'bad-request' });
    await expect(b.resumeFill(v.id)).rejects.toMatchObject({
      code: 'bad-request',
    });
    await expect(b.runFill(v.id + 1)).rejects.toMatchObject({
      code: 'stale-job',
    });
  });

  it('refuses decisions the real backend refuses, recording none of them', async () => {
    const { b, view } = await opened();
    const v = await planned(b, view.generation);
    const review = (await b.fillJobItems(v.id, 'review'))[0]!;
    const none = (await b.fillJobItems(v.id, 'all')).find(
      (i) => i.action === 'none',
    )!;
    const last = review.candidates.length;
    await expect(
      b.decideFill(v.id, [
        { index: review.index, choice: 'accept' },
        { index: review.index, choice: 'pick', candidate: last },
      ]),
    ).rejects.toMatchObject({ code: 'bad-request' });
    await expect(
      b.decideFill(v.id, [{ index: none.index, choice: 'accept' }]),
    ).rejects.toMatchObject({ code: 'bad-request' });
    await expect(
      b.decideFill(v.id, [{ index: none.index, choice: 'skip' }]),
    ).rejects.toMatchObject({ code: 'bad-request' });
    expect((await b.fillJob())?.decided).toBe(0);
    const ok = await b.decideFill(v.id, [
      { index: review.index, choice: 'pick', candidate: last - 1 },
    ]);
    expect(ok.decided).toBe(1);
  });

  it('changes, sets from file and removes art from the drawer', async () => {
    const { b, view } = await opened();
    const e = view.entries.find((x) => x.art.cover === 'missing')!;
    await expect(
      b.setEntryArt(view.generation, e.id, 'cover', 0),
    ).rejects.toMatchObject({ code: 'bad-request' });
    const cands = await b.entryCandidates(view.generation, e.id, 'cover');
    expect(cands).toHaveLength(3);
    const art = await b.entryCandidateArt(view.generation, e.id, 'cover', 1);
    expect(art.mime).toBe('image/svg+xml');
    const [set] = await b.setEntryArt(view.generation, e.id, 'cover', 1);
    expect(set?.art.cover).toBe('present');
    const [removed] = await b.removeEntryArt(view.generation, e.id, 'cover');
    expect(removed?.art.cover).toBe('missing');
    await expect(
      b.removeEntryArt(view.generation, e.id, 'cover'),
    ).rejects.toMatchObject({ code: 'art-missing' });
    const undo = await b.undoLastJob(view.generation);
    expect(undo.restored).toBe(1);
    expect(undo.entries[0]?.art.cover).toBe('present');
    expect(
      await b.setEntryArtFromFile(view.generation, e.id, 'title'),
    ).not.toBeNull();
    const cancel = await opened({ pick: 'cancel' });
    await expect(
      cancel.b.setEntryArtFromFile(cancel.view.generation, e.id, 'cover'),
    ).resolves.toBeNull();
    const bad = await opened({ pick: 'not-image' });
    await expect(
      bad.b.setEntryArtFromFile(bad.view.generation, e.id, 'cover'),
    ).rejects.toMatchObject({ code: 'bad-image' });
  });

  it('exports the audit and the job report as formula-safe text', async () => {
    const { b, view } = await opened();
    expect(await b.exportAudit(view.generation, 'csv')).toBe(
      'coverly-audit.csv',
    );
    const audit = b.exports[0]!.text;
    expect(audit.split('\n')[0]).toBe(
      'system,folder,rel_path,stem,size,modified,cover,screenshot,title,background,logo',
    );
    expect(audit.split('\n')).toHaveLength(view.entries.length + 2);
    const v = await planned(b, view.generation);
    await expect(b.exportJobReport(v.id, 'csv')).rejects.toMatchObject({
      code: 'bad-request',
    });
    const done = next(b, 'done');
    await b.runFill(v.id);
    await done;
    expect(await b.exportJobReport(v.id, 'json')).toBe(
      `coverly-job-${v.id}.json`,
    );
    expect(JSON.parse(b.exports[1]!.text)).toHaveProperty('items');
  });
});
describe('mock drawer search', () => {
  it('lists candidates for a typed title, writes the pick and remembers it', async () => {
    const b = createMockBackend({
      delayMs: 0,
      now: FIXTURE_NOW,
      storage: null,
    });
    const view = await b.openLibrary(MOCK_LIBRARIES[1].path);
    const entry = view.entries.find((e) => e.art.cover === 'missing')!;
    const found = await b.searchEntryArt(
      view.generation,
      entry.id,
      'cover',
      '  Golden Sun ',
    );
    expect(found.map((c) => c.name)).toEqual([
      'Golden Sun (USA)',
      'Golden Sun (Europe)',
      'Golden Sun (Japan)',
    ]);
    const art = await b.entrySearchArt(view.generation, entry.id, 'cover', 1);
    expect(art.mime).toBe('image/svg+xml');
    const updates = await b.setEntryArtFromSearch(
      view.generation,
      entry.id,
      'cover',
      1,
    );
    expect(updates[0]!.art.cover).toBe('present');
    const id = await b.identifyEntry(view.generation, entry.id);
    expect(id).toMatchObject({
      method: 'manual',
      canonical: 'Golden Sun (Europe)',
      confidence: 1,
    });
    await b.clearIdentityOverride(view.generation, entry.id);
    expect((await b.identifyEntry(view.generation, entry.id)).method).not.toBe(
      'manual',
    );
  });

  it('refuses empty, control-character and overlong queries', async () => {
    const b = createMockBackend({
      delayMs: 0,
      now: FIXTURE_NOW,
      storage: null,
    });
    const view = await b.openLibrary(MOCK_LIBRARIES[1].path);
    for (const q of ['', '   ', 'a\u0007b', 'x'.repeat(121)]) {
      await expect(
        b.searchEntryArt(view.generation, 0, 'cover', q),
      ).rejects.toMatchObject({ code: 'bad-request' });
    }
    await expect(
      b.setEntryArtFromSearch(view.generation, 0, 'cover', 0),
    ).rejects.toMatchObject({ code: 'bad-request' });
  });
});

describe('mock fill sources', () => {
  it('popularity with SteamGridDB ready picks voted grids and says why', async () => {
    const { b, view } = await opened({ storage: new MemoryStorage() });
    await b.updateSettings({
      sources: {
        order: [
          { id: 'libretro', enabled: true },
          { id: 'steamgriddb', enabled: true },
          { id: 'screenscraper', enabled: false },
        ],
      },
    });
    await b.setCredential('steamgriddb-api-key', 'sk');
    const v = await planned(b, view.generation, {
      ...REQUEST,
      strategy: 'popularity',
    });
    const items = await b.fillJobItems(v.id, 'all');
    // Variant (beta) items keep their own reason, as in Rust (D22).
    const chosen = items
      .filter((i) => i.action !== 'none' && i.note === null)
      .map((i) => i.candidates[0]!);
    expect(chosen.length).toBeGreaterThan(0);
    expect(
      chosen.every((c) => c.source === 'steamgriddb' && c.votes !== null),
    ).toBe(true);
    expect(chosen.every((c) => c.reason?.why === 'votes')).toBe(true);
    const first = items.find((i) => i.action !== 'none')!;
    expect(first.candidates.map((c) => c.index)).toEqual(
      first.candidates.map((_, n) => n),
    );
    expect(first.candidates.slice(1).every((c) => c.reason === null)).toBe(
      true,
    );
    expect(first.candidates[0]!.origin).toMatch(/^game \d+ · grid \d+$/);
  });

  it('without a SteamGridDB key, popularity explains consensus and priority explains source order', async () => {
    const { b, view } = await opened({ storage: new MemoryStorage() });
    // Enabled but no key stored: not ready, so libretro only.
    await b.updateSettings({
      sources: {
        order: [
          { id: 'libretro', enabled: true },
          { id: 'steamgriddb', enabled: true },
          { id: 'screenscraper', enabled: false },
        ],
      },
    });
    const cases = [
      ['popularity', 'consensus'],
      ['priority', 'source-order'],
      ['rom-region', 'region'],
    ] as const;
    for (const [strategy, why] of cases) {
      const v = await planned(b, view.generation, { ...REQUEST, strategy });
      const items = await b.fillJobItems(v.id, 'all');
      const chosen = items
        .filter((i) => i.action !== 'none' && i.note === null)
        .map((i) => i.candidates[0]!);
      expect(chosen.length).toBeGreaterThan(0);
      expect(
        chosen.every((c) => c.source === 'libretro' && c.votes === null),
      ).toBe(true);
      expect(chosen.some((c) => c.reason?.why === why)).toBe(true);
      await b.cancelFill(v.id);
    }
  });

  it('a refused SteamGridDB key skips the source with one warning, like Rust', async () => {
    const { b, view } = await opened({ storage: new MemoryStorage() });
    await b.updateSettings({
      sources: {
        order: [
          { id: 'libretro', enabled: true },
          { id: 'steamgriddb', enabled: true },
          { id: 'screenscraper', enabled: false },
        ],
      },
    });
    await b.setCredential('steamgriddb-api-key', 'bad-key');
    expect(await b.testSourceKey('steamgriddb')).toBe('invalid');
    const v = await planned(b, view.generation, {
      ...REQUEST,
      strategy: 'popularity',
    });
    expect(v.plan?.warnings).toEqual([MOCK_SGDB_REFUSED_WARNING]);
    // As data too, for the notice that links to the SteamGridDB card.
    expect(v.plan?.troubles).toEqual([{ source: 'steamgriddb', kind: 'auth' }]);
    // And the card says so, like Rust's `note_troubles` after a gather.
    const refusedCard = (await b.integrationsView()).find(
      (c) => c.id === 'steamgriddb',
    );
    expect(refusedCard?.state).toBe('error');
    expect(refusedCard?.reason).toEqual({ kind: 'check', detail: 'invalid' });
    const items = await b.fillJobItems(v.id, 'all');
    expect(
      items.every((i) => i.candidates.every((c) => c.source !== 'steamgriddb')),
    ).toBe(true);
    await b.cancelFill(v.id);
    // A good key again: the grids are back and nothing is said.
    await b.setCredential('steamgriddb-api-key', 'sk');
    const ok = await planned(b, view.generation, {
      ...REQUEST,
      strategy: 'popularity',
    });
    expect(ok.plan?.warnings).toEqual([]);
    // Rust leaves `troubles` out when no source refused.
    expect(ok.plan && 'troubles' in ok.plan).toBe(false);
    // SteamGridDB answered this run: its card is connected.
    expect(
      (await b.integrationsView()).find((c) => c.id === 'steamgriddb')?.state,
    ).toBe('connected');
    const again = await b.fillJobItems(ok.id, 'all');
    expect(
      again.some((i) => i.candidates.some((c) => c.source === 'steamgriddb')),
    ).toBe(true);
  });

  it('the drawer list explains its first candidate only', async () => {
    const { b, view } = await opened({ storage: new MemoryStorage() });
    const list = await b.entryCandidates(view.generation, 0, 'cover');
    expect(list[0]!.reason).toEqual({ why: 'better-match' });
    expect(list.slice(1).every((c) => c.reason === null)).toBe(true);
    const found = await b.searchEntryArt(view.generation, 0, 'cover', 'Zelda');
    expect(found.every((c) => c.reason === null)).toBe(true);
  });

  it('the drawer lists SteamGridDB covers too when it is ready', async () => {
    const { b, view } = await opened({ storage: new MemoryStorage() });
    await b.updateSettings({
      sources: {
        order: [
          { id: 'libretro', enabled: true },
          { id: 'steamgriddb', enabled: true },
          { id: 'screenscraper', enabled: false },
        ],
      },
    });
    await b.setCredential('steamgriddb-api-key', 'sk');
    const covers = await b.entryCandidates(view.generation, 0, 'cover');
    const grids = covers.filter((c) => c.source === 'steamgriddb');
    expect(grids.length).toBe(2);
    expect(grids.every((c) => c.votes !== null && c.reason === null)).toBe(
      true,
    );
    expect(covers.map((c) => c.index)).toEqual(covers.map((_, n) => n));
    expect(covers[0]!.reason).toEqual({ why: 'better-match' });
    const shots = await b.entryCandidates(view.generation, 0, 'screenshot');
    expect(shots.every((c) => c.source === 'libretro')).toBe(true);
  });

  it('SteamGridDB grids are covers only (D35)', async () => {
    const { b, view } = await opened({ storage: new MemoryStorage() });
    await b.updateSettings({
      sources: {
        order: [
          { id: 'libretro', enabled: true },
          { id: 'steamgriddb', enabled: true },
          { id: 'screenscraper', enabled: false },
        ],
      },
    });
    await b.setCredential('steamgriddb-api-key', 'sk');
    const v = await planned(b, view.generation, {
      ...REQUEST,
      media: ['cover', 'screenshot', 'title'],
      strategy: 'popularity',
    });
    const items = await b.fillJobItems(v.id, 'all');
    const withGrids = items.filter((i) =>
      i.candidates.some((c) => c.source === 'steamgriddb'),
    );
    expect(withGrids.length).toBeGreaterThan(0);
    expect(withGrids.every((i) => i.media === 'cover')).toBe(true);
    expect(items.some((i) => i.media !== 'cover' && i.action !== 'none')).toBe(
      true,
    );
  });

  it('a key but SteamGridDB disabled keeps the grids out', async () => {
    const { b, view } = await opened({ storage: new MemoryStorage() });
    await b.setCredential('steamgriddb-api-key', 'sk');
    const v = await planned(b, view.generation, {
      ...REQUEST,
      strategy: 'popularity',
    });
    const items = await b.fillJobItems(v.id, 'all');
    expect(
      items.every((i) => i.candidates.every((c) => c.source === 'libretro')),
    ).toBe(true);
  });
});

describe('mock art gallery (art slots)', () => {
  it('lists, pages, keeps and undoes an icon on a layout without icons', async () => {
    const { b, view } = await opened({ storage: new MemoryStorage() });
    await b.updateSettings({
      sources: {
        order: [
          { id: 'libretro', enabled: true },
          { id: 'steamgriddb', enabled: true },
          { id: 'screenscraper', enabled: false },
        ],
      },
    });
    await b.setCredential('steamgriddb-api-key', 'sk');
    const e = view.entries[0]!;
    expect(view.profile.media).not.toContain('icon');
    for (const m of ['cover', 'screenshot', 'title'] as const) {
      if (view.profile.media.includes(m)) continue;
      await expect(
        b.entryCandidates(view.generation, e.id, m),
      ).rejects.toMatchObject({ code: 'bad-request' });
    }
    const icons = await b.entryCandidates(view.generation, e.id, 'icon');
    expect(icons.length).toBeGreaterThan(5);
    expect(icons[0]).toMatchObject({ source: 'steamgriddb', has_thumb: true });
    const more = await b.entryCandidates(view.generation, e.id, 'icon', {
      page: 1,
    });
    expect(more[0]!.index).toBe(icons.length);
    await expect(
      b.entryCandidates(view.generation, e.id, 'icon', { page: 4 }),
    ).rejects.toMatchObject({ code: 'bad-request' });
    const [u] = await b.setEntryArt(view.generation, e.id, 'icon', 0);
    expect(u!.art.icon).toBe('kept');
    const games = await b.sgdbGames(view.generation, e.id);
    expect(games.filter((g) => g.current)).toHaveLength(1);
    const picked = await b.setSgdbGame(view.generation, e.id, {
      steam: '620',
    });
    expect(picked?.current).toBe(true);
    await expect(
      b.setSgdbGame(view.generation, e.id, { steam: '6a' }),
    ).rejects.toMatchObject({ code: 'bad-request' });
    const [back] = await b.clearEntryChoice(view.generation, e.id, 'icon');
    expect(back!.art.icon).toBeUndefined();
  });
});

describe('mock fill jobs across locations (library A.2)', () => {
  async function twoLocations() {
    const b = createMockBackend({
      delayMs: 0,
      now: FIXTURE_NOW,
      pauseAfter: null,
      storage: null,
      library: 'two-locations',
    });
    const view = await b.openMyLibrary();
    return { b, view };
  }
  const tinyIds = (view: { entries: { id: number; location?: number }[] }) =>
    view.entries.filter((e) => e.location === 1).map((e) => e.id);

  it('two_location_fill_has_two_parts_and_journals', async () => {
    const { b, view } = await twoLocations();
    expect(view.locations.map((l) => l.label)).toEqual([
      'Macintosh HD',
      'TinyExt',
    ]);
    const mainId = view.entries.find(
      (e) => e.location === 0 && e.art.cover === 'missing',
    )!.id;
    const ids = [mainId, ...tinyIds(view)];
    const v = await planned(b, view.generation, { ...REQUEST, entry_ids: ids });
    expect(v.locations.map((l) => [l.label, l.state])).toEqual([
      ['Macintosh HD', 'pending'],
      ['TinyExt', 'pending'],
    ]);
    expect(v.plan?.offline).toEqual([]);
    const done = next(b, 'done');
    await b.runFill(v.id);
    const d = await done;
    expect(d.locations.map((l) => l.state)).toEqual(['done', 'done']);
    expect(d.journals).toHaveLength(2);
    const history = await b.jobHistory();
    const rows = history.filter((h) => d.journals.includes(h.job));
    expect(new Set(rows.map((r) => r.group)).size).toBe(1);
    expect(rows.map((r) => r.location?.label).sort()).toEqual([
      'Macintosh HD',
      'TinyExt',
    ]);
    // Undo last takes both parts back.
    const undo = await b.undoLastJob(view.generation);
    expect(undo.removed).toBeGreaterThanOrEqual(2);
    expect((await b.jobHistory()).filter((h) => h.undone)).toHaveLength(2);
  });

  it('set_location_offline_pauses_with_location', async () => {
    const { b, view } = await twoLocations();
    const v = await planned(b, view.generation, {
      ...REQUEST,
      entry_ids: tinyIds(view),
    });
    const paused = next(b, 'paused');
    const w = window as unknown as {
      __coverlyMock: {
        setLocation(l: string, s: 'online' | 'offline'): void;
      };
    };
    w.__coverlyMock.setLocation('TinyExt', 'offline');
    await b.runFill(v.id);
    const p = await paused;
    expect(p.paused).toMatchObject({
      kind: 'volume',
      location: { id: 'root-arcade', label: 'TinyExt' },
    });
    expect(p.locations[0]!.state).toBe('paused');
    await expect(b.resumeFill(v.id)).rejects.toMatchObject({
      code: 'location-offline',
    });
    w.__coverlyMock.setLocation('TinyExt', 'online');
    const done = next(b, 'done');
    await b.resumeFill(v.id);
    expect((await done).locations[0]!.state).toBe('done');
  });

  it('resume_follows_a_drive_back_at_another_mount_point', async () => {
    const { b, view } = await twoLocations();
    const v = await planned(b, view.generation, {
      ...REQUEST,
      entry_ids: tinyIds(view),
    });
    const paused = next(b, 'paused');
    const w = window as unknown as {
      __coverlyMock: {
        setLocation(l: string, s: 'online' | 'offline', path?: string): void;
      };
    };
    w.__coverlyMock.setLocation('TinyExt', 'offline');
    await b.runFill(v.id);
    await paused;
    // The drive comes back as `/Volumes/TinyExt 1` (A.2 §29).
    w.__coverlyMock.setLocation(
      'TinyExt',
      'online',
      '/Volumes/TinyExt 1/Arcade',
    );
    const home = await b.libraryHome();
    expect(home.roots.find((r) => r.label === 'TinyExt')?.path).toBe(
      '/Volumes/TinyExt 1/Arcade',
    );
    const done = next(b, 'done');
    await b.resumeFill(v.id);
    expect((await done).locations[0]!.state).toBe('done');
  });

  it('skip_location_continues', async () => {
    const { b, view } = await twoLocations();
    const mainIds = view.entries
      .filter((e) => e.location === 0 && e.art.cover === 'missing')
      .slice(0, 5)
      .map((e) => e.id);
    const v = await planned(b, view.generation, {
      ...REQUEST,
      entry_ids: [...tinyIds(view), ...mainIds],
    });
    // A part on TinyExt pauses as it starts; the main one goes on.
    const w = window as unknown as {
      __coverlyMock: {
        setLocation(l: string, s: 'online' | 'offline'): void;
      };
    };
    const paused = next(b, 'paused');
    await expect(b.skipFillLocation(v.id)).rejects.toMatchObject({
      code: 'bad-request',
    });
    w.__coverlyMock.setLocation('TinyExt', 'offline');
    await b.runFill(v.id);
    await paused;
    const done = next(b, 'done');
    await b.skipFillLocation(v.id);
    const d = await done;
    expect(d.locations.map((l) => l.state)).toEqual(['done', 'skipped']);
    expect(d.journals).toHaveLength(1);
    w.__coverlyMock.setLocation('TinyExt', 'online');
  });

  it('an offline location is left out of the plan and named', async () => {
    const b = createMockBackend({
      delayMs: 0,
      now: FIXTURE_NOW,
      pauseAfter: null,
      storage: null,
      library: 'two-roots',
    });
    const view = await b.openMyLibrary();
    const v = await planned(b, view.generation, {
      ...REQUEST,
      entry_ids: [
        view.entries.find((e) => e.location === 0)!.id,
        ...tinyIds(view),
      ],
    });
    expect(v.plan?.offline).toEqual([
      { id: 'root-arcade', label: 'TinyExt', entries: 3 },
    ]);
    expect(v.locations).toHaveLength(1);
    await expect(
      b.startFill(view.generation, { ...REQUEST, entry_ids: tinyIds(view) }),
    ).rejects.toMatchObject({ code: 'location-offline', detail: 'TinyExt' });
  });
});
