import { beforeEach, describe, expect, it } from 'vitest';

import { useSelectionStore } from './selectionStore';

const s = () => useSelectionStore.getState();

describe('selection (tanda 3.3 K17)', () => {
  beforeEach(() => s().select(null));

  it('select keeps one game, the anchor', () => {
    s().select(3);
    expect(s().selectedId).toBe(3);
    expect([...s().selected]).toEqual([3]);
    s().select(null);
    expect(s().selected.size).toBe(0);
  });

  it('toggle adds and removes, moving the anchor', () => {
    s().select(1);
    s().toggle(4);
    expect(s().selectedId).toBe(4);
    expect([...s().selected]).toEqual([1, 4]);
    s().toggle(4);
    expect([...s().selected]).toEqual([1]);
    expect(s().selectedId).toBe(1);
  });

  it('extendTo walks the order from the anchor, either way', () => {
    const order = [9, 2, 7, 5, 1];
    s().select(7);
    s().extendTo(1, order);
    expect([...s().selected]).toEqual([7, 5, 1]);
    expect(s().selectedId).toBe(7);
    s().extendTo(2, order);
    expect([...s().selected]).toEqual([2, 7]);
  });

  it('selectAll and clear', () => {
    s().select(5);
    s().selectAll([1, 5, 9]);
    expect(s().selected.size).toBe(3);
    expect(s().selectedId).toBe(5);
    s().clear();
    expect([...s().selected]).toEqual([5]);
  });
});
