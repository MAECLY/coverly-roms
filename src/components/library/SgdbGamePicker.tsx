import { useEffect, useId, useRef, useState } from 'react';

import { Alert } from '@/components/ui/alert';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import type { SgdbGamePick, SgdbGameView } from '@/ipc/types';

/** A SteamGridDB game id (a bare number), or a Steam app id given as a
 * store link (`store.steampowered.com/app/620`) or as `steam:620`; null
 * when it is neither. A bare number is never read as a Steam id. */
// eslint-disable-next-line react-refresh/only-export-components -- tested on its own
export function parseGameId(raw: string): SgdbGamePick | null {
  const v = raw.trim();
  const steam = /steampowered\.com\/app\/(\d{1,10})(?:\D|$)/.exec(v);
  if (steam) return { steam: steam[1]! };
  const prefixed = /^steam:\s*(\d{1,10})$/i.exec(v);
  if (prefixed) return { steam: prefixed[1]! };
  if (/^\d{1,10}$/.test(v)) {
    const id = Number(v);
    return id > 0 ? { id } : null;
  }
  return null;
}

/**
 * «No es este juego» (art slots spec §8.3): an inline list of the
 * SteamGridDB games that match the ROM, a title search and a field for an
 * id. Never a modal: the game the images are for stays in view.
 */
export function SgdbGamePicker({
  generation,
  entryId,
  onPicked,
}: {
  generation: number;
  entryId: number;
  /** A game is now the one the images come from. */
  onPicked: (game: SgdbGameView) => void;
}) {
  const t = useT();
  const uid = useId();
  const [open, setOpen] = useState(false);
  const [games, setGames] = useState<SgdbGameView[] | null>(null);
  const [query, setQuery] = useState('');
  const [asked, setAsked] = useState<string | undefined>(undefined);
  const [id, setId] = useState('');
  const [idError, setIdError] = useState(false);
  const [error, setError] = useState<BackendError | null>(null);
  const [busy, setBusy] = useState(false);
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    let live = true;
    void (async () => {
      try {
        const b = await getBackend();
        const list = await b.sgdbGames(generation, entryId, asked);
        if (live) setGames(list);
      } catch (e) {
        if (live) {
          setGames([]);
          setError(toBackendError(e));
        }
      }
    })();
    return () => {
      live = false;
    };
  }, [open, asked, generation, entryId]);

  async function pick(game: SgdbGamePick) {
    setBusy(true);
    setError(null);
    try {
      const b = await getBackend();
      const set = await b.setSgdbGame(generation, entryId, game);
      if (set) {
        setOpen(false);
        onPicked(set);
      }
    } catch (e) {
      setError(toBackendError(e));
    } finally {
      setBusy(false);
    }
  }

  function applyId() {
    const parsed = parseGameId(id);
    setIdError(parsed === null);
    if (parsed) void pick(parsed);
  }

  return (
    <div className="art-gal__game">
      <Button
        variant="link"
        size="sm"
        aria-expanded={open}
        aria-controls={open ? `${uid}-games` : undefined}
        onClick={() => {
          setGames(null);
          setError(null);
          setOpen((o) => !o);
        }}
      >
        {t('drawer.gallery.notThisGame')}
      </Button>
      {open && (
        <div
          id={`${uid}-games`}
          ref={listRef}
          role="region"
          aria-label={t('drawer.gallery.games')}
          className="art-gal__games"
        >
          <form
            role="search"
            className="flex gap-1.5"
            onSubmit={(e) => {
              e.preventDefault();
              const q = query.trim();
              setGames(null);
              setError(null);
              setAsked(q || undefined);
            }}
          >
            <label className="flex min-w-0 flex-1">
              <span className="sr-only">{t('drawer.gallery.gamesSearch')}</span>
              <Input
                type="search"
                size="sm"
                value={query}
                maxLength={120}
                placeholder={t('drawer.gallery.gamesSearch')}
                onChange={(e) => setQuery(e.target.value)}
              />
            </label>
            <Button type="submit" size="sm" disabled={!query.trim()}>
              {t('drawer.searchGo')}
            </Button>
          </form>
          {games === null ? (
            <div className="art-gal__games-skeleton" aria-hidden="true" />
          ) : games.length === 0 ? (
            !error && (
              <p className="art-ws__note">{t('drawer.gallery.gamesNone')}</p>
            )
          ) : (
            <ul className="art-gal__gamelist">
              {games.map((g) => (
                <li key={g.id}>
                  <button
                    type="button"
                    className="art-gal__gamebtn"
                    aria-current={g.current || undefined}
                    disabled={busy}
                    onClick={() => void pick({ id: g.id })}
                  >
                    <span className="art-gal__gamename">{g.name}</span>
                    {g.year !== null && (
                      <span className="font-mono text-caption text-cr-text-secondary">
                        {g.year}
                      </span>
                    )}
                    {g.verified && (
                      <Badge variant="neutral">
                        {t('drawer.gallery.verified')}
                      </Badge>
                    )}
                    {g.current && (
                      <Badge variant="success">
                        {t('drawer.gallery.current')}
                      </Badge>
                    )}
                  </button>
                </li>
              ))}
            </ul>
          )}
          <form
            className="grid gap-1"
            onSubmit={(e) => {
              e.preventDefault();
              applyId();
            }}
          >
            <label htmlFor={`${uid}-id`} className="text-caption">
              {t('drawer.gallery.idField')}
            </label>
            <div className="flex gap-1.5">
              <Input
                id={`${uid}-id`}
                size="sm"
                inputMode="numeric"
                value={id}
                maxLength={80}
                aria-invalid={idError || undefined}
                aria-describedby={idError ? `${uid}-id-error` : undefined}
                onChange={(e) => {
                  setId(e.target.value);
                  setIdError(false);
                }}
              />
              <Button type="submit" size="sm" disabled={!id.trim() || busy}>
                {t('drawer.gallery.idUse')}
              </Button>
            </div>
            {idError && (
              <p id={`${uid}-id-error`} className="art-gal__error">
                {t('drawer.gallery.idInvalid')}
              </p>
            )}
          </form>
          {error && (
            <Alert variant="danger">
              {error.code === 'network'
                ? t('drawer.gallery.offline')
                : t(errorKey(error.code), { detail: error.detail ?? '' })}
            </Alert>
          )}
        </div>
      )}
    </div>
  );
}
