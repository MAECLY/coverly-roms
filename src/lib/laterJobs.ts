// The unfinished jobs the user left for later, so «Almacenamiento» stops
// naming them. They stay in Trabajos.

/** A list of job ids; kept in the webview only. */
export const LATER_KEY = 'coverly.storage.later.v1';
const MOST = 50;

export function leftForLater(): readonly string[] {
  try {
    const kept: unknown = JSON.parse(
      globalThis.localStorage.getItem(LATER_KEY) ?? '[]',
    );
    return Array.isArray(kept)
      ? kept.filter((id): id is string => typeof id === 'string')
      : [];
  } catch {
    return [];
  }
}

export function leaveForLater(job: string): void {
  try {
    const ids = [job, ...leftForLater().filter((id) => id !== job)];
    globalThis.localStorage.setItem(
      LATER_KEY,
      JSON.stringify(ids.slice(0, MOST)),
    );
  } catch {
    // Remembering it is a convenience only.
  }
}
