import { describe, expect, it } from 'vitest';

import { MOCK_BUILTIN_PROFILES } from '@/ipc/mock/mockBackend';
import type { ProfileFile } from '@/ipc/types';

import {
  previewProfile,
  profileFromBuiltin,
  renderTemplate,
  validateProfile,
} from './profileTemplate';

const mine: ProfileFile = {
  id: 'my-sd',
  name: 'My SD',
  roms_root: 'Roms',
  art_dirs: ['Imgs'],
  gamelist: false,
  slots: {
    cover: {
      template: '{system_dir}/{rel_dir}/Imgs/{stem}.png',
      format: 'png',
      max_width: 250,
      max_height: 360,
    },
  },
};
const builtins = ['onion', 'batocera'];

describe('profile templates (mirror of profiles::custom)', () => {
  it('renders without empty or doubled separators', () => {
    expect(
      renderTemplate('{system_dir}/{rel_dir}/Imgs/{stem}.png', {
        root: 'LIB',
        system_dir: 'LIB/Roms/SFC',
        rel_dir: '',
        stem: 'Zelda',
        system_id: 'snes',
        system_folder: 'SFC',
        libretro: null,
      }),
    ).toBe('LIB/Roms/SFC/Imgs/Zelda.png');
  });

  it('previews library-relative paths', () => {
    expect(
      previewProfile(mine, {
        system_folder: 'SFC',
        rel_dir: 'Hacks',
        file_name: 'Zelda (USA).sfc',
      }),
    ).toEqual({ cover: 'Roms/SFC/Hacks/Imgs/Zelda (USA).png' });
  });

  it('takes the art folder of the frontend, or the one of the games', () => {
    const p: ProfileFile = {
      ...mine,
      slots: {
        cover: {
          ...mine.slots.cover!,
          template: '{root}/media/{system_folder}/{stem}.png',
        },
      },
    };
    const ex = { system_folder: 'SFC', rel_dir: '', file_name: 'Zelda.sfc' };
    expect(validateProfile(p, builtins)).toEqual([]);
    expect(previewProfile(p, ex)).toEqual({ cover: 'media/SFC/Zelda.png' });
    p.art_folders = { snes: 'Nintendo SNES - SFC' };
    expect(previewProfile(p, ex)).toEqual({
      cover: 'media/Nintendo SNES - SFC/Zelda.png',
    });
    // A system the frontend has no folder for: no art.
    p.art_folders = { gba: 'Nintendo Game Boy Advance' };
    expect(previewProfile(p, ex)).toEqual({});
  });

  it('refuses templates that escape the library and reserved ids', () => {
    const bad: ProfileFile = {
      ...mine,
      id: 'onion',
      slots: {
        cover: { ...mine.slots.cover!, template: '{root}/../{stem}.png' },
      },
    };
    expect(
      validateProfile(bad, builtins).map((e) => `${e.field}:${e.code}`),
    ).toEqual(['id:duplicate', 'slots.cover.template:invalid']);
    expect(validateProfile(mine, builtins)).toEqual([]);
  });

  it('names RetroArch thumbnails as RetroArch looks them up', () => {
    const retroarch = MOCK_BUILTIN_PROFILES.find(
      (p) => p.profile.id === 'retroarch',
    );
    expect(retroarch).toBeDefined();
    const copy = profileFromBuiltin(retroarch!, 'my-ra', 'My RA');
    expect(validateProfile(copy, builtins)).toEqual([]);
    expect(
      previewProfile(copy, {
        system_folder: 'SFC',
        rel_dir: '',
        file_name: 'Mario & Luigi: A*B`C"D<E>F?G\\H|I (USA).sfc',
      }),
    ).toEqual({
      cover:
        'thumbnails/Nintendo - Super Nintendo Entertainment System/Named_Boxarts/Mario _ Luigi_ A_B_C_D_E_F_G_H_I (USA).png',
      screenshot:
        'thumbnails/Nintendo - Super Nintendo Entertainment System/Named_Snaps/Mario _ Luigi_ A_B_C_D_E_F_G_H_I (USA).png',
      title:
        'thumbnails/Nintendo - Super Nintendo Entertainment System/Named_Titles/Mario _ Luigi_ A_B_C_D_E_F_G_H_I (USA).png',
      logo: 'thumbnails/Nintendo - Super Nintendo Entertainment System/Named_Logos/Mario _ Luigi_ A_B_C_D_E_F_G_H_I (USA).png',
    });
    expect(
      renderTemplate('{system_dir}/Imgs/{stem}.png', {
        root: 'LIB',
        system_dir: 'LIB/Roms/SFC',
        rel_dir: '',
        stem: 'Mario & Luigi',
        system_id: 'snes',
        system_folder: 'SFC',
        libretro: null,
      }),
    ).toBe('LIB/Roms/SFC/Imgs/Mario & Luigi.png');
  });
});

describe('profileFromBuiltin', () => {
  it('keeps the Batocera PS4 folder suffix and DLC folder', () => {
    const batocera = MOCK_BUILTIN_PROFILES.find(
      (p) => p.profile.id === 'batocera',
    )!;
    const copy = profileFromBuiltin(batocera, 'batocera-copy', 'Mine');
    expect(copy.folder_game_suffix).toEqual({ ps3: '.ps3', ps4: '.ps4' });
    expect(copy.dlc_folder).toEqual({ ps4: 'DLC/{title_id}' });
    expect(copy.id).toBe('batocera-copy');
    copy.dlc_folder!.ps4 = 'x';
    expect(batocera.profile.dlc_folder).toEqual({ ps4: 'DLC/{title_id}' });
  });
});
