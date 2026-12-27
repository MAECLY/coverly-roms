import * as DialogPrimitive from '@radix-ui/react-dialog';
import {
  ChevronLeft,
  ChevronRight,
  Maximize,
  Minimize,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import {
  useContext,
  useEffect,
  useRef,
  type KeyboardEvent,
  type ReactNode,
} from 'react';

import { Button } from '@/components/ui/button';
import {
  CenterLayer,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogTitle,
} from '@/components/ui/dialog';
import { LocaleContext } from '@/i18n/core';
import { useRichT } from '@/i18n/rich';
import { useT } from '@/i18n/useT';
import { useReducedMotion } from '@/lib/useReducedMotion';
import { cn } from '@/lib/utils';

import { useFullscreen } from './useFullscreen';

/** The zoom of what is shown, and what the bar and the keys do to it. */
export interface ViewerZoom {
  /** As a scale: 1 is 100 %. */
  level: number;
  fitted: boolean;
  canIn: boolean;
  canOut: boolean;
  step(dir: 1 | -1): void;
  fit(): void;
  /** 100 %, where it can be asked for. */
  actual?: (() => void) | undefined;
  /** Moves what is enlarged, in the directions where some of it is out of
   * sight. Nothing: what is shown scrolls by itself. */
  pan?:
    { x: boolean; y: boolean; by(dx: number, dy: number): void } | undefined;
}

/** The keys the viewer owns: never the library's while it is open (D23). */
const ZOOM_KEYS: Record<string, 1 | -1 | 0> = {
  '+': 1,
  '=': 1,
  '-': -1,
  _: -1,
  '0': 0,
};

/** What an arrow moves an enlarged image by. */
const PAN_PX = 60;
const PAN_KEYS: Record<string, readonly [number, number]> = {
  ArrowLeft: [PAN_PX, 0],
  ArrowRight: [-PAN_PX, 0],
  ArrowUp: [0, PAN_PX],
  ArrowDown: [0, -PAN_PX],
};

/** Whether `el` has content past its sides to scroll to. */
function scrollsSideways(el: HTMLElement | null): boolean {
  return el !== null && el.scrollWidth > el.clientWidth;
}

/**
 * The viewer's window: a large Dialog with a title, what it shows, and a
 * bar that steps, zooms and fills the screen. With a `panel` the title is at
 * its side and the step buttons are over the picture. It owns the keys (←/→, + − 0
 * 1, F, Escape), full screen and the way back of the focus; what it shows
 * comes from `MediaViewer`. Escape leaves full screen first, then closes.
 */
export function ViewerFrame({
  title,
  meta,
  route,
  labels,
  canGo,
  onGo,
  zoom,
  canFill,
  status,
  actions,
  panel,
  note,
  busy,
  onKey,
  onClose,
  returnFocus,
  children,
}: {
  title: string;
  meta: ReactNode;
  route: string | null;
  /** The names of the two step buttons. */
  labels: { previous: string; next: string };
  canGo: { previous: boolean; next: boolean };
  onGo(dir: 1 | -1): void;
  /** `null`: nothing here zooms. */
  zoom: ViewerZoom | null;
  /** Whether full screen is offered for what is shown. */
  canFill: boolean;
  /** Beside the step buttons (a page counter). */
  status?: ReactNode;
  /** At the end of the bar. */
  actions?: ReactNode;
  /** What is said of it, at its side; not in full screen. */
  panel?: ReactNode;
  /** A message over the picture, with what can be done about it. */
  note?: ReactNode;
  busy: boolean;
  /** Keys of what is shown; `true` when it took this one. */
  onKey?(e: KeyboardEvent<HTMLElement>): boolean;
  onClose(): void;
  /** What the focus goes back to; nothing: what had it. */
  returnFocus(): HTMLElement | null;
  children(full: boolean): ReactNode;
}) {
  const t = useT();
  const tr = useRichT();
  const locale = useContext(LocaleContext);
  const num = new Intl.NumberFormat(locale);
  const reduced = useReducedMotion();
  const contentRef = useRef<HTMLDivElement>(null);
  const { full: asked, setFull } = useFullscreen();
  // Between two files nothing is shown yet: that does not leave it.
  const full = asked && (canFill || busy);
  const fills = canFill || full;

  // Stepping on to something that is not shown here leaves full screen.
  useEffect(() => {
    if (asked && !canFill && !busy) setFull(false);
  }, [asked, canFill, busy, setFull]);

  // Ctrl + wheel anywhere on it would zoom the whole webview.
  useEffect(() => {
    const el = contentRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.metaKey) e.preventDefault();
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, []);

  function onKeyDown(e: KeyboardEvent<HTMLElement>) {
    // A modal: no key reaches the panel or the library behind it.
    e.stopPropagation();
    if (e.key === 'Escape') return;
    const el = e.target;
    // The video's own controls use the arrows (seek) and Space.
    const media = el instanceof HTMLMediaElement;
    const inField =
      el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement;
    if (e.altKey || inField) return;
    const command = e.metaKey || e.ctrlKey;
    const stage =
      el instanceof Element
        ? el.closest<HTMLElement>('.media-viewer__stage')
        : null;

    const pan = PAN_KEYS[e.key];
    if (pan && !command && !media) {
      const sideways = e.key === 'ArrowLeft' || e.key === 'ArrowRight';
      // An enlarged image moves with the arrows when the focus is on it,
      // and from anywhere with Shift, or up and down; only where some of it
      // is out of sight.
      const inside = stage?.dataset.pans !== undefined;
      const moves = sideways ? zoom?.pan?.x : zoom?.pan?.y;
      if (moves && (inside || e.shiftKey || !sideways)) {
        e.preventDefault();
        zoom?.pan?.by(...pan);
        return;
      }
      // A wide .nfo or page keeps ←/→ to scroll.
      const scrolls = !zoom?.pan && scrollsSideways(stage);
      if (sideways && !e.shiftKey && !scrolls) {
        e.preventDefault();
        const dir = e.key === 'ArrowLeft' ? -1 : 1;
        if (dir < 0 ? canGo.previous : canGo.next) onGo(dir);
      }
      return;
    }
    const z = ZOOM_KEYS[e.key];
    if (z !== undefined) {
      // Always ours while open, so ⌘+ never zooms the webview or the covers.
      e.preventDefault();
      if (z === 0) zoom?.fit();
      else zoom?.step(z);
      return;
    }
    if (command || media) return;
    if (e.key === '1' && zoom?.actual) {
      e.preventDefault();
      zoom.actual();
      return;
    }
    if ((e.key === 'f' || e.key === 'F') && fills) {
      e.preventDefault();
      if (!e.repeat) setFull(!full);
      return;
    }
    if (onKey?.(e)) e.preventDefault();
  }

  /** Not `disabled`: at the end of its way it keeps the focus. */
  const unless = (can: boolean, act: () => void) => ({
    'aria-disabled': can ? undefined : (true as const),
    onClick: () => {
      if (can) act();
    },
  });

  const step = (dir: 1 | -1) => (
    <Button
      variant={panel === undefined ? 'ghost' : 'outline'}
      size="icon-sm"
      className={cn(
        panel !== undefined && 'media-viewer__side',
        panel !== undefined && dir > 0 && 'media-viewer__side--next',
      )}
      aria-label={dir < 0 ? labels.previous : labels.next}
      {...unless(dir < 0 ? canGo.previous : canGo.next, () => onGo(dir))}
    >
      {dir < 0 ? <ChevronLeft aria-hidden /> : <ChevronRight aria-hidden />}
    </Button>
  );

  return (
    <DialogPrimitive.Root
      open
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
    >
      <DialogPortal>
        <DialogOverlay
          className={cn(
            'data-[state=open]:duration-fast',
            reduced && 'animate-none data-[state=open]:animate-none',
          )}
        />
        <CenterLayer>
          <DialogPrimitive.Content
            className={cn(
              'media-viewer pointer-events-auto',
              panel !== undefined && 'media-viewer--panel',
              !reduced && 'media-viewer--fade',
            )}
            data-route={route}
            data-full={full || undefined}
            onKeyDown={onKeyDown}
            ref={contentRef}
            onEscapeKeyDown={(e) => {
              if (!full) return;
              e.preventDefault();
              setFull(false);
            }}
            onOpenAutoFocus={(e) => {
              // The viewer itself takes the keys; no button pre-focused.
              e.preventDefault();
              contentRef.current?.focus();
            }}
            onCloseAutoFocus={(e) => {
              const back = returnFocus();
              if (!back) return;
              e.preventDefault();
              back.focus();
            }}
            tabIndex={-1}
          >
            <header className="media-viewer__head">
              <DialogTitle
                className="media-viewer__title font-display"
                title={title}
              >
                {title}
              </DialogTitle>
              <DialogDescription asChild>
                <p className="media-viewer__meta">{meta}</p>
              </DialogDescription>
              <DialogPrimitive.Close asChild>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  className="media-viewer__close text-cr-text-secondary"
                  aria-label={t('ui.close')}
                >
                  <X aria-hidden />
                </Button>
              </DialogPrimitive.Close>
            </header>

            <div className="media-viewer__body" aria-busy={busy}>
              {children(full)}
              <div className="media-viewer__note" role="status">
                {note}
              </div>
              {panel !== undefined && (
                <>
                  {step(-1)}
                  {step(1)}
                </>
              )}
            </div>
            {panel !== undefined && (
              <div className="media-viewer__panel">{panel}</div>
            )}

            <footer className="media-viewer__bar">
              {panel === undefined && (
                <div className="media-viewer__group">
                  {step(-1)}
                  {step(1)}
                </div>
              )}
              {status}
              {zoom && (
                <div className="media-viewer__group">
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label={t('viewer.zoomOut')}
                    {...unless(zoom.canOut, () => zoom.step(-1))}
                  >
                    <ZoomOut aria-hidden />
                  </Button>
                  <span className="media-viewer__zoom" aria-live="polite">
                    {tr(
                      'viewer.zoomLevel',
                      { n: num.format(Math.round(zoom.level * 100)) },
                      ['n'],
                    )}
                  </span>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label={t('viewer.zoomIn')}
                    {...unless(zoom.canIn, () => zoom.step(1))}
                  >
                    <ZoomIn aria-hidden />
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    {...unless(!zoom.fitted, () => zoom.fit())}
                  >
                    {t('viewer.fit')}
                  </Button>
                </div>
              )}
              {fills && (
                <Button
                  variant="ghost"
                  size="sm"
                  aria-keyshortcuts="F"
                  onClick={() => setFull(!full)}
                >
                  {full ? <Minimize aria-hidden /> : <Maximize aria-hidden />}
                  {t(full ? 'viewer.exitFullscreen' : 'viewer.fullscreen')}
                </Button>
              )}
              {actions && (
                <div className="media-viewer__group media-viewer__group--end">
                  {actions}
                </div>
              )}
            </footer>
          </DialogPrimitive.Content>
        </CenterLayer>
      </DialogPortal>
    </DialogPrimitive.Root>
  );
}
