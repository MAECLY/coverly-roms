import { ChevronRight, Search } from 'lucide-react';
import {
  useEffect,
  useId,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from 'react';

import { Alert } from '@/components/ui/alert';
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from '@/components/ui/collapsible';
import { Input } from '@/components/ui/input';
import { SlotMark, type SlotState } from '@/components/ui/slot-mark';
import { Spinner } from '@/components/ui/spinner';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useT } from '@/i18n/useT';
import { getBackend, type Backend } from '@/ipc/backend';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import {
  BOX_MEDIA,
  LEGACY_MEDIA,
  MEDIA,
  type ArtMark,
  type CandidateView,
  type EntryArtUpdate,
  type EntryView,
  type LibraryView,
  type Media,
} from '@/ipc/types';
import {
  identityKey,
  useIdentityStore,
  type IdentityState,
} from '@/stores/identityStore';
import { isRunning, useJobStore } from '@/stores/jobStore';
import { useLibraryStore } from '@/stores/libraryStore';
import { useSettingsStore } from '@/stores/settingsStore';
import { useSheetStore } from '@/stores/sheetStore';
import { MAIN_MEDIA, countBox } from '@/lib/artGroups';
import { artMark } from '@/lib/artMarks';
import { cn } from '@/lib/utils';

import {
  ArtGallery,
  GallerySkeleton,
  SgdbKeyNotice,
  sgdbFamily,
} from './ArtGallery';
import { ArtOrigin } from './ArtOrigin';
import { ArtThumb } from './ArtThumb';

/** SteamGridDB pages a slot can show: the first and three more (D22). */
const MAX_PAGES = 4;

/** Four mini mounts a row, instead of the tab strip. */
const SLOT_GRID =
  'grid grid-cols-4 gap-1 data-[orientation=horizontal]:items-stretch data-[orientation=horizontal]:gap-1 data-[orientation=horizontal]:border-b-0';

const isLegacy = (m: Media) => (LEGACY_MEDIA as readonly Media[]).includes(m);

/** Quiet time before an automatic candidate lookup: browsing the library or
 * the slots with the arrow keys does not fire one request per step. */
export const AUTO_LOAD_DELAY_MS = 250;

type ListKind = 'entry' | 'search';

/** One lookup: the automatic candidates of a media, or a title search. */
interface Lookup {
  seq: number;
  media: Media;
  kind: ListKind;
  query: string;
  delay: number;
  /** One SteamGridDB style only (the chips). */
  style: string | null;
}

interface Listing {
  seq: number;
  media: Media;
  kind: ListKind;
  query: string;
  style: string | null;
  items: CandidateView[];
  /** SteamGridDB pages loaded so far; `done` once one came back empty. */
  pages: number;
  done: boolean;
}

/** A title to start a search from: the identified title, else the file
 * name without its `(…)`/`[…]` tags. */
function searchTitle(state: IdentityState | undefined, name: string): string {
  if (state?.status === 'done' && state.identity.title.trim()) {
    return state.identity.title;
  }
  return name.replace(/\s*[([][^)\]]*[)\]]/g, '').trim() || name;
}

const SLOT_STATE: Record<ArtMark, SlotState> = {
  present: 'filled',
  missing: 'missing',
  unsupported: 'unsupported',
  kept: 'filled',
};

/**
 * The drawer's art surface: one slot per media (the layout's writable ones
 * are actionable) and a single workspace for the active slot, where the
 * candidates load on their own, a title search replaces them in place and a
 * click applies one.
 */
export function ArtWorkspace({
  view,
  entry,
  initialMedia = null,
}: {
  view: LibraryView;
  entry: EntryView;
  /** The slot to open on (Art slots: Enter on a slot); else the first
   *  missing one the layout can store. */
  initialMedia?: Media | null;
}) {
  const t = useT();
  const uid = useId();
  const job = useJobStore((s) => s.job);
  const applyArtUpdates = useLibraryStore((s) => s.applyArtUpdates);
  const overwrite = useSettingsStore(
    (s) => s.settings?.art.overwrite ?? 'never',
  );
  const artMedia = useSettingsStore(
    (s) => s.settings?.art.media ?? (LEGACY_MEDIA as readonly Media[]),
  );
  const sourceOrder = useSettingsStore((s) => s.settings?.sources.order);
  const sgdbEnabled =
    sourceOrder?.some((e) => e.id === 'steamgriddb' && e.enabled) ?? false;
  const [sgdbKey, setSgdbKey] = useState<boolean | null>(null);
  const identity = useIdentityStore(
    (s) => s.byKey[identityKey(view.generation, entry.id)],
  );
  const busy = isRunning(job);
  const writable = view.profile.media;
  const canWrite = (m: Media) => writable.includes(m);
  /** A new type the layout has no folder for: Coverly keeps it (D26). */
  const isKept = (m: Media) => !canWrite(m) && !isLegacy(m);
  const actionable = (m: Media) => canWrite(m) || isKept(m);
  const markOf = (m: Media): ArtMark => artMark(entry, m);
  // What the library keeps per slot (tanda B §8.4), from the open sheet.
  const keptArt = useSheetStore((st) =>
    st.key === `${view.generation}:${entry.id}`
      ? st.sheet?.kept_art
      : undefined,
  );
  const keptOf = (m: Media) => keptArt?.find((k) => k.slot === m) ?? null;
  const artOrigins = useSheetStore((st) =>
    st.key === `${view.generation}:${entry.id}`
      ? st.sheet?.art_origins
      : undefined,
  );
  const hasArt = (m: Media) => {
    const mark = markOf(m);
    return mark === 'present' || mark === 'kept';
  };
  const sgdbReady = sgdbEnabled && sgdbKey === true;

  const seq = useRef(0);
  const [active, setActive] = useState<Media | null>(() =>
    initialMedia !== null && writable.includes(initialMedia)
      ? initialMedia
      : // Only a type that is on in Ajustes › Arte opens (and loads) on
        // its own: a layout's logo or fanart folder alone asks nothing.
        (writable.find(
          (m) => artMedia.includes(m) && entry.art[m] === 'missing',
        ) ??
        writable[0] ??
        null),
  );
  // The slot just opened, ahead of the render: moving the focus onto it
  // (advance) makes the Radix tab report it again, which must be a no-op.
  const activeRef = useRef(active);
  const [lookup, setLookup] = useState<Lookup | null>(() =>
    active && entry.art[active] === 'missing'
      ? {
          seq: 0,
          media: active,
          kind: 'entry',
          query: '',
          delay: AUTO_LOAD_DELAY_MS,
          style: null,
        }
      : null,
  );
  const [listing, setListing] = useState<Listing | null>(null);
  const [settled, setSettled] = useState<number | null>(null);
  const [typed, setTyped] = useState<string | null>(null);
  const [pending, setPending] = useState<number | null>(null);
  const [applied, setApplied] = useState<{
    seq: number;
    index: number;
  } | null>(null);
  const [boxOpen, setBoxOpen] = useState<boolean | null>(null);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [writing, setWriting] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<BackendError | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const focusAt = useRef<number | null>(null);
  /** The next focus on a slot comes from an arrow key. */
  const arrowed = useRef(false);
  /** The slot to focus as soon as it is on screen. */
  const focusSlot = useRef<Media | null>(null);

  // Whether SteamGridDB has its key (Integrations); unknown reads as no.
  useEffect(() => {
    let alive = true;
    void getBackend()
      .then((b) => b.sourcesInfo())
      .then(
        (list) =>
          alive &&
          setSgdbKey(list.some((i) => i.id === 'steamgriddb' && i.ready)),
        () => alive && setSgdbKey(false),
      );
    return () => {
      alive = false;
    };
  }, []);

  const query = typed ?? searchTitle(identity, entry.name);
  // A lookup waits while a fill job runs and goes out once it ends.
  const loading = lookup !== null && settled !== lookup.seq && !busy;
  const tabRefs = useRef(new Map<Media, HTMLButtonElement>());
  const replaceRef = useRef<HTMLButtonElement>(null);
  const candidateRefs = useRef(new Map<number, HTMLButtonElement>());
  const keepRef = useRef<HTMLButtonElement>(null);
  const fileRef = useRef<HTMLButtonElement>(null);
  const removeRef = useRef<HTMLButtonElement>(null);
  const removeAsked = useRef(false);

  /* Runs the current lookup after its delay; a newer lookup (or closing the
   * drawer) cancels the timer and drops a late answer, so responses that
   * arrive out of order never overwrite the newer list. While a fill job
   * runs nothing goes out; the same lookup starts when the job ends. */
  useEffect(() => {
    if (!lookup || busy) return;
    let live = true;
    const timer = setTimeout(() => {
      void (async () => {
        try {
          const b = await getBackend();
          const items =
            lookup.kind === 'entry'
              ? await b.entryCandidates(
                  view.generation,
                  entry.id,
                  lookup.media,
                  lookup.style === null ? undefined : { style: lookup.style },
                )
              : await b.searchEntryArt(
                  view.generation,
                  entry.id,
                  lookup.media,
                  lookup.query,
                );
          if (!live) return;
          setListing({
            seq: lookup.seq,
            media: lookup.media,
            kind: lookup.kind,
            query: lookup.query,
            style: lookup.style,
            items,
            pages: 1,
            done: false,
          });
        } catch (e) {
          if (live) setError(toBackendError(e));
        } finally {
          if (live) setSettled(lookup.seq);
        }
      })();
    }, lookup.delay);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [lookup, busy, view.generation, entry.id]);

  useEffect(() => {
    if (pending !== null) replaceRef.current?.focus();
  }, [pending]);

  // The remove question takes the focus on its safe answer and gives it
  // back to the header when it closes; after "Remove image" that waits for
  // the write to end, since the header buttons are disabled meanwhile.
  useEffect(() => {
    if (confirmRemove) {
      removeAsked.current = true;
      keepRef.current?.focus();
    } else if (removeAsked.current && !writing) {
      removeAsked.current = false;
      const back = removeRef.current;
      (back && !back.disabled ? back : fileRef.current)?.focus();
    }
  }, [confirmRemove, writing]);

  // The replace bar that held the focus is gone: the applied image keeps it.
  useEffect(() => {
    if (applied) candidateRefs.current.get(applied.index)?.focus();
  }, [applied]);

  // «Cargar más»: the focus goes to the first new tile.
  useEffect(() => {
    const at = focusAt.current;
    if (at === null) return;
    const el = candidateRefs.current.get(at);
    if (el) {
      focusAt.current = null;
      el.focus();
    }
  });

  function startLookup(
    media: Media,
    kind: ListKind,
    q: string,
    delay: number,
    style: string | null = null,
  ): void {
    seq.current += 1;
    setListing(null);
    setPending(null);
    setError(null);
    setLookup({ seq: seq.current, media, kind, query: q, delay, style });
  }

  /** Opens a slot and starts its lookup (held back while a job runs). */
  function goTo(m: Media, kind: ListKind = 'entry', q = '') {
    activeRef.current = m;
    setActive(m);
    if (BOX_MEDIA.includes(m)) setBoxOpen(true);
    setConfirmRemove(false);
    setApplied(null);
    startLookup(m, kind, q, AUTO_LOAD_DELAY_MS);
  }

  function activate(m: Media) {
    if (!actionable(m) || m === activeRef.current) return;
    setStatus(null);
    goTo(m);
  }

  /** The next writable slot still missing its image after `from`, if any:
   * only among the types Ajustes asks for, so applying a cover never opens
   * a type nobody turned on. */
  function nextMissing(from: Media): Media | undefined {
    const order = MEDIA.filter((m) => canWrite(m) && artMedia.includes(m));
    const at = order.indexOf(from);
    return [...order.slice(at + 1), ...order.slice(0, at)].find(
      (m) => entry.art[m] === 'missing',
    );
  }

  /** After filling an empty slot, moves on to the next empty one (with the
   * same kind of list) so filling a ROM is one click per slot. `done` is
   * the message of the write. Returns whether it moved. */
  function advance(
    filled: Media,
    kind: ListKind,
    q: string,
    done: string,
  ): boolean {
    const next = nextMissing(filled);
    if (!next) return false;
    goTo(next, kind, q);
    setStatus(`${done} ${t('drawer.nextSlot', { next: mediaName(next) })}`);
    const tab = tabRefs.current.get(next);
    if (tab) tab.focus();
    else focusSlot.current = next; // folded: once its group is open
    return true;
  }

  async function attempt(
    f: (b: Backend) => Promise<EntryArtUpdate[] | null>,
    done: string,
  ): Promise<boolean> {
    setError(null);
    setStatus(null);
    setWriting(true);
    try {
      const b = await getBackend();
      const updates = await f(b);
      if (!updates) return false;
      applyArtUpdates(view.generation, updates);
      void useLibraryStore.getState().recountMisplaced();
      setStatus(done);
      // The sheet's kept art (and the gallery's «Elegida») follows.
      const sheet = useSheetStore.getState();
      if (sheet.key === `${view.generation}:${entry.id}`)
        void sheet.load(view.generation, entry.id);
      return true;
    } catch (e) {
      setError(toBackendError(e));
      return false;
    } finally {
      setWriting(false);
    }
  }

  const mediaName = (m: Media) => t(`art.media.${m}`);

  async function apply(c: CandidateView, from: Listing) {
    setPending(null);
    const wasEmpty = markOf(from.media) === 'missing';
    const done = isKept(from.media)
      ? `${t('drawer.gallery.kept')}.`
      : from.kind === 'search'
        ? t('drawer.searchUpdated', { name: c.name })
        : t('drawer.mediaUpdated', { media: mediaName(from.media) });
    const ok = await attempt(
      (b) =>
        from.kind === 'entry'
          ? b.setEntryArt(view.generation, entry.id, from.media, c.index)
          : b.setEntryArtFromSearch(
              view.generation,
              entry.id,
              from.media,
              c.index,
            ),
      done,
    );
    if (!ok) return;
    if (from.kind === 'search') {
      void useIdentityStore.getState().identify(view.generation, entry.id);
    }
    if (wasEmpty && advance(from.media, from.kind, from.query, done)) return;
    setApplied({ seq: from.seq, index: c.index });
  }

  async function fromFile(media: Media) {
    const wasEmpty = entry.art[media] === 'missing';
    const done = t('drawer.mediaUpdated', { media: mediaName(media) });
    const ok = await attempt(
      (b) => b.setEntryArtFromFile(view.generation, entry.id, media),
      done,
    );
    if (!ok) return;
    setApplied(null);
    if (wasEmpty) advance(media, 'entry', '', done);
  }

  /** D25: replacing an existing image is confirmed unless the setting says
   * to replace (with a backup). An empty slot fills at once. */
  function pick(c: CandidateView, from: Listing) {
    if (busy || writing) return;
    if (markOf(from.media) === 'present' && overwrite !== 'backup') {
      setPending(c.index);
    } else {
      void apply(c, from);
    }
  }

  function cancelPending() {
    const at = pending;
    setPending(null);
    if (at !== null) candidateRefs.current.get(at)?.focus();
  }

  /** Escape inside the replace bar cancels it (and keeps the drawer open). */
  function onConfirmKey(e: KeyboardEvent<HTMLButtonElement>) {
    if (e.key !== 'Escape') return;
    e.stopPropagation();
    cancelPending();
  }

  function submitSearch() {
    const q = query.trim();
    if (!q || !active || busy) return;
    setStatus(null);
    startLookup(active, 'search', q, 0);
  }

  function onQueryChange(value: string) {
    setTyped(value);
    // Clearing the box goes back to the automatic candidates.
    if (value === '' && active && !busy && lookup?.kind === 'search') {
      startLookup(active, 'entry', '', 0);
    }
  }

  async function remove() {
    if (!active) return;
    const media = active;
    setConfirmRemove(false);
    const ok = await attempt(
      (b) =>
        // «Quitar» removes: an older choice never comes back in its place.
        markOf(media) === 'kept'
          ? b.clearEntryChoice(view.generation, entry.id, media, true)
          : b.removeEntryArt(view.generation, entry.id, media),
      t('drawer.mediaRemoved', { media: mediaName(media) }),
    );
    if (ok) setApplied(null);
  }

  async function loadMore(from: Listing) {
    if (loadingMore || from.done || from.pages >= MAX_PAGES) return;
    setLoadingMore(true);
    setError(null);
    try {
      const b = await getBackend();
      const more = await b.entryCandidates(
        view.generation,
        entry.id,
        from.media,
        {
          page: from.pages,
          ...(from.style === null ? {} : { style: from.style }),
        },
      );
      if (seq.current !== from.seq) return;
      if (more[0]) focusAt.current = more[0].index;
      setListing({
        ...from,
        items: [...from.items, ...more],
        pages: from.pages + 1,
        done: more.length === 0,
      });
    } catch (e) {
      setError(toBackendError(e));
    } finally {
      setLoadingMore(false);
    }
  }

  const shown = listing && listing.media === active ? listing : null;

  let body: ReactNode = null;
  if (active) {
    const newType = !isLegacy(active);
    const keyNotice =
      newType && sgdbFamily(active) !== null && !sgdbReady ? (
        <SgdbKeyNotice id={`${uid}-sgdb-key`} />
      ) : null;
    if (loading) {
      body = (
        <>
          <p role="status" className="art-ws__note flex items-center gap-2">
            <Spinner size="sm" decorative />
            {t('drawer.loadingCandidates')}
          </p>
          <GallerySkeleton media={active} />
        </>
      );
    } else if (shown) {
      const label =
        shown.kind === 'search'
          ? t('drawer.searchResults')
          : t('drawer.candidates');
      const sgdbGroup =
        shown.kind === 'entry' && sgdbReady && sgdbFamily(shown.media) !== null;
      body =
        shown.items.length === 0 && !sgdbGroup ? (
          <>
            {keyNotice}
            <p className="art-ws__note">
              {shown.kind === 'search'
                ? t('drawer.searchNone')
                : t('drawer.noCandidates')}
            </p>
          </>
        ) : (
          <>
            {keyNotice}
            <div className="art-ws__listhead">
              <span className="art-ws__caption">{label}</span>
              {keptOf(shown.media)?.stored &&
                markOf(shown.media) === 'kept' && (
                  <span className="art-ws__keptnote">
                    {t('gallery.keptInLibrary')}
                  </span>
                )}
              {shown.kind === 'search' && (
                <Button
                  variant="link"
                  size="sm"
                  disabled={busy}
                  onClick={() => {
                    setTyped(null);
                    startLookup(active, 'entry', '', 0);
                  }}
                >
                  {t('drawer.backToCandidates')}
                </Button>
              )}
            </div>
            <ArtGallery
              label={label}
              kind={shown.kind}
              generation={view.generation}
              entryId={entry.id}
              media={shown.media}
              items={shown.items}
              order={(sourceOrder ?? []).map((o) => o.id)}
              tiles={{
                pending,
                inUse:
                  applied?.seq === shown.seq && hasArt(shown.media)
                    ? applied.index
                    : null,
                pressed: hasArt(shown.media),
                kept: isKept(shown.media),
                chosen: keptOf(shown.media),
                disabled: busy || writing,
                candidateRef: (index, el) => {
                  if (el) candidateRefs.current.set(index, el);
                  else candidateRefs.current.delete(index);
                },
                replaceRef,
                onPick: (c) => pick(c, shown),
                onConfirm: (c) => void apply(c, shown),
                onCancel: cancelPending,
                onConfirmKey: onConfirmKey,
              }}
              sgdb={
                shown.kind === 'entry'
                  ? {
                      ready: sgdbReady,
                      style: shown.style,
                      canLoadMore: !shown.done && shown.pages < MAX_PAGES,
                      loadingMore,
                      onStyle: (s) => {
                        if (s === shown.style) return;
                        startLookup(shown.media, 'entry', '', 0, s);
                      },
                      onLoadMore: () => void loadMore(shown),
                      onGame: (g) => {
                        startLookup(shown.media, 'entry', '', 0);
                        setStatus(
                          t('drawer.gallery.gameSet', { name: g.name }),
                        );
                      },
                    }
                  : null
              }
            />
          </>
        );
    } else {
      body = (
        <>
          {keyNotice}
          <Button
            size="sm"
            className="justify-self-start"
            disabled={busy}
            onClick={() => startLookup(active, 'entry', '', 0)}
          >
            {t('drawer.showCandidates')}
          </Button>
        </>
      );
    }
  }

  // The box, media and arcade types stay folded for a game (and settings)
  // that uses none of them, until the person folds or opens them.
  const boxShown =
    boxOpen ??
    BOX_MEDIA.some((m) => m === active || hasArt(m) || artMedia.includes(m));
  const slotTab = (m: Media) => {
    const mark = markOf(m);
    const open = actionable(m);
    // A legacy type the layout lacks stays unsupported; a new one is
    // kept in Coverly (D26) and reads as such once it has an image.
    const shownMark: ArtMark = canWrite(m)
      ? mark
      : mark === 'kept'
        ? 'kept'
        : isKept(m)
          ? 'missing'
          : 'unsupported';
    const stateId = `${uid}-state-${m}`;
    return (
      <TabsTrigger
        key={m}
        value={m}
        ref={(el) => {
          if (!el) {
            tabRefs.current.delete(m);
            return;
          }
          tabRefs.current.set(m, el);
          if (focusSlot.current === m) {
            focusSlot.current = null;
            el.focus();
          }
        }}
        onFocus={() => {
          if (!arrowed.current) return;
          arrowed.current = false;
          activate(m);
        }}
        data-mark={shownMark}
        aria-label={mediaName(m)}
        aria-describedby={stateId}
        disabled={!open}
        className={cn(
          'grid h-auto min-w-0 content-start justify-items-stretch gap-0.5 whitespace-normal rounded-lg border border-transparent px-1 pb-1.5 pt-1.5 text-left font-normal text-cr-text after:hidden',
          'hover:bg-cr-hover disabled:text-cr-text disabled:opacity-50',
          'data-[state=active]:border-[color:var(--ws-edge)] data-[state=active]:bg-[var(--ws-tint)]',
        )}
      >
        <span className="art-ws__mount" aria-hidden="true">
          <span
            className="art-ws__thumb art-ws__shape"
            data-shape={m}
            data-mark={shownMark}
          >
            <ArtThumb
              generation={view.generation}
              entry={entry}
              media={m}
              placeholder=""
            />
          </span>
        </span>
        <span className="mt-1 hyphens-auto text-caption font-semibold leading-tight [overflow-wrap:break-word]">
          {mediaName(m)}
        </span>
        <span
          id={stateId}
          className="flex items-center gap-1.5 text-caption leading-tight text-cr-text-secondary"
        >
          <SlotMark state={SLOT_STATE[shownMark]} size={11} />
          {shownMark === 'unsupported'
            ? t('drawer.slotUnsupported')
            : shownMark === 'kept'
              ? t('drawer.gallery.keptShort')
              : t(`art.mark.${shownMark}`)}
        </span>
      </TabsTrigger>
    );
  };

  const panelClass = 'art-ws__panel';
  const origin =
    active !== null && hasArt(active)
      ? artOrigins?.find((o) => o.slot === active)
      : undefined;
  const activeKept = active !== null && isKept(active);
  const offline =
    error?.code === 'network' && /steamgriddb/i.test(error.detail ?? '');

  return (
    <section
      aria-label={t('drawer.art')}
      className="art-ws"
      data-panel-section="art"
    >
      <Tabs
        value={active ?? ''}
        onValueChange={(v) => activate(v as Media)}
        // Two lists share the panel: tabbing through the second one on the
        // way to it must not open (and search for) another type. Only the
        // arrows open what they reach; elsewhere, Enter does.
        activationMode="manual"
        onKeyDownCapture={(e) => {
          arrowed.current =
            /^(Arrow|Home$|End$)/.test(e.key) &&
            (e.target as Element).getAttribute('role') === 'tab';
        }}
        className="gap-0"
      >
        <TabsList aria-label={t('drawer.art')} className={SLOT_GRID}>
          {MAIN_MEDIA.map(slotTab)}
        </TabsList>
        <Collapsible
          open={boxShown}
          onOpenChange={setBoxOpen}
          className="mt-1.5 grid gap-1"
        >
          <CollapsibleTrigger asChild>
            <Button
              variant="ghost"
              size="sm"
              className="group justify-self-start px-1"
            >
              <ChevronRight
                aria-hidden
                className="transition-transform duration-fast ease-standard group-data-[state=open]:rotate-90 motion-reduce:transition-none"
              />
              {t('settings.art.boxGroup')}{' '}
              <span className="font-normal text-cr-text-secondary">
                {t('settings.art.boxGroupCount', {
                  n: countBox(hasArt),
                  total: BOX_MEDIA.length,
                })}
              </span>
            </Button>
          </CollapsibleTrigger>
          {/* Room for the focus ring, which the fold would cut. */}
          <CollapsibleContent className="-m-1 p-1">
            <TabsList
              aria-label={t('settings.art.boxGroup')}
              className={SLOT_GRID}
            >
              {BOX_MEDIA.map(slotTab)}
            </TabsList>
          </CollapsibleContent>
        </Collapsible>

        {!active ? (
          <div className={panelClass}>
            <p className="art-ws__note">{t('art.mark.unsupported')}</p>
          </div>
        ) : (
          <TabsContent
            value={active}
            // Its tab may be folded away: the name does not depend on it.
            aria-labelledby={undefined}
            aria-label={mediaName(active)}
            className={panelClass}
          >
            <div className="art-ws__head">
              <h3 className="art-ws__title">{mediaName(active)}</h3>
              <div className="flex flex-wrap gap-1.5">
                <Button
                  ref={fileRef}
                  size="sm"
                  disabled={busy || writing || activeKept}
                  onClick={() => void fromFile(active)}
                >
                  {t('drawer.fromFile')}
                </Button>
                <Button
                  ref={removeRef}
                  size="sm"
                  disabled={busy || writing || !hasArt(active)}
                  onClick={() => setConfirmRemove(true)}
                >
                  {t('drawer.remove')}
                </Button>
              </div>
            </div>

            {origin && (
              <ArtOrigin
                key={`${entry.id}:${active}`}
                generation={view.generation}
                entryId={entry.id}
                origin={origin}
              />
            )}

            {activeKept && (
              <p className="art-ws__note">
                {t('drawer.gallery.noFolder', {
                  layout: view.profile.name,
                  media: mediaName(active).toLocaleLowerCase(),
                })}
              </p>
            )}

            <form
              className={cn('flex gap-1.5', activeKept && 'hidden')}
              role="search"
              onSubmit={(e) => {
                e.preventDefault();
                submitSearch();
              }}
            >
              <label className="relative flex min-w-0 flex-1 items-center">
                <span className="sr-only">{t('drawer.searchLabel')}</span>
                <Search
                  aria-hidden
                  className="pointer-events-none absolute left-2 size-3.5 text-cr-text-secondary"
                />
                <Input
                  type="search"
                  name="drawer-search"
                  size="sm"
                  className="pl-7"
                  value={query}
                  maxLength={120}
                  disabled={busy}
                  onChange={(e) => onQueryChange(e.target.value)}
                />
              </label>
              <Button type="submit" size="sm" disabled={!query.trim() || busy}>
                {t('drawer.searchGo')}
              </Button>
            </form>

            {busy && <p className="art-ws__note">{t('drawer.busy')}</p>}
            <p role="status" className="art-ws__status">
              {status}
            </p>
            {error && (
              <Alert variant="danger">
                {offline
                  ? t('drawer.gallery.offline')
                  : t(errorKey(error.code), { detail: error.detail ?? '' })}
              </Alert>
            )}
            {body}
          </TabsContent>
        )}
      </Tabs>

      <AlertDialog
        open={confirmRemove}
        onOpenChange={(open) => setConfirmRemove(open)}
      >
        <AlertDialogContent
          // Focus goes back to the header (see the effect above), not to
          // whatever Radix remembers: Remove may be disabled by then.
          onCloseAutoFocus={(e) => e.preventDefault()}
          onOpenAutoFocus={(e) => {
            e.preventDefault();
            keepRef.current?.focus();
          }}
        >
          <AlertDialogHeader>
            <AlertDialogTitle>{t('drawer.removeTitle')}</AlertDialogTitle>
            <AlertDialogDescription>
              {active ? `${mediaName(active)}. ` : ''}
              {active && markOf(active) === 'kept'
                ? t('drawer.removeKept')
                : t('drawer.replaceShort')}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel ref={keepRef}>
              {t('drawer.removeNo')}
            </AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => void remove()}
            >
              {t('drawer.removeYes')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  );
}
