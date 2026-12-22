import { useContext, useEffect, useId, useState, type JSX } from 'react';

import { IntegrationLink } from '@/components/settings/IntegrationLink';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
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
import { errorKey, toBackendError } from '@/ipc/errors';
import type { LibraryView } from '@/ipc/types';
import { useCheckStore } from '@/stores/checkStore';

/** Whether RetroAchievements can be part of a check. */
type Account = 'none' | 'off' | 'ready';

/**
 * «Comprobar la biblioteca» (tanda D §8.3): what to check, how many games
 * it reads and how many it skips because their drive is away. Coverly
 * only reads; the check goes on in the status bar once started.
 */
export function CheckDialog({
  view,
}: {
  view: LibraryView;
}): JSX.Element | null {
  const dialog = useCheckStore((s) => s.dialog);
  if (!dialog) return null;
  return <CheckForm view={view} ids={dialog.ids} />;
}

function CheckForm({
  view,
  ids,
}: {
  view: LibraryView;
  ids: readonly string[] | null;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const n = new Intl.NumberFormat(locale);
  const close = useCheckStore((s) => s.close);
  const start = useCheckStore((s) => s.start);
  const busyElsewhere = useCheckStore((s) => s.running !== null);
  const [integrity, setIntegrity] = useState(true);
  const [dats, setDats] = useState(true);
  const [ra, setRa] = useState(true);
  const [account, setAccount] = useState<Account>('none');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    void (async () => {
      try {
        const all = await (await getBackend()).integrationsView();
        const mine = all.find((i) => i.id === 'retroachievements');
        const stored = Boolean(mine?.fields.every((f) => f.set));
        if (live)
          setAccount(!stored ? 'none' : mine?.enabled ? 'ready' : 'off');
      } catch {
        // Unknown: the option stays off.
      }
    })();
    return () => {
      live = false;
    };
  }, []);

  const wanted = ids ? new Set(ids) : null;
  const perLocation = new Map<number, number>();
  for (const e of view.entries) {
    if (!e.game_id || (wanted && !wanted.has(e.game_id))) continue;
    const at = e.location ?? 0;
    perLocation.set(at, (perLocation.get(at) ?? 0) + 1);
  }
  const rows = [...perLocation].map(([at, games]) => ({
    location: view.locations[at],
    games,
  }));
  const online = rows.filter((r) => r.location?.state === 'online');
  const away = rows.filter((r) => r.location && r.location.state !== 'online');
  const games = online.reduce((sum, r) => sum + r.games, 0);
  const counted = (key: string, count: number) =>
    count === 1 ? t(`${key}One`) : t(key, { count: n.format(count) });

  const withRa = account === 'ready' && ra;
  // Not the one this dialog is starting.
  const waiting = busyElsewhere && !busy;
  const nothing = (!integrity && !withRa) || games === 0;

  async function go() {
    setBusy(true);
    setError(null);
    try {
      await start(
        ids ? { kind: 'games', ids: [...ids] } : { kind: 'all' },
        // Catalogues are only for the integrity.
        { integrity, ra: withRa, downloadDats: integrity && dats },
      );
      close();
    } catch (e) {
      const err = toBackendError(e);
      setError(t(errorKey(err.code), { detail: err.detail ?? '' }));
      setBusy(false);
    }
  }

  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogContent size="md" aria-describedby={`${id}-ro`}>
        <DialogHeader>
          <DialogTitle>{t('check.title')}</DialogTitle>
        </DialogHeader>
        <DialogBody className="grid gap-4">
          <div className="grid gap-2">
            <label className="check-option">
              <Checkbox
                checked={integrity}
                onCheckedChange={(on) => setIntegrity(on === true)}
              />
              <span>{t('check.integrity')}</span>
            </label>
            <label className="check-option check-option--sub">
              <Checkbox
                checked={integrity && dats}
                disabled={!integrity}
                onCheckedChange={(on) => setDats(on === true)}
              />
              <span>{t('check.downloadDats')}</span>
            </label>
            <div className="check-option">
              <Checkbox
                id={`${id}-ra`}
                checked={withRa}
                disabled={account !== 'ready'}
                onCheckedChange={(on) => setRa(on === true)}
              />
              <span className="check-option__text">
                <label htmlFor={`${id}-ra`}>
                  {t('check.ra')}
                  {account === 'none' && ` (${t('check.raNoAccount')})`}
                </label>
                {account !== 'ready' && (
                  <IntegrationLink id="retroachievements" />
                )}
              </span>
            </div>
          </div>
          <div className="grid gap-1 text-ui">
            {games > 0 ? (
              <p className="m-0 tabular-nums">
                {t('check.scope', {
                  games: counted('check.nGames', games),
                  locations: counted('check.nLocations', online.length),
                })}
              </p>
            ) : (
              <p className="m-0">{t('check.noneOnline')}</p>
            )}
            {away.map((r) => (
              <p key={r.location!.index} className="check-away">
                {r.games === 1
                  ? t('check.offlineSkippedOne', { volume: r.location!.label })
                  : t('check.offlineSkipped', {
                      count: n.format(r.games),
                      volume: r.location!.label,
                    })}
              </p>
            ))}
            <p id={`${id}-ro`} className="m-0 text-cr-text-secondary">
              {t('check.readOnly')}
            </p>
          </div>
          {error ? (
            <p role="alert" className="ra-block__error">
              {error}
            </p>
          ) : (
            waiting && (
              <p id={`${id}-busy`} className="m-0 text-ui">
                {t('errors.busy')}
              </p>
            )
          )}
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" onClick={close}>
            {t('check.cancel')}
          </Button>
          <Button
            variant="primary"
            disabled={nothing || busyElsewhere}
            aria-describedby={waiting && !error ? `${id}-busy` : undefined}
            loading={busy}
            onClick={() => void go()}
          >
            {t('check.start')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
