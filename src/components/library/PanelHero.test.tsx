import { fireEvent, render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { setBackend, type Backend } from '@/ipc/backend';
import type { ArtMarks, EntryView, Media } from '@/ipc/types';
import { clearArtCache } from '@/lib/artCache';
import { DEFAULT_SETTINGS } from '@/lib/settingsRules';
import { resetSettingsStore, useSettingsStore } from '@/stores/settingsStore';

import { PanelHero } from './PanelHero';

let reads: Media[] = [];
let stills: (boolean | undefined)[] = [];

function entry(art: Partial<ArtMarks>): EntryView {
  return {
    id: 3,
    name: 'Lantern Harbor (USA)',
    art: { cover: 'present', screenshot: 'missing', title: 'missing', ...art },
  } as unknown as EntryView;
}

function animated(on: boolean) {
  useSettingsStore.setState({
    settings: {
      ...DEFAULT_SETTINGS,
      sources: {
        ...DEFAULT_SETTINGS.sources,
        steamgriddb: { ...DEFAULT_SETTINGS.sources.steamgriddb, animated: on },
      },
    },
  });
}

function reducedMotion(reduce: boolean) {
  vi.stubGlobal('matchMedia', (q: string) => ({
    matches: reduce && q.includes('reduce'),
    media: q,
    addEventListener() {},
    removeEventListener() {},
  }));
}

const imgs = (c: HTMLElement) => [...c.querySelectorAll('img')];

describe('PanelHero', () => {
  beforeEach(() => {
    reads = [];
    stills = [];
    clearArtCache();
    resetSettingsStore();
    setBackend({
      readArt: async (
        _g: number,
        _id: number,
        media: Media,
        still?: boolean,
      ) => {
        reads.push(media);
        stills.push(still);
        return { bytes: new Uint8Array([1]), mime: 'image/png' };
      },
    } as unknown as Backend);
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    setBackend(null);
  });

  it('no_band_without_background', () => {
    const { container } = render(
      <PanelHero generation={1} entry={entry({ logo: 'kept' })} />,
    );
    expect(container.querySelector('.drawer-hero')).toBeNull();
    expect(reads).toEqual([]);
  });

  it('background_alone_without_logo_and_no_scrim', async () => {
    const { container, findByRole } = render(
      <PanelHero generation={1} entry={entry({ background: 'present' })} />,
    );
    const band = container.querySelector('.drawer-hero')!;
    await findByRole('presentation', { hidden: true });
    expect(band).not.toHaveAttribute('data-logo');
    expect(imgs(container)).toHaveLength(1);
    expect(reads).toEqual(['background']);
  });

  it('logo_bottom_left_with_scrim_alt_empty', async () => {
    const { container, findAllByRole } = render(
      <PanelHero
        generation={1}
        entry={entry({ background: 'present', logo: 'present' })}
      />,
    );
    await findAllByRole('presentation', { hidden: true });
    await vi.waitFor(() => expect(imgs(container)).toHaveLength(2));
    const band = container.querySelector('.drawer-hero')!;
    expect(band).toHaveAttribute('data-logo', 'true');
    expect(band).toHaveAttribute('aria-hidden', 'true');
    expect(container.querySelector('.drawer-hero__logo')).toHaveAttribute(
      'alt',
      '',
    );
  });

  it('crop_setting_shows_the_band_at_16_9', () => {
    const e = entry({ background: 'present' });
    const a = render(<PanelHero generation={1} entry={e} />);
    expect(a.container.querySelector('.drawer-hero')).toHaveAttribute(
      'data-fit',
      'contain',
    );
    a.unmount();
    useSettingsStore.setState({
      settings: {
        ...DEFAULT_SETTINGS,
        art: { ...DEFAULT_SETTINGS.art, backgrounds: 'crop-16x9' },
      },
    });
    const b = render(<PanelHero generation={1} entry={e} />);
    expect(b.container.querySelector('.drawer-hero')).toHaveAttribute(
      'data-fit',
      'crop-16x9',
    );
  });

  it('whole_setting_gives_the_band_the_image_ratio_up_to_16_9', async () => {
    const shownAt = async (w: number, h: number) => {
      const { container, findByRole, unmount } = render(
        <PanelHero generation={1} entry={entry({ background: 'present' })} />,
      );
      const img = (await findByRole('presentation', {
        hidden: true,
      })) as HTMLImageElement;
      Object.defineProperty(img, 'naturalWidth', { value: w });
      Object.defineProperty(img, 'naturalHeight', { value: h });
      fireEvent.load(img);
      const band = container.querySelector<HTMLElement>('.drawer-hero')!;
      const ratio = band.style.getPropertyValue('--hero-ratio');
      unmount();
      return Number(ratio);
    };
    expect(await shownAt(1920, 620)).toBeCloseTo(1920 / 620);
    expect(await shownAt(1000, 1000)).toBeCloseTo(16 / 9);
  });

  it('heading_order_unchanged', () => {
    const { container } = render(
      <PanelHero
        generation={1}
        entry={entry({ background: 'present', logo: 'present' })}
      />,
    );
    expect(container.querySelector('h1, h2, h3, [role=heading]')).toBeNull();
  });

  it('still_under_reduced_motion_or_animated_off', () => {
    reducedMotion(false);
    animated(true);
    const e = entry({ background: 'kept' });
    const a = render(<PanelHero generation={1} entry={e} />);
    expect(a.container.querySelector('.drawer-hero')).toHaveAttribute(
      'data-motion',
      'play',
    );
    a.unmount();
    reducedMotion(true);
    const b = render(<PanelHero generation={1} entry={e} />);
    expect(b.container.querySelector('.drawer-hero')).toHaveAttribute(
      'data-motion',
      'still',
    );
    b.unmount();
    reducedMotion(false);
    animated(false);
    const c = render(<PanelHero generation={1} entry={e} />);
    expect(c.container.querySelector('.drawer-hero')).toHaveAttribute(
      'data-motion',
      'still',
    );
  });

  it('kept_background_is_shown', async () => {
    const { container } = render(
      <PanelHero generation={1} entry={entry({ background: 'kept' })} />,
    );
    await vi.waitFor(() => expect(imgs(container)).toHaveLength(1));
    expect(reads).toEqual(['background']);
    // Animated art is off by default: the first frame is asked for.
    expect(stills).toEqual([true]);
  });
});
