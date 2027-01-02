import {
  CircleHelp,
  Ellipsis,
  HardDrive,
  SearchX,
  Star,
  Unplug,
  type LucideIcon,
} from 'lucide-react';
import { useContext, type JSX } from 'react';

import { shortPath } from '@/components/start/home';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { LocationStorage, RootState } from '@/ipc/types';
import { shownPath } from '@/lib/shownPath';
import { counted } from '@/lib/storage';
import { cn } from '@/lib/utils';

import { DiskBar } from './DiskBar';

const ICONS: Record<RootState, LucideIcon> = {
  online: HardDrive,
  offline: Unplug,
  missing: SearchX,
  ambiguous: CircleHelp,
};

export interface LocationActions {
  onVerify(l: LocationStorage): void;
  onMakeMain(l: LocationStorage): void;
  onUpdatePath(l: LocationStorage): void;
  onPick(l: LocationStorage, path: string): void;
  onRemove(l: LocationStorage): void;
}

/** Every location with its disk, the ones that are away too. */
export function LocationList({
  locations,
  ...actions
}: { locations: readonly LocationStorage[] } & LocationActions): JSX.Element {
  return (
    <ul className="storage-locations">
      {locations.map((l) => (
        <LocationRow key={l.root.id} location={l} {...actions} />
      ))}
    </ul>
  );
}

function LocationRow({
  location: l,
  ...actions
}: { location: LocationStorage } & LocationActions): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const { state, main } = l.root;
  const Icon = ICONS[state];
  const online = state === 'online';
  const path = l.root.path ?? l.root.last_path;
  return (
    <li className="storage-location" aria-label={l.label}>
      <Icon
        aria-hidden
        className={cn(
          'storage-location__icon',
          online ? 'text-cr-text-secondary' : 'text-cr-manila-text',
        )}
      />
      <div className="storage-location__head">
        <h3 className="m-0 truncate text-dense font-semibold text-cr-text">
          {l.label}
        </h3>
        {main && (
          <Badge variant="primary">
            <Star aria-hidden className="fill-current" />
            {t('storage.main')}
          </Badge>
        )}
        {(state === 'offline' || state === 'missing') && (
          <Badge variant="tag">{t(`storage.${state}`)}</Badge>
        )}
        {online && !l.writable && (
          <Badge variant="outline">{t('storage.readOnly')}</Badge>
        )}
        <span className="ml-auto whitespace-nowrap text-ui tabular-nums text-cr-text-secondary">
          {counted(t, 'storage.nGames', l.games, locale)}
        </span>
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon-sm"
              className="text-cr-text-secondary"
              aria-label={t('storage.menu', { name: l.label })}
            >
              <Ellipsis aria-hidden />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem
              disabled={!online}
              onSelect={() => actions.onVerify(l)}
            >
              {t('storage.verify')}
            </DropdownMenuItem>
            {!main && (
              <DropdownMenuItem onSelect={() => actions.onMakeMain(l)}>
                {t('storage.makeMain')}
              </DropdownMenuItem>
            )}
            {(state === 'offline' || state === 'missing') && (
              <DropdownMenuItem onSelect={() => actions.onUpdatePath(l)}>
                {t('storage.updatePath')}
              </DropdownMenuItem>
            )}
            <DropdownMenuSeparator />
            <DropdownMenuItem
              variant="destructive"
              onSelect={() => actions.onRemove(l)}
            >
              {t('storage.remove')}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
      <p
        className="m-0 truncate font-mono text-caption text-cr-text-secondary"
        title={shownPath(path)}
      >
        {shortPath(path)}
      </p>
      <DiskBar location={l} />
      {l.unmeasured > 0 && (
        <p className="m-0 text-ui text-cr-text-secondary">
          {counted(t, 'storage.unmeasured', l.unmeasured, locale)}
        </p>
      )}
      {state === 'ambiguous' && (
        <div className="grid justify-items-start gap-1.5 text-ui">
          <span>{t('start.library.ambiguous')}</span>
          {l.root.candidates.map((c) => (
            <Button
              key={c}
              variant="outline"
              size="sm"
              className="max-w-full"
              aria-label={`${t('start.library.pick')}: ${shownPath(c)}`}
              onClick={() => actions.onPick(l, c)}
            >
              <span className="truncate font-mono text-caption">
                {shownPath(c)}
              </span>
            </Button>
          ))}
        </div>
      )}
    </li>
  );
}
