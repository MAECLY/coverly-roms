import { Import } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

import { SystemIcon } from '@/components/system/SystemIcon';
import { Button } from '@/components/ui/button';
import { EmptyState } from '@/components/ui/empty-state';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { cn } from '@/lib/utils';

export interface EmptySystemProps {
  /** The system shown; none for a library with no games yet. */
  system?: { name: string; system_id: string | null } | undefined;
  /** «Importar…»: a folder the user picks. */
  onImport(): void;
  /** Files dropped from the OS, recorded by Rust under `token`. */
  onDrop(token: number): void;
  /** Drops are taken only while nothing else (a panel) takes them. */
  enabled?: boolean;
  /** Why no location can receive files now (every drive away): drops
   * are not taken and the reason is shown instead. */
  blocked?: string | undefined;
}

/** Whether a modal surface is open: it owns the drop then. */
function modalOpen(): boolean {
  return (
    document.querySelector('[role="dialog"],[role="alertdialog"]') !== null
  );
}

/**
 * A system (or the whole library) with no games yet (library A.2 D52,
 * §9.5, §24.4): what goes here, «Importar…», and the whole area as a
 * drop target while files are dragged over the window. A drop imports
 * them by copy; the originals stay where they are.
 */
export function EmptySystem({
  system,
  onImport,
  onDrop,
  enabled = true,
  blocked,
}: EmptySystemProps) {
  const t = useT();
  const [over, setOver] = useState(false);
  const takes = enabled && !blocked;
  const latest = useRef({ onDrop, enabled: takes });
  useEffect(() => {
    latest.current = { onDrop, enabled: takes };
  });

  // OS drags reach the webview through Rust (the extras drop events).
  useEffect(() => {
    let alive = true;
    const offs: (() => void)[] = [];
    void getBackend()
      .then(async (b) => {
        const offOver = await b.onExtrasDragOver((point) => {
          setOver(point !== null && latest.current.enabled && !modalOpen());
        });
        const offDrop = await b.onExtrasDrop((e) => {
          setOver(false);
          if (!latest.current.enabled || modalOpen()) return;
          latest.current.onDrop(e.token);
        });
        if (alive) offs.push(offOver, offDrop);
        else {
          offOver();
          offDrop();
        }
      })
      // A backend that cannot report OS drags only offers «Importar…».
      .catch(() => undefined);
    return () => {
      alive = false;
      offs.forEach((off) => off());
    };
  }, []);

  return (
    <div
      data-testid="empty-system"
      data-over={over || undefined}
      className="flex h-full items-center justify-center p-6"
    >
      <EmptyState
        className={cn(
          'w-full max-w-xl rounded-lg border border-dashed border-transparent',
          over && 'border-primary bg-cr-primary-subtle',
        )}
        illustration={
          system ? (
            <SystemIcon systemId={system.system_id} size={56} />
          ) : undefined
        }
        title={
          system
            ? t('library.emptySystem.title', { system: system.name })
            : t('library.emptySystem.libraryTitle')
        }
        description={
          <>
            {t('library.emptySystem.body')}
            <span aria-live="polite" className="sr-only">
              {over ? t('library.emptySystem.drop') : ''}
            </span>
          </>
        }
        actions={
          blocked ? (
            <p role="status" className="m-0 max-w-[48ch] text-ui text-cr-text">
              {blocked}
            </p>
          ) : over ? (
            <p className="m-0 text-ui font-semibold text-cr-primary-subtle-fg">
              {t('library.emptySystem.drop')}
            </p>
          ) : (
            <Button variant="outline" onClick={onImport}>
              <Import aria-hidden />
              {t('library.emptySystem.import')}
            </Button>
          )
        }
      />
    </div>
  );
}
