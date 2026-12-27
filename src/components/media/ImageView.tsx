import {
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
  type Ref,
} from 'react';

import { MAX_PIXELS } from '@/lib/viewer';
import {
  FITTED,
  MAX_ZOOM,
  canPan,
  fitZoom,
  leastZoom,
  panBy,
  placed,
  stepZoom,
  wheelZoom,
  zoomAt,
  type ImagePlace,
  type Point,
  type Size2,
} from '@/lib/zoom';

/** Room between a fitted image and the sides of the stage, both added. */
const PAD = 32;
const CENTRE: Point = { x: 0, y: 0 };

/** What the zoom bar shows. */
export interface ImageZoom {
  zoom: number;
  /** At the size that shows the whole image. */
  fitted: boolean;
  /** It cannot be made smaller. */
  least: boolean;
  /** It cannot be made larger. */
  most: boolean;
  /** Some of it is out of sight sideways, or up and down: it can be moved
   * that way. */
  pansX: boolean;
  pansY: boolean;
}

/** The zoom bar's buttons and keys. */
export interface ImageHandle {
  step(dir: 1 | -1): void;
  fit(): void;
  /** One image pixel per screen pixel. */
  actual(): void;
  pan(dx: number, dy: number): void;
}

/** Safari's trackpad pinch (WKWebView on macOS); not in the DOM types. */
interface GestureEvent extends UIEvent {
  scale: number;
  clientX: number;
  clientY: number;
}

/**
 * One image of the viewer: centred on a quiet checkerboard, because
 * transparency is information for artwork. It starts fitted; the wheel, a
 * pinch or a double click zoom at the pointer, the bar and the keys
 * (through `ref`) at the centre, and a drag moves an enlarged one. Reports
 * its zoom, and gives up (`onUnplayable`) on a load error or an image over
 * 100 megapixels.
 */
export function ImageView({
  ref,
  url,
  name,
  edge = false,
  onZoom,
  onUnplayable,
}: {
  ref?: Ref<ImageHandle>;
  url: string;
  name: string;
  /** Full screen: a fitted image reaches the edges. */
  edge?: boolean;
  onZoom(zoom: ImageZoom): void;
  onUnplayable(): void;
}) {
  const stageRef = useRef<HTMLDivElement>(null);
  const [image, setImage] = useState<Size2 | null>(null);
  const [stage, setStage] = useState<Size2>({ w: 0, h: 0 });
  const [place, setPlace] = useState<ImagePlace>(FITTED);
  const pad = edge ? 0 : PAD;
  const at = image && placed(place, image, stage, pad);
  const out = image && canPan(place, image, stage, pad);
  const pansX = out?.x ?? false;
  const pansY = out?.y ?? false;
  const pans = pansX || pansY;

  // Several events can land between two renders (a wheel burst): each one
  // goes on from the last, not from what is on screen.
  const live = useRef({ image, stage, place, pad });
  useLayoutEffect(() => {
    live.current = { image, stage, place, pad };
  });
  const [api] = useState(() => {
    const set = (next: ImagePlace) => {
      live.current.place = next;
      setPlace(next);
    };
    const zoomTo = (zoom: (from: number) => number, point = CENTRE) => {
      const { image: im, stage: st, place: p, pad: pd } = live.current;
      if (!im) return;
      set(zoomAt(p, zoom(placed(p, im, st, pd).zoom), point, im, st, pd));
    };
    const handle: ImageHandle = {
      step(dir) {
        const { image: im, stage: st, pad: pd } = live.current;
        if (!im) return;
        const fit = fitZoom(im, st, pd);
        zoomTo((z) => stepZoom(z, dir, fit));
      },
      fit: () => set(FITTED),
      actual: () => zoomTo(() => 1),
      pan(dx, dy) {
        const { image: im, stage: st, place: p } = live.current;
        if (im) set(panBy(p, dx, dy, im, st));
      },
    };
    return { zoomTo, handle };
  });
  useImperativeHandle(ref, () => api.handle, [api]);

  useLayoutEffect(() => {
    const box = stageRef.current;
    if (!box) return;
    const measure = () =>
      setStage((was) =>
        was.w === box.clientWidth && was.h === box.clientHeight
          ? was
          : { w: box.clientWidth, h: box.clientHeight },
      );
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(box);
    return () => ro.disconnect();
  }, []);

  const report = useRef(onZoom);
  useEffect(() => {
    report.current = onZoom;
  });
  const zoom = at?.zoom ?? null;
  const fit = image && fitZoom(image, stage, pad);
  const fitted = zoom !== null && zoom === fit;
  const least = zoom !== null && fit !== null && zoom <= leastZoom(fit) + 1e-4;
  useEffect(() => {
    if (zoom !== null)
      report.current({
        zoom,
        fitted,
        least,
        most: zoom >= MAX_ZOOM - 1e-4,
        pansX,
        pansY,
      });
  }, [zoom, fitted, least, pansX, pansY]);

  // Pointer, wheel and pinch. Native listeners: React's wheel ones are
  // passive, and `gesturechange` it does not know.
  useEffect(() => {
    const box = stageRef.current;
    if (!box) return;
    const { zoomTo, handle } = api;
    const from = (e: { clientX: number; clientY: number }): Point => {
      const r = box.getBoundingClientRect();
      return {
        x: e.clientX - r.left - r.width / 2,
        y: e.clientY - r.top - r.height / 2,
      };
    };
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      zoomTo((z) => wheelZoom(z, e), from(e));
    };
    let pinched = 1;
    const onGestureStart = (e: Event) => {
      e.preventDefault();
      pinched = 1;
    };
    const onGesture = (e: Event) => {
      e.preventDefault();
      const g = e as GestureEvent;
      const by = g.scale / pinched;
      pinched = g.scale;
      zoomTo((z) => z * by, from(g));
    };
    const onDouble = (e: MouseEvent) => {
      const { image: im, stage: st, place: p, pad: pd } = live.current;
      if (!im) return;
      if (p !== FITTED) handle.fit();
      else
        zoomTo((z) => Math.max(1, z * 2, fitZoom(im, st, pd) * 1.5), from(e));
    };

    // One pointer drags, two pinch (a touch screen).
    const down = new Map<number, Point>();
    const gap = () => {
      const [a, b] = [...down.values()] as [Point, Point];
      return {
        size: Math.hypot(a.x - b.x, a.y - b.y),
        x: (a.x + b.x) / 2,
        y: (a.y + b.y) / 2,
      };
    };
    const onDown = (e: PointerEvent) => {
      if (e.button !== 0) return;
      down.set(e.pointerId, from(e));
      box.setPointerCapture(e.pointerId);
      box.dataset.dragging = '';
    };
    const onMove = (e: PointerEvent) => {
      const was = down.get(e.pointerId);
      if (!was) return;
      // Released where no `pointerup` came from (a menu, another window).
      if ((e.buttons & 1) === 0) {
        onUp(e);
        return;
      }
      const now = from(e);
      if (down.size === 2) {
        const before = gap();
        down.set(e.pointerId, now);
        const after = gap();
        if (before.size > 0)
          zoomTo((z) => (z * after.size) / before.size, after);
        return;
      }
      down.set(e.pointerId, now);
      if (down.size === 1) handle.pan(now.x - was.x, now.y - was.y);
    };
    const onUp = (e: PointerEvent) => {
      down.delete(e.pointerId);
      if (down.size === 0) delete box.dataset.dragging;
    };
    const on: [string, EventListener][] = [
      ['wheel', onWheel as EventListener],
      ['gesturestart', onGestureStart],
      ['gesturechange', onGesture],
      ['gestureend', (e) => e.preventDefault()],
      ['dblclick', onDouble as EventListener],
      ['pointerdown', onDown as EventListener],
      ['pointermove', onMove as EventListener],
      ['pointerup', onUp as EventListener],
      ['pointercancel', onUp as EventListener],
    ];
    for (const [type, f] of on)
      box.addEventListener(type, f, { passive: false });
    return () => {
      for (const [type, f] of on) box.removeEventListener(type, f);
    };
  }, [api]);

  return (
    // With something out of sight it is a tab stop: the arrows move it.
    // Fitted again it can still hold the focus, or the keys would be lost.
    <div
      ref={stageRef}
      className="media-viewer__stage media-viewer__stage--image"
      data-pans={pans || undefined}
      role={pans ? 'group' : undefined}
      aria-label={pans ? name : undefined}
      tabIndex={pans ? 0 : -1}
    >
      <img
        src={url}
        alt={name}
        draggable={false}
        className="media-viewer__checker media-viewer__image"
        style={
          image && at
            ? {
                width: `${image.w * at.zoom}px`,
                height: `${image.h * at.zoom}px`,
                transform: `translate(calc(-50% + ${at.x}px), calc(-50% + ${at.y}px))`,
              }
            : { opacity: 0 }
        }
        onLoad={(e) => {
          const el = e.currentTarget;
          if (el.naturalWidth * el.naturalHeight > MAX_PIXELS) {
            onUnplayable();
            return;
          }
          setImage({ w: el.naturalWidth, h: el.naturalHeight });
        }}
        onError={onUnplayable}
      />
    </div>
  );
}
