import { describe, expect, it } from 'vitest';

import {
  FITTED,
  MAX_FIT,
  MAX_ZOOM,
  canPan,
  fitZoom,
  panBy,
  placed,
  stepZoom,
  wheelZoom,
  zoomAt,
} from './zoom';

const image = { w: 1000, h: 500 };
const stage = { w: 500, h: 500 };

describe('zoom of an image in its stage', () => {
  it('fits the whole image, and enlarges a small one only a little', () => {
    expect(fitZoom(image, stage)).toBe(0.5);
    expect(fitZoom({ w: 500, h: 2000 }, stage)).toBe(0.25);
    expect(fitZoom({ w: 32, h: 32 }, stage)).toBe(MAX_FIT);
    expect(fitZoom(image, stage, 100)).toBe(0.4);
  });

  it('without a layout an image is shown at its own size', () => {
    expect(fitZoom(image, { w: 0, h: 0 })).toBe(1);
  });

  it('keeps what is under the pointer there', () => {
    // 100 px right of the centre, fitted at 0.5: 200 image px from its centre.
    const v = zoomAt(FITTED, 2, { x: 100, y: 0 }, image, stage);
    expect(v).not.toBe(FITTED);
    const p = placed(v, image, stage);
    expect((100 - p.x) / p.zoom).toBeCloseTo(200);
  });

  it('never goes under the fitted size nor over the largest', () => {
    const v = zoomAt(FITTED, 3, { x: 0, y: 0 }, image, stage);
    expect(zoomAt(v, 0.01, { x: 0, y: 0 }, image, stage)).toBe(FITTED);
    const most = zoomAt(v, 99, { x: 0, y: 0 }, image, stage);
    expect(placed(most, image, stage).zoom).toBe(MAX_ZOOM);
  });

  it('an image that fits over 100 % can still be shown at 100 %', () => {
    const small = { w: 200, h: 300 };
    const box = { w: 800, h: 600 };
    expect(fitZoom(small, box)).toBe(MAX_FIT);
    const c = { x: 0, y: 0 };
    const own = zoomAt(FITTED, 1, { x: 90, y: 0 }, small, box);
    expect(placed(own, small, box)).toEqual({ zoom: 1, x: 0, y: 0 });
    // No smaller than that, and back through the fitted size.
    expect(placed(zoomAt(own, 0.2, c, small, box), small, box).zoom).toBe(1);
    expect(zoomAt(own, MAX_FIT, c, small, box)).toBe(FITTED);
    expect(stepZoom(MAX_FIT, -1, MAX_FIT)).toBeLessThan(MAX_FIT);
    expect(stepZoom(1, -1, MAX_FIT)).toBe(1);
  });

  it('an edge never leaves its side of the stage', () => {
    const v = zoomAt(FITTED, 1, { x: 0, y: 0 }, image, stage);
    // 1000 wide in 500: 250 each way; 500 high in 500: nowhere to go.
    const p = placed(panBy(v, 9999, 9999, image, stage), image, stage);
    expect(p).toEqual({ zoom: 1, x: 250, y: 0 });
    expect(panBy(FITTED, 50, 50, image, stage)).toBe(FITTED);
  });

  it('a smaller stage moves the image back inside its limits', () => {
    const v = panBy(
      zoomAt(FITTED, 1, { x: 0, y: 0 }, image, stage),
      250,
      0,
      image,
      stage,
    );
    expect(placed(v, image, { w: 900, h: 500 }).x).toBe(50);
    // The stage grew until all of the image shows: 100 % stays 100 %, and
    // anything under it is fitted.
    const large = { w: 1200, h: 900 };
    expect(placed(v, image, large)).toEqual({ zoom: 1, x: 0, y: 0 });
    const less = zoomAt(FITTED, 0.8, { x: 0, y: 0 }, image, stage);
    expect(placed(less, image, large)).toEqual({ zoom: 1.2, x: 0, y: 0 });
  });

  it('says when there is something to move', () => {
    expect(canPan(FITTED, image, stage)).toEqual({ x: false, y: false });
    const v = zoomAt(FITTED, 1, { x: 0, y: 0 }, image, stage);
    expect(canPan(v, image, stage)).toEqual({ x: true, y: false });
    const more = zoomAt(FITTED, 2, { x: 0, y: 0 }, image, stage);
    expect(canPan(more, image, stage)).toEqual({ x: true, y: true });
  });

  it('steps by the stops, down to the fitted size', () => {
    expect(stepZoom(0.4, 1, 0.4)).toBe(0.5);
    expect(stepZoom(0.5, -1, 0.4)).toBe(0.4);
    expect(stepZoom(1.5, 1, 0.4)).toBe(2);
    expect(stepZoom(8, 1, 0.4)).toBe(8);
  });

  it('a wheel notch is a step, a pinch follows the fingers', () => {
    const notch = { deltaY: -100, deltaMode: 0, ctrlKey: false };
    expect(wheelZoom(1, notch)).toBeCloseTo(1.246, 2);
    expect(wheelZoom(1, { ...notch, deltaY: 100 })).toBeCloseTo(0.803, 2);
    expect(wheelZoom(1, { ...notch, deltaY: -10, ctrlKey: true })).toBeCloseTo(
      1.127,
      2,
    );
    // Lines (a mouse in Firefox) count as pixels.
    expect(wheelZoom(1, { ...notch, deltaY: -3, deltaMode: 1 })).toBeCloseTo(
      1.111,
      2,
    );
  });
});
