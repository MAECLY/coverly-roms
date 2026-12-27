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
import type { LibraryImage } from '@/ipc/imageTypes';
import type { LibraryView, Media } from '@/ipc/types';
import { loadArtUrl } from '@/lib/artCache';
import { formatSize } from '@/lib/format';
import type { ShownImage } from '@/lib/images';
import { useImagesStore } from '@/stores/imagesStore';

import { addedLabel, sourceOf } from './labels';

/** Long enough to read it and go back to the button. */
const TOAST_MS = 10_000;
/** An image taken away, and what brings it back. */
interface Gone {
  image: ShownImage;
  ticket: number;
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
  const [note, setNote] = useState<{ gone: Gone } | { error: string } | null>(
    null,
  );
  // It goes by itself; an error stays until the next thing done.
  useEffect(() => {
    if (!note || !('gone' in note)) return;
    const timer = setTimeout(() => setNote(null), TOAST_MS);
    return () => clearTimeout(timer);
  }, [note]);

  /** Closes the viewer and gives the focus to what `then` opens. */
  const left = useRef(false);
  function leave(then: () => void) {
    left.current = true;
    close();
    then();
  }

  const failed = (e: unknown, later = false) => {
    const { code, detail } = toBackendError(e);
    return later && code === 'nothing-to-undo'
      ? t('images.later')
      : t(errorKey(code), { detail: detail ?? '' });
  };

  async function remove() {
    if (removing) return;
    setRemoving(true);
    const store = useImagesStore.getState();
    const next = images[at + 1] ?? images[at - 1];
    try {
      const ticket = await store.remove(generation, image, next?.key ?? null);
      const gone: Gone = { image, ticket };
      if (next) {
        setNote({ gone });
        onGo(next.key);
      } else {
        onClose();
        offer(gone);
      }
    } catch (e) {
      setNote({ error: failed(e) });
    } finally {
      setRemoving(false);
    }
  }

  async function recover({ image: back, ticket }: Gone) {
    try {
      await useImagesStore.getState().recover(generation, back, ticket);
      setNote(null);
      onGo(back.key);
    } catch (e) {
      setNote({ error: failed(e, true) });
    }
  }

  /** Out of the viewer, the way back goes on in a message of the app. */
  function offer({ image: back, ticket }: Gone) {
    toast(t('images.removed'), {
      description: t('images.tile', {
        type: t(`art.media.${back.slot}`),
        game: back.title,
      }),
      duration: TOAST_MS,
      action: {
        label: t('images.recover'),
        onClick: () =>
          void useImagesStore
            .getState()
            .recover(generation, back, ticket)
            .catch((e: unknown) => toast.error(failed(e, true))),
      },
    });
  }

  function close() {
    onClose();
    if (note && 'gone' in note) offer(note.gone);
  }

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
        note &&
        ('gone' in note ? (
          <>
            {t('images.removed')}
            <Button size="sm" onClick={() => void recover(note.gone)}>
              {t('images.recover')}
            </Button>
          </>
        ) : (
          <span className="text-cr-danger">{note.error}</span>
        ))
      }
      onClose={close}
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
