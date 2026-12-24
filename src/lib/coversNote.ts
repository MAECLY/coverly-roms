// Locations whose covers are kept in a device's layout: the library says so
// once per location and layout, until the person closes the note.

/** A list of `location:layout`; kept in the webview only. */
export const COVERS_NOTE_KEY = 'coverly.library.coversNote.v1';
const MOST = 50;

const keyOf = (location: string, layout: string) => `${location}:${layout}`;

function closed(): readonly string[] {
  try {
    const kept: unknown = JSON.parse(
      globalThis.localStorage.getItem(COVERS_NOTE_KEY) ?? '[]',
    );
    return Array.isArray(kept)
      ? kept.filter((k): k is string => typeof k === 'string')
      : [];
  } catch {
    return [];
  }
}

export function coversNoteClosed(location: string, layout: string): boolean {
  return closed().includes(keyOf(location, layout));
}

export function closeCoversNote(location: string, layout: string): void {
  try {
    const key = keyOf(location, layout);
    const all = [key, ...closed().filter((k) => k !== key)];
    globalThis.localStorage.setItem(
      COVERS_NOTE_KEY,
      JSON.stringify(all.slice(0, MOST)),
    );
  } catch {
    // Remembering it is a convenience only.
  }
}
