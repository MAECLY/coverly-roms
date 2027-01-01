import { act, render, screen } from '@testing-library/react';
import { useRef, useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { useViewStore } from '@/stores/viewStore';

import { usePanelSection } from './usePanelSection';

function Panel({ late = false }: { late?: boolean }) {
  const ref = useRef<HTMLElement>(null);
  const [shown, setShown] = useState(!late);
  usePanelSection(ref);
  return (
    <aside ref={ref}>
      <button type="button" onClick={() => setShown(true)}>
        load
      </button>
      {shown && (
        <section data-panel-section="version">
          <h3>Versión</h3>
        </section>
      )}
    </aside>
  );
}

describe('usePanelSection', () => {
  afterEach(() => {
    act(() => useViewStore.getState().closeDrawer());
  });

  it('focuses the asked section heading and drops the request', () => {
    render(<Panel />);
    act(() => useViewStore.getState().openDrawer('version'));
    expect(document.activeElement).toBe(screen.getByText('Versión'));
    expect(useViewStore.getState().panelSection).toBeNull();
  });

  it('waits for a section that renders later', async () => {
    render(<Panel late />);
    act(() => useViewStore.getState().openDrawer('version'));
    expect(useViewStore.getState().panelSection).toBe('version');
    await act(async () => screen.getByText('load').click());
    expect(document.activeElement).toBe(screen.getByText('Versión'));
    expect(useViewStore.getState().panelSection).toBeNull();
  });

  it('does nothing when the panel opens plainly', () => {
    render(<Panel />);
    act(() => useViewStore.getState().openDrawer());
    expect(document.activeElement).toBe(document.body);
  });
});

describe('usePanelSection, while the panel loads', () => {
  const scroll = vi.fn();
  beforeEach(() => {
    vi.useFakeTimers();
    scroll.mockClear();
    Element.prototype.scrollIntoView = scroll;
  });
  afterEach(() => {
    act(() => useViewStore.getState().closeDrawer());
    vi.useRealTimers();
    Reflect.deleteProperty(Element.prototype, 'scrollIntoView');
  });

  function open() {
    render(<Panel />);
    act(() => useViewStore.getState().openDrawer('version'));
    expect(scroll).toHaveBeenCalledTimes(1);
    return screen.getByText('load');
  }
  /** Something above the section arrives late. */
  const grow = (el: HTMLElement) =>
    act(async () => {
      el.append(document.createElement('span'));
      await Promise.resolve();
    });

  it('keeps the section in place', async () => {
    const above = open();
    await grow(above);
    expect(scroll).toHaveBeenCalledTimes(2);
  });

  it('lets go once the person scrolls', async () => {
    const above = open();
    above.dispatchEvent(new Event('wheel', { bubbles: true }));
    await grow(above);
    expect(scroll).toHaveBeenCalledTimes(1);
  });

  it('lets go once the panel has settled', async () => {
    const above = open();
    act(() => vi.advanceTimersByTime(5000));
    await grow(above);
    expect(scroll).toHaveBeenCalledTimes(1);
  });
});
