import {
  ChartBar,
  ChevronDown,
  ChevronLeft,
  Copy,
  FileText,
  FolderTree,
  ImageOff,
  Import,
  ListChecks,
  Search,
  Settings,
  SlidersHorizontal,
  Unplug,
} from 'lucide-react';
import { useContext, useMemo, type RefObject } from 'react';

import { LanguageSwitch } from '@/components/LanguageSwitch';
import { Badge } from '@/components/ui/badge';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Kbd } from '@/components/ui/kbd';
import { Spinner } from '@/components/ui/spinner';
import { LocaleContext } from '@/i18n/core';
import { useT, type TFunction } from '@/i18n/useT';
import type { LibraryView } from '@/ipc/types';
import { activeFilterCount } from '@/lib/filters';
import { useDedupeStore } from '@/stores/dedupeStore';
import { useFilterStore } from '@/stores/filterStore';
import { isRunning, useJobStore } from '@/stores/jobStore';
import { useLibraryStore } from '@/stores/libraryStore';
import { WHOLE_LIBRARY } from '@/stores/navStore';
import { useViewStore } from '@/stores/viewStore';

import { Tip } from './Tip';
import { ViewOptions } from './ViewOptions';
import { ViewSwitcher } from './ViewSwitcher';
import { looseFilesLocations, viewOffline } from '@/lib/locations';
import { shownPath } from '@/lib/shownPath';
import { cn } from '@/lib/utils';

export function Toolbar({
  view,
  searchRef,
  onSettings,
  onStorage,
  onFill,
  onJobs,
  onReports,
  onOrganizeLoose,
  onDuplicates,
  onImport,
  misplaced,
}: {
  view: LibraryView;
  searchRef: RefObject<HTMLInputElement | null>;
  onSettings(): void;
  /** «Almacenamiento»; only the library has it. */
  onStorage?: (() => void) | undefined;
  onFill(): void;
  onJobs(): void;
  onReports(): void;
  /** Sorts the ROMs lying outside any system folder (spec §4.5), from
   * `root`: a location with loose files (library A.2 D58). */
  onOrganizeLoose(root: string): void;
  /** Opens the duplicates screen for this library (spec §4). */
  onDuplicates(): void;
  /** Imports a folder into this library root (library spec §8.5). */
  onImport?(): void;
  /** Pictures the frontend does not see, once their note is closed. */
  misplaced?: { frontend: string; onOpen(): void } | undefined;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = useMemo(() => new Intl.NumberFormat(locale), [locale]);
  const loose = looseFilesLocations(view);
  const awayCount = view.library
    ? view.locations.filter((l) => l.state !== 'online').length
    : 0;
  const filters = useFilterStore((s) => s.filters);
  const setQuery = useFilterStore((s) => s.setQuery);
  const filtersOpen = useViewStore((s) => s.filtersOpen);
  const toggleFilters = useViewStore((s) => s.toggleFilters);
  const close = useLibraryStore((s) => s.close);
  const job = useJobStore((s) => s.job);
  const offline = viewOffline(view);
  // Offline, the art filter is off (D20): it does not count.
  const active = activeFilterCount(
    offline ? { ...filters, art: 'all' } : filters,
  );
  const dupCount = useDedupeStore(
    (s) => s.counts[view.library ? WHOLE_LIBRARY : view.root] ?? 0,
  );
  const dupLabel =
    dupCount > 0
      ? t('dedupe.entry.count', { count: dupCount })
      : t('dedupe.entry.find');
  const running = isRunning(job);
  // Actions that need the files wait for the drive (D20).
  const needsVolume = offline
    ? t('library.needsVolume', { volume: offline.volume })
    : null;
  const jobsLabel = running
    ? t('toolbar.jobsRunning')
    : job?.state === 'paused'
      ? t('toolbar.jobsPaused')
      : t('toolbar.jobs');

  return (
    <header className={cn('toolbar', view.library && 'toolbar--library')}>
      {/* Closing the library goes back to the start screen: a back
          affordance before the title, so it never wraps onto its own row. */}
      <Tip content={t('library.close')}>
        <Button
          variant="ghost"
          size="icon"
          className="-ml-1.5 text-cr-text-secondary"
          aria-label={t('library.close')}
          onClick={close}
        >
          <ChevronLeft aria-hidden />
        </Button>
      </Tip>
      <div className="toolbar-title">
        <h1 className="toolbar-name truncate" title={shownPath(view.root)}>
          {view.library?.name ?? view.name}
        </h1>
        <span
          className="toolbar-subtitle text-caption text-cr-text-secondary"
          title={view.library ? locationSummary(t, view) : undefined}
        >
          <span className="toolbar-subtitle__count truncate">
            {view.library ? locationCount(t, view) : view.profile.name}
          </span>
          {awayCount > 0 && (
            <span className="away-badge shrink-0">
              <Unplug aria-hidden className="away-badge__icon" />
              <span className="toolbar-away__wide">
                {t('library.awayCount', { away: awayCount })}
              </span>
              {/* Narrow windows: the number alone, the phrase in the title
                  and for screen readers. */}
              <span aria-hidden className="toolbar-away__narrow tabular-nums">
                {awayCount}
              </span>
            </span>
          )}
        </span>
      </div>
      <div className="toolbar-search relative shrink-0">
        <Search
          aria-hidden
          className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-cr-text-secondary"
        />
        <Input
          ref={searchRef}
          type="search"
          name="search"
          className="pl-8 pr-9"
          aria-label={t('toolbar.search')}
          placeholder={t('toolbar.searchShort')}
          value={filters.query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <Kbd
          aria-hidden
          className="toolbar-search-kbd pointer-events-none absolute right-2 top-1/2 -translate-y-1/2"
        >
          /
        </Kbd>
      </div>
      <Button
        variant="outline"
        aria-expanded={filtersOpen}
        aria-controls="filter-panel"
        className="aria-expanded:border-primary aria-expanded:bg-cr-primary-subtle aria-expanded:text-cr-primary-subtle-fg"
        onClick={toggleFilters}
      >
        <SlidersHorizontal aria-hidden />
        <span className="sr-only">
          {active > 0
            ? t('toolbar.filtersActive', { n: active })
            : t('toolbar.filters')}
        </span>
        <span aria-hidden className="toolbar-label">
          {t('toolbar.filters')}
        </span>
        {active > 0 && (
          <Badge variant="primary" aria-hidden>
            {active}
          </Badge>
        )}
      </Button>
      <ViewSwitcher />
      <ViewOptions />
      <span className="toolbar-spacer" />
      {view.library && onImport && (
        <Tip content={needsVolume ?? t('library.import')}>
          <Button
            variant="outline"
            aria-disabled={needsVolume !== null || undefined}
            className="aria-disabled:text-cr-text-disabled"
            onClick={() => !needsVolume && onImport()}
          >
            <Import aria-hidden className="toolbar-icon" />
            <span className="toolbar-label">{t('library.import')}</span>
          </Button>
        </Tip>
      )}
      {misplaced && (
        <Tip
          content={t('library.misplaced.menu', {
            frontend: misplaced.frontend,
          })}
        >
          <Button variant="outline" onClick={misplaced.onOpen}>
            <ImageOff aria-hidden className="toolbar-icon" />
            <span className="toolbar-label">
              {t('library.misplaced.menu', { frontend: misplaced.frontend })}
            </span>
          </Button>
        </Tip>
      )}
      {loose.length === 1 && (
        <Tip content={t('library.organizeLoose')}>
          <Button
            variant="outline"
            onClick={() => onOrganizeLoose(loose[0]!.path)}
          >
            <FolderTree aria-hidden className="toolbar-icon" />
            <span className="toolbar-label">{t('library.organizeLoose')}</span>
          </Button>
        </Tip>
      )}
      {loose.length >= 2 && (
        // One entry per connected location with loose files (A.2 D58).
        <DropdownMenu>
          <Tip content={t('library.organizeLoose')}>
            <DropdownMenuTrigger asChild>
              <Button variant="outline">
                <FolderTree aria-hidden className="toolbar-icon" />
                <span className="toolbar-label">
                  {t('library.organizeLoose')}
                </span>
                <ChevronDown aria-hidden className="toolbar-icon" />
              </Button>
            </DropdownMenuTrigger>
          </Tip>
          <DropdownMenuContent align="end">
            {loose.map((l) => (
              <DropdownMenuItem
                key={l.path}
                onSelect={() => onOrganizeLoose(l.path)}
                className="justify-between gap-6"
              >
                <span>{t('organize.looseIn', { location: l.label })}</span>
                <span className="tabular-nums text-cr-text-secondary">
                  {t('organize.looseInCount', { n: n.format(l.count) })}
                </span>
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
      <Tip content={needsVolume ?? dupLabel}>
        <Button
          variant="outline"
          aria-disabled={needsVolume !== null || undefined}
          className="aria-disabled:text-cr-text-disabled"
          onClick={() => !needsVolume && onDuplicates()}
        >
          <Copy aria-hidden className="toolbar-icon" />
          <span className="toolbar-label tabular-nums">{dupLabel}</span>
        </Button>
      </Tip>
      {needsVolume ? (
        <Tip content={needsVolume}>
          <Button
            variant="primary"
            aria-disabled
            className="bg-cr-surface-sunken text-cr-text-disabled shadow-none hover:bg-cr-surface-sunken"
          >
            {t('toolbar.fill')}
          </Button>
        </Tip>
      ) : (
        <Button variant="primary" onClick={onFill}>
          {t('toolbar.fill')}
        </Button>
      )}
      {/* Secondary actions: text buttons on wide windows; on narrower ones they
          turn into icon buttons (.toolbar-icon) and the label moves to the
          tooltip (.toolbar-label), so the toolbar stays on one row. */}
      <Tip content={jobsLabel}>
        <Button variant="outline" onClick={onJobs}>
          {running ? (
            <Spinner size="sm" decorative />
          ) : (
            <ListChecks aria-hidden className="toolbar-icon" />
          )}
          <span className="toolbar-label">{jobsLabel}</span>
        </Button>
      </Tip>
      <Tip content={t('toolbar.reports')}>
        <Button variant="outline" onClick={onReports}>
          <FileText aria-hidden className="toolbar-icon" />
          <span className="toolbar-label">{t('toolbar.reports')}</span>
        </Button>
      </Tip>
      {onStorage && (
        <Tip content={t('storage.open')}>
          <Button variant="outline" onClick={onStorage}>
            <ChartBar aria-hidden className="toolbar-icon" />
            <span className="toolbar-label">{t('storage.open')}</span>
          </Button>
        </Tip>
      )}
      <Tip content={t('settings.open')}>
        <Button variant="outline" data-settings-opener onClick={onSettings}>
          <Settings aria-hidden className="toolbar-icon" />
          <span className="toolbar-label">{t('settings.open')}</span>
        </Button>
      </Tip>
      <LanguageSwitch
        size="md"
        className="toolbar-lang"
        valueClassName="toolbar-label"
      />
    </header>
  );
}

/** «2 ubicaciones» (or the one location's name). */
function locationCount(t: TFunction, view: LibraryView): string {
  const n = view.locations.length;
  if (n === 1) return view.locations[0]!.label;
  return t('library.locations', { count: n });
}

/** «2 ubicaciones», and how many are not connected (library A.2 §9.1). */
function locationSummary(t: TFunction, view: LibraryView): string {
  const n = view.locations.length;
  const away = view.locations.filter((l) => l.state !== 'online').length;
  if (n === 1) return view.locations[0]!.label;
  return away > 0
    ? t('library.locationsAway', { count: n, away })
    : t('library.locations', { count: n });
}
