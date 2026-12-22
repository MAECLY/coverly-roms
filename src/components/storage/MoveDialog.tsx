import { useContext, useEffect, useId, useState, type JSX } from 'react';

import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { Spinner } from '@/components/ui/spinner';
import { LocaleContext } from '@/i18n/core';
import { useReturnFocus } from '@/components/ui/useReturnFocus';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import type { LocationStorage, MovePreview, RefusedGame } from '@/ipc/types';
import { formatDecimalSize } from '@/lib/format';
import { counted } from '@/lib/storage';
import { useMyLibraryStore } from '@/stores/myLibraryStore';
import { useStorageJobStore } from '@/stores/storageJobStore';
import { useStorageStore } from '@/stores/storageStore';

/** Where the games go, what that writes and which ones stay, before
 * anything is written (S9–S14). */
export function MoveDialog({
  games,
  initialTo,
}: {
  games: readonly string[];
  initialTo: string | null;
}): JSX.Element {
  const t = useT();
  const onCloseAutoFocus = useReturnFocus();
  const locale = useContext(LocaleContext);
  const id = useId();
  const view = useStorageStore((s) => s.view);
  const failed = useStorageStore((s) => s.error);
  const names = useMyLibraryStore((s) => s.systemNames);
  const refusedStart = useStorageJobStore((s) => s.error);
  const { closeMove, move } = useStorageJobStore.getState();
  const [chosen, setChosen] = useState(initialTo);
  const [planned, setPlanned] = useState<{
    to: string;
    preview: MovePreview | null;
    error: BackendError | null;
  } | null>(null);
  const [sending, setSending] = useState(false);

  // Opened from the library, the storage view was never read; from here,
  // it may be old.
  useEffect(() => {
    void useStorageStore.getState().load();
    if (Object.keys(useMyLibraryStore.getState().systemNames).length === 0)
      void useMyLibraryStore.getState().load();
  }, []);

  const size = (n: number) => formatDecimalSize(n, locale);
  const locations = view?.locations ?? [];
  const wanted = new Set(games);
  const mine = view?.games.filter((g) => wanted.has(g.id)) ?? [];
  const from = new Set(mine.map((g) => g.root_id));
  /** Why games cannot go there; null: they can. */
  const blocked = (l: LocationStorage): string | null =>
    l.root.state !== 'online'
      ? t('storage.offline')
      : !l.writable
        ? t('storage.readOnly')
        : from.size === 1 && from.has(l.root.id)
          ? t('storage.move.here')
          : null;
  const first = locations.find((l) => !blocked(l));
  const picked = locations.find((l) => l.root.id === chosen);
  const target = picked && !blocked(picked) ? picked : first;
  const to = target?.root.id ?? null;

  const key = games.join('\n');
  useEffect(() => {
    if (to === null) return;
    let live = true;
    const say = (preview: MovePreview | null, error: BackendError | null) =>
      live && setPlanned({ to, preview, error });
    void (async () => {
      try {
        say(await (await getBackend()).planMove(key.split('\n'), to), null);
      } catch (e) {
        say(null, toBackendError(e));
      }
    })();
    return () => {
      live = false;
    };
  }, [key, to]);

  const current = planned?.to === to ? planned : null;
  const preview = current?.preview ?? null;
  const count = preview?.legs.reduce((n, l) => n + l.games.length, 0) ?? 0;
  const labels = new Map(locations.map((l) => [l.root.id, l.label]));
  const list = new Intl.ListFormat(locale, { type: 'conjunction' });
  const error = refusedStart ?? current?.error ?? (view ? null : failed);
  const only = mine.length === 1 ? mine[0] : undefined;

  return (
    <Dialog open onOpenChange={(open) => !open && !sending && closeMove()}>
      <DialogContent
        onCloseAutoFocus={onCloseAutoFocus}
        aria-describedby={undefined}
      >
        <DialogHeader>
          <DialogTitle className="pr-8">
            {only
              ? t('storage.move.titleOne', { name: only.title })
              : t('storage.move.title', {
                  n: new Intl.NumberFormat(locale).format(games.length),
                })}
          </DialogTitle>
        </DialogHeader>
        <DialogBody className="grid gap-4 text-ui">
          {view && locations.length < 2 ? (
            <p className="m-0">{t('storage.move.one')}</p>
          ) : (
            <RadioGroup
              aria-label={t('storage.move.to')}
              value={to ?? ''}
              onValueChange={setChosen}
              disabled={sending}
              className="gap-1"
            >
              {locations.map((l) => {
                const why = blocked(l);
                return (
                  <label
                    key={l.root.id}
                    htmlFor={`${id}-${l.root.id}`}
                    className="storage-target"
                    data-blocked={why !== null || undefined}
                  >
                    <RadioGroupItem
                      id={`${id}-${l.root.id}`}
                      value={l.root.id}
                      disabled={why !== null}
                    />
                    <span className="truncate font-medium">{l.label}</span>
                    <span className="storage-target__note">
                      {why ??
                        (l.disk &&
                          t('storage.move.left', {
                            size: size(l.disk.free),
                          }))}
                    </span>
                  </label>
                );
              })}
            </RadioGroup>
          )}
          {((to && !current) || (!view && !failed)) && (
            <p role="status" className="m-0 flex items-center gap-2.5">
              <Spinner size="sm" decorative />
              {t('storage.move.planning')}
            </p>
          )}
          {preview && target && (
            <>
              {count > 0 ? (
                <p className="m-0">
                  {preview.free !== null && preview.needed > 0
                    ? t('storage.move.summary', {
                        size: size(preview.bytes),
                        from: list.format(
                          preview.legs.map((l) => labels.get(l.from) ?? ''),
                        ),
                        left: size(Math.max(0, preview.free - preview.needed)),
                        to: target.label,
                      })
                    : t('storage.move.summaryNoFree', {
                        size: size(preview.bytes),
                        from: list.format(
                          preview.legs.map((l) => labels.get(l.from) ?? ''),
                        ),
                      })}
                  {preview.needed === 0 && ` ${t('storage.move.sameDisk')}`}
                </p>
              ) : (
                <p className="m-0">
                  {t('storage.move.none', { to: target.label })}
                </p>
              )}
              {preview.along.length > 0 && (
                <p className="m-0">
                  {t('storage.move.along', {
                    names: list.format(preview.along),
                  })}
                </p>
              )}
              {preview.gamelist_systems.length > 0 && (
                <p className="m-0 text-cr-text-secondary">
                  {t('storage.move.gamelist', {
                    systems: list.format(
                      preview.gamelist_systems.map((s) => names[s] ?? s),
                    ),
                  })}
                </p>
              )}
              {!preview.enough && (
                <Alert variant="danger">
                  {t('storage.move.space', {
                    needed: size(preview.needed),
                    to: target.label,
                    free: size(preview.free ?? 0),
                  })}
                </Alert>
              )}
              <Refused games={preview.refused} />
              {count > 0 && preview.needed > 0 && (
                <p className="m-0 max-w-[65ch] text-cr-text-secondary">
                  {t('storage.move.how')}
                </p>
              )}
            </>
          )}
          {error && (
            <Alert variant="danger">
              {t(errorKey(error.code), { detail: error.detail ?? '' })}
            </Alert>
          )}
        </DialogBody>
        <DialogFooter>
          <Button disabled={sending} onClick={closeMove}>
            {t('storage.move.cancel')}
          </Button>
          {(locations.length > 1 || !view) && (
            <Button
              variant="primary"
              disabled={sending || !preview?.enough || count === 0}
              onClick={() => {
                if (!preview || !target) return;
                setSending(true);
                void move(preview, target.label).then(
                  (ok) => !ok && setSending(false),
                );
              }}
            >
              {count > 0
                ? counted(t, 'storage.move.go', count, locale)
                : t('storage.move.goNone')}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** The games that stay, each with why. */
function Refused({
  games,
}: {
  games: readonly RefusedGame[];
}): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  if (games.length === 0) return null;
  const title = counted(t, 'storage.move.refused', games.length, locale);
  return (
    <section aria-label={title} className="grid gap-1">
      <h3 className="m-0 text-ui font-semibold">{title}</h3>
      <ul className="storage-refused">
        {games.map((g) => (
          <li key={g.game_id}>
            <span className="truncate" title={g.title}>
              {g.title}
            </span>
            <span className="text-cr-text-secondary">
              {t(`storage.move.reason.${g.reason}`, {
                path: g.path ?? '',
                label: g.label ?? '',
                file: g.file ?? '',
                files: (g.files ?? [])
                  .map((f) => f.split(/[\\/]/).pop())
                  .join(', '),
              })}
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}
