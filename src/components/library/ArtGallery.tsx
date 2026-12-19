import {
  useEffect,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
} from 'react';

import { CandidateImage } from '@/components/fill/CandidateImage';
import { CandidateMeta } from '@/components/fill/CandidateMeta';
import { IntegrationLink } from '@/components/settings/IntegrationLink';
import { Alert, AlertDescription } from '@/components/ui/alert';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { useT, type TFunction } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import {
  LEGACY_MEDIA,
  SGDB_STYLES,
  type CandidateView,
  type KeptArtView,
  type Media,
  type SgdbFamily,
  type SgdbGameView,
} from '@/ipc/types';
import { isChosen } from '@/lib/sheet';
import { KNOWN_SOURCES } from '@/lib/settingsRules';
import { useReducedMotion } from '@/lib/useReducedMotion';

import { SgdbGamePicker } from './SgdbGamePicker';

/** The SteamGridDB family that serves a type (none for screenshots). */
// eslint-disable-next-line react-refresh/only-export-components -- shared with ArtWorkspace
export function sgdbFamily(media: Media): SgdbFamily | null {
  switch (media) {
    case 'cover':
    case 'cover-wide':
    case 'cover-square':
      return 'grids';
    case 'background':
      return 'heroes';
    case 'logo':
      return 'logos';
    case 'icon':
      return 'icons';
    default:
      return null;
  }
}

const isLegacy = (m: Media) => (LEGACY_MEDIA as readonly Media[]).includes(m);

/** Columns of the tile grid: wide shapes take the row, icons pack three. */
function columns(media: Media): 1 | 2 | 3 {
  if (media === 'cover-wide' || media === 'background') return 1;
  if (media === 'icon') return 3;
  return 2;
}

/** A logo's mount follows its style so no logo disappears into it. */
function mountOf(c: CandidateView): 'dark' | 'light' | 'mid' {
  if (c.style === 'white') return 'dark';
  if (c.style === 'black') return 'light';
  return 'mid';
}

function styleName(t: TFunction, style: string | undefined): string {
  if (!style) return '';
  const all = Object.values(SGDB_STYLES).flat() as readonly string[];
  return all.includes(style) ? t(`art.style.${style}`) : style;
}

function sourceName(t: TFunction, id: string): string {
  return (KNOWN_SOURCES as readonly string[]).includes(id)
    ? t(`settings.sources.name.${id}`)
    : id;
}

/* At most four previews load at once: a page of logos never fires twelve
 * downloads in one go, and tiles out of view wait until they scroll in. */
const MAX_IN_FLIGHT = 4;
let inFlight = 0;
const waiting: (() => void)[] = [];

function acquire(): Promise<void> {
  if (inFlight < MAX_IN_FLIGHT) {
    inFlight += 1;
    return Promise.resolve();
  }
  return new Promise((resolve) =>
    waiting.push(() => {
      inFlight += 1;
      resolve();
    }),
  );
}

function release(): void {
  inFlight -= 1;
  waiting.shift()?.();
}

/** Whether `el` is (about to be) on screen; true at once without an
 * IntersectionObserver. */
function useVisible(el: HTMLElement | null): boolean {
  const [seen, setSeen] = useState(
    () => typeof IntersectionObserver === 'undefined',
  );
  useEffect(() => {
    if (seen || !el || typeof IntersectionObserver === 'undefined') return;
    const io = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          setSeen(true);
          io.disconnect();
        }
      },
      { rootMargin: '120px' },
    );
    io.observe(el);
    return () => io.disconnect();
  }, [el, seen]);
  return seen;
}

/** The preview of one tile: its small version once visible, the full image
 * (which may move) only while an animated tile is hovered or focused. */
function TilePic({
  kind,
  generation,
  entryId,
  media,
  c,
  play,
}: {
  kind: 'entry' | 'search';
  generation: number;
  entryId: number;
  media: Media;
  c: CandidateView;
  play: boolean;
}) {
  const t = useT();
  const [box, setBox] = useState<HTMLSpanElement | null>(null);
  const visible = useVisible(box);
  const [still, setStill] = useState<string | null>(null);
  const [moving, setMoving] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const wantMoving = play && c.animated === true && kind === 'entry';

  useEffect(() => {
    if (!visible) return;
    let live = true;
    let url: string | null = null;
    void (async () => {
      await acquire();
      try {
        if (!live) return;
        const b = await getBackend();
        const img =
          kind === 'entry'
            ? await b.entryCandidateArt(
                generation,
                entryId,
                media,
                c.index,
                c.has_thumb === true ? true : undefined,
              )
            : await b.entrySearchArt(generation, entryId, media, c.index);
        url = URL.createObjectURL(new Blob([img.bytes], { type: img.mime }));
        if (live) setStill(url);
        else URL.revokeObjectURL(url);
      } catch {
        if (live) setFailed(true);
      } finally {
        release();
      }
    })();
    return () => {
      live = false;
      if (url) URL.revokeObjectURL(url);
    };
  }, [visible, kind, generation, entryId, media, c.index, c.has_thumb]);

  useEffect(() => {
    if (!wantMoving || moving) return;
    let live = true;
    void (async () => {
      try {
        const b = await getBackend();
        const img = await b.entryCandidateArt(
          generation,
          entryId,
          media,
          c.index,
          undefined,
          true,
        );
        const url = URL.createObjectURL(
          new Blob([img.bytes], { type: img.mime }),
        );
        if (live) setMoving(url);
        else URL.revokeObjectURL(url);
      } catch {
        /* the still stays */
      }
    })();
    return () => {
      live = false;
    };
  }, [wantMoving, moving, generation, entryId, media, c.index]);

  useEffect(
    () => () => {
      if (moving) URL.revokeObjectURL(moving);
    },
    [moving],
  );

  const src = wantMoving && moving ? moving : still;
  return (
    <span
      ref={setBox}
      className="art-gal__pic"
      data-shape={media}
      data-mount={media === 'logo' ? mountOf(c) : undefined}
      data-loaded={src ? true : undefined}
    >
      {src ? (
        <img src={src} alt="" draggable={false} className="art-gal__img" />
      ) : (
        failed && (
          <span className="art-gal__failed">{t('fill.imageFailed')}</span>
        )
      )}
    </span>
  );
}

export interface GalleryTiles {
  /** The candidate waiting for «Reemplazar / Cancelar». */
  pending: number | null;
  /** The candidate just applied (the `drawer.inUse` badge). */
  inUse: number | null;
  /** The slot has art: tiles are toggle buttons (`aria-pressed`). */
  pressed: boolean;
  /** The layout has no folder for the slot: a pick is kept in Coverly. */
  kept: boolean;
  /** The image chosen for the slot and kept by the library (tanda B): the
   * candidate with its source, author and size carries «Elegida». */
  chosen?: Pick<KeptArtView, 'source' | 'author' | 'size' | 'asset_id'> | null;
  disabled: boolean;
  candidateRef: (index: number, el: HTMLButtonElement | null) => void;
  replaceRef: Ref<HTMLButtonElement>;
  onPick: (c: CandidateView) => void;
  onConfirm: (c: CandidateView) => void;
  onCancel: () => void;
  onConfirmKey: (e: KeyboardEvent<HTMLButtonElement>) => void;
}

export interface GallerySgdb {
  /** Enabled in Fuentes with a key: the controls show. */
  ready: boolean;
  style: string | null;
  canLoadMore: boolean;
  loadingMore: boolean;
  onStyle: (style: string | null) => void;
  onLoadMore: () => void;
  onGame: (game: SgdbGameView) => void;
}

/**
 * The candidates of one slot, grouped by source in the Fuentes order (art
 * slots spec §8.3). The legacy types keep today's rows; the new ones are
 * tiles at their real shape. SteamGridDB's own controls (the game, the
 * style chips, «Cargar más») sit with its group only.
 */
export function ArtGallery({
  label,
  kind,
  generation,
  entryId,
  media,
  items,
  order,
  tiles,
  sgdb,
}: {
  label: string;
  kind: 'entry' | 'search';
  generation: number;
  entryId: number;
  media: Media;
  items: CandidateView[];
  /** Source ids in the Fuentes order. */
  order: readonly string[];
  tiles: GalleryTiles;
  /** Null for a title search or a type SteamGridDB does not serve. */
  sgdb: GallerySgdb | null;
}) {
  const t = useT();
  const [hot, setHot] = useState<number | null>(null);
  const motion = !useReducedMotion();
  const rows = isLegacy(media);
  const family = sgdbFamily(media);
  const sgdbShown = sgdb !== null && sgdb.ready && family !== null;

  const ids = [...new Set(items.map((c) => c.source))];
  if (sgdbShown && !ids.includes('steamgriddb')) ids.push('steamgriddb');
  const rank = (id: string) => {
    const i = order.indexOf(id);
    return i === -1 ? order.length : i;
  };
  ids.sort((a, b) => rank(a) - rank(b));

  function tile(c: CandidateView): ReactNode {
    const isPending = tiles.pending === c.index;
    const chosen = isChosen(c, tiles.chosen ?? null);
    const chosenBadge = chosen && (
      <Badge variant="primary">{t('gallery.chosen')}</Badge>
    );
    const inUse = tiles.pressed && tiles.inUse === c.index;
    const meta = rows ? (
      <span className="art-ws__info">
        <span className="art-ws__name" title={c.name}>
          {c.name}
        </span>
        <CandidateMeta c={c} position={c.index + 1} compact hideSource />
        {c.style && <span className="hint">{styleName(t, c.style)}</span>}
        {inUse && <Badge variant="success">{t('drawer.inUse')}</Badge>}
        {!inUse && chosenBadge}
      </span>
    ) : !c.style && !c.size && !c.author ? (
      // A source without SteamGridDB's details (libretro, ScreenScraper):
      // its name, region and score tell two tiles apart, like the rows.
      <span className="art-gal__meta">
        <span className="art-gal__name" title={c.name}>
          {c.name}
        </span>
        <CandidateMeta c={c} position={c.index + 1} compact hideSource />
        {inUse && <Badge variant="success">{t('drawer.inUse')}</Badge>}
        {!inUse && chosenBadge}
      </span>
    ) : (
      <span className="art-gal__meta">
        {c.style && (
          <span className="art-gal__style">{styleName(t, c.style)}</span>
        )}
        {c.size && (
          <span className="font-mono">
            {t('drawer.gallery.size', { w: c.size[0], h: c.size[1] })}
          </span>
        )}
        {c.votes && (
          <span>
            {t('drawer.gallery.votes', {
              count: Math.max(0, c.votes.up - c.votes.down),
            })}
          </span>
        )}
        {c.author && (
          <span className="art-gal__author" title={c.author}>
            {t('drawer.gallery.byAuthor', { author: c.author })}
          </span>
        )}
        {c.animated && (
          <Badge variant="neutral" mono>
            {t('drawer.gallery.animated')}
          </Badge>
        )}
        {inUse && <Badge variant="success">{t('drawer.inUse')}</Badge>}
        {!inUse && chosenBadge}
      </span>
    );
    return (
      <div
        key={c.index}
        className={rows ? 'art-ws__cell' : 'art-gal__cell'}
        data-pending={isPending || undefined}
      >
        <button
          ref={(el) => tiles.candidateRef(c.index, el)}
          type="button"
          className={
            rows ? 'candidate art-ws__candidate' : 'candidate art-gal__tile'
          }
          aria-pressed={tiles.pressed ? isPending : undefined}
          aria-label={
            rows
              ? undefined
              : [c.name, styleName(t, c.style), c.author ?? '']
                  .filter(Boolean)
                  .join(', ')
          }
          disabled={tiles.disabled}
          data-animated={c.animated || undefined}
          data-chosen={chosen || undefined}
          onClick={() => tiles.onPick(c)}
          onPointerEnter={() => setHot(c.index)}
          onPointerLeave={() => setHot((h) => (h === c.index ? null : h))}
          onFocus={() => setHot(c.index)}
          onBlur={() => setHot((h) => (h === c.index ? null : h))}
        >
          {rows ? (
            <span
              className="art-ws__pic"
              data-wide={media !== 'cover' || undefined}
            >
              <CandidateImage
                source={{
                  kind,
                  generation,
                  entryId,
                  media,
                  candidate: c.index,
                }}
                label={c.name}
                className={media === 'cover' ? '' : 'art-thumb--wide'}
              />
            </span>
          ) : (
            <TilePic
              kind={kind}
              generation={generation}
              entryId={entryId}
              media={media}
              c={c}
              play={hot === c.index && motion}
            />
          )}
          {meta}
        </button>
        {isPending && (
          <div
            className="art-ws__confirm"
            role="group"
            aria-label={t('drawer.replaceConfirm', { name: c.name })}
          >
            <p>{t('drawer.replaceShort')}</p>
            <div className="flex flex-wrap gap-1.5">
              <Button
                ref={tiles.replaceRef}
                variant="primary"
                size="sm"
                onKeyDown={tiles.onConfirmKey}
                onClick={() => tiles.onConfirm(c)}
              >
                {t('drawer.replace')}
              </Button>
              <Button
                size="sm"
                onKeyDown={tiles.onConfirmKey}
                onClick={tiles.onCancel}
              >
                {t('drawer.cancel')}
              </Button>
            </div>
          </div>
        )}
      </div>
    );
  }

  const mediaWord = t(`art.media.${media}`).toLocaleLowerCase();

  return (
    <div role="group" aria-label={label} className="art-gal">
      {ids.map((id) => {
        const list = items.filter((c) => c.source === id);
        const isSgdb = id === 'steamgriddb' && sgdbShown && sgdb !== null;
        const styles = isSgdb && family ? SGDB_STYLES[family] : [];
        const name = sourceName(t, id);
        return (
          <section
            key={id}
            className="art-gal__source"
            aria-label={name}
            data-source={id}
          >
            <div className="art-gal__head">
              <span className="art-ws__caption">{name}</span>
              {isSgdb && kind === 'entry' && (
                <SgdbGamePicker
                  generation={generation}
                  entryId={entryId}
                  onPicked={sgdb.onGame}
                />
              )}
            </div>
            {styles.length > 0 && (
              <div
                role="group"
                aria-label={t('drawer.gallery.style')}
                className="art-gal__chips"
              >
                {[null, ...styles].map((s) => (
                  <button
                    key={s ?? 'all'}
                    type="button"
                    className="art-gal__chip"
                    aria-pressed={sgdb!.style === s}
                    disabled={tiles.disabled}
                    onClick={() => sgdb!.onStyle(s)}
                  >
                    {s === null
                      ? t('drawer.gallery.allStyles')
                      : styleName(t, s)}
                  </button>
                ))}
              </div>
            )}
            {!tiles.kept && list.some((c) => c.animated) && (
              <p className="art-ws__note">{t('drawer.gallery.firstFrame')}</p>
            )}
            {list.length === 0 ? (
              <p className="art-ws__note">
                {t('drawer.gallery.empty', { media: mediaWord })}
              </p>
            ) : (
              <div
                className={rows ? 'art-ws__grid' : 'art-gal__grid'}
                data-cols={rows ? undefined : columns(media)}
              >
                {list.map(tile)}
              </div>
            )}
            {isSgdb && sgdb.canLoadMore && list.length > 0 && (
              <Button
                size="sm"
                className="justify-self-start"
                disabled={tiles.disabled || sgdb.loadingMore}
                onClick={sgdb.onLoadMore}
              >
                {t('drawer.gallery.loadMore')}
              </Button>
            )}
          </section>
        );
      })}
    </div>
  );
}

/** «Añade tu clave…»: shown instead of SteamGridDB's group on the new types. */
export function SgdbKeyNotice({ id }: { id: string }) {
  const t = useT();
  return (
    <Alert
      variant="info"
      role="note"
      action={<IntegrationLink id="steamgriddb" describedBy={id} />}
    >
      <AlertDescription id={id}>{t('drawer.gallery.noKey')}</AlertDescription>
    </Alert>
  );
}

/** Skeleton tiles at the shape of `media` while its candidates load. */
export function GallerySkeleton({ media }: { media: Media }) {
  if (isLegacy(media)) {
    return (
      <div className="art-ws__grid" aria-hidden="true">
        {[0, 1, 2].map((i) => (
          <div key={i} className="art-ws__skeleton" />
        ))}
      </div>
    );
  }
  const n = columns(media) * 2;
  return (
    <div
      className="art-gal__grid"
      data-cols={columns(media)}
      aria-hidden="true"
    >
      {Array.from({ length: n }, (_, i) => (
        <span
          key={i}
          className="art-gal__pic art-gal__pic--skeleton"
          data-shape={media}
        />
      ))}
    </div>
  );
}

/** Test hook: previews loading right now. */
// eslint-disable-next-line react-refresh/only-export-components -- tests only
export const thumbsInFlight = () => inFlight;
