import { afterEach, describe, expect, it, vi } from 'vitest';

import { setBackend, type Backend } from '@/ipc/backend';

import { clearArtCache } from './artCache';
import { MAX_AT_ONCE, askThumb } from './thumbs';

afterEach(() => {
  setBackend(null);
  clearArtCache();
  vi.unstubAllGlobals();
});

describe('the small pictures', () => {
  it('load six at a time, the last asked first, and skip what is gone', async () => {
    vi.stubGlobal(
      'URL',
      Object.assign(URL, {
        createObjectURL: () => 'blob:x',
        revokeObjectURL: () => undefined,
      }),
    );
    const asked: number[] = [];
    const free: (() => void)[] = [];
    setBackend({
      libraryImageThumb: (_g: number, entry: number) => {
        asked.push(entry);
        return new Promise((done) =>
          free.push(() =>
            done({ bytes: new Uint8Array([1]), mime: 'image/png' }),
          ),
        );
      },
    } as unknown as Backend);
    const done = vi.fn();
    const cancels = Array.from({ length: 10 }, (_, i) =>
      askThumb(1, i, 'cover', done),
    );
    await vi.waitFor(() => expect(asked).toHaveLength(MAX_AT_ONCE));
    expect(asked).toEqual([0, 1, 2, 3, 4, 5]);
    cancels[9]!();
    cancels[0]!();
    for (const f of free.splice(0)) f();
    await vi.waitFor(() => expect(asked).toHaveLength(9));
    expect(asked.slice(6)).toEqual([8, 7, 6]);
    for (const f of free.splice(0)) f();
    // Neither the one that never started nor the one that was let go.
    await vi.waitFor(() => expect(done).toHaveBeenCalledTimes(8));
  });
});
