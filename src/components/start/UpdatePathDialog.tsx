import {
  CircleCheck,
  Info,
  TriangleAlert,
  type LucideIcon,
} from 'lucide-react';
import { useContext, useEffect, useRef, useState } from 'react';

import { Tip } from '@/components/library/Tip';
import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import type { PathCheck } from '@/ipc/types';
import { shownPath } from '@/lib/shownPath';
import { cn } from '@/lib/utils';
import { useLibraryStore } from '@/stores/libraryStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

export interface UpdatePathDialogProps {
  location: { id: string; label: string; path: string };
  /** The folder the user picked (or the one «Añadir ubicación…» found to
   * be this location's). */
  initialPath?: string;
  open: boolean;
  onOpenChange(open: boolean): void;
}

/** One line of what Coverly checked: an icon and the sentence. */
function Fact({
  icon: Icon,
  tone,
  children,
}: {
  icon: LucideIcon;
  tone: 'ok' | 'warn' | 'info';
  children: string;
}) {
  return (
    <li className="flex items-start gap-2">
      <Icon
        aria-hidden
        className={cn(
          'mt-0.5 size-4 shrink-0',
          tone === 'ok' && 'text-cr-success',
          tone === 'warn' && 'text-cr-warning',
          tone === 'info' && 'text-cr-text-secondary',
        )}
      />
      <span className="min-w-0 tabular-nums">{children}</span>
    </li>
  );
}

/**
 * «Actualizar ruta» (library A.2 D48/D49, §24.2): before a location is
 * pointed at a new folder, Coverly says what it checked there (a sample
 * of the last read's files, the drive) and the update waits for the
 * user. Below the threshold the update is not offered. A confirmation,
 * so an AlertDialog; nothing is written until «Actualizar ruta».
 */
export function UpdatePathDialog({
  location,
  initialPath,
  open,
  onOpenChange,
}: UpdatePathDialogProps) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = new Intl.NumberFormat(locale);
  // Mounted per open (its callers render it while they have a folder).
  const [path, setPath] = useState(initialPath ?? '');
  /** The last answer, for the folder it is about. */
  const [result, setResult] = useState<{
    path: string;
    check: PathCheck | null;
    error: BackendError | null;
  } | null>(null);
  const [saveError, setSaveError] = useState<BackendError | null>(null);
  const [saving, setSaving] = useState(false);
  const titleRef = useRef<HTMLHeadingElement | null>(null);

  useEffect(() => {
    if (!open || !path) return;
    let live = true;
    useMyLibraryStore
      .getState()
      .checkPath(location.id, path)
      .then(
        (check) => {
          if (live) setResult({ path, check, error: null });
        },
        (e: unknown) => {
          if (live) setResult({ path, check: null, error: toBackendError(e) });
        },
      );
    return () => {
      live = false;
    };
  }, [open, path, location.id]);

  const current = result?.path === path ? result : null;
  const checking = Boolean(path) && current === null;
  const check = current?.check ?? null;
  const error = saveError ?? current?.error ?? null;

  async function pickAgain() {
    try {
      const next = await (await getBackend()).pickFolder();
      if (next) {
        setSaveError(null);
        setPath(next);
      }
    } catch {
      // A picker that fails leaves the folder as it was.
    }
  }

  async function confirm() {
    if (!check?.accepted) return;
    setSaving(true);
    const ok = await useMyLibraryStore
      .getState()
      .updatePath(location.id, check.new_path);
    setSaving(false);
    if (!ok) {
      setSaveError(useMyLibraryStore.getState().error);
      return;
    }
    onOpenChange(false);
    // The open library reads the location again at its new folder.
    const view = useLibraryStore.getState().view;
    if (view?.library && view.locations.some((l) => l.id === location.id))
      await useLibraryStore.getState().refreshLocation(location.id);
  }

  const sample = (c: PathCheck) =>
    c.sampled === 0
      ? { tone: 'info' as const, icon: Info, text: t('updatePath.sampleNone') }
      : c.accepted
        ? {
            tone: 'ok' as const,
            icon: CircleCheck,
            text: t('updatePath.sampleOk', {
              found: n.format(c.found),
              sampled: n.format(c.sampled),
            }),
          }
        : {
            tone: 'warn' as const,
            icon: TriangleAlert,
            text: t('updatePath.sampleLow', {
              found: n.format(c.found),
              sampled: n.format(c.sampled),
            }),
          };
  const lines = check ? [sample(check)] : [];
  const volume = check?.volume_label ?? null;
  // The drive's identity is always shown; a drive with no name says so.
  if (check)
    lines.push(
      check.same_volume
        ? {
            tone: 'ok',
            icon: CircleCheck,
            text: volume
              ? t('updatePath.sameVolume', { label: volume })
              : t('updatePath.sameVolumeUnnamed'),
          }
        : {
            tone: 'info',
            icon: Info,
            text: volume
              ? t('updatePath.otherVolume', { label: volume })
              : t('updatePath.otherVolumeUnnamed'),
          },
    );
  const blocked = !check?.accepted || checking || saving;
  const reason =
    check && !check.accepted
      ? t('updatePath.sampleLow', {
          found: n.format(check.found),
          sampled: n.format(check.sampled),
        })
      : null;

  return (
    <AlertDialog open={open} onOpenChange={onOpenChange}>
      <AlertDialogContent
        size="md"
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          titleRef.current?.focus();
        }}
      >
        <AlertDialogHeader>
          <AlertDialogTitle
            ref={titleRef}
            tabIndex={-1}
            className="outline-none"
          >
            {t('updatePath.title', { label: location.label })}
          </AlertDialogTitle>
          {/* The description is the two paths only; the button to pick
              another folder sits beside it, outside. */}
          <div className="flex items-end gap-3 pt-1">
            <AlertDialogDescription asChild>
              <dl className="m-0 grid min-w-0 flex-1 grid-cols-[auto_minmax(0,1fr)] items-center gap-x-3 gap-y-1.5">
                <dt className="text-ui text-cr-text-secondary">
                  {t('updatePath.before')}
                </dt>
                <dd
                  className="m-0 truncate font-mono text-caption text-cr-text"
                  title={shownPath(location.path)}
                >
                  {shownPath(location.path)}
                </dd>
                <dt className="text-ui text-cr-text-secondary">
                  {t('updatePath.after')}
                </dt>
                <dd
                  className="m-0 truncate font-mono text-caption text-cr-text"
                  title={shownPath(path)}
                >
                  {shownPath(path) || '—'}
                </dd>
              </dl>
            </AlertDialogDescription>
            <Button
              variant="ghost"
              size="sm"
              className="shrink-0"
              disabled={saving}
              onClick={() => void pickAgain()}
            >
              {t('updatePath.pickAgain')}
            </Button>
          </div>
        </AlertDialogHeader>

        <section
          aria-labelledby="update-path-checked"
          aria-busy={checking || undefined}
          className="flex flex-col gap-2 border-t border-cr-border pt-3"
        >
          <h3
            id="update-path-checked"
            className="m-0 text-ui font-semibold text-cr-text"
          >
            {t('updatePath.checked')}
          </h3>
          <div aria-live="polite" className="text-ui text-cr-text">
            {checking ? (
              <p className="m-0 text-cr-text-secondary">
                {t('updatePath.checking')}
              </p>
            ) : error ? (
              <p className="m-0 flex items-start gap-2 text-cr-text">
                <TriangleAlert
                  aria-hidden
                  className="mt-0.5 size-4 shrink-0 text-cr-warning"
                />
                <span>
                  {error.code === 'root-invalid' && error.detail
                    ? t(`start.create.rootInvalid.${error.detail}`)
                    : t(errorKey(error.code), { detail: error.detail ?? '' })}
                </span>
              </p>
            ) : (
              <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
                {lines.map((l) => (
                  <Fact key={l.text} icon={l.icon} tone={l.tone}>
                    {l.text}
                  </Fact>
                ))}
              </ul>
            )}
          </div>
        </section>

        <p className="m-0 text-caption text-cr-text-secondary">
          {t('updatePath.noUndo')}
        </p>

        <AlertDialogFooter>
          <AlertDialogCancel>{t('updatePath.cancel')}</AlertDialogCancel>
          {reason ? (
            // Focusable with its reason (like the library toolbar, D20).
            <Tip content={reason}>
              <Button
                variant="primary"
                aria-disabled
                className="aria-disabled:opacity-60"
              >
                {t('updatePath.confirm')}
              </Button>
            </Tip>
          ) : (
            <Button
              variant="primary"
              disabled={blocked}
              onClick={() => void confirm()}
            >
              {t('updatePath.confirm')}
            </Button>
          )}
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
