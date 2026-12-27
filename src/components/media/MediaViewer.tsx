import { ExternalLink, FolderOpen } from 'lucide-react';
import { useContext, useEffect, useRef, useState } from 'react';

import { Button } from '@/components/ui/button';
import { useRichT } from '@/i18n/rich';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import type { ExtrasTextView, ExtrasView } from '@/ipc/types';
import { categoryLabel, extOf } from '@/lib/extras';
import { revealLabelKey } from '@/lib/reveal';
import { routeOf, viewerQueue, zoomStep } from '@/lib/viewer';
import { usePlayerStore } from '@/stores/playerStore';
import { useViewerStore } from '@/stores/viewerStore';

import { ImageView, type ImageHandle, type ImageZoom } from './ImageView';
import { PdfView, type PdfHandle, type PdfStep } from './PdfView';
import { TextView } from './TextView';
import { UnplayableView } from './UnplayableView';
import { VideoView } from './VideoView';
import { ViewerFrame, type ViewerZoom } from './ViewerFrame';

type Content =
  | { state: 'loading' }
  | { state: 'media'; url: string }
  | { state: 'text'; text: ExtrasTextView }
  | { state: 'unplayable' };

/** The PDF page keys (D18, §8.3). */
const PAGE_KEYS: Record<string, PdfStep> = {
  PageDown: 'next',
  PageUp: 'previous',
  Home: 'first',
  End: 'last',
};

/**
 * The Extras viewer (extras D17, D18, D19, D23, §8.1): video, images,
 * PDF, text and an honest «doesn't play here» for the rest, in the
 * viewer's window (`ViewerFrame`). The header names the file (Archivo, the
 * one accent), its category and its place in mono; the bar steps through
 * the category (←/→), zooms images and PDFs (+ − 0), counts PDF pages
 * (PageUp/PageDown/Home/End), fills the screen (F) and reveals the file or
 * hands an allowed type to another app. It fetches
 * by the listing's `(rev, index)` handle, never a path; a video pauses
 * the mini player; the focus goes back to the file's row on close.
 * Opened through `viewerStore`, which also stands the library's window
 * shortcuts down.
 */
export function MediaViewer({
  generation,
  listing,
}: {
  generation: number;
  listing: ExtrasView | null;
}) {
  const t = useT();
  const tr = useRichT();
  const locale = useContext(LocaleContext);
  const target = useViewerStore((s) => s.open);
  const entryId = listing?.entry_id ?? null;
  const ours =
    target !== null &&
    listing !== null &&
    target.generation === generation &&
    target.entryId === entryId;
  const file = ours
    ? (listing.files.find((f) => f.path === target.path) ?? null)
    : null;
  const queue = file && listing ? viewerQueue(listing, file) : [];
  const at = file ? queue.findIndex((f) => f.index === file.index) : -1;
  const route = file ? routeOf(file) : null;

  // What was fetched, for the file it names (game and path).
  const path = file?.path ?? null;
  const key = path ? `${generation}:${String(entryId)}:${path}` : null;
  const [content, setContent] = useState<{
    key: string;
    content: Content;
  } | null>(null);
  // What the image on screen says of its zoom, for the file it belongs to.
  const imageRef = useRef<ImageHandle>(null);
  const [imageZoom, setImageZoom] = useState<{
    key: string;
    at: ImageZoom;
  } | null>(null);
  // A PDF's zoom belongs to one file: another file starts fitted (reset
  // while rendering, not in an effect).
  const [zoomed, setZoomed] = useState<{ key: string; zoom: number } | null>(
    null,
  );
  const [fitted, setFitted] = useState<{ key: string; fit: number } | null>(
    null,
  );
  const zoom = zoomed && zoomed.key === key ? zoomed.zoom : null;
  const fit = fitted && fitted.key === key ? fitted.fit : 1;
  const fetches =
    route === 'image' ||
    route === 'video' ||
    route === 'pdf' ||
    route === 'text';
  const pdfRef = useRef<PdfHandle>(null);
  // The PDF's page counter, for the file it belongs to.
  const [paged, setPaged] = useState<{
    key: string;
    page: number;
    pages: number;
  } | null>(null);
  const pageAt = paged && paged.key === key ? paged : null;
  const shown: Content = !fetches
    ? { state: 'unplayable' }
    : content && content.key === key
      ? content.content
      : { state: 'loading' };
  // The row the focus goes back to; kept past the close.
  const returnTo = useRef<number | null>(null);
  const latest = useRef(listing);
  useEffect(() => {
    latest.current = listing;
    if (file) returnTo.current = file.index;
  });

  // Its file left the listing (trashed, moved out): nothing to show.
  useEffect(() => {
    if (ours && listing && !file) useViewerStore.getState().close();
  }, [ours, listing, file]);

  // The section unmounts (another game, the panel closes): so does this.
  useEffect(
    () => () => {
      const open = useViewerStore.getState().open;
      if (open && open.generation === generation && open.entryId === entryId)
        useViewerStore.getState().close();
    },
    [generation, entryId],
  );

  // Only one thing plays at a time (D19).
  useEffect(() => {
    if (key && route === 'video') usePlayerStore.getState().pauseForVideo();
  }, [key, route]);

  // Fetch the shown file by the newest handle of its path; a refusal gives
  // up on it. A new `rev` of the same file keeps what is shown.
  useEffect(() => {
    if (!key || !fetches) return;
    const now = latest.current;
    const f = now?.files.find((x) => x.path === path);
    if (!now || !f) return;
    let live = true;
    const settle = (c: Content) => {
      if (live) setContent({ key, content: c });
    };
    const handle = [generation, now.entry_id, now.rev, f.index] as const;
    getBackend()
      .then((b) =>
        route === 'text'
          ? b
              .extrasReadText(...handle)
              .then((text): Content => ({ state: 'text', text }))
          : b
              .extrasMedia(...handle)
              .then((m): Content => ({ state: 'media', url: m.url })),
      )
      .then(settle, () => settle({ state: 'unplayable' }));
    return () => {
      live = false;
    };
  }, [key, path, fetches, route, generation]);

  function unplayable() {
    if (key) setContent({ key, content: { state: 'unplayable' } });
  }

  function go(dir: 1 | -1) {
    const next = queue[at + dir];
    if (next && target)
      useViewerStore.getState().show({ ...target, path: next.path });
  }

  async function handOver(how: 'reveal' | 'external') {
    if (!file || !listing) return;
    const b = await getBackend();
    const args = [
      generation,
      listing.entry_id,
      listing.rev,
      file.index,
    ] as const;
    try {
      if (how === 'reveal') await b.extrasReveal(...args);
      else await b.extrasOpenExternal(...args);
    } catch {
      // Gone or refused: the next listing says why.
    }
  }

  if (!file || !listing) return null;

  const image = route === 'image' && shown.state === 'media';
  const pdf = route === 'pdf' && shown.state === 'media';
  const at100 = imageZoom && imageZoom.key === key ? imageZoom.at : null;
  function pdfZoom(dir: 1 | -1 | 0) {
    if (!key) return;
    setZoomed(dir === 0 ? null : { key, zoom: zoomStep(zoom, dir, fit) });
  }
  const zooms: ViewerZoom | null = image
    ? {
        level: at100?.zoom ?? 1,
        fitted: at100?.fitted ?? true,
        canIn: at100 !== null && !at100.most,
        canOut: at100 !== null && !at100.least,
        step: (dir) => imageRef.current?.step(dir),
        fit: () => imageRef.current?.fit(),
        actual: () => imageRef.current?.actual(),
        pan: {
          x: at100?.pansX ?? false,
          y: at100?.pansY ?? false,
          by: (dx, dy) => imageRef.current?.pan(dx, dy),
        },
      }
    : pdf
      ? {
          level: zoom ?? fit,
          fitted: zoom === null,
          canIn: true,
          canOut: true,
          step: pdfZoom,
          fit: () => pdfZoom(0),
        }
      : null;

  const num = new Intl.NumberFormat(locale);
  const canExternal =
    file.playable !== 'reveal-only' && shown.state !== 'unplayable';

  return (
    <ViewerFrame
      title={file.name}
      meta={
        <>
          <span>{categoryLabel(file.category, t)}</span>
          {queue.length > 1 && (
            <span>
              {tr(
                'viewer.of',
                { i: num.format(at + 1), n: num.format(queue.length) },
                ['i', 'n'],
              )}
            </span>
          )}
        </>
      }
      route={route}
      labels={{ previous: t('viewer.previous'), next: t('viewer.next') }}
      canGo={{ previous: at > 0, next: at >= 0 && at + 1 < queue.length }}
      onGo={go}
      zoom={zooms}
      canFill={shown.state === 'media' || shown.state === 'text'}
      status={
        pdf &&
        pageAt && (
          <span className="media-viewer__page" aria-live="polite">
            {tr(
              'viewer.page',
              { i: num.format(pageAt.page), n: num.format(pageAt.pages) },
              ['i', 'n'],
            )}
          </span>
        )
      }
      actions={
        shown.state !== 'unplayable' && (
          <>
            {canExternal && (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => void handOver('external')}
              >
                <ExternalLink aria-hidden />
                {t('viewer.openExternal')}
              </Button>
            )}
            <Button
              variant="ghost"
              size="sm"
              onClick={() => void handOver('reveal')}
            >
              <FolderOpen aria-hidden />
              {t(revealLabelKey())}
            </Button>
          </>
        )
      }
      busy={shown.state === 'loading'}
      onKey={(e) => {
        const step = PAGE_KEYS[e.key];
        if (!step || !pdf) return false;
        pdfRef.current?.step(step);
        return true;
      }}
      onClose={() => useViewerStore.getState().close()}
      returnFocus={() =>
        document.querySelector<HTMLElement>(
          `[data-file="${String(returnTo.current)}"] [data-extras-primary]`,
        )
      }
    >
      {(full) => (
        <>
          {shown.state === 'unplayable' && (
            <UnplayableView
              name={file.name}
              playable={file.playable}
              onReveal={() => void handOver('reveal')}
              onOpenExternal={() => void handOver('external')}
            />
          )}
          {shown.state === 'media' && route === 'image' && (
            <ImageView
              key={file.path}
              ref={imageRef}
              url={shown.url}
              name={file.name}
              edge={full}
              onZoom={(z) => key && setImageZoom({ key, at: z })}
              onUnplayable={unplayable}
            />
          )}
          {shown.state === 'media' && route === 'pdf' && (
            <PdfView
              key={file.path}
              ref={pdfRef}
              url={shown.url}
              name={file.name}
              zoom={zoom}
              onFit={(f) => key && setFitted({ key, fit: f })}
              onPage={(page, pages) => key && setPaged({ key, page, pages })}
              onUnplayable={unplayable}
              canExternal={file.playable !== 'reveal-only'}
              onOpenExternal={() => void handOver('external')}
            />
          )}
          {shown.state === 'media' && route === 'video' && (
            <VideoView
              key={file.path}
              url={shown.url}
              name={file.name}
              onUnplayable={unplayable}
            />
          )}
          {shown.state === 'text' && (
            <TextView view={shown.text} mono={extOf(file.name) === 'nfo'} />
          )}
        </>
      )}
    </ViewerFrame>
  );
}
