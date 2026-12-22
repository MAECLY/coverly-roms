import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import { setBackend, type Backend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, MOCK_LIBRARIES } from '@/ipc/mock/mockBackend';
import type { GameSheetView, LibraryView } from '@/ipc/types';

import { useSheetStore } from './sheetStore';

const store = () => useSheetStore.getState();

function sheet(request: number, title: string): GameSheetView {
  return {
    request,
    game_id: 'g-1',
    editable: true,
    fields: [
      {
        field: 'title',
        qualifier: '',
        value: { kind: 'text', text: title },
        origin: 'nointro',
        edited: false,
        alternatives: [],
      },
    ],
    ext_ids: [],
    notes: {},
    kept_art: [],
    art_origins: [],
  };
}

describe('sheetStore', () => {
  afterEach(() => {
    store().clear();
    setBackend(null);
  });

  it('stale_answer_is_dropped', async () => {
    const pending: ((v: GameSheetView) => void)[] = [];
    const requests: number[] = [];
    setBackend({
      gameSheet: (_g: number, _id: number, request: number) => {
        requests.push(request);
        return new Promise<GameSheetView>((r) => pending.push(r));
      },
    } as unknown as Backend);
    const first = store().load(1, 4);
    const second = store().load(1, 4);
    await Promise.resolve();
    await Promise.resolve();
    // The second answer arrives first; the first one is older: dropped.
    pending[1]!(sheet(requests[1]!, 'New'));
    await second;
    pending[0]!(sheet(requests[0]!, 'Old'));
    await first;
    expect(store().sheet?.fields[0]?.value).toEqual({
      kind: 'text',
      text: 'New',
    });
  });

  it('drops an answer for a game no longer open', async () => {
    let resolve: (v: GameSheetView) => void = () => {};
    const requests: number[] = [];
    setBackend({
      gameSheet: (_g: number, id: number, request: number) => {
        requests.push(request);
        return id === 4
          ? new Promise<GameSheetView>((r) => (resolve = r))
          : Promise.resolve(sheet(request, 'Other'));
      },
    } as unknown as Backend);
    const slow = store().load(1, 4);
    await store().load(1, 5);
    await Promise.resolve();
    resolve(sheet(requests[0]!, 'Slow'));
    await slow;
    expect(store().key).toBe('1:5');
    expect(store().sheet?.fields[0]?.value).toEqual({
      kind: 'text',
      text: 'Other',
    });
  });

  describe('with the mock backend', () => {
    let lib: LibraryView;
    beforeEach(async () => {
      const b = createMockBackend({
        delayMs: 0,
        now: FIXTURE_NOW,
        storage: null,
        pauseAfter: null,
      });
      setBackend(b);
      lib = await b.openLibrary(MOCK_LIBRARIES[1].path);
    });

    it('edit_updates_cached_sheet', async () => {
      await store().load(lib.generation, 0);
      const before = store().sheet!.fields.find((f) => f.field === 'developer');
      expect(before?.origin).toBe('gametdb');
      const ok = await store().setField(lib.generation, 0, 'developer', '', {
        kind: 'list',
        items: ['Mine'],
      });
      expect(ok).toBe(true);
      const after = store().sheet!.fields.find((f) => f.field === 'developer');
      expect(after).toMatchObject({
        origin: 'user',
        edited: true,
        value: { kind: 'list', items: ['Mine'] },
      });
      expect(after?.alternatives[0]?.source).toBe('gametdb');
      await store().revertField(lib.generation, 0, 'developer', '');
      expect(
        store().sheet!.fields.find((f) => f.field === 'developer')?.origin,
      ).toBe('gametdb');
      expect(store().busy).toBeNull();
    });

    it('a refused value keeps the sheet and says why', async () => {
      await store().load(lib.generation, 0);
      const ok = await store().setField(lib.generation, 0, 'players', '', {
        kind: 'players',
        min: 0,
        max: 2,
      });
      expect(ok).toBe(false);
      expect(store().error?.code).toBe('bad-field');
      expect(store().sheet).not.toBeNull();
    });

    it('sets and reverts an external id', async () => {
      await store().load(lib.generation, 1);
      expect(await store().setExtId(lib.generation, 1, 'wikidata', 'q42')).toBe(
        true,
      );
      const wikidata = store().sheet!.ext_ids.find(
        (e) => e.kind === 'wikidata',
      );
      expect(wikidata).toMatchObject({
        value: 'Q42',
        edited: true,
        link: true,
      });
      expect(await store().setExtId(lib.generation, 1, 'steam', 'abc')).toBe(
        false,
      );
      expect(store().error?.code).toBe('bad-ext-id');
      await store().revertExtId(lib.generation, 1, 'wikidata');
      expect(
        store().sheet!.ext_ids.find((e) => e.kind === 'wikidata')?.value,
      ).toBeNull();
    });

    it('a refresh replaces the sheet with the sources notes', async () => {
      await store().load(lib.generation, 2);
      await store().refresh(lib.generation, 2);
      expect(store().sheet!.refreshed_at).toBeGreaterThan(0);
      expect(store().busy).toBeNull();
    });
  });
});
