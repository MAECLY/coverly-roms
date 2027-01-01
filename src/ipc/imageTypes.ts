/** What the backend says of the images of the library («Imágenes»); the
 * shapes of `src-tauri/src/library/images.rs`. */
import type { EntryArtUpdate, Media } from './types';

export interface LibraryImage {
  entry: number;
  slot: Media;
  /** Coverly wrote it, or the user gave it. */
  mine: boolean;
  /** It was there before Coverly was. With neither, nobody knows. */
  before?: boolean;
  /** An art source id, or `upload`; absent when it is not known. */
  source?: string;
  /** Unix seconds; absent when it is not known. */
  added_at?: number;
  width?: number;
  height?: number;
  bytes?: number;
  /** `png`, `jpg`, `webp` or `gif`. */
  format?: string;
}

export interface RemovedImage {
  entries: EntryArtUpdate[];
  /** What `undoRemoveLibraryImage` takes to bring it back. */
  ticket: number;
  /** It can also be undone from «Trabajos»; not an image that only
   * Coverly kept. */
  in_jobs: boolean;
}
