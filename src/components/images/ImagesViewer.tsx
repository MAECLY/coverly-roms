import { useContext, useEffect, useRef, useState } from 'react';

import {
  ImageView,
  type ImageHandle,
  type ImageZoom,
} from '@/components/media/ImageView';
import { ViewerFrame } from '@/components/media/ViewerFrame';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { toast } from '@/components/ui/toaster';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError } from '@/ipc/errors';
import type { LibraryImage, RemovedImage } from '@/ipc/imageTypes';
import type { LibraryView, Media } from '@/ipc/types';
import { loadArtUrl } from '@/lib/artCache';
import { formatSize } from '@/lib/format';
import type { ShownImage } from '@/lib/images';
import { useImagesStore } from '@/stores/imagesStore';
import { useLibraryStore } from '@/stores/libraryStore';

import { addedLabel, sourceOf } from './labels';

/** Long enough to read it and go back to the button. */
const TOAST_MS = 10_000;
/** An image taken away, and what brings it back. */
interface Gone extends Pick<RemovedImage, 'ticket' | 'in_jobs'> {
  image: ShownImage;
}
const FORMATS: Record<string, string> = { jpg: 'JPEG', webp: 'WebP' };

/**
 * An image of the library in the viewer, with what is known of it at its
 * side: «Cambiar» looks for another, «Ver el juego» opens its sheet and
 * «Quitar» takes it away, with a way back in the message.
 */
export function ImagesViewer({
  view,
  image,
  images,
  onGo,
  onClose,
  onChange,
  onOpenGame,
}: {
  view: LibraryView;
  image: ShownImage;
  /** What the step buttons go through, in the order it is seen. */
  images: readonly ShownImage[];
  onGo(key: string): void;
  onClose(): void;
  onChange(entry: number, slot: Media): void;
  onOpenGame(entry: number): void;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = new Intl.NumberFormat(locale);
  const { generation } = view;
  const { key, entry, slot } = image;
  const at = images.findIndex((i) => i.key === key);

  const [loaded, setLoaded] = useState<{ key: string; url: string | null }>();
  const [exact, setExact] = useState<{ key: string; image: LibraryImage }>();
  useEffect(() => {
    let alive = true;
    loadArtUrl(generation, entry, slot).then(
      (url) => alive && setLoaded({ key, url }),
      () => alive && setLoaded({ key, url: null }),
    );
    // The list goes by length and size; this looked at the file itself.
    getBackend()
      .then((b) => b.libraryImage(generation, entry, slot))
      .then(
        (found) => alive && setExact({ key, image: found }),
        () => undefined,
      );
    return () => {
      alive = false;
    };
  }, [generation, entry, slot, key]);
  const url = loaded?.key === key ? loaded.url : undefined;
  const facts: LibraryImage = exact?.key === key ? exact.image : image;

  const handle = useRef<ImageHandle>(null);
  const [zoomed, setZoomed] = useState<{ key: string; at: ImageZoom }>();
  const zoom = zoomed?.key === key ? zoomed.at : null;
  const [removing, setRemoving] = useState(false);
  /** What was taken away and can come back, the last one at the end. */
  const [gone, setGone] = useState<readonly Gone[]>([]);
  const [error, setError] = useState<string | null>(null);
  // It goes by itself, but not the only way back to an image that no job
  // has; an error stays until the next thing done.
  useEffect(() => {
    if (!gone.some((g) => g.in_jobs)) return;
    const timer = setTimeout(
      () => setGone((all) => all.filter((g) => !g.in_jobs)),
      TOAST_MS,
    );
    return () => clearTimeout(timer);
  }, [gone]);

  const failed = (e: unknown, of?: Gone) => {
    const { code, detail } = toBackendError(e);
    return of && code === 'nothing-to-undo'
      ? t(of.in_jobs ? 'images.later' : 'images.replaced')
      : t(errorKey(code), { detail: detail ?? '' });
  };

  /** The way back out of the viewer, while its library is open. */
  function offer(last: Gone) {
    if (!useLibraryStore.getState().view) return;
    toast(t(last.in_jobs ? 'images.removed' : 'images.removedKept'), {
      description: t('images.tile', {
        type: t(`art.media.${last.image.slot}`),
        game: last.image.title,
      }),
      duration: TOAST_MS,
      action: {
        label: t('images.recover'),
        onClick: () =>
          void useImagesStore
            .getState()
            .recover(generation, last.image, last.ticket)
            .catch((e: unknown) => toast.error(failed(e, last))),
      },
    });
  }

  // However the viewer closes, also with a removal running, the way back
  // goes on in a message of the app.
  const live = useRef({ closed: false, gone, offer });
  useEffect(() => {
    live.current.gone = gone;
    live.current.offer = offer;
  });
  useEffect(() => {
    const here = live.current;
    here.closed = false;
    return () => {
      here.closed = true;
      here.gone
        .filter((g, i, all) => !g.in_jobs || i === all.length - 1)
        .forEach((g) => here.offer(g));
    };
  }, []);

  /** Closes the viewer and gives the focus to what `then` opens. */
  const left = useRef(false);
  function leave(then: () => void) {
    left.current = true;
    onClose();
    then();
  }

  async function remove() {
    if (removing) return;
    setRemoving(true);
    setError(null);
    const next = images[at + 1] ?? images[at - 1] ?? null;
    try {
      const { ticket, in_jobs } = await useImagesStore
        .getState()
        .remove(generation, image, next?.key ?? null);
      const last: Gone = { image, ticket, in_jobs };
      if (live.current.closed) {
        live.current.offer(last);
        return;
      }
      setGone((all) => [...all, last]);
      // Unless another one was gone to meanwhile.
      const { viewing } = useImagesStore.getState();
      if (next && viewing === next.key) onGo(next.key);
    } catch (e) {
      if (live.current.closed) toast.error(failed(e));
      else setError(failed(e));
    } finally {
      setRemoving(false);
    }
  }

  async function recover(last: Gone) {
    setError(null);
    try {
      await useImagesStore
        .getState()
        .recover(generation, last.image, last.ticket);
      setGone((all) => all.filter((g) => g !== last));
      if (!live.current.closed) onGo(last.image.key);
    } catch (e) {
      if (live.current.closed) toast.error(failed(e, last));
      else setError(failed(e, last));
    }
  }

  const last = gone.at(-1);
  const rows: [string, string][] = [
    [t('images.from'), sourceOf(t, facts)],
    ...(facts.mine
      ? ([[t('images.added'), addedLabel(t, facts.added_at, locale)]] as [
          string,
          string,
        ][])
      : []),
    ...(facts.width && facts.height
      ? ([[t('images.size'), `${facts.width} × ${facts.height}`]] as [
          string,
          string,
        ][])
      : []),
    ...(facts.bytes
      ? ([[t('images.weight'), formatSize(facts.bytes, locale)]] as [
          string,
          string,
        ][])
      : []),
    ...(facts.format
      ? ([
          [
            t('images.format'),
            FORMATS[facts.format] ?? facts.format.toUpperCase(),
          ],
        ] as [string, string][])
      : []),
  ];

  return (
    <ViewerFrame
      title={image.title}
      meta={
        <span>
          {t('images.typeIn', {
            type: t(`art.media.${slot}`),
            system: view.systems[image.system]?.name ?? '',
          })}
        </span>
      }
      route="image"
      labels={{ previous: t('images.previous'), next: t('images.next') }}
      canGo={{ previous: at > 0, next: at >= 0 && at + 1 < images.length }}
      onGo={(dir) => {
        const to = images[at + dir];
        if (to) onGo(to.key);
      }}
      zoom={{
        level: zoom?.zoom ?? 1,
        fitted: zoom?.fitted ?? true,
        canIn: zoom !== null && !zoom.most,
        canOut: zoom !== null && !zoom.least,
        step: (dir) => handle.current?.step(dir),
        fit: () => handle.current?.fit(),
        actual: () => handle.current?.actual(),
        pan: {
          x: zoom?.pansX ?? false,
          y: zoom?.pansY ?? false,
          by: (dx, dy) => handle.current?.pan(dx, dy),
        },
      }}
      canFill={url !== null}
      busy={url === undefined}
      panel={
        <>
          <dl className="images-facts">
            {rows.map(([name, value]) => (
              <div key={name}>
                <dt>{name}</dt>
                <dd>{value}</dd>
              </div>
            ))}
          </dl>
          <div className="flex flex-wrap gap-1.5">
            <Button
              variant="outline"
              onClick={() => leave(() => onChange(entry, slot))}
            >
              {t('images.change')}
            </Button>
            <Button
              variant="outline"
              onClick={() => leave(() => onOpenGame(entry))}
            >
              {t('images.openGame')}
            </Button>
            <Button
              variant="ghost"
              aria-disabled={removing || undefined}
              onClick={() => void remove()}
            >
              {t('images.remove')}
            </Button>
          </div>
          {at >= 0 && (
            <p className="mono m-0 text-cr-text-secondary" aria-live="polite">
              {t('viewer.of', {
                i: n.format(at + 1),
                n: n.format(images.length),
              })}
            </p>
          )}
        </>
      }
      note={
        error !== null ? (
          <span className="text-cr-danger">{error}</span>
        ) : (
          last && (
            <>
              {t(last.in_jobs ? 'images.removed' : 'images.removedKept')}
              <Button size="sm" onClick={() => void recover(last)}>
                {t('images.recover')}
              </Button>
            </>
          )
        )
      }
      onClose={onClose}
      returnFocus={() =>
        left.current
          ? null
          : (document.querySelector<HTMLElement>(`[data-image="${key}"]`) ??
            document.querySelector<HTMLElement>('[data-image][tabindex="0"]'))
      }
    >
      {(full) =>
        url ? (
          <ImageView
            key={key}
            ref={handle}
            url={url}
            name={t('images.tile', {
              type: t(`art.media.${slot}`),
              game: image.title,
            })}
            edge={full}
            onZoom={(z) => setZoomed({ key, at: z })}
            onUnplayable={() => setLoaded({ key, url: null })}
          />
        ) : (
          <div className="media-viewer__stage grid place-items-center">
            {url === null ? (
              <p className="text-cr-text-secondary">{t('images.unreadable')}</p>
            ) : (
              <Spinner />
            )}
          </div>
        )
      }
    </ViewerFrame>
  );
}
