import {
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  type JSX,
} from 'react';

import { IntegrationLink } from '@/components/settings/IntegrationLink';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import type { AchievementsView, AchievementView } from '@/ipc/libraryDTypes';
import type { EntryView, LibraryView } from '@/ipc/types';
import { formatDate, formatRelative } from '@/lib/format';
import { cn, focusRing } from '@/lib/utils';
import { useCheckStore } from '@/stores/checkStore';
import { useSettingsStore } from '@/stores/settingsStore';

import { RaBadge } from './RaBadge';

/** Stored progress older than this is asked again when the sheet opens
 * (spec T4), only with an account, achievements on and the drive here. */
const STALE_SECS = 6 * 3600;
/** The strip under the counts: at most this many badges (spec T8). */
const STRIP = 12;

/**
 * «Logros» in the game sheet (tanda D §8.2, T8): two short lines of
 * counts, the latest unlock, a strip of badges and «Ver los N». What it
 * shows comes from the library (no request); «Actualizar logros» asks
 * RetroAchievements about this game. Badges are RetroAchievements' own
 * images, dimmed by opacity only when not earned. A version that is not
 * compatible lists the compatible names as words, never as links: Coverly
 * does not download games.
 */
export function AchievementsBlock({
  view,
  entry,
  headingLevel = 3,
}: {
  view: LibraryView;
  entry: EntryView;
  headingLevel?: 3 | 4;
}): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const headingId = useId();
  const library = view.library !== null && view.library !== undefined;
  const gameId = library ? (entry.game_id ?? null) : null;
  const location = view.locations[entry.location ?? 0];
  const away = location !== undefined && location.state !== 'online';
  const badges = useSettingsStore(
    (s) => s.settings?.sources.achievements.show_badges ?? true,
  );
  const [data, setData] = useState<AchievementsView | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<BackendError | null>(null);
  const [listing, setListing] = useState(false);
  // A check, or the pass after a scan, may have changed what is stored.
  const rev = useCheckStore((s) => s.rev);
  /** The sheet asks RetroAchievements by itself once, not on every rev. */
  const asked = useRef(false);

  useEffect(() => {
    if (gameId === null) return;
    // The sheet mounts once per game (keyed by it): nothing to reset.
    let live = true;
    void (async () => {
      try {
        const b = await getBackend();
        const v = await b.gameAchievements(gameId);
        if (!live) return;
        setData(v);
        const now = Date.now() / 1000;
        const stale =
          v.account &&
          v.enabled &&
          !asked.current &&
          !v.offline &&
          !away &&
          v.state === 'has-achievements' &&
          (v.progress_at === undefined || now - v.progress_at > STALE_SECS);
        if (stale) {
          asked.current = true;
          setBusy(true);
          try {
            const fresh = await b.refreshAchievements(gameId);
            if (live) setData(fresh);
          } catch (e) {
            // Nobody asked for it: without a network the stored progress
            // and its date are the answer.
            const { code } = toBackendError(e);
            if (code !== 'offline' && code !== 'rate-limited') throw e;
          }
        }
      } catch (e) {
        if (live) setError(toBackendError(e));
      } finally {
        if (live) setBusy(false);
      }
    })();
    return () => {
      live = false;
    };
  }, [gameId, away, rev]);

  if (gameId === null) return null;

  async function refresh(): Promise<AchievementsView | null> {
    if (gameId === null || busy) return null;
    setBusy(true);
    setError(null);
    try {
      const v = await (await getBackend()).refreshAchievements(gameId);
      setData(v);
      return v;
    } catch (e) {
      setError(toBackendError(e));
      return null;
    } finally {
      setBusy(false);
    }
  }

  async function seeAll() {
    if (data?.achievements) {
      setListing(true);
      return;
    }
    const v = await refresh();
    if (v?.achievements) setListing(true);
  }

  const H = headingLevel === 3 ? 'h3' : 'h4';
  const nf = new Intl.NumberFormat(locale);
  // Only a game whose hash is not known yet needs its file.
  const needsDrive =
    data?.state === 'not-hashed' &&
    data.hashed !== true &&
    (away || data.offline === true);
  const ago = (at: number) => formatRelative(at * 1000, locale);

  let body: JSX.Element | null = null;
  if (data?.state === 'unknown-system') {
    // No account changes this one.
    body = <p className="ra-block__line">{t('ra.state.unknown-system')}</p>;
  } else if (data && !data.account) {
    // The account comes first: achievements cannot be turned on without it.
    body = (
      <p className="ra-block__line">
        {t('ra.connect')} <IntegrationLink id="retroachievements" />
      </p>
    );
  } else if (data && !data.enabled) {
    body = (
      <p className="ra-block__line">
        {t('ra.enable')} <IntegrationLink id="retroachievements" />
      </p>
    );
  } else if (data?.state === 'has-achievements') {
    body = (
      <HasAchievements
        data={data}
        badges={badges}
        nf={nf}
        ago={ago}
        onSeeAll={() => void seeAll()}
        busy={busy}
      />
    );
  } else if (data?.state === 'unsupported-version') {
    body = (
      <>
        <p className="ra-block__line">{t('ra.unsupportedVersion')}</p>
        {data.compatible && data.compatible.length > 0 && (
          <p className="ra-block__line ra-block__quiet">
            {t('ra.compatible', { names: data.compatible.join(', ') })}
          </p>
        )}
      </>
    );
  } else if (data) {
    body = <p className="ra-block__line">{t(`ra.state.${data.state}`)}</p>;
  }

  const canRefresh = data !== null && data.account && data.enabled;
  const checked =
    data?.state === 'not-hashed'
      ? undefined
      : (data?.progress_at ?? data?.resolved_at);

  return (
    <section className="ra-block" aria-labelledby={headingId}>
      <div className="ra-block__head">
        <H id={headingId} className="game-sheet__h">
          {t('ra.title')}
        </H>
        <span className="ra-block__source">{t('ra.source')}</span>
      </div>
      {body}
      {data?.source === 'user' && (
        <p className="ra-block__line ra-block__quiet">{t('ra.userId')}</p>
      )}
      {canRefresh && needsDrive && location && (
        <p className="ra-block__offline">
          {t('integrity.offlineNote', { volume: location.label })}
        </p>
      )}
      {error && (
        <p role="alert" className="ra-block__error">
          {t(errorKey(error.code), { detail: error.detail ?? '' })}
        </p>
      )}
      {canRefresh && (
        <div className="ra-block__actions">
          <Button
            variant="ghost"
            size="sm"
            // While it asks, the button keeps the keyboard focus.
            disabled={needsDrive}
            aria-disabled={busy || undefined}
            aria-busy={busy || undefined}
            className="aria-disabled:opacity-60"
            onClick={() => void refresh()}
          >
            {busy ? t('ra.refreshing') : t('ra.refresh')}
          </Button>
          {checked !== undefined && (
            <span className="ra-block__when">
              {t('ra.checkedAt', { when: ago(checked) })}
            </span>
          )}
        </div>
      )}
      {listing && data?.achievements && (
        <AchievementList
          title={data.ra_title ?? entry.name}
          items={data.achievements}
          badges={badges}
          locale={locale}
          onClose={() => setListing(false)}
        />
      )}
    </section>
  );
}

/** Earned first, newest first; then the rest in RetroAchievements' order. */
function ordered(items: readonly AchievementView[]): AchievementView[] {
  const earned = items
    .filter((a) => a.earned_at !== undefined)
    .sort((a, b) => (b.earned_at ?? 0) - (a.earned_at ?? 0));
  return [...earned, ...items.filter((a) => a.earned_at === undefined)];
}

function HasAchievements({
  data,
  badges,
  nf,
  ago,
  onSeeAll,
  busy,
}: {
  data: AchievementsView;
  badges: boolean;
  nf: Intl.NumberFormat;
  ago(at: number): string;
  onSeeAll(): void;
  busy: boolean;
}) {
  const t = useT();
  const total = data.total ?? 0;
  const strip = badges && data.achievements ? ordered(data.achievements) : [];
  return (
    <>
      {data.earned !== undefined && (
        <p className="ra-block__line ra-block__count">
          {t('ra.earned', {
            earned: nf.format(data.earned),
            total: nf.format(total),
            hardcore: nf.format(data.earned_hardcore ?? 0),
          })}
        </p>
      )}
      {data.points_earned !== undefined && data.points_total !== undefined && (
        <p className="ra-block__line ra-block__count">
          {t('ra.points', {
            earned: nf.format(data.points_earned),
            total: nf.format(data.points_total),
          })}
        </p>
      )}
      {data.earned === undefined && (
        <p className="ra-block__line">{t('ra.state.has-achievements')}</p>
      )}
      {data.last_unlock && (
        <p className="ra-block__last">
          {badges && data.last_unlock.badge_url && (
            <RaBadge
              url={data.last_unlock.badge_url}
              className="ra-badge--small"
            />
          )}
          <span className="ra-block__last-title">
            {t('ra.last', { title: data.last_unlock.title })}
          </span>
          <span className="ra-block__when">{ago(data.last_unlock.at)}</span>
        </p>
      )}
      {(strip.length > 0 || total > 0) && (
        <div className="ra-block__strip-row">
          {strip.length > 0 && (
            <ul className="ra-strip">
              {strip.slice(0, STRIP).map((a) => (
                <Badge key={a.id} a={a} />
              ))}
            </ul>
          )}
          {total > 0 && (
            <Button
              variant="link"
              size="sm"
              className="ra-block__all aria-disabled:opacity-60"
              aria-disabled={busy || undefined}
              onClick={onSeeAll}
            >
              {t('ra.seeAll', { count: nf.format(total) })}
            </Button>
          )}
        </div>
      )}
    </>
  );
}

function Badge({ a }: { a: AchievementView }) {
  const t = useT();
  const earned = a.earned_at !== undefined;
  if (!a.badge_url) return null;
  return (
    <li>
      <RaBadge url={a.badge_url} alt={a.title} earned={earned} />
      {!earned && <span className="sr-only">{t('ra.notEarned')}</span>}
    </li>
  );
}

/** «Ver los N»: every achievement with its description, points and date. */
function AchievementList({
  title,
  items,
  badges,
  locale,
  onClose,
}: {
  title: string;
  items: readonly AchievementView[];
  badges: boolean;
  locale: string;
  onClose(): void;
}) {
  const t = useT();
  const name = t('ra.list', { title });
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent size="md" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>{name}</DialogTitle>
        </DialogHeader>
        {/* Nothing inside takes the focus: the list itself scrolls with
            the keyboard. */}
        <DialogBody
          tabIndex={0}
          role="region"
          aria-label={name}
          className={cn('rounded-sm', focusRing)}
        >
          <ul className="ra-list">
            {ordered(items).map((a) => {
              const earned = a.earned_at !== undefined;
              return (
                <li key={a.id} className="ra-list__item" data-earned={earned}>
                  {badges && a.badge_url ? (
                    <RaBadge url={a.badge_url} earned={earned} />
                  ) : (
                    <span aria-hidden className="ra-list__nobadge" />
                  )}
                  <div className="ra-list__text">
                    <p className="ra-list__title">{a.title}</p>
                    <p className="ra-list__desc">{a.description}</p>
                    <p className="ra-list__meta">
                      <span>
                        {t('ra.pointsShort', { points: String(a.points) })}
                      </span>
                      <span>
                        {earned
                          ? t('ra.earnedOn', {
                              date: formatDate(a.earned_at!, locale),
                            })
                          : t('ra.notEarned')}
                      </span>
                      {a.earned_hardcore_at !== undefined && (
                        <span>{t('ra.hardcore')}</span>
                      )}
                    </p>
                  </div>
                </li>
              );
            })}
          </ul>
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {t('sheet.close')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
