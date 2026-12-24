import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { useStorageJobStore } from '@/stores/storageJobStore';

import { StorageJobDialog } from './StorageJobDialog';

const initial = useStorageJobStore.getState();

describe('StorageJobDialog', () => {
  beforeEach(() => useStorageJobStore.setState(initial, true));

  it('says which file was open, and that the original stays', () => {
    useStorageJobStore.setState({
      job: { kind: 'move', names: new Map(), to: 'B' },
      status: 'done',
      report: {
        job: 'organize-0001',
        moved: 0,
        copied: 1,
        extracted: 0,
        skipped: 0,
        failed: 0,
        set_aside: 0,
        paused: null,
        pause_reason: null,
        resumable_items: [],
        items: [
          {
            item: 0,
            status: 'copied-not-removed',
            targets: ['/B/GBA/Alpha.gba', '/B/GBA/Alpha.sav'],
            in_use: ['/A/GBA/Alpha.sav'],
          },
        ],
      },
    });
    render(
      <I18nProvider locale="en">
        <StorageJobDialog />
      </I18nProvider>,
    );
    expect(screen.getByRole('listitem')).toHaveTextContent(
      /^Alpha\.sav · A program had it open, so the original stays\./,
    );
    // Not the other reason as well.
    expect(screen.queryByText(/could not be deleted/)).toBeNull();
  });

  it('says that a game was moved elsewhere since', () => {
    useStorageJobStore.setState({
      job: { kind: 'move', names: new Map([[0, 'Alpha']]), to: 'B' },
      status: 'done',
      report: {
        job: 'organize-0001',
        moved: 0,
        copied: 0,
        extracted: 0,
        skipped: 1,
        failed: 0,
        set_aside: 0,
        paused: null,
        pause_reason: null,
        resumable_items: [],
        items: [
          { item: 0, status: 'skipped', reason: 'moved-on', targets: [] },
        ],
      },
    });
    render(
      <I18nProvider locale="en">
        <StorageJobDialog />
      </I18nProvider>,
    );
    expect(screen.getByRole('listitem')).toHaveTextContent(
      /moved elsewhere since/,
    );
  });

  it('says the new name of an original whose name was taken', () => {
    useStorageJobStore.setState({
      job: { kind: 'move', names: new Map(), to: 'B' },
      status: 'done',
      report: {
        job: 'organize-0001',
        moved: 0,
        copied: 1,
        extracted: 0,
        skipped: 0,
        failed: 0,
        set_aside: 0,
        paused: null,
        pause_reason: null,
        resumable_items: [],
        items: [
          {
            item: 0,
            status: 'copied-not-removed',
            targets: ['/B/GBA/Alpha.sav'],
          },
        ],
        originals_renamed: ['/A/GBA/Alpha (1).sav'],
      },
    });
    render(
      <I18nProvider locale="en">
        <StorageJobDialog />
      </I18nProvider>,
    );
    expect(screen.getByRole('listitem')).toHaveTextContent(
      /^Alpha \(1\)\.sav · Another file took the name/,
    );
  });
});
