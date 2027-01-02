import {
  CircleHelp,
  HardDrive,
  SearchX,
  Star,
  Unplug,
  X,
  type LucideIcon,
} from 'lucide-react';
import { useContext, useMemo } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { SimpleTooltip } from '@/components/ui/tooltip';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { LibraryRoot, RootState } from '@/ipc/types';
import { shownPath } from '@/lib/shownPath';
import { cn } from '@/lib/utils';

import { folderName, shortPath } from './home';

export interface RootListProps {
  roots: readonly LibraryRoot[];
  /** «Actualizar ruta…» of a location not connected or not found. */
  onUpdatePath(root: LibraryRoot): void;
  onPick(root: LibraryRoot, path: string): void;
  onRemove(root: LibraryRoot): void;
  /** A change is running: buttons wait. */
  busy?: boolean;
}

const ICONS: Record<RootState, LucideIcon> = {
  online: HardDrive,
  offline: Unplug,
  missing: SearchX,
  ambiguous: CircleHelp,
};

/**
 * The library's folders with where each one is now (library spec §5.4,
 * §8.2): connected, not connected (its snapshot still shows), not found
 * (locate it) or on two identical drives (pick one). A folder with no
 * games can leave the library.
 */
export function RootList({
  roots,
  onUpdatePath,
  onPick,
  onRemove,
  busy = false,
}: RootListProps) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = useMemo(() => new Intl.NumberFormat(locale), [locale]);

  return (
    <ul className="m-0 flex list-none flex-col p-0">
      {roots.map((root) => {
        const Icon = ICONS[root.state];
        const name = root.label ?? folderName(root.path);
        const away = root.state === 'offline' || root.state === 'missing';
        const removable = root.games === 0 && !root.main;
        return (
          <li
            key={root.id}
            className="grid grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-3 gap-y-1 border-t border-cr-border py-2.5 first:border-t-0"
          >
            <Icon
              aria-hidden
              className={cn(
                'row-span-2 size-4 self-start mt-0.5',
                away ? 'text-cr-manila-text' : 'text-cr-text-secondary',
              )}
            />
            <div className="flex min-w-0 flex-wrap items-baseline gap-x-3 gap-y-0.5">
              <span className="truncate text-ui font-semibold text-cr-text">
                {name}
              </span>
              <span
                className="min-w-0 truncate font-mono text-caption text-cr-text-secondary"
                title={shownPath(root.path)}
              >
                {shortPath(root.path)}
              </span>
            </div>
            <div className="col-start-3 row-span-2 row-start-1 flex items-center gap-2 self-start">
              <span className="whitespace-nowrap text-ui tabular-nums text-cr-text-secondary">
                {t('start.library.games', { n: n.format(root.games) })}
              </span>
              {removable && (
                <SimpleTooltip content={t('start.library.remove')}>
                  <Button
                    variant="ghost"
                    size="icon"
                    className="size-7 text-cr-text-secondary"
                    aria-label={`${t('start.library.remove')}: ${name}`}
                    disabled={busy}
                    onClick={() => onRemove(root)}
                  >
                    <X aria-hidden />
                  </Button>
                </SimpleTooltip>
              )}
            </div>
            <div className="col-start-2 flex min-w-0 flex-wrap items-center gap-2">
              {root.main && (
                <Badge variant="primary">
                  <Star aria-hidden className="fill-current" />
                  {t('start.library.main')}
                </Badge>
              )}
              {root.state === 'offline' && (
                <Badge variant="tag">
                  <Unplug aria-hidden />
                  {t('start.library.offline')}
                </Badge>
              )}
              {root.state === 'missing' && (
                <Badge variant="tag">
                  <SearchX aria-hidden />
                  {t('start.library.missing')}
                </Badge>
              )}
              {away && (
                // A moved drive or a renamed folder (A.2 D49): pick its
                // new folder, Coverly checks it before anything changes.
                <Button
                  variant="link"
                  size="sm"
                  disabled={busy}
                  aria-label={`${t('library.updatePath')} ${name}`}
                  onClick={() => onUpdatePath(root)}
                >
                  {t('library.updatePath')}
                </Button>
              )}
              {root.state === 'ambiguous' && (
                <div className="flex min-w-0 flex-col gap-1">
                  <span className="text-caption text-cr-text-secondary">
                    {t('start.library.ambiguous')}
                  </span>
                  <ul className="m-0 flex list-none flex-col gap-1 p-0">
                    {(root.candidates ?? []).map((path) => (
                      <li
                        key={path}
                        className="flex min-w-0 items-center gap-2"
                      >
                        <span
                          className="min-w-0 truncate font-mono text-caption text-cr-text"
                          title={shownPath(path)}
                        >
                          {shownPath(path)}
                        </span>
                        <Button
                          variant="outline"
                          size="sm"
                          disabled={busy}
                          aria-label={`${t('start.library.pick')}: ${shownPath(path)}`}
                          onClick={() => onPick(root, path)}
                        >
                          {t('start.library.pick')}
                        </Button>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          </li>
        );
      })}
    </ul>
  );
}
