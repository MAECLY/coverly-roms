import { act, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import { Root } from '@/Root';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import { resetLibraryStore } from '@/stores/libraryStore';
import {
  resetNavStore,
  SETTINGS_SECTIONS,
  useNavStore,
  type SettingsSection,
} from '@/stores/navStore';
import { resetSettingsStore } from '@/stores/settingsStore';
import { stubLayout } from '@/test/layout';
import { MemoryStorage } from '@/test/storage';

import en from '../../../locales/en/ui.json';
import es from '../../../locales/es/ui.json';
import { CREDITS } from '@/lib/credits';
import { integrationDomId, PLANNED, WORKING } from '@/lib/integrations';

import { foldCount, SETTINGS_INDEX, type SettingsFold } from './registry';

const FOLDS: readonly SettingsFold[] = [
  'library-advanced',
  'organize-advanced',
  'duplicates-advanced',
  'integrations-switch-advanced',
];

/** Ids that belong to a control but are not one (its help, hint, error,
 * details). */
const NOT_A_CONTROL = /-(description|hint|error|more)$/;

function lookup(catalog: object, key: string): string | undefined {
  const value = key
    .split('.')
    .reduce<unknown>(
      (node, part) =>
        node && typeof node === 'object'
          ? (node as Record<string, unknown>)[part]
          : undefined,
      catalog,
    );
  return typeof value === 'string' ? value : undefined;
}

let backend: MockBackend;
let restore: () => void;

describe('settings registry', () => {
  beforeEach(() => {
    backend = createMockBackend({
      delayMs: 0,
      now: FIXTURE_NOW,
      storage: new MemoryStorage(),
    });
    setBackend(backend);
    resetSettingsStore();
    resetLibraryStore();
    resetNavStore();
    restore = stubLayout(1280, 800);
  });
  afterEach(() => {
    restore();
    setBackend(null);
  });

  it('has one credit- entry per credits.json entry, in the Credits tab', () => {
    const credits = SETTINGS_INDEX.filter((e) => e.id.startsWith('credit-'));
    expect(credits.map((e) => e.id)).toEqual(
      CREDITS.map((c) => `credit-${c.id}`),
    );
    expect(credits.every((e) => e.section === 'credits')).toBe(true);
  });

  it('ids are unique', () => {
    const ids = SETTINGS_INDEX.map((e) => e.id);
    expect(ids.filter((id, i) => ids.indexOf(id) !== i)).toEqual([]);
  });

  it('every label, hint and keywords key exists in both locales', () => {
    const missing = SETTINGS_INDEX.flatMap((e) =>
      [e.label, e.hint, e.keywords]
        .filter((k): k is string => typeof k === 'string')
        .flatMap((k) =>
          (
            [
              ['en', en],
              ['es', es],
            ] as const
          )
            .filter(([, catalog]) => lookup(catalog, k) === undefined)
            .map(([l]) => `${l}:${k} (${e.id})`),
        ),
    );
    expect(missing).toEqual([]);
  });

  it('every search keyword group is used by an entry', () => {
    const used = new Set(SETTINGS_INDEX.map((e) => e.keywords));
    const orphans = [en, es].flatMap((catalog) =>
      [
        ...Object.keys(catalog.settings.keywords).map(
          (k) => `settings.keywords.${k}`,
        ),
        ...Object.keys(catalog.integrations.keywords).map(
          (k) => `integrations.keywords.${k}`,
        ),
      ].filter((k) => !used.has(k)),
    );
    expect(orphans).toEqual([]);
  });

  it('has one integration- entry per working service, in the Integrations tab', () => {
    const cards = SETTINGS_INDEX.filter((e) => e.id.startsWith('integration-'));
    expect(cards.map((e) => e.id)).toEqual(
      WORKING.map((e) => integrationDomId(e.id)),
    );
    expect(cards.every((e) => e.section === 'integrations')).toBe(true);
    // The card is the landing spot: no fold, the focus effect opens it.
    expect(cards.every((e) => e.fold === undefined)).toBe(true);
  });

  it('finds the coming-later list, with no entry per planned service', () => {
    expect(
      SETTINGS_INDEX.filter((e) => e.id === 'integrations-planned'),
    ).toHaveLength(1);
    for (const p of PLANNED)
      expect(
        SETTINGS_INDEX.some((e) => e.id === integrationDomId(p.id)),
        p.id,
      ).toBe(false);
  });

  it('no longer has the Switch catalogue ids of the Sources tab', () => {
    expect(
      SETTINGS_INDEX.filter((e) => e.id.startsWith('setting-sources-switch')),
    ).toEqual([]);
    // Fuentes only indexes its SteamGridDB group (art slots §8.5) and its
    // game sheet sources (tanda B §8.5).
    expect(
      SETTINGS_INDEX.filter(
        (e) =>
          e.section === 'sources' &&
          !e.id.startsWith('setting-sgdb-') &&
          !e.id.startsWith('setting-sheet-'),
      ),
    ).toEqual([]);
  });

  it('counts the entries of each fold', () => {
    expect(foldCount('library-advanced')).toBe(2);
    expect(foldCount('organize-advanced')).toBe(1);
    expect(foldCount('integrations-switch-advanced')).toBe(2);
    expect(
      FOLDS.every((f) => foldCount(f) > 0),
      'every fold holds at least one setting',
    ).toBe(true);
  });

  it('has an entry for every setting control in every tab, and no other', async () => {
    const settings = (await backend.getSettings()).settings;
    expect(
      Object.keys(settings.dedupe.container_order).length,
      'the mock seeds at least one format order row',
    ).toBeGreaterThan(0);

    render(<Root />);
    await screen.findByRole('button', { name: 'Settings' });
    act(() => {
      for (const f of FOLDS) useNavStore.getState().setFold(f, true);
    });

    const unindexed: string[] = [];
    const absent: string[] = [];
    const wrongFold: string[] = [];
    for (const s of SETTINGS_SECTIONS.filter(
      (x): x is Exclude<SettingsSection, 'about'> => x !== 'about',
    )) {
      act(() => useNavStore.getState().openSettings(s));
      const entries = SETTINGS_INDEX.filter((e) => e.section === s);
      const panel = await screen.findByRole('tabpanel');
      // Wait for the tab's async content (profiles, settings) to render.
      await waitFor(() => {
        for (const e of entries.filter((x) => !x.family))
          if (!document.getElementById(e.id)) throw new Error(e.id);
      }).catch(() => undefined);

      const controls = [
        ...panel.querySelectorAll('[id^="setting-"]'),
        // An integration card's header: the card it opens is its own.
        ...[...panel.querySelectorAll('[id^="integration-"]')].filter(
          (el) =>
            el
              .closest('[data-advanced-fold]')
              ?.getAttribute('data-advanced-fold') === el.id,
        ),
      ].filter((el) => !NOT_A_CONTROL.test(el.id));
      for (const el of controls) {
        const entry =
          entries.find((e) => e.id === el.id) ??
          entries.find((e) => e.family && el.id.startsWith(e.id));
        if (!entry) {
          unindexed.push(`${s}: ${el.id}`);
          continue;
        }
        const closest =
          el
            .closest('[data-advanced-fold]')
            ?.getAttribute('data-advanced-fold') ?? undefined;
        const fold = closest === el.id ? undefined : closest;
        if (entry.fold !== fold)
          wrongFold.push(`${el.id}: entry ${entry.fold} vs DOM ${fold}`);
      }
      for (const e of entries)
        if (!document.getElementById(e.id)) absent.push(`${s}: ${e.id}`);
    }

    // One assertion, so a failure lists every gap at once.
    expect({ unindexed, absent, wrongFold }).toEqual({
      unindexed: [],
      absent: [],
      wrongFold: [],
    });
  });
});
