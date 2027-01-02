import { expect, test } from 'vitest';

import { shownPath } from './shownPath';

test.each([
  ['\\\\?\\V:\\', 'V:\\'],
  ['\\\\?\\C:\\Mis juegos\\gba', 'C:\\Mis juegos\\gba'],
  ['\\\\?\\UNC\\nas\\roms\\', '\\\\nas\\roms\\'],
  ['\\\\?\\C:\\a: in use by \\\\?\\D:\\b', 'C:\\a: in use by D:\\b'],
])('%s is shown without the prefix of Windows', (path, shown) => {
  expect(shownPath(path)).toBe(shown);
});

test.each(['V:\\', '/Volumes/Card', '\\\\nas\\roms', '\\\\?\\Volume{0a1b}\\'])(
  '%s stays as it is',
  (path) => {
    expect(shownPath(path)).toBe(path);
  },
);
