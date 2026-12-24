import { beforeEach, describe, expect, it } from 'vitest';

import {
  resetNavStore,
  SETTINGS_GROUPS,
  SETTINGS_SECTIONS,
  useNavStore,
} from './navStore';

const nav = () => useNavStore.getState();

describe('navStore settings round trip', () => {
  beforeEach(() => resetNavStore());

  it('records the screen Settings was opened from and returns there', () => {
    nav().openDuplicates('/Volumes/SD');
    nav().openSettings('library');
    expect(nav().settingsFrom).toBe('duplicates');
    nav().closeSettings();
    expect(nav().screen).toBe('duplicates');
    expect(nav().settingsFrom).toBeNull();
    expect(nav().duplicatesRoot).toBe('/Volumes/SD');
  });

  it('opening Settings from a device returns to it', () => {
    nav().openDevice('dev-1');
    nav().openSettings();
    nav().closeSettings();
    expect(nav().screen).toBe('device');
    expect(nav().deviceId).toBe('dev-1');
    nav().closeDevice();
    expect(nav()).toMatchObject({ screen: 'main', deviceId: null });
  });

  it('does not overwrite settingsFrom from inside Settings', () => {
    nav().openOrganize('/Users/demo/Downloads');
    nav().openSettings('library');
    nav().openSettings('matching');
    expect(nav().settingsFrom).toBe('organize');
    expect(nav().section).toBe('matching');
  });

  it('falls back to main when the screen has nothing to show', () => {
    nav().openDuplicates('/Volumes/SD');
    nav().openSettings();
    useNavStore.setState({ duplicatesRoot: null });
    nav().closeSettings();
    expect(nav().screen).toBe('main');
    nav().openOrganize('/Users/demo/Downloads');
    nav().openSettings();
    useNavStore.setState({ organizeSource: null });
    nav().closeSettings();
    expect(nav().screen).toBe('main');
  });

  it('records main as the opener and clears the focus target on Back', () => {
    nav().openSettings('library', { focus: 'setting-library-include-hidden' });
    expect(nav().settingsFrom).toBe('main');
    nav().closeSettings();
    expect(nav().screen).toBe('main');
    expect(nav().settingsFrom).toBeNull();
    expect(nav().focusSetting).toBeNull();
  });

  it('ignores an unknown tab id passed to openSettings', () => {
    nav().openSettings('sources');
    nav().openSettings('nope' as never);
    expect(nav().screen).toBe('settings');
    expect(nav().section).toBe('sources');
  });

  it('keeps the last tab, ignores unknown ids and sets the focus target', () => {
    nav().openSettings('art');
    nav().closeSettings();
    nav().openSettings();
    expect(nav().section).toBe('art');
    nav().setSection('nope' as never);
    expect(nav().section).toBe('art');
    nav().openSettings('library', { focus: 'setting-library-include-hidden' });
    expect(nav().focusSetting).toBe('setting-library-include-hidden');
    nav().clearFocusSetting();
    expect(nav().focusSetting).toBeNull();
  });

  it('keeps folds open for the session, not across a reset', () => {
    nav().setFold('library-advanced', true);
    nav().setFold('library-advanced', true);
    expect(nav().openFolds).toEqual(['library-advanced']);
    nav().closeSettings();
    expect(nav().openFolds).toEqual(['library-advanced']);
    nav().setFold('library-advanced', false);
    expect(nav().openFolds).toEqual([]);
    nav().setFold('x', true);
    resetNavStore();
    expect(nav().openFolds).toEqual([]);
  });
});

describe('settings tabs', () => {
  it('has Credits as the last tab, after About, outside any group', () => {
    expect(SETTINGS_SECTIONS).toHaveLength(14);
    expect(SETTINGS_SECTIONS.slice(-2)).toEqual(['about', 'credits']);
    expect(SETTINGS_GROUPS.credits).toBeNull();
  });

  it('has Integrations right after Sources, in the covers group', () => {
    const i = SETTINGS_SECTIONS.indexOf('integrations');
    expect(SETTINGS_SECTIONS[i - 1]).toBe('sources');
    expect(SETTINGS_SECTIONS[i + 1]).toBe('network');
    expect(SETTINGS_GROUPS.integrations).toBe('covers');
  });

  it('opens the Integrations tab focused on a card', () => {
    resetNavStore();
    nav().openSettings('integrations', { focus: 'integration-screenscraper' });
    expect(nav().section).toBe('integrations');
    expect(nav().focusSetting).toBe('integration-screenscraper');
  });

  it('opens the Credits tab', () => {
    resetNavStore();
    nav().openSettings('credits');
    expect(nav().section).toBe('credits');
  });
});
