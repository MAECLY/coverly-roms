import { Folder, FolderOpen, X } from 'lucide-react';
import { useContext, useMemo, type ReactNode } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { SimpleTooltip } from '@/components/ui/tooltip';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { shownPath } from '@/lib/shownPath';
import { useLibraryStore } from '@/stores/libraryStore';

import { shortPath } from './home';

export interface OtherFoldersProps {
  onPick(): void;
  opening: boolean;
  /** The probe offer or the open error, under the button. */
  children?: ReactNode;
}

/**
 * «Otras carpetas» on Inicio (library spec §8.2): any folder or card
 * opened on its own, as before the library, with the recent ones.
 */
export function OtherFolders({ onPick, opening, children }: OtherFoldersProps) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = useMemo(() => new Intl.NumberFormat(locale), [locale]);
  const recents = useLibraryStore((s) => s.recents);
  const open = useLibraryStore((s) => s.open);
  const forget = useLibraryStore((s) => s.forget);

  return (
    <section aria-labelledby="other-heading" className="flex flex-col gap-3">
      <h2
        id="other-heading"
        className="m-0 text-dense font-semibold text-cr-text"
      >
        {t('start.other.heading')}
      </h2>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <Button variant="outline" loading={opening} onClick={onPick}>
          {!opening && <FolderOpen aria-hidden />}
          {t('start.openFolder')}
        </Button>
        <span className="text-ui text-cr-text-secondary">
          {t('start.dropHint')}
        </span>
      </div>
      {children}
      <section aria-labelledby="recent-heading" className="flex flex-col gap-1">
        <h3
          id="recent-heading"
          className="m-0 text-ui font-semibold text-cr-text-secondary"
        >
          {t('start.recent')}
        </h3>
        {recents.length === 0 ? (
          <p className="m-0 text-ui text-cr-text-secondary">
            {t('start.noRecent')}
          </p>
        ) : (
          <ul className="m-0 flex list-none flex-col p-0">
            {recents.map((r) => (
              <li
                key={r.path}
                className="flex items-center gap-1 border-b border-cr-border py-1"
              >
                <Button
                  variant="ghost"
                  className="group grid h-auto min-w-0 flex-1 grid-cols-[auto_minmax(0,1fr)_auto] items-center justify-stretch gap-x-3 whitespace-normal px-2 py-1.5 text-left font-normal"
                  disabled={!r.available || opening}
                  onClick={() => void open(r.path)}
                >
                  <Folder
                    aria-hidden
                    className="size-4 text-cr-text-secondary group-disabled:text-cr-text-disabled"
                  />
                  <span className="flex min-w-0 items-baseline gap-3">
                    <span
                      className="truncate text-ui font-semibold text-cr-text group-disabled:text-cr-text-disabled"
                      title={r.name}
                    >
                      {r.name}
                    </span>
                    <span
                      className="min-w-0 truncate font-mono text-caption text-cr-text-secondary"
                      title={shownPath(r.path)}
                    >
                      {shortPath(r.path)}
                    </span>
                  </span>
                  {r.available ? (
                    <span className="whitespace-nowrap text-ui tabular-nums text-cr-text-secondary">
                      {t('start.roms', { n: n.format(r.roms) })}
                    </span>
                  ) : (
                    <Badge variant="outline">{t('start.notConnected')}</Badge>
                  )}
                </Button>
                <SimpleTooltip content={t('start.forget', { name: r.name })}>
                  <Button
                    variant="ghost"
                    size="icon"
                    className="text-cr-text-secondary"
                    aria-label={t('start.forget', { name: r.name })}
                    onClick={() => void forget(r.path)}
                  >
                    <X aria-hidden />
                  </Button>
                </SimpleTooltip>
              </li>
            ))}
          </ul>
        )}
      </section>
    </section>
  );
}
