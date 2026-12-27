import { act, cleanup, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { stageAfter, type FillStage } from '@/components/progress/seatQueue';
import { STEP_MS } from '@/components/progress/useStage';
import { I18nProvider } from '@/i18n/I18nProvider';
import type { Ending, JobProgressEvent } from '@/ipc/types';
import { NO_TALLY } from '@/test/fill';

import { FillScene } from './FillScene';

const event = (over: Partial<JobProgressEvent> = {}): JobProgressEvent => ({
  job: 1,
  phase: 'gather',
  done: 0,
  total: 40,
  label: 'Moss Harbor',
  tally: NO_TALLY,
  ...over,
});

const scene = (stage: FillStage, stopped = false, over = false) => (
  <I18nProvider locale="es">
    <FillScene stage={stage} stopped={stopped} over={over}>
      <p>{stage.done} de 40</p>
    </FillScene>
  </I18nProvider>
);

const seats = () =>
  [...document.querySelectorAll('[data-seat]')]
    .map((x) => x.getAttribute('data-seat'))
    .filter((x) => x !== 'waiting');
const moving = () => document.querySelectorAll('.ws-seat, .ws-peek').length;
const drawing = () => screen.getByRole('img');

function hide(hidden: boolean) {
  Object.defineProperty(document, 'hidden', {
    configurable: true,
    value: hidden,
  });
  act(() => {
    document.dispatchEvent(new Event('visibilitychange'));
  });
}

describe('FillScene', () => {
  const media = window.matchMedia;
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    vi.useRealTimers();
    window.matchMedia = media;
    Reflect.deleteProperty(document, 'hidden');
  });
  const wait = (ms: number) => act(() => vi.advanceTimersByTime(ms));

  it('draws what each game came to, with a word for every mark', () => {
    const landed: Ending[] = [
      'found',
      'found-partly',
      'nothing',
      'not-searched',
    ];
    const stage = stageAfter(
      null,
      event({
        done: 4,
        landed,
        tally: { ...NO_TALLY, found: 2, not_searched: 1 },
        troubles: [
          { source: 'libretro', kind: 'not-responding' },
          { source: 'steamgriddb', kind: 'missing-key' },
        ],
      }),
    )!;
    render(scene(stage));
    expect(seats()).toEqual(landed);
    expect(document.querySelectorAll('.ws-cover')).toHaveLength(2);
    expect(document.querySelectorAll('.ws-now')).toHaveLength(0);
    expect(screen.getByText('2 con imagen, 1 sin buscar')).toBeVisible();
    // A missing key was said before the search.
    expect(screen.getAllByRole('listitem')).toHaveLength(1);
    expect(screen.getByText('libretro: no responde')).toBeVisible();
    expect(drawing()).toHaveAccessibleName('Búsqueda de arte, juego a juego');
  });

  it('marks as undoable only what this run wrote', () => {
    const landed: Ending[] = ['filled', 'replaced', 'kept', 'no-art', 'failed'];
    const tally = {
      ...NO_TALLY,
      filled: 1,
      replaced: 1,
      no_art: 1,
      failed: 1,
    };
    const e = event({ phase: 'apply', done: 5, landed, tally });
    render(scene(stageAfter(null, e)!));
    expect(document.querySelectorAll('.ws-cover')).toHaveLength(3);
    expect(document.querySelectorAll('.ws-now')).toHaveLength(2);
    expect(document.querySelectorAll('.ws-alert')).toHaveLength(2);
    expect(
      screen.getByText('1 rellenada, 1 sustituida, 1 no disponible, 1 fallida'),
    ).toBeVisible();
    // Paused, the counts of the whole job stand under these.
    cleanup();
    render(scene(stageAfter(null, e)!, true));
    expect(
      screen.getByText(
        'En esta escritura: 1 rellenada, 1 sustituida, 1 no disponible, 1 fallida',
      ),
    ).toBeVisible();
  });

  it('follows the numbers at once and moves every 400 ms at most', () => {
    let stage = stageAfter(null, event())!;
    const { rerender } = render(scene(stage));
    wait(1);
    for (let done = 1; done <= 6; done++) {
      stage = stageAfter(
        stage,
        event({ done, landed: ['found'], label: `Quarry ${done}` }),
      )!;
      rerender(scene(stage));
      expect(screen.getByText(`${done} de 40`)).toBeVisible();
      wait(50);
    }
    // The name goes with the scene.
    expect(seats()).toHaveLength(0);
    expect(screen.getByText('Moss Harbor')).toBeVisible();
    wait(STEP_MS);
    expect(seats()).toHaveLength(4);
    expect(moving()).toBe(3);
    expect(screen.getByText('Quarry 6')).toBeVisible();
  });

  it('is still when paused, and shows the same', () => {
    const first = stageAfter(null, event())!;
    const { rerender } = render(scene(first));
    wait(1);
    const stage = stageAfter(first, event({ done: 1, landed: ['found'] }))!;
    rerender(scene(stage, true));
    wait(1);
    expect(seats()).toEqual(['found']);
    expect(moving()).toBe(0);
    expect(drawing()).toHaveAttribute('data-still');
    expect(screen.queryByText('Moss Harbor')).toBeNull();
  });

  it('draws nothing while the window is hidden, and the truth after', () => {
    const first = stageAfter(null, event())!;
    const { rerender } = render(scene(first));
    wait(1);
    hide(true);
    const stage = stageAfter(
      first,
      event({ done: 3, landed: ['found', 'nothing', 'found'] }),
    )!;
    rerender(scene(stage));
    wait(5000);
    expect(seats()).toHaveLength(0);
    expect(drawing()).toHaveAttribute('data-still');
    hide(false);
    wait(1);
    expect(seats()).toEqual(['found', 'nothing', 'found']);
  });

  it('is a still picture with reduced motion', () => {
    window.matchMedia = ((query: string) => ({
      matches: query.includes('reduce'),
      media: query,
      addEventListener: () => {},
      removeEventListener: () => {},
    })) as unknown as typeof window.matchMedia;
    const first = stageAfter(null, event())!;
    const { rerender } = render(scene(first));
    wait(1);
    rerender(scene(stageAfter(first, event({ done: 1, landed: ['found'] }))!));
    wait(STEP_MS);
    expect(seats()).toEqual(['found']);
    expect(moving()).toBe(0);
  });

  it('keeps only the picture beside the result', () => {
    const e = event({ phase: 'apply', done: 40, landed: ['filled', 'failed'] });
    render(scene(stageAfter(null, e)!, true, true));
    expect(seats()).toEqual(['filled', 'failed']);
    expect(within(document.body).queryByText('40 de 40')).toBeNull();
  });

  it('shows empty slots when there was nothing to do', () => {
    const none = { ...stageAfter(null, event())!, done: 0, total: 0 };
    render(scene(none, true));
    expect(document.querySelectorAll('.ws-slot').length).toBeGreaterThan(5);
    expect(document.querySelectorAll('.ws-cover')).toHaveLength(0);
  });
});
