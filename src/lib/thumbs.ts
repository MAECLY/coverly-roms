/**
 * The small pictures of «Imágenes»: at most six at a time, the last asked
 * first (what is on screen now), and none for a row that is already gone.
 * The addresses live in the art cache.
 */
import { getBackend } from '@/ipc/backend';
import type { Media } from '@/ipc/types';

import { loadUrl, thumbKey } from './artCache';

export const MAX_AT_ONCE = 6;

interface Waiting {
  run(): Promise<void>;
  wanted: boolean;
}
const queue: Waiting[] = [];
let running = 0;

function next(): void {
  while (running < MAX_AT_ONCE) {
    const job = queue.pop();
    if (!job) return;
    if (!job.wanted) continue;
    running += 1;
    void job.run().finally(() => {
      running -= 1;
      next();
    });
  }
}

/** Asks for a small picture; the answer is dropped after `cancel`. */
export function askThumb(
  generation: number,
  entry: number,
  slot: Media,
  done: (url: string | null) => void,
): () => void {
  const job: Waiting = {
    wanted: true,
    run: () =>
      loadUrl(thumbKey(generation, entry, slot), async () => {
        const image = await (
          await getBackend()
        ).libraryImageThumb(generation, entry, slot);
        return new Blob([image.bytes], { type: image.mime });
      }).then(
        (url) => {
          if (job.wanted) done(url);
        },
        () => {
          if (job.wanted) done(null);
        },
      ),
  };
  queue.push(job);
  next();
  return () => {
    job.wanted = false;
  };
}
