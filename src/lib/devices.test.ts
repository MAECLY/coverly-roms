import { expect, test } from 'vitest';

import { inside } from './devices';

test.each([
  ['/Volumes/SD', '/Volumes/SD/Roms', 'Roms'],
  ['/Volumes/SD', '/Volumes/SD2/Roms', null],
  // The app gives the card with the prefix of Windows; the window that picks
  // a folder, without it.
  ['\\\\?\\E:\\', 'E:\\Roms\\gba', 'Roms/gba'],
  ['\\\\?\\E:\\', 'E:\\', ''],
  ['\\\\?\\E:\\', 'F:\\Roms', null],
])('in the card %s, %s is %s', (card, folder, rel) => {
  expect(inside(card, folder)).toBe(rel);
});
