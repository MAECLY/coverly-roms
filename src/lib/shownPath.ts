/**
 * A path, or a text with paths, as the user knows it. On Windows the real path of a folder begins
 * with `\\?\` (`\\?\E:\roms`, `\\?\UNC\nas\roms`), and the list of drives
 * does not have it. Only to show it or to tell two drives apart: what goes
 * back to the app is the path it gave.
 */
export function shownPath(path: string): string {
  return path.replace(/\\\\\?\\(?:(UNC\\)|(?=[A-Za-z]:))/g, (_, unc) =>
    unc ? '\\\\' : '',
  );
}
