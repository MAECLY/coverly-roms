import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { setBackend, type Backend } from '@/ipc/backend';

import { SETTLE_MS, useFullscreen } from './useFullscreen';

/** A window that is full screen or not, and what it was asked. */
function fakeWindow(on = false, refuse = false) {
  const w = {
    on,
    asked: [] as boolean[],
  };
  setBackend({
    windowFullscreen: async () => w.on,
    setWindowFullscreen: async (next: boolean) => {
      w.asked.push(next);
      if (refuse) throw new Error('no');
      w.on = next;
    },
  } as unknown as Backend);
  return w;
}

const flush = () => act(() => vi.advanceTimersByTimeAsync(SETTLE_MS + 1));

describe('useFullscreen', () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => {
    vi.useRealTimers();
    setBackend(null);
  });

  it('makes the window full screen, and back', async () => {
    const w = fakeWindow();
    const { result } = renderHook(() => useFullscreen());
    expect(result.current.full).toBe(false);
    act(() => result.current.setFull(true));
    // At once: the viewer does not wait for the system.
    expect(result.current.full).toBe(true);
    await flush();
    expect(w.on).toBe(true);
    act(() => result.current.setFull(false));
    await flush();
    expect(w.asked).toEqual([true, false]);
  });

  it('leaves a window that already was full screen as it was', async () => {
    const w = fakeWindow(true);
    const { result } = renderHook(() => useFullscreen());
    act(() => result.current.setFull(true));
    await flush();
    act(() => result.current.setFull(false));
    await flush();
    expect(w.asked).toEqual([]);
    expect(w.on).toBe(true);
  });

  it('fills the window when the system says no', async () => {
    const w = fakeWindow(false, true);
    const { result } = renderHook(() => useFullscreen());
    act(() => result.current.setFull(true));
    await flush();
    window.dispatchEvent(new Event('resize'));
    await flush();
    expect(result.current.full).toBe(true);
    act(() => result.current.setFull(false));
    await flush();
    expect(w.asked).toEqual([true]);
  });

  it('follows the system when it leaves full screen', async () => {
    const w = fakeWindow();
    const { result } = renderHook(() => useFullscreen());
    act(() => result.current.setFull(true));
    await flush();
    window.dispatchEvent(new Event('resize'));
    await flush();
    expect(result.current.full).toBe(true);
    w.on = false;
    window.dispatchEvent(new Event('resize'));
    await flush();
    expect(result.current.full).toBe(false);
    expect(w.asked).toEqual([true]);
  });

  it('gives the window back when the viewer closes', async () => {
    const w = fakeWindow();
    const { result, unmount } = renderHook(() => useFullscreen());
    act(() => result.current.setFull(true));
    unmount();
    await flush();
    expect(w.on).toBe(false);
  });
});
