import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { BackendError } from '@/ipc/errors';
import { createMockBackend } from '@/ipc/mock/mockBackend';
import type { ArtOriginView } from '@/ipc/types';

import { ArtOrigin } from './ArtOrigin';

const origin = (over: Partial<ArtOriginView> = {}): ArtOriginView => ({
  slot: 'box-back',
  source: 'gametdb',
  language: 'en',
  format: 'jpg',
  size: [1024, 717],
  bytes: 217_000,
  written_at: 1_800_000_000,
  changed: false,
  link: true,
  ...over,
});

function show(o: ArtOriginView, locale: 'es' | 'en' = 'es') {
  const backend = createMockBackend({ delayMs: 0 });
  setBackend(backend);
  const open = vi.spyOn(backend, 'openArtOrigin').mockResolvedValue();
  const { container } = render(
    <I18nProvider locale={locale}>
      <ArtOrigin generation={3} entryId={7} origin={o} />
    </I18nProvider>,
  );
  return { open, text: () => container.textContent };
}

describe('ArtOrigin', () => {
  afterEach(() => setBackend(null));

  it('says the source, the language, the format, the size and the weight', () => {
    const { text } = show(origin());
    expect(text()).toContain('De GameTDB · inglés · JPEG');
    expect(text()).toMatch(/1024 × 717 · 211,9 KB/);
  });

  it('names the author and leaves out what is not known', () => {
    const o = origin({
      source: 'steamgriddb',
      author: 'lantern',
      format: 'png',
    });
    delete o.language;
    const { text } = show(o, 'en');
    expect(text()).toContain('From SteamGridDB, by lantern · PNG');
  });

  it('opens the image at its source through the back end', async () => {
    const { open } = show(origin());
    await userEvent.click(
      screen.getByRole('button', { name: 'Ver el origen' }),
    );
    expect(open).toHaveBeenCalledWith(3, 7, 'box-back');
  });

  it('says when the link could not be opened', async () => {
    const { open } = show(origin());
    open.mockRejectedValue(new BackendError('not-found', 'art origin'));
    await userEvent.click(
      screen.getByRole('button', { name: 'Ver el origen' }),
    );
    expect(await screen.findByRole('alert')).toBeInTheDocument();
  });

  it('has no link when the source has no page to show', () => {
    show(origin({ link: false }));
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('a file changed later says so, not the size of the old one', () => {
    const { text } = show(origin({ changed: true }));
    expect(text()).toContain('Cambiada después');
    expect(text()).not.toContain('1024');
    expect(text()).not.toContain('JPEG');
  });

  it('shows a source it does not know by its own id, as text', () => {
    const { text } = show(origin({ source: '<b>x</b>' }));
    expect(text()).toContain('De <b>x</b>');
  });
});
