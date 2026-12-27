import { afterEach, describe, expect, it, vi } from 'vitest';

import { DEFAULT_SETTINGS } from '@/lib/settingsRules';
import { MemoryStorage } from '@/test/storage';

import { BackendError } from '../errors';
import type { CatalogStatus, IntegrationView, SettingsPatch } from '../types';
import { FIXTURE_NOW } from './fixture';
import { createMockBackend, type MockOptions } from './mockBackend';
import {
  readMockIntegrations,
  readMockKeychain,
  readMockPlatform,
} from './mockSettings';

const make = (storage: Storage | null = new MemoryStorage()) =>
  createMockBackend({ delayMs: 0, now: FIXTURE_NOW, storage });

describe('mock settings', () => {
  it('starts with the defaults and persists valid updates across a reload', async () => {
    const storage = new MemoryStorage();
    const a = make(storage);
    expect((await a.getSettings()).settings).toEqual(DEFAULT_SETTINGS);
    const changed: string[] = [];
    await a.onSettingsChanged((s) => changed.push(s.general.theme));
    const out = await a.updateSettings({
      general: { theme: 'dark' },
      network: { timeout_secs: 45 },
    });
    expect(out.errors).toEqual([]);
    expect(changed).toEqual(['dark']);
    const b = make(storage);
    const again = (await b.getSettings()).settings;
    expect(again.general.theme).toBe('dark');
    expect(again.network.timeout_secs).toBe(45);
  });

  it('returns field errors and saves nothing for invalid input', async () => {
    const storage = new MemoryStorage();
    const m = make(storage);
    const out = await m.updateSettings({ network: { timeout_secs: 1 } });
    expect(out.errors).toEqual([
      { field: 'network.timeout_secs', code: 'range', min: 5, max: 300 },
    ]);
    expect(out.settings.network.timeout_secs).toBe(30);
    expect(storage.getItem('coverly.mock.settings')).toBeNull();
  });

  it('falls back to defaults with a notice when storage holds garbage', async () => {
    const storage = new MemoryStorage();
    storage.setItem('coverly.mock.settings', '{nope');
    const view = await make(storage).getSettings();
    expect(view.settings).toEqual(DEFAULT_SETTINGS);
    expect(view.notice).toBe('reset-corrupt');
  });

  it('works without storage', async () => {
    const m = make(null);
    await m.updateSettings({ general: { language: 'es' } });
    expect((await m.getSettings()).settings.general.language).toBe('es');
  });

  it('resets to defaults', async () => {
    const m = make();
    await m.updateSettings({ art: { jpeg_quality: 70 } });
    expect((await m.resetSettings()).settings.art.jpeg_quality).toBe(90);
  });

  it('external_tools_found: none by default, like the organise mock', async () => {
    const m = make();
    expect((await m.getSettings()).external_tools_found).toEqual([]);
    expect((await m.resetSettings()).external_tools_found).toEqual([]);
  });

  it('external_tools_found: lists the tools it was given, whatever the setting says', async () => {
    const found = [
      { tool: 'seven-zip', version: '24.08', path: '/opt/homebrew/bin/7zz' },
      { tool: 'bsdtar', version: '3.5.3', path: '/usr/bin/bsdtar' },
    ] as const;
    const m = createMockBackend({
      delayMs: 0,
      now: FIXTURE_NOW,
      storage: new MemoryStorage(),
      externalTools: [...found],
    });
    const view = await m.getSettings();
    expect(view.external_tools_found).toEqual(found);
    // A copy: what the caller does with it never changes the mock.
    view.external_tools_found.pop();
    expect((await m.getSettings()).external_tools_found).toEqual(found);
    const off = await m.updateSettings({ organize: { external_tools: 'off' } });
    expect(off.errors).toEqual([]);
    expect(off.settings.organize.external_tools).toBe('off');
    expect((await m.getSettings()).external_tools_found).toEqual(found);
    expect((await m.resetSettings()).external_tools_found).toEqual(found);
  });

  it('reports SteamGridDB ready only with a key and tests it without keeping the value', async () => {
    const storage = new MemoryStorage();
    const m = make(storage);
    const info = await m.sourcesInfo();
    expect(info.map((i) => [i.id, i.built, i.ready])).toEqual([
      ['libretro', true, true],
      ['steamgriddb', true, false],
      ['screenscraper', false, false],
      ['embedded', true, true],
      ['gametdb', true, true],
      ['titledb', true, true],
    ]);
    expect(info[1]!.needs).toEqual(['steamgriddb-api-key']);
    // Like Rust, `needs` comes from the registry: ScreenScraper lists its
    // account even in a build that cannot use it.
    expect(info[2]!.needs).toEqual([
      'screenscraper-user',
      'screenscraper-password',
    ]);
    expect(info[0]!.needs).toEqual([]);
    expect(await m.testSourceKey('steamgriddb')).toBe('missing');
    await m.setCredential('steamgriddb-api-key', 'bad-key');
    expect(await m.testSourceKey('steamgriddb')).toBe('invalid');
    await m.setCredential('steamgriddb-api-key', 'sk-good');
    expect(await m.testSourceKey('steamgriddb')).toBe('ok');
    expect((await m.sourcesInfo())[1]!.ready).toBe(true);
    for (let i = 0; i < storage.length; i++) {
      const v = storage.getItem(storage.key(i)!) ?? '';
      expect(v).not.toContain('sk-good');
      expect(v).not.toContain('bad-key');
    }
    await m.setCredential('steamgriddb-api-key', 'bad-again');
    await m.clearCredential('steamgriddb-api-key');
    expect(await m.testSourceKey('steamgriddb')).toBe('missing');
    expect(await m.testSourceKey('screenscraper')).toBe('unavailable');
    // No key, but a server that answers.
    expect(await m.testSourceKey('libretro')).toBe('ok');
    await expect(m.testSourceKey('nope' as never)).rejects.toBeInstanceOf(
      BackendError,
    );
  });

  it('never stores secret values', async () => {
    const storage = new MemoryStorage();
    const m = make(storage);
    const st = await m.setCredential('steamgriddb-api-key', 'sk-SECRET');
    expect(st.set['steamgriddb-api-key']).toBe(true);
    for (let i = 0; i < storage.length; i++) {
      expect(storage.getItem(storage.key(i)!)).not.toContain('SECRET');
    }
    expect(
      (await make(storage).credentialStatus()).set['steamgriddb-api-key'],
    ).toBe(true);
    expect(
      (await m.clearCredential('steamgriddb-api-key')).set[
        'steamgriddb-api-key'
      ],
    ).toBe(false);
  });

  it('lists built-in profiles read-only and saves, renames and deletes custom ones', async () => {
    const m = make();
    const builtins = await m.listProfiles();
    expect(builtins.length).toBeGreaterThan(0);
    expect(builtins.every((p) => p.builtin)).toBe(true);
    const onion = builtins.find((p) => p.profile.id === 'onion')!;
    const copy = { ...onion.profile, id: 'my-onion', name: 'My Onion' };
    expect((await m.saveProfile(copy, null)).errors).toEqual([]);
    const renamed = await m.saveProfile(
      { ...copy, id: 'my-onion-2' },
      'my-onion',
    );
    expect(renamed.profiles.map((p) => p.profile.id)).toContain('my-onion-2');
    expect(renamed.profiles.map((p) => p.profile.id)).not.toContain('my-onion');
    const bad = await m.saveProfile({ ...copy, id: 'onion' }, null);
    expect(bad.errors.map((e) => e.field)).toContain('id');
    await expect(m.deleteProfile('onion')).rejects.toBeInstanceOf(BackendError);
    expect(
      (await m.deleteProfile('my-onion-2')).some(
        (p) => p.profile.id === 'my-onion-2',
      ),
    ).toBe(false);
  });

  it('previews a profile and records opened folders and links', async () => {
    const m = make();
    const p = (await m.listProfiles()).find(
      (x) => x.profile.id === 'onion',
    )!.profile;
    const prev = await m.previewProfile(p, {
      system_folder: 'GBA',
      rel_dir: '',
      file_name: 'Golden Sun.gba',
    });
    expect(prev.paths.cover).toBe('Roms/GBA/Imgs/Golden Sun.png');
    await m.openLink('license');
    await m.openLogsFolder();
    expect(m.opened).toEqual(['link:license', 'folder:logs']);
    expect(await m.cacheUsage()).toBeGreaterThan(0);
    expect(await m.clearCache()).toBeGreaterThan(0);
    expect(await m.cacheUsage()).toBe(0);
  });

  it('keeps what it understands from wrong-shaped or newer stored settings', async () => {
    const storage = new MemoryStorage();
    storage.setItem(
      'coverly.mock.settings',
      JSON.stringify({
        version: 9,
        general: { theme: 'neon', language: 'es' },
        network: 'fast',
        art: {
          jpeg_quality: 70.5,
          max_size: { ghost: { width: 100, height: 100 } },
        },
        future_group: { x: 1 },
      }),
    );
    const view = await make(storage).getSettings();
    expect(view.notice).toBe('future-version');
    expect(view.settings.general).toEqual({
      ...DEFAULT_SETTINGS.general,
      language: 'es',
    });
    expect(view.settings.network).toEqual(DEFAULT_SETTINGS.network);
    expect(view.settings.art.jpeg_quality).toBe(90);
    expect(view.settings.art.max_size).toEqual({});
    expect(view.fixed).toEqual(
      expect.arrayContaining([
        'general.theme',
        'network',
        'art.jpeg_quality',
        'art.max_size',
      ]),
    );
    expect(Object.keys(view.settings)).not.toContain('future_group');
  });

  it('refuses patches of the wrong shape without saving anything', async () => {
    const storage = new MemoryStorage();
    const m = make(storage);
    const bad = [
      [{ general: { theme: 'neon' } }, 'general.theme'],
      [{ network: { timeout_secs: 'soon' } }, 'network.timeout_secs'],
      [{ network: { retries: 2.5 } }, 'network.retries'],
      [{ network: 5 }, 'network'],
      [
        { art: { max_size: { onion: { width: 'x', height: 1 } } } },
        'art.max_size.onion',
      ],
    ] as const;
    for (const [patch, field] of bad) {
      const out = await m.updateSettings(patch as never);
      expect(out.errors.map((e) => `${e.field}:${e.code}`)).toEqual([
        `${field}:invalid`,
      ]);
    }
    expect((await m.updateSettings('nope' as never)).errors[0]?.code).toBe(
      'invalid',
    );
    expect(storage.getItem('coverly.mock.settings')).toBeNull();
  });

  it('treats null as the default and ignores unknown keys', async () => {
    const m = make();
    await m.updateSettings({
      network: { timeout_secs: 60 },
      art: { max_size: { onion: { width: 200, height: 300 } } },
    });
    const sized = await m.updateSettings({
      art: { max_size: { onion: null } },
    });
    expect(sized.errors).toEqual([]);
    expect(sized.settings.art.max_size).toEqual({});
    expect(sized.reopen).toBe(true);
    const out = await m.updateSettings({
      network: null,
      junk: { a: 1 },
    } as never);
    expect(out.settings.network.timeout_secs).toBe(30);
    expect(Object.keys(out.settings)).not.toContain('junk');
    const proto = JSON.parse(
      '{"__proto__": {"polluted": true}, "general": {"theme": "dark"}}',
    );
    expect((await m.updateSettings(proto)).settings.general.theme).toBe('dark');
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
  });

  it('sets and removes one game folders override, like the Rust merge patch', async () => {
    const m = make();
    const on = await m.updateSettings({
      organize: { game_folders: { onion: true, 'coverly-library': false } },
    });
    expect(on.errors).toEqual([]);
    const off = await m.updateSettings({
      organize: { game_folders: { onion: null } },
    } as never);
    expect(off.errors).toEqual([]);
    expect(off.settings.organize.game_folders).toEqual({
      'coverly-library': false,
    });
    const bad = await m.updateSettings({
      organize: { game_folders: { onion: 'yes' } },
    } as never);
    expect(bad.errors.map((e) => e.field)).toEqual([
      'organize.game_folders.onion',
    ]);
  });

  it('moves the game folders override with a renamed profile and drops it on delete', async () => {
    const storage = new MemoryStorage();
    const m = make(storage);
    const onion = (await m.listProfiles()).find(
      (p) => p.profile.id === 'onion',
    )!;
    await m.saveProfile({ ...onion.profile, id: 'mine', name: 'Mine' }, null);
    await m.updateSettings({ organize: { game_folders: { mine: true } } });
    await m.saveProfile({ ...onion.profile, id: 'ours', name: 'Ours' }, 'mine');
    let s = (await m.getSettings()).settings;
    expect(s.organize.game_folders).toEqual({ ours: true });
    await m.deleteProfile('ours');
    s = (await make(storage).getSettings()).settings;
    expect(s.organize.game_folders ?? {}).toEqual({});
  });

  it('skips hostile stored profiles and renames references with a profile', async () => {
    const storage = new MemoryStorage();
    storage.setItem(
      'coverly.mock.profiles',
      JSON.stringify([
        null,
        { id: 'x' },
        {
          id: 'evil',
          name: 'Evil',
          roms_root: '',
          art_dirs: [],
          gamelist: false,
          slots: {
            cover: {
              template: '{root}/../{stem}.png',
              format: 'png',
              max_width: null,
              max_height: null,
            },
          },
        },
      ]),
    );
    const m = make(storage);
    expect((await m.listProfiles()).every((p) => p.builtin)).toBe(true);
    const onion = (await m.listProfiles()).find(
      (p) => p.profile.id === 'onion',
    )!;
    await m.saveProfile({ ...onion.profile, id: 'mine', name: 'Mine' }, null);
    await m.updateSettings({
      library: { default_profile: 'mine' },
      art: { max_size: { mine: { width: 100, height: 100 } } },
    });
    await m.saveProfile({ ...onion.profile, id: 'ours', name: 'Ours' }, 'mine');
    let s = (await m.getSettings()).settings;
    expect(s.library.default_profile).toBe('ours');
    expect(s.art.max_size).toEqual({ ours: { width: 100, height: 100 } });
    await m.deleteProfile('ours');
    s = (await make(storage).getSettings()).settings;
    expect(s.library.default_profile).toBeNull();
    expect(s.art.max_size).toEqual({});
    await expect(
      m.saveProfile({ id: 'x' } as never, null),
    ).rejects.toMatchObject({ code: 'bad-request' });
  });

  it('refuses unknown credential keys and control characters', async () => {
    const m = make();
    await expect(m.setCredential('nope' as never, 'v')).rejects.toMatchObject({
      code: 'bad-request',
    });
    await expect(
      m.setCredential('screenscraper-user', 'a\u0000b'),
    ).rejects.toMatchObject({ code: 'bad-request' });
    expect(
      (await m.setCredential('screenscraper-user', '   ')).set[
        'screenscraper-user'
      ],
    ).toBe(false);
  });
  describe('Switch name catalogue (catalogs.switch)', () => {
    it('is off by default with the core defaults', async () => {
      const { settings } = await make().getSettings();
      expect(settings.catalogs).toEqual({
        switch: {
          enabled: false,
          icons: false,
          refresh_days: 7,
          fallback: false,
          fallback_url: 'https://api.nlib.cc',
        },
      });
    });

    it('loads stored settings without the group, and keeps good leaves of a bad one', async () => {
      const storage = new MemoryStorage();
      storage.setItem(
        'coverly.mock.settings',
        JSON.stringify({ version: 3, general: { theme: 'dark' } }),
      );
      expect((await make(storage).getSettings()).settings.catalogs).toEqual(
        DEFAULT_SETTINGS.catalogs,
      );
      storage.setItem(
        'coverly.mock.settings',
        JSON.stringify({
          version: 3,
          catalogs: {
            other: { enabled: true },
            switch: {
              enabled: true,
              refresh_days: 1,
              fallback: 'yes',
              fallback_url: 'http://x',
            },
          },
        }),
      );
      const view = await make(storage).getSettings();
      expect(view.settings.catalogs.switch).toEqual({
        ...DEFAULT_SETTINGS.catalogs.switch,
        enabled: true,
      });
      expect(view.fixed).toEqual(
        expect.arrayContaining([
          'catalogs.switch.refresh_days',
          'catalogs.switch.fallback',
          'catalogs.switch.fallback_url',
        ]),
      );
      expect(Object.keys(view.settings.catalogs)).toEqual(['switch']);
    });

    it('validates refresh_days and the fallback URL like the core', async () => {
      const m = make();
      const errs = async (patch: unknown) =>
        (await m.updateSettings(patch as never)).errors.map(
          (e) => `${e.field}:${e.code}`,
        );
      expect(await errs({ catalogs: { switch: { refresh_days: 3 } } })).toEqual(
        ['catalogs.switch.refresh_days:range'],
      );
      expect(
        await errs({ catalogs: { switch: { refresh_days: 200 } } }),
      ).toEqual(['catalogs.switch.refresh_days:range']);
      for (const url of [
        'http://x',
        'https://',
        'https://a b',
        'https://a?x=1',
        'https://u:p@a',
        // Refused by the core's network allowlist too (`is_user_base`).
        'https://api_nlib.cc',
        'https://api.nlib.cc:99999',
        'https://ñ.example',
        'https://api.nlib.cc/a/../b',
        'https://api.nlib.cc/%2e%2e/x',
        'https://api.nlib.cc/a%2Fb',
        'https://api.nlib.cc/a%5cb',
        'https://api.nlib.cc/\u007f',
      ])
        expect(
          await errs({ catalogs: { switch: { fallback_url: url } } }),
        ).toEqual(['catalogs.switch.fallback_url:invalid']);
      for (const url of [
        'https://api.nlib.cc',
        'https://mirror.example.org/titles',
        'https://127.0.0.1:8443',
        'https://[::1]:8443/v1',
      ])
        expect(
          await errs({ catalogs: { switch: { fallback_url: url } } }),
        ).toEqual([]);
      expect(
        await errs({ catalogs: { switch: { fallback_url: ' ' } } }),
      ).toEqual(['catalogs.switch.fallback_url:required']);
      expect(await errs({ catalogs: { switch: { enabled: 'yes' } } })).toEqual([
        'catalogs.switch.enabled:invalid',
      ]);
      expect(await errs({ catalogs: { switch: 5 } })).toEqual([
        'catalogs.switch:invalid',
      ]);
    });

    it('round-trips a patch, trims the URL and keeps icons and fallback off without the catalogue', async () => {
      const storage = new MemoryStorage();
      const m = make(storage);
      const alone = await m.updateSettings({
        catalogs: { switch: { icons: true, fallback: true } },
      });
      expect(alone.errors).toEqual([]);
      expect(alone.settings.catalogs.switch.icons).toBe(false);
      expect(alone.settings.catalogs.switch.fallback).toBe(false);
      const on = await m.updateSettings({
        catalogs: {
          switch: {
            enabled: true,
            icons: true,
            fallback: true,
            refresh_days: 30,
            fallback_url: ' https://mirror.example.org/ ',
          },
        },
      });
      expect(on.errors).toEqual([]);
      expect(on.reopen).toBe(false);
      expect(
        (await make(storage).getSettings()).settings.catalogs.switch,
      ).toEqual({
        enabled: true,
        icons: true,
        refresh_days: 30,
        fallback: true,
        fallback_url: 'https://mirror.example.org',
      });
      const off = await m.updateSettings({
        catalogs: { switch: { enabled: false } },
      });
      expect(off.settings.catalogs.switch).toMatchObject({
        enabled: false,
        icons: false,
        fallback: false,
        refresh_days: 30,
      });
      const reset = await m.updateSettings({ catalogs: null } as never);
      expect(reset.settings.catalogs).toEqual(DEFAULT_SETTINGS.catalogs);
    });
  });

  it('opens credit links by id and keeps the Switch catalogue behind its setting', async () => {
    const m = make();
    await m.openCredit('screenscraper', 'license');
    expect(m.opened).toEqual(['credit:screenscraper:license']);
    // Emulator sources carry no link; unknown ids neither (like Rust).
    await expect(m.openCredit('dolphin', 'site')).rejects.toMatchObject({
      code: 'bad-request',
    });
    await expect(m.openCredit('nope', 'site')).rejects.toMatchObject({
      code: 'bad-request',
    });

    expect(await m.catalogStatus('es-ES')).toEqual({ state: 'off' });
    await expect(m.catalogUpdate()).rejects.toMatchObject({
      code: 'bad-request',
    });
    await m.updateSettings({ catalogs: { switch: { enabled: true } } });
    expect(await m.catalogStatus()).toEqual({ state: 'pending' });
    expect((await m.catalogUpdate()).state).toBe('ready');
    expect((await m.catalogRemove()).state).toBe('pending');
    await expect(m.catalogIcon('0100000000AA0000')).rejects.toMatchObject({
      code: 'art-missing',
    });
  });

  it('simulates the catalogue download with progress, and keeps nothing when it is turned off meanwhile', async () => {
    const m = make();
    await m.updateSettings({ catalogs: { switch: { enabled: true } } });
    const seen: CatalogStatus[] = [];
    const stop = await m.onCatalogProgress((s) => seen.push(s));
    const done = await m.catalogUpdate('en');
    stop();
    expect(done).toMatchObject({ state: 'ready', count: 17_342 });
    expect(seen.length).toBeGreaterThan(1);
    expect(seen.every((s) => s.state === 'downloading')).toBe(true);
    const bytes = seen.map((s) => (s.state === 'downloading' ? s.done : -1));
    expect(bytes).toEqual([...bytes].sort((a, b) => a - b));
    expect(seen[0]).toMatchObject({ done: 0, total: 92_400_000 });

    // Off deletes it; on again, a download stopped half way keeps nothing.
    await m.updateSettings({ catalogs: { switch: { enabled: false } } });
    expect(await m.catalogStatus()).toEqual({ state: 'off' });
    await m.updateSettings({ catalogs: { switch: { enabled: true } } });
    expect(await m.catalogStatus()).toEqual({ state: 'pending' });
    const running = m.catalogUpdate();
    expect((await m.catalogStatus()).state).toBe('downloading');
    await m.catalogCancel();
    expect((await running).state).toBe('pending');
  });
});

describe('mock integrations', () => {
  afterEach(() => window.history.replaceState(null, '', '/'));

  const backend = (o: MockOptions = {}) =>
    createMockBackend({
      delayMs: 0,
      now: FIXTURE_NOW,
      storage: new MemoryStorage(),
      ...o,
    });
  const card = (views: IntegrationView[], id: string) => {
    const v = views.find((x) => x.id === id);
    if (!v) throw new Error(`no card ${id}`);
    return v;
  };
  const sgdbOn = {
    sources: {
      order: [
        { id: 'libretro', enabled: true },
        { id: 'steamgriddb', enabled: true },
        { id: 'screenscraper', enabled: false },
        { id: 'embedded', enabled: true },
      ],
    },
  } satisfies SettingsPatch;

  it('default: one card per working integration, SteamGridDB follows its key and test', async () => {
    const m = backend();
    let v = await m.integrationsView();
    expect(v.map((x) => x.id)).toEqual([
      'libretro',
      'steamgriddb',
      'screenscraper',
      'switch-catalog',
      'updates',
      'igdb',
      'retroachievements',
      'gametdb',
      'wikidata',
      'x360db',
    ]);
    // Off in Fuentes by default (D6: `off` comes first).
    expect(card(v, 'steamgriddb')).toEqual({
      id: 'steamgriddb',
      enabled: false,
      built: true,
      fields: [{ key: 'steamgriddb-api-key', set: false }],
      state: 'off',
      status: { state: 'off' },
    });
    // No developer credentials, like every official build.
    expect(card(v, 'screenscraper')).toMatchObject({
      built: false,
      state: 'unavailable',
    });
    expect(card(v, 'switch-catalog')).toMatchObject({
      enabled: false,
      fields: [],
      state: 'off',
    });
    expect(card(v, 'updates')).toMatchObject({ enabled: true, state: 'saved' });

    await m.updateSettings(sgdbOn);
    v = await m.integrationsView();
    expect(card(v, 'steamgriddb')).toMatchObject({
      enabled: true,
      state: 'not-configured',
      reason: { kind: 'missing', detail: 'api-key' },
    });
    await m.setCredential('steamgriddb-api-key', 'x');
    v = await m.integrationsView();
    expect(card(v, 'steamgriddb')).toEqual({
      id: 'steamgriddb',
      enabled: true,
      built: true,
      fields: [{ key: 'steamgriddb-api-key', set: true }],
      state: 'saved',
      status: { state: 'unchecked' },
    });
    expect(await m.testIntegration('steamgriddb')).toEqual({ verdict: 'ok' });
    expect(card(await m.integrationsView(), 'steamgriddb')).toMatchObject({
      state: 'connected',
      checked_at: FIXTURE_NOW,
    });

    // Saving another key drops what the last test said about the old one.
    await m.setCredential('steamgriddb-api-key', 'bad-key');
    expect(card(await m.integrationsView(), 'steamgriddb').state).toBe('saved');
    expect(await m.testIntegration('steamgriddb')).toEqual({
      verdict: 'invalid',
    });
    expect(card(await m.integrationsView(), 'steamgriddb')).toMatchObject({
      state: 'error',
      reason: { kind: 'check', detail: 'invalid' },
      checked_at: FIXTURE_NOW,
    });
    await m.setCredential('steamgriddb-api-key', 'offline-key');
    expect((await m.testIntegration('steamgriddb')).verdict).toBe('offline');
    expect(card(await m.integrationsView(), 'steamgriddb')).toMatchObject({
      state: 'error',
      reason: { kind: 'check', detail: 'offline' },
    });
    await m.setCredential('steamgriddb-api-key', 'down-key');
    expect((await m.testIntegration('steamgriddb')).verdict).toBe(
      'unavailable',
    );
    expect(card(await m.integrationsView(), 'steamgriddb')).toMatchObject({
      state: 'error',
      reason: { kind: 'check', detail: 'unavailable' },
    });

    expect(await m.testIntegration('screenscraper')).toEqual({
      verdict: 'unavailable',
    });
    expect(await m.testIntegration('retroachievements')).toEqual({
      verdict: 'missing',
    });
    for (const id of ['switch-catalog', 'updates', 'rawg', 'nope'])
      await expect(m.testIntegration(id)).rejects.toMatchObject({
        code: 'bad-request',
      });
  });

  it('the catalogue card follows its switch; the state is mapped in the UI (IP-1)', async () => {
    const m = backend();
    await m.updateSettings({ catalogs: { switch: { enabled: true } } });
    expect(card(await m.integrationsView(), 'switch-catalog')).toMatchObject({
      enabled: true,
      state: 'saved',
    });
  });

  it('?mockIntegrations=empty: nothing stored and the catalogue off', async () => {
    const storage = new MemoryStorage();
    const seeded = backend({ storage });
    await seeded.setCredential('steamgriddb-api-key', 'x');
    await seeded.updateSettings({ catalogs: { switch: { enabled: true } } });
    window.history.replaceState(null, '', '/?mockIntegrations=empty');
    const m = backend({ storage });
    const v = await m.integrationsView();
    expect(v.flatMap((x) => x.fields).every((f) => !f.set)).toBe(true);
    expect(card(v, 'switch-catalog').state).toBe('off');
    expect(Object.values((await m.credentialStatus()).set)).toEqual([
      false,
      false,
      false,
      false,
      false,
      false,
      false,
    ]);
  });

  it('?mockIntegrations=saved: every key stored', async () => {
    window.history.replaceState(null, '', '/?mockIntegrations=saved');
    const m = backend();
    const st = await m.credentialStatus();
    expect(Object.values(st.set)).toEqual([
      true,
      true,
      true,
      true,
      true,
      true,
      true,
    ]);
    const v = await m.integrationsView();
    expect(card(v, 'steamgriddb').state).toBe('saved');
    expect(card(v, 'screenscraper')).toMatchObject({
      state: 'unavailable',
      fields: [
        { key: 'screenscraper-user', set: true },
        { key: 'screenscraper-password', set: true },
      ],
    });
  });

  it('?mockIntegrations=error: SteamGridDB stored and refused', async () => {
    window.history.replaceState(null, '', '/?mockIntegrations=error');
    const m = backend();
    expect(card(await m.integrationsView(), 'steamgriddb')).toMatchObject({
      enabled: true,
      state: 'error',
      reason: { kind: 'check', detail: 'invalid' },
      checked_at: FIXTURE_NOW,
    });
    expect(await m.testSourceKey('steamgriddb')).toBe('invalid');
  });

  it('?mockIntegrations=quota: a dev build whose ScreenScraper quota is used up', async () => {
    window.history.replaceState(null, '', '/?mockIntegrations=quota');
    const m = backend();
    expect(card(await m.integrationsView(), 'screenscraper')).toEqual({
      id: 'screenscraper',
      enabled: true,
      built: true,
      fields: [
        { key: 'screenscraper-user', set: true },
        { key: 'screenscraper-password', set: true },
      ],
      state: 'quota',
      quota: {
        requests_today: 20_000,
        max_requests_per_day: 20_000,
        max_threads: 1,
      },
      quota_at: FIXTURE_NOW,
      status: {
        state: 'limited-daily',
        since: FIXTURE_NOW,
        at: FIXTURE_NOW,
        fresh_until: FIXTURE_NOW + 86_400,
      },
    });
  });

  it('?mockIntegrations=nodev is the default; dev builds ScreenScraper with a quota on test', async () => {
    window.history.replaceState(null, '', '/?mockIntegrations=nodev');
    expect(
      card(await backend().integrationsView(), 'screenscraper').state,
    ).toBe('unavailable');
    window.history.replaceState(null, '', '/?mockIntegrations=dev');
    const m = backend();
    expect((await m.sourcesInfo())[2]).toMatchObject({
      id: 'screenscraper',
      built: true,
    });
    expect(card(await m.integrationsView(), 'screenscraper')).toMatchObject({
      built: true,
      state: 'saved',
    });
    const quota = {
      requests_today: 1234,
      max_requests_per_day: 20_000,
      max_threads: 1,
      errors_today: 37,
      max_errors_per_day: 2_000,
    };
    expect(await m.testIntegration('screenscraper')).toEqual({
      verdict: 'ok',
      quota,
    });
    expect(card(await m.integrationsView(), 'screenscraper')).toMatchObject({
      state: 'connected',
      quota,
      quota_at: FIXTURE_NOW,
      checked_at: FIXTURE_NOW,
    });
    // «Olvidar credenciales» clears both keys and what the test said.
    const after = card(
      await m.forgetIntegration('screenscraper'),
      'screenscraper',
    );
    expect(after).toMatchObject({
      state: 'not-configured',
      reason: { kind: 'missing', detail: 'user' },
    });
    expect(after.quota).toBeUndefined();
    expect(after.checked_at).toBeUndefined();
    const st = await m.credentialStatus();
    expect(st.set['screenscraper-user']).toBe(false);
    expect(st.set['screenscraper-password']).toBe(false);
    expect(await m.testIntegration('screenscraper')).toEqual({
      verdict: 'missing',
    });
  });

  it('an unknown scenario is the default', () => {
    expect(readMockIntegrations()).toBeNull();
    window.history.replaceState(null, '', '/?mockIntegrations=lots');
    expect(readMockIntegrations()).toBeNull();
    window.history.replaceState(null, '', '/?mockIntegrations=quota');
    expect(readMockIntegrations()).toBe('quota');
  });

  it.each(['locked', 'denied', 'unavailable'] as const)(
    '?mockKeychain=%s: saving fails and credentialed cards say why',
    async (kind) => {
      expect(readMockKeychain()).toBeNull();
      window.history.replaceState(
        null,
        '',
        `/?mockKeychain=${kind}&mockIntegrations=saved`,
      );
      expect(readMockKeychain()).toBe(kind);
      const m = backend();
      const st = await m.credentialStatus();
      expect(st.available).toBe(kind !== 'unavailable');
      expect(Object.values(st.set)).toEqual([
        false,
        false,
        false,
        false,
        false,
        false,
        false,
      ]);
      await expect(
        m.setCredential('steamgriddb-api-key', 'x'),
      ).rejects.toMatchObject({ code: `keychain-${kind}` });
      await expect(
        m.clearCredential('steamgriddb-api-key'),
      ).rejects.toMatchObject({ code: `keychain-${kind}` });
      await expect(m.forgetIntegration('steamgriddb')).rejects.toMatchObject({
        code: `keychain-${kind}`,
      });
      const v = await m.integrationsView();
      for (const id of ['steamgriddb'] as const)
        expect(card(v, id)).toMatchObject({
          state: 'error',
          reason: { kind: 'keychain', detail: kind },
          fields: [{ key: 'steamgriddb-api-key', set: false }],
        });
      // A card without fields never reads the keychain.
      expect(card(v, 'updates').state).toBe('saved');
      expect(card(v, 'switch-catalog').state).toBe('off');
    },
  );

  it('?mockPlatform= picks appInfo().platform', async () => {
    expect(readMockPlatform()).toBe('macos');
    for (const p of ['macos', 'windows', 'linux'] as const) {
      window.history.replaceState(null, '', `/?mockPlatform=${p}`);
      expect((await backend().appInfo()).platform).toBe(p);
    }
    window.history.replaceState(null, '', '/?mockPlatform=amiga');
    expect(readMockPlatform()).toBe('macos');
    expect((await backend({ platform: 'linux' }).appInfo()).platform).toBe(
      'linux',
    );
  });

  it('forget refuses planned, unknown and field-less integrations', async () => {
    const m = backend();
    for (const id of ['rawg', 'nope', 'switch-catalog', 'updates'])
      await expect(m.forgetIntegration(id)).rejects.toMatchObject({
        code: 'bad-request',
      });
  });

  it('opens the official help page of an integration by id, and the roadmap', async () => {
    const m = backend();
    await m.openIntegrationHelp('steamgriddb');
    await m.openIntegrationHelp('screenscraper');
    await m.openLink('roadmap');
    expect(m.opened).toEqual([
      'help:steamgriddb',
      'help:screenscraper',
      'link:roadmap',
    ]);
    for (const id of ['updates', 'nope'])
      await expect(m.openIntegrationHelp(id)).rejects.toMatchObject({
        code: 'bad-request',
      });
  });

  it('never stores a credential value', async () => {
    window.localStorage.clear();
    const m = backend({ storage: window.localStorage });
    await m.setCredential('steamgriddb-api-key', 'sk-SECRET');
    await m.setCredential('screenscraper-password', 'sk-SECRET');
    await m.testIntegration('steamgriddb');
    await m.integrationsView();
    expect(JSON.stringify(window.localStorage)).not.toContain('sk-SECRET');
    expect(JSON.stringify(await m.integrationsView())).not.toContain('SECRET');
    window.localStorage.clear();
  });

  it('?mockServices=down: the second check finds libretro back, and it rests', async () => {
    const m = createMockBackend({
      delayMs: 0,
      storage: null,
      now: FIXTURE_NOW,
      services: 'down',
    });
    const state = async () =>
      card(await m.integrationsStatus(), 'libretro').status.state;
    const told = vi.fn();
    await m.onIntegrationsChanged(told);
    expect(await state()).toBe('down');
    expect(await m.checkService('libretro')).toEqual({ asked: true });
    expect(told).toHaveBeenCalledTimes(1);
    expect(await m.checkService('libretro')).toEqual({
      asked: false,
      wait: 60,
    });
    expect(await state()).toBe('down');
    await m.testIntegration('libretro');
    expect(await state()).toBe('ok');
    await expect(m.checkService('wikidata')).rejects.toMatchObject({
      code: 'bad-request',
    });
  });
});
