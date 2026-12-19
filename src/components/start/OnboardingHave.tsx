import { FolderOpen } from 'lucide-react';
import { useContext, useEffect, useId, useState, type FormEvent } from 'react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Progress } from '@/components/ui/progress';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import type { ProbeView } from '@/ipc/types';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { MASTER_LAYOUT, shortPath } from './home';
import { StepHeading } from './OnboardingStep';

/** Systems shown by name in the summary; the rest are counted. */
const SHOWN_SYSTEMS = 8;

export interface OnboardingHaveProps {
  /** A folder to read at once («Ya tengo juegos» offered from path B). */
  initialPath?: string | undefined;
  /** Where tanda A suggested the library (never read until chosen). */
  suggestion?: string | null | undefined;
  onBack(): void;
  /** The library was created on `path`. */
  onDone(path: string): void;
}

/**
 * Path A, «Ya tengo juegos» (library A.2 D50, §9.4): choose the folder,
 * read it without writing (the probe), then the summary with the name
 * and «Crear biblioteca». The folder becomes the main location; nothing
 * is moved.
 */
export function OnboardingHave({
  initialPath,
  suggestion,
  onBack,
  onDone,
}: OnboardingHaveProps) {
  const t = useT();
  const id = useId();
  const locale = useContext(LocaleContext);
  const n = new Intl.NumberFormat(locale);
  const [path, setPath] = useState<string | null>(initialPath ?? null);
  const [probe, setProbe] = useState<ProbeView | null>(null);
  const [error, setError] = useState<BackendError | null>(null);
  const [name, setName] = useState(() => t('start.create.defaultName'));
  const [names, setNames] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const createError = useMyLibraryStore((s) => s.error);

  // The folder is read (never written) once chosen.
  useEffect(() => {
    if (!path) return;
    let live = true;
    void (async () => {
      try {
        const backend = await getBackend();
        const got = await backend.probeLibraryFolder(path);
        const systems = await backend.listSystems().catch(() => []);
        if (!live) return;
        setNames(
          Object.fromEntries(
            (Array.isArray(systems) ? systems : []).map((s) => [s.id, s.name]),
          ),
        );
        setProbe(got);
      } catch (e) {
        if (live) setError(toBackendError(e));
      }
    })();
    return () => {
      live = false;
    };
  }, [path]);

  async function pick() {
    let next: string | null;
    try {
      next = await (await getBackend()).pickFolder();
    } catch {
      return;
    }
    if (next) choose(next);
  }

  function choose(next: string) {
    setProbe(null);
    setError(null);
    setPath(next);
  }

  async function create(e: FormEvent) {
    e.preventDefault();
    if (!probe || !name.trim()) return;
    setBusy(true);
    const ok = await useMyLibraryStore
      .getState()
      .create(name.trim(), MASTER_LAYOUT, [probe.path]);
    setBusy(false);
    if (ok) onDone(probe.path);
  }

  const reading = path !== null && probe === null && error === null;
  const failure = error ?? createError;
  const failureText = failure
    ? failure.code === 'root-invalid' && failure.detail
      ? t(`start.create.rootInvalid.${failure.detail}`)
      : t(errorKey(failure.code), { detail: failure.detail ?? '' })
    : null;

  if (!probe)
    return (
      <div className="flex flex-col gap-5">
        <StepHeading step={2} title={t('onboard.have.title')} />
        <p className="m-0 max-w-[64ch] text-dense text-cr-text-secondary">
          {t('onboard.have.body')}
        </p>
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
          <Button
            variant="primary"
            disabled={reading}
            onClick={() => void pick()}
          >
            <FolderOpen aria-hidden />
            {t('onboard.pick')}
          </Button>
          {suggestion && !path && (
            <Button variant="link" size="sm" onClick={() => choose(suggestion)}>
              {t('onboard.useSuggested', { path: shortPath(suggestion) })}
            </Button>
          )}
        </div>
        <div className="flex max-w-[28rem] flex-col gap-2">
          <p
            id={`${id}-probing`}
            aria-live="polite"
            className="m-0 min-h-5 truncate text-ui text-cr-text-secondary"
          >
            {reading && path
              ? t('onboard.probing', { path: shortPath(path) })
              : ''}
          </p>
          {reading && (
            // The read has no count to show: an indeterminate bar says it
            // is still working on a large folder.
            <Progress
              value={null}
              size="sm"
              aria-labelledby={`${id}-probing`}
            />
          )}
        </div>
        {failureText && (
          <p role="alert" className="m-0 text-ui text-cr-danger">
            {failureText}
          </p>
        )}
        <div className="flex flex-wrap items-center gap-2 border-t border-cr-border pt-4">
          <Button variant="ghost" onClick={onBack}>
            {t('onboard.back')}
          </Button>
        </div>
      </div>
    );

  const shown = probe.systems.slice(0, SHOWN_SYSTEMS);
  const more = probe.systems.length - shown.length;
  return (
    <form className="flex flex-col gap-5" onSubmit={(e) => void create(e)}>
      {/* Still step 2: «Listo» is the last step of both paths. */}
      <StepHeading step={2} title={shortPath(probe.path)} mono />
      <p className="m-0 flex flex-wrap gap-x-6 gap-y-1 text-ui text-cr-text-secondary">
        <span className="tabular-nums">
          {t('start.library.games', { n: n.format(probe.games) })}
        </span>
        <span className="tabular-nums">
          {t('start.library.systems', { n: n.format(probe.systems.length) })}
        </span>
      </p>
      {shown.length > 0 && (
        <ul
          aria-label={t('start.library.shelf')}
          className="m-0 flex list-none flex-wrap gap-1.5 p-0"
        >
          {shown.map((s) => (
            <li
              key={s.id}
              className="rounded-sm border border-cr-border px-2 py-0.5 text-caption text-cr-text"
            >
              {names[s.id] ?? s.id}{' '}
              <span className="tabular-nums text-cr-text-secondary">
                {n.format(s.games)}
              </span>
            </li>
          ))}
          {more > 0 && (
            <li className="px-2 py-0.5 text-caption text-cr-text-secondary">
              {t('start.library.shelfMore', { n: n.format(more) })}
            </li>
          )}
        </ul>
      )}
      <div className="flex max-w-[28rem] flex-col gap-1.5">
        <label
          htmlFor={`${id}-name`}
          className="text-ui font-semibold text-cr-text"
        >
          {t('start.create.name')}
        </label>
        <Input
          id={`${id}-name`}
          value={name}
          maxLength={80}
          onChange={(e) => setName(e.target.value)}
        />
      </div>
      <div className="flex max-w-[64ch] flex-col gap-1.5 text-ui text-cr-text">
        {probe.games === 0 && (
          <p className="m-0">{t('onboard.summary.empty')}</p>
        )}
        {probe.device_profile && (
          <p className="m-0">
            {t('start.create.deviceLayout', { profile: probe.device_profile })}
          </p>
        )}
        <p className="m-0 text-cr-text-secondary">
          {t('onboard.summary.mainNote')}
        </p>
        <p className="m-0 text-cr-text-secondary">
          {t('onboard.summary.touch')}
        </p>
      </div>
      {failureText && (
        <p role="alert" className="m-0 text-ui text-cr-danger">
          {failureText}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-2 border-t border-cr-border pt-4">
        <Button
          type="submit"
          variant="primary"
          loading={busy}
          disabled={!name.trim()}
        >
          {t('start.create.submit')}
        </Button>
        <Button
          type="button"
          variant="ghost"
          onClick={() => {
            setProbe(null);
            setPath(null);
          }}
        >
          {t('onboard.back')}
        </Button>
      </div>
    </form>
  );
}
