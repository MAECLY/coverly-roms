/**
 * Where an image is in the viewer's stage: fitted, or enlarged and moved.
 * Pure: `ImageView` turns pointer, wheel and key events into these calls.
 * Points and offsets are CSS pixels from the centre of the stage; a zoom of
 * 1 is one image pixel per CSS pixel.
 */
import { zoomStep } from './viewer';

export interface Size2 {
  w: number;
  h: number;
}
export interface Point {
  x: number;
  y: number;
}
/** Zoom, and the offset of the image's centre. */
export interface Placed extends Point {
  zoom: number;
}
/** `null`: fitted, whatever size the stage has. */
export type ImagePlace = Placed | null;

export const FITTED: ImagePlace = null;
export const MAX_ZOOM = 8;
/** A small image is enlarged this much at most to fit: no 32 px icon
 * filling the screen. */
export const MAX_FIT = 1.6;

const EPS = 1e-4;
/** `WheelEvent.deltaMode` lines and pages, roughly in px. */
const LINE_PX = 16;
const PAGE_PX = 800;

const clamp = (v: number, lo: number, hi: number) =>
  Math.min(hi, Math.max(lo, v));

/** The largest zoom that shows the whole image, `pad` px short of the
 * stage. Without a layout (a test, a hidden stage) it is 1. */
export function fitZoom(image: Size2, stage: Size2, pad = 0): number {
  if (stage.w <= 0 || stage.h <= 0 || image.w <= 0 || image.h <= 0) return 1;
  const w = Math.max(1, stage.w - pad);
  const h = Math.max(1, stage.h - pad);
  return Math.min(MAX_FIT, w / image.w, h / image.h);
}

/** The smallest zoom: the fitted size, or 100 % for an image that is
 * enlarged to fit. */
export function leastZoom(fit: number): number {
  return Math.min(1, fit);
}

function inside(p: Placed, image: Size2, stage: Size2): Placed {
  const mx = Math.max(0, (image.w * p.zoom - stage.w) / 2);
  const my = Math.max(0, (image.h * p.zoom - stage.h) / 2);
  // `+ 0` turns -0 into 0.
  return {
    zoom: p.zoom,
    x: clamp(p.x, -mx, mx) + 0,
    y: clamp(p.y, -my, my) + 0,
  };
}

/** Where the image is drawn in this stage. */
export function placed(
  at: ImagePlace,
  image: Size2,
  stage: Size2,
  pad = 0,
): Placed {
  const fit = fitZoom(image, stage, pad);
  if (
    at === null ||
    at.zoom < leastZoom(fit) - EPS ||
    Math.abs(at.zoom - fit) <= EPS
  )
    return { zoom: fit, x: 0, y: 0 };
  return inside(at, image, stage);
}

/** `at` zoomed to `zoom`, with what is under `point` staying there. */
export function zoomAt(
  at: ImagePlace,
  zoom: number,
  point: Point,
  image: Size2,
  stage: Size2,
  pad = 0,
): ImagePlace {
  const from = placed(at, image, stage, pad);
  const fit = fitZoom(image, stage, pad);
  const to = clamp(zoom, leastZoom(fit), MAX_ZOOM);
  if (Math.abs(to - fit) <= EPS) return FITTED;
  const r = to / from.zoom;
  return inside(
    {
      zoom: to,
      x: point.x - (point.x - from.x) * r,
      y: point.y - (point.y - from.y) * r,
    },
    image,
    stage,
  );
}

/** `at` moved by `dx`, `dy`. */
export function panBy(
  at: ImagePlace,
  dx: number,
  dy: number,
  image: Size2,
  stage: Size2,
): ImagePlace {
  if (at === null) return at;
  return inside({ ...at, x: at.x + dx, y: at.y + dy }, image, stage);
}

/** The directions in which some of the image is out of the stage. */
export function canPan(
  at: ImagePlace,
  image: Size2,
  stage: Size2,
  pad = 0,
): { x: boolean; y: boolean } {
  if (stage.w <= 0 || stage.h <= 0) return { x: false, y: false };
  const { zoom } = placed(at, image, stage, pad);
  return {
    x: image.w * zoom > stage.w + 0.5,
    y: image.h * zoom > stage.h + 0.5,
  };
}

/** The next stop from `zoom`, never under the smallest. */
export function stepZoom(zoom: number, dir: 1 | -1, fit: number): number {
  return Math.max(leastZoom(fit), zoomStep(zoom, dir, fit));
}

/** The zoom a wheel event asks for. A trackpad pinch comes as a wheel with
 * Ctrl (WebView2), in smaller deltas. */
export function wheelZoom(
  zoom: number,
  e: Pick<WheelEvent, 'deltaY' | 'deltaMode' | 'ctrlKey'>,
): number {
  const px =
    e.deltaY * (e.deltaMode === 1 ? LINE_PX : e.deltaMode === 2 ? PAGE_PX : 1);
  return zoom * Math.exp(-px * (e.ctrlKey ? 0.012 : 0.0022));
}
