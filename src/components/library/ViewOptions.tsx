import {
  ArrowDown,
  ArrowDownWideNarrow,
  ArrowUp,
  Settings2,
} from 'lucide-react';
import { useId, type ReactNode } from 'react';

import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Label } from '@/components/ui/label';
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from '@/components/ui/popover';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { NativeSelect } from '@/components/ui/select';
import { Slider } from '@/components/ui/slider';
import { Switch } from '@/components/ui/switch';
import { Toggle } from '@/components/ui/toggle';
import { useT } from '@/i18n/useT';
import type { LegacyMedia as Media } from '@/ipc/types';
import { cn } from '@/lib/utils';
import { COLUMN_DEFS, moveColumn, toggleColumn } from '@/lib/detailsColumns';
import type { SortKey } from '@/lib/sort';
import {
  COVER_SIZE_IDS,
  DENSITY_IDS,
  DETAILS_COLUMN_IDS,
  GROUP_BY_IDS,
  INSPECTOR_VIEWS,
  THUMB_IDS,
  type Density,
  type ThumbShape,
  type GroupBy,
  type ViewId,
} from '@/lib/viewPrefs';
import { COLLECTION_GROUP_VIEWS } from '@/lib/collectionName';
import { multiLocation } from '@/lib/locations';
import { useCollectionsStore } from '@/stores/collectionsStore';
import { collectionSortKeys } from '@/stores/useCollectionSort';
import { useLibraryStore } from '@/stores/libraryStore';
import { useViewStore } from '@/stores/viewStore';

import { Tip } from './Tip';

const SIZED: readonly ViewId[] = ['covers', 'shelves', 'showcase'];
const ART_CHOICE: readonly ViewId[] = ['covers', 'shelves', 'showcase'];
const SORT_KEYS: readonly SortKey[] = [
  'library',
  'name',
  'system',
  'size',
  'mtime',
];
const SORT_LABEL: Record<SortKey, string> = {
  library: 'layouts.sortLibrary',
  name: 'columns.name',
  system: 'columns.system',
  size: 'columns.size',
  mtime: 'columns.modified',
  version: 'layouts.column.version',
  content: 'layouts.column.content',
  added: 'collections.sort.added',
  year: 'collections.sort.year',
  manual: 'collections.sort.manual',
  lastPlayed: 'layouts.sort.lastPlayed',
  rating: 'layouts.sort.rating',
  status: 'layouts.sort.status',
};
/** Library mode adds «Añadido» and «Año» (tanda 3.3), «Última partida»,
 * «Valoración» and «Estado» (tanda C). */
const LIBRARY_SORT_KEYS: readonly SortKey[] = [
  ...SORT_KEYS,
  'added',
  'year',
  'lastPlayed',
  'rating',
  'status',
];
const ART_CHOICES: readonly { media: Media; key: string }[] = [
  { media: 'cover', key: 'layouts.artCover' },
  { media: 'title', key: 'layouts.artTitle' },
  { media: 'screenshot', key: 'layouts.artScreenshot' },
];
const DENSITY_LABEL: Record<Density, string> = {
  comfortable: 'layouts.densityComfortable',
  compact: 'layouts.densityCompact',
};

/** What a view offers (spec §B.6): only the controls that apply to it. */
function controlsFor(view: ViewId) {
  return {
    size: SIZED.includes(view),
    density: view === 'details',
    art: ART_CHOICE.includes(view),
    // The Vitrina's shelves group and sort themselves (tanda 3.3 K14).
    groupBy: view !== 'columns' && view !== 'showcase',
    sort: view !== 'details' && view !== 'showcase',
    columns: view === 'details',
    inspector: INSPECTOR_VIEWS.includes(view),
  };
}

/** One labelled block of the popover; the label names the control. */
function Section({
  label,
  labelId,
  aside,
  children,
}: {
  label: string;
  labelId: string;
  aside?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="view-options__section">
      <div className="flex items-baseline justify-between gap-2">
        <span id={labelId} className="text-caption text-cr-text-secondary">
          {label}
        </span>
        {aside}
      </div>
      {children}
    </section>
  );
}

/**
 * The View options popover next to the view switcher (spec §B.6). It shows
 * only what applies to the current view: size and art in Covers and
 * Shelves, density and columns in Details, group and sort where they mean
 * something, and the docked inspector where the view has no preview pane.
 */
export function ViewOptions() {
  const t = useT();
  const prefs = useViewStore((s) => s.prefs);
  const sort = useViewStore((s) => s.sort);
  const setPrefs = useViewStore((s) => s.setPrefs);
  const setSort = useViewStore((s) => s.setSort);
  const id = useId().replace(/:/g, '');
  const ids = {
    size: `${id}-size`,
    density: `${id}-density`,
    thumb: `${id}-thumb`,
    art: `${id}-art`,
    group: `${id}-group`,
    sort: `${id}-sort`,
    columns: `${id}-columns`,
    inspector: `${id}-inspector`,
  };
  const show = controlsFor(prefs.view);
  const shelves = prefs.view === 'shelves';
  // Shelves are always grouped: no grouping reads as System (spec §B.5).
  // «Ubicación» only with two or more locations (library A.2 D47).
  const multi = useLibraryStore((s) => multiLocation(s.view));
  // Collections live in a library (tanda 3.3): group by collection,
  // the added/year sorts and «Mostrar ocultos» only there.
  const library = useLibraryStore((s) => Boolean(s.view?.library));
  const showHidden = useCollectionsStore((s) => s.showHidden);
  const setShowHidden = useCollectionsStore((s) => s.setShowHidden);
  // An open collection sorts by its own keys («Manual» if manual).
  const scope = useViewStore((s) => s.scope);
  const openCollection = useCollectionsStore((s) =>
    scope.kind === 'collection'
      ? s.collections.find((c) => c.id === scope.id)
      : undefined,
  );
  const sortKeys = openCollection
    ? collectionSortKeys(openCollection)
    : library
      ? LIBRARY_SORT_KEYS
      : SORT_KEYS;
  const groupChoices = GROUP_BY_IDS.filter(
    (g) =>
      !(shelves && g === 'none') &&
      (multi || g !== 'location') &&
      ((library && COLLECTION_GROUP_VIEWS.has(prefs.view)) ||
        (g !== 'collection' && g !== 'tag')) &&
      (library || g !== 'status'),
  );
  const groupValue: GroupBy =
    shelves && prefs.groupBy === 'none'
      ? 'system'
      : (prefs.groupBy === 'location' && !multi) ||
          ((prefs.groupBy === 'collection' || prefs.groupBy === 'tag') &&
            (!library || !COLLECTION_GROUP_VIEWS.has(prefs.view))) ||
          (prefs.groupBy === 'status' && !library)
        ? shelves
          ? 'system'
          : 'none'
        : prefs.groupBy;
  const sizeIndex = COVER_SIZE_IDS.indexOf(prefs.coverSize);
  const shown = new Set(prefs.columns.map((c) => c.id));
  const rows = [
    ...prefs.columns.map((c, at) => ({ col: c.id, at })),
    ...DETAILS_COLUMN_IDS.filter((c) => !shown.has(c)).map((col) => ({
      col,
      at: -1,
    })),
  ];
  const lastAt = prefs.columns.length - 1;
  const missingFirst = prefs.groupBy === 'art';

  return (
    <Popover>
      <Tip content={t('layouts.options')}>
        <PopoverTrigger asChild>
          <Button
            variant="ghost"
            size="icon"
            className="text-cr-text-secondary"
            aria-label={t('layouts.options')}
          >
            <Settings2 aria-hidden />
          </Button>
        </PopoverTrigger>
      </Tip>
      <PopoverContent
        align="end"
        aria-label={t('layouts.options')}
        className="view-options w-[17rem] p-0"
      >
        {show.size && (
          <Section
            label={t('layouts.size')}
            labelId={ids.size}
            aside={
              <span aria-hidden className="text-caption text-cr-text">
                {t(`layouts.sizeStops.${prefs.coverSize}`)}
              </span>
            }
          >
            <Slider
              min={0}
              max={COVER_SIZE_IDS.length - 1}
              step={1}
              value={[sizeIndex]}
              thumbLabel={t('layouts.size')}
              thumbValueText={t(`layouts.sizeStops.${prefs.coverSize}`)}
              className="py-1.5"
              onValueChange={([i]) => {
                const next = COVER_SIZE_IDS[i ?? sizeIndex];
                if (next) setPrefs({ coverSize: next });
              }}
            />
          </Section>
        )}

        {show.density && (
          <Section label={t('layouts.density')} labelId={ids.density}>
            <RadioGroup
              aria-labelledby={ids.density}
              orientation="horizontal"
              value={prefs.density}
              onValueChange={(v) => setPrefs({ density: v as Density })}
            >
              {DENSITY_IDS.map((d) => (
                <div key={d} className="flex items-center gap-2">
                  <RadioGroupItem id={`${ids.density}-${d}`} value={d} />
                  <Label
                    htmlFor={`${ids.density}-${d}`}
                    className="font-normal"
                  >
                    {t(DENSITY_LABEL[d])}
                  </Label>
                </div>
              ))}
            </RadioGroup>
          </Section>
        )}

        {show.density && (
          <Section label={t('layouts.column.thumb')} labelId={ids.thumb}>
            <RadioGroup
              aria-labelledby={ids.thumb}
              orientation="horizontal"
              value={prefs.thumb}
              onValueChange={(v) => setPrefs({ thumb: v as ThumbShape })}
            >
              {THUMB_IDS.map((d) => (
                <div key={d} className="flex items-center gap-2">
                  <RadioGroupItem id={`${ids.thumb}-${d}`} value={d} />
                  <Label htmlFor={`${ids.thumb}-${d}`} className="font-normal">
                    {t(`views.thumb.${d}`)}
                  </Label>
                </div>
              ))}
            </RadioGroup>
          </Section>
        )}

        {show.art && (
          <Section label={t('layouts.art')} labelId={ids.art}>
            <RadioGroup
              aria-labelledby={ids.art}
              value={prefs.art}
              onValueChange={(v) => setPrefs({ art: v as Media })}
            >
              {ART_CHOICES.map(({ media, key }) => (
                <div key={media} className="flex items-center gap-2">
                  <RadioGroupItem id={`${ids.art}-${media}`} value={media} />
                  <Label
                    htmlFor={`${ids.art}-${media}`}
                    className="font-normal"
                  >
                    {t(key)}
                  </Label>
                </div>
              ))}
            </RadioGroup>
          </Section>
        )}

        {show.groupBy && (
          <Section label={t('layouts.groupBy')} labelId={ids.group}>
            <NativeSelect
              size="sm"
              aria-labelledby={ids.group}
              value={groupValue}
              onChange={(e) => setPrefs({ groupBy: e.target.value as GroupBy })}
            >
              {groupChoices.map((g) => (
                <option key={g} value={g}>
                  {t(`layouts.group.${g}`)}
                </option>
              ))}
            </NativeSelect>
            {shelves && (
              <Button
                variant="ghost"
                size="sm"
                className="justify-self-start"
                aria-pressed={missingFirst}
                onClick={() =>
                  setPrefs({ groupBy: missingFirst ? 'system' : 'art' })
                }
              >
                <ArrowDownWideNarrow aria-hidden />
                {t('layouts.missingArtFirst')}
              </Button>
            )}
          </Section>
        )}

        {show.sort && (
          <Section label={t('layouts.sortBy')} labelId={ids.sort}>
            <div className="flex items-center gap-1.5">
              <NativeSelect
                size="sm"
                aria-labelledby={ids.sort}
                value={sort.key}
                onChange={(e) =>
                  setSort({ key: e.target.value as SortKey, dir: sort.dir })
                }
              >
                {(sortKeys.includes(sort.key)
                  ? sortKeys
                  : [...sortKeys, sort.key]
                ).map((k) => (
                  <option key={k} value={k}>
                    {t(SORT_LABEL[k])}
                  </option>
                ))}
              </NativeSelect>
              <Toggle
                variant="outline"
                size="sm"
                aria-label={t('layouts.sortDescending')}
                pressed={sort.dir === 'desc'}
                onPressedChange={(on) =>
                  setSort({ key: sort.key, dir: on ? 'desc' : 'asc' })
                }
              >
                {sort.dir === 'desc' ? (
                  <ArrowDown aria-hidden />
                ) : (
                  <ArrowUp aria-hidden />
                )}
              </Toggle>
            </div>
          </Section>
        )}

        {show.columns && (
          <Section label={t('layouts.columnsPicker')} labelId={ids.columns}>
            <div role="group" aria-labelledby={ids.columns}>
              {/* One keyed list for shown and hidden columns, so a row moves
                  rather than remounts when toggled and keeps the focus. */}
              <ul className="view-options__columns">
                {rows.map(({ col, at }) => {
                  const name = t(COLUMN_DEFS[col].labelKey);
                  const cid = `${ids.columns}-${col}`;
                  const shownRow = at >= 0;
                  const move = (delta: -1 | 1) => {
                    const edge = delta < 0 ? at === 0 : at === lastAt;
                    if (edge) return;
                    setPrefs({
                      columns: moveColumn(prefs.columns, col, delta),
                    });
                  };
                  return (
                    <li key={col} className="view-options__column">
                      <Checkbox
                        id={cid}
                        checked={shownRow}
                        disabled={col === 'name'}
                        onCheckedChange={() =>
                          setPrefs({
                            columns: toggleColumn(prefs.columns, col),
                          })
                        }
                      />
                      <Label
                        htmlFor={cid}
                        className={cn(
                          'flex-1 truncate font-normal',
                          !shownRow && 'text-cr-text-secondary',
                        )}
                      >
                        {name}
                      </Label>
                      {shownRow && (
                        <>
                          {/* aria-disabled, not disabled: the button keeps
                              the focus when its column reaches the end. */}
                          <Button
                            variant="ghost"
                            size="icon-sm"
                            className="aria-disabled:text-cr-text-disabled"
                            aria-label={t('layouts.columnMoveUp', {
                              column: name,
                            })}
                            aria-disabled={at === 0 || undefined}
                            onClick={() => move(-1)}
                          >
                            <ArrowUp aria-hidden />
                          </Button>
                          <Button
                            variant="ghost"
                            size="icon-sm"
                            className="aria-disabled:text-cr-text-disabled"
                            aria-label={t('layouts.columnMoveDown', {
                              column: name,
                            })}
                            aria-disabled={at === lastAt || undefined}
                            onClick={() => move(1)}
                          >
                            <ArrowDown aria-hidden />
                          </Button>
                        </>
                      )}
                    </li>
                  );
                })}
              </ul>
            </div>
          </Section>
        )}

        {library && (
          <div className="view-options__section flex items-center justify-between gap-3">
            <Label htmlFor={`${id}-hidden`} className="font-normal">
              {t('collections.showHidden')}
            </Label>
            <Switch
              id={`${id}-hidden`}
              checked={showHidden}
              onCheckedChange={setShowHidden}
            />
          </div>
        )}

        {show.inspector && (
          <div className="view-options__section flex items-center justify-between gap-3">
            <Label htmlFor={ids.inspector} className="font-normal">
              {t('layouts.inspector')}
            </Label>
            <Switch
              id={ids.inspector}
              checked={prefs.inspector}
              onCheckedChange={(on) => setPrefs({ inspector: on })}
            />
          </div>
        )}
      </PopoverContent>
    </Popover>
  );
}
