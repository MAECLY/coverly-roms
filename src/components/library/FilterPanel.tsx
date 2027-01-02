import { useContext, useId, useMemo, useState, type ReactNode } from 'react';

import { DeviceIcon } from '@/components/devices/DeviceIcon';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Field, FieldControl, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { SystemIcon } from '@/components/system/SystemIcon';
import { LocaleContext } from '@/i18n/core';

import { useT } from '@/i18n/useT';
import {
  RULE_ACHIEVEMENT_VALUES,
  RULE_INTEGRITY_VALUES,
} from '@/ipc/collectionTypes';
import { REGIONS, type LibraryView, type Media } from '@/ipc/types';
import {
  ART_FILTERS,
  artFilterMedia,
  dayEnd,
  dayStart,
  toDateInput,
  type ArtFilter,
  type DeviceFacets,
  type Facets,
} from '@/lib/filters';
import { filtersToRule } from '@/lib/collectionRule';
import { PLAY_STATUSES, VARIANTS } from '@/ipc/playerTypes';
import { useCollectionsUiStore } from '@/stores/collectionsUiStore';
import { useTagsStore } from '@/stores/tagsStore';
import { useFilterStore } from '@/stores/filterStore';
import { useOnDevicesStore } from '@/stores/onDevicesStore';

import { useShownArt } from './useShownArt';
import { multiLocation, viewOffline } from '@/lib/locations';
import { Star, Unplug } from 'lucide-react';

const MB = 1024 * 1024;
const toMb = (bytes: number | null) =>
  bytes === null ? '' : String(Math.round((bytes / MB) * 100) / 100);
function toBytes(value: string): number | null {
  const n = Number.parseFloat(value);
  return Number.isFinite(n) && n >= 0 ? Math.round(n * MB) : null;
}

/**
 * A size bound in MB. Keeps the text being typed ("1.0", "0.0") instead of
 * echoing back the rounded store value, which would rewrite the field
 * mid-entry; re-syncs only when the store changes from elsewhere (Clear).
 */
function SizeField({
  name,
  label,
  bytes,
  onChange,
}: {
  name: string;
  label: string;
  bytes: number | null;
  onChange(bytes: number | null): void;
}) {
  const [draft, setDraft] = useState(() => toMb(bytes));
  const shown = toBytes(draft) === bytes ? draft : toMb(bytes);
  return (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <FieldControl>
        <Input
          type="number"
          name={name}
          min={0}
          step="any"
          size="sm"
          mono
          value={shown}
          onChange={(e) => {
            setDraft(e.target.value);
            onChange(toBytes(e.target.value));
          }}
        />
      </FieldControl>
    </Field>
  );
}

/**
 * One fieldset of the panel: the legend names the group and sits on the
 * shelf rule (brand §2: 1px rule, 3px Buckram cap on the left), pinned while
 * a long list (systems, extensions) scrolls under it.
 */
function Group({
  legend,
  legendId,
  children,
}: {
  legend: string;
  legendId?: string;
  children: ReactNode;
}) {
  return (
    <fieldset className="m-0 grid max-h-56 min-w-48 content-start gap-1.5 overflow-auto border-0 p-0 pr-1">
      <legend
        id={legendId}
        className="sticky top-0 z-[1] float-left mb-0.5 w-full border-b border-cr-border bg-cr-surface pb-1 pl-2 text-caption font-semibold text-cr-text before:absolute before:bottom-1 before:left-0 before:top-0 before:w-[3px] before:rounded-r-sm before:bg-primary"
      >
        {legend}
      </legend>
      {children}
    </fieldset>
  );
}

/** A choice row: control, an optional icon, its label, then the count it
 *  would show. */
function Option({
  id,
  control,
  icon,
  label,
  count,
}: {
  id: string;
  control: ReactNode;
  icon?: ReactNode;
  label: ReactNode;
  count: string;
}) {
  return (
    <div className="flex min-w-0 items-center gap-2">
      {control}
      <Label
        htmlFor={id}
        className="flex min-w-0 flex-1 cursor-pointer items-center gap-2 font-normal"
      >
        {icon}
        <span className="truncate">{label}</span>
        <Badge mono className="ml-auto">
          {count}
        </Badge>
      </Label>
    </div>
  );
}

/** Where a game is (devices spec §9.3). What nobody knows is said apart, and
 * is not «En ningún dispositivo». */
function DeviceGroup({
  counts,
  id,
  n,
}: {
  counts: DeviceFacets;
  id(kind: string, value: string): string;
  n: Intl.NumberFormat;
}) {
  const t = useT();
  const devices = useOnDevicesStore((s) => s.devices);
  const chosen = useFilterStore((s) => s.filters.devices);
  const onNone = useFilterStore((s) => s.filters.onNone);
  const { toggleDevice, setOnNone } = useFilterStore.getState();
  return (
    <Group legend={t('filters.devices')}>
      {devices.map((d) => (
        <Option
          key={d.id}
          id={id('device', d.id)}
          control={
            <Checkbox
              id={id('device', d.id)}
              name="device"
              value={d.id}
              checked={chosen.includes(d.id)}
              onCheckedChange={() => toggleDevice(d.id)}
            />
          }
          icon={<DeviceIcon icon={d.icon} size={16} />}
          label={
            <span className="block max-w-44 truncate" title={d.nickname}>
              {d.nickname}
            </span>
          }
          count={
            d.read
              ? n.format(counts.on.get(d.id) ?? 0)
              : t('filters.deviceNeverRead')
          }
        />
      ))}
      {devices.some((d) => d.read) && (
        <Option
          id={id('device', 'none')}
          control={
            <Checkbox
              id={id('device', 'none')}
              name="on-no-device"
              checked={onNone}
              onCheckedChange={(on) => setOnNone(on === true)}
            />
          }
          label={t('filters.noDevice')}
          count={n.format(counts.none)}
        />
      )}
      {counts.maybe > 0 && (
        <p className="m-0 max-w-56 pl-2 text-caption text-cr-text-secondary">
          {t(counts.maybe === 1 ? 'filters.maybeOne' : 'filters.maybe', {
            n: n.format(counts.maybe),
          })}
        </p>
      )}
      {devices
        .flatMap((d) => [
          ...(d.skipped_links.length > 0
            ? [t('filters.deviceLinks', { name: d.nickname })]
            : []),
          ...(d.unknown_folders.length > 0
            ? [t('filters.deviceFolders', { name: d.nickname })]
            : []),
        ])
        .map((text, i) => (
          <p
            key={i}
            className="m-0 max-w-56 break-words pl-2 text-caption text-cr-text-secondary"
          >
            {text}
          </p>
        ))}
    </Group>
  );
}

/** Art filters for the types on that this layout can store, and the one in
 * use even when its type is no longer one of them. */
function artOptions(
  view: LibraryView,
  shown: readonly Media[],
  current: ArtFilter,
): ArtFilter[] {
  return ART_FILTERS.filter((a) => {
    const media = artFilterMedia(a);
    return (
      media === null ||
      a === current ||
      (shown.includes(media) && view.profile.media.includes(media))
    );
  });
}

export function FilterPanel({
  view,
  facets,
  devices = null,
}: {
  view: LibraryView;
  facets: Facets;
  /** null: no device was added. */
  devices?: DeviceFacets | null;
}) {
  const offline = viewOffline(view);
  const shownArt = useShownArt(view);
  const t = useT();
  const uid = useId();
  const locale = useContext(LocaleContext);
  const n = useMemo(() => new Intl.NumberFormat(locale), [locale]);
  const f = useFilterStore((s) => s.filters);
  const setArt = useFilterStore((s) => s.setArt);
  const toggleSystem = useFilterStore((s) => s.toggleSystem);
  const toggleExt = useFilterStore((s) => s.toggleExt);
  const toggleRegion = useFilterStore((s) => s.toggleRegion);
  const toggleLocation = useFilterStore((s) => s.toggleLocation);
  const setDates = useFilterStore((s) => s.setDates);
  const setSizes = useFilterStore((s) => s.setSizes);
  const clear = useFilterStore((s) => s.clear);
  const toggleTag = useFilterStore((s) => s.toggleTag);
  const toggleVariant = useFilterStore((s) => s.toggleVariant);
  const setHideVariants = useFilterStore((s) => s.setHideVariants);
  const toggleStatus = useFilterStore((s) => s.toggleStatus);
  const toggleAchievement = useFilterStore((s) => s.toggleAchievement);
  const toggleIntegrity = useFilterStore((s) => s.toggleIntegrity);
  const tags = useTagsStore((s) => s.tags);
  const [tagQuery, setTagQuery] = useState('');
  const library = view.library !== null && view.library !== undefined;
  const tq = tagQuery.trim().toLowerCase();
  const shownTags = useMemo(
    () =>
      [...tags]
        .sort((a, b) =>
          a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }),
        )
        .filter((x) => tq === '' || x.name.toLowerCase().includes(tq)),
    [tags, tq],
  );
  // A label shows when a game has it, or when it is chosen (so it can be
  // taken off again).
  const variants = VARIANTS.filter(
    (v) => (facets.variants?.get(v) ?? 0) > 0 || (f.variants ?? []).includes(v),
  );
  // The same for achievements and integrity (tanda D §8.4), and «Sin
  // comprobar» always, so the group is never empty.
  const achievements = RULE_ACHIEVEMENT_VALUES.filter(
    (v) =>
      v === 'unchecked' ||
      (facets.achievements?.get(v) ?? 0) > 0 ||
      (f.achievements ?? []).includes(v),
  );
  const integrity = RULE_INTEGRITY_VALUES.filter(
    (v) =>
      v === 'unchecked' ||
      (facets.integrity?.get(v) ?? 0) > 0 ||
      (f.integrity ?? []).includes(v),
  );
  const exts = useMemo(
    () => [...new Set(view.entries.map((e) => e.ext))].sort(),
    [view.entries],
  );
  const regions = useMemo(() => {
    const present = new Set(view.entries.flatMap((e) => e.regions));
    return REGIONS.filter((r) => present.has(r));
  }, [view.entries]);

  const id = (kind: string, value: string | number) =>
    `${uid}-${kind}-${value}`;

  return (
    <section
      id="filter-panel"
      // `relative` keeps Radix's hidden absolute inputs inside the panel's
      // own scroll; without it they stretched the whole window.
      className="relative flex max-h-[40vh] flex-wrap items-start gap-4 overflow-auto border-b border-cr-border bg-cr-surface px-4 py-3"
      aria-label={t('toolbar.filters')}
    >
      {/* A form so the Radix radios and checkboxes carry named native
          inputs (autofill, devtools); nothing is ever submitted. */}
      <form
        className="contents"
        onSubmit={(e) => e.preventDefault()}
        noValidate
      >
        <Group legend={t('filters.art')} legendId={`${uid}-art`}>
          {offline ? (
            // No art is read from a disconnected volume (D20): nothing to
            // filter by, and the reason instead of empty choices.
            <p className="m-0 max-w-48 pl-2 text-caption text-cr-text-secondary">
              {t('library.needsVolumeArt', { volume: offline.volume })}
            </p>
          ) : (
            <RadioGroup
              name="art-filter"
              aria-labelledby={`${uid}-art`}
              value={f.art}
              onValueChange={(v) => setArt(v as ArtFilter)}
              className="gap-1.5"
            >
              {artOptions(view, shownArt, f.art).map((a) => (
                <Option
                  key={a}
                  id={id('art', a)}
                  control={<RadioGroupItem id={id('art', a)} value={a} />}
                  label={t(`filters.artOptions.${a}`)}
                  count={n.format(facets.art[a])}
                />
              ))}
            </RadioGroup>
          )}
        </Group>
        {multiLocation(view) && (
          <Group legend={t('library.filter.location')}>
            {view.locations.map((l) => {
              const away = l.state !== 'online';
              return (
                <Option
                  key={l.index}
                  id={id('location', l.index)}
                  control={
                    <Checkbox
                      id={id('location', l.index)}
                      name="location"
                      value={l.id ?? String(l.index)}
                      checked={(f.locations ?? []).includes(l.index)}
                      onCheckedChange={() => toggleLocation(l.index)}
                    />
                  }
                  icon={
                    away ? (
                      <Unplug aria-hidden className="size-4 shrink-0" />
                    ) : l.main ? (
                      <Star
                        aria-hidden
                        className="size-4 shrink-0 fill-current text-cr-primary"
                      />
                    ) : undefined
                  }
                  label={
                    away ? (
                      <>
                        {l.label}
                        <span className="ml-1.5 text-caption text-cr-text-secondary">
                          {t('library.locationOffline')}
                        </span>
                      </>
                    ) : (
                      l.label
                    )
                  }
                  count={n.format(facets.locations?.get(l.index) ?? 0)}
                />
              );
            })}
          </Group>
        )}
        {library && devices && <DeviceGroup counts={devices} id={id} n={n} />}
        {library && (
          <Group legend={t('filters.tags')}>
            {tags.length > 8 && (
              <Input
                size="sm"
                name="tag-search"
                value={tagQuery}
                placeholder={t('tags.search')}
                aria-label={t('tags.search')}
                onChange={(e) => setTagQuery(e.target.value)}
              />
            )}
            {tags.length === 0 && (
              <p className="m-0 max-w-48 pl-2 text-caption text-cr-text-secondary">
                {t('tags.empty')}
              </p>
            )}
            {shownTags.map((tag) => (
              <Option
                key={tag.id}
                id={id('tag', tag.id)}
                control={
                  <Checkbox
                    id={id('tag', tag.id)}
                    name="tag"
                    value={tag.id}
                    checked={(f.tags ?? []).includes(tag.id)}
                    onCheckedChange={() => toggleTag(tag.id)}
                  />
                }
                label={tag.name}
                count={n.format(facets.tags?.get(tag.id) ?? 0)}
              />
            ))}
            <button
              type="button"
              className="filter-link"
              onClick={() => useTagsStore.getState().openManager()}
            >
              {t('tags.manage')}
            </button>
          </Group>
        )}
        {library && (
          <Group legend={t('filters.variants')}>
            <Option
              id={id('variant', 'hide')}
              control={
                <Checkbox
                  id={id('variant', 'hide')}
                  name="hide-variants"
                  checked={f.hideVariants === true}
                  onCheckedChange={(on) => setHideVariants(on === true)}
                />
              }
              label={t('variants.hideAll')}
              count={n.format(facets.plain ?? 0)}
            />
            {variants.map((v) => (
              <Option
                key={v}
                id={id('variant', v)}
                control={
                  <Checkbox
                    id={id('variant', v)}
                    name="variant"
                    value={v}
                    disabled={f.hideVariants === true}
                    checked={(f.variants ?? []).includes(v)}
                    onCheckedChange={() => toggleVariant(v)}
                  />
                }
                label={t(`variants.${v}`)}
                count={n.format(facets.variants?.get(v) ?? 0)}
              />
            ))}
          </Group>
        )}
        {library && (
          <Group legend={t('filters.status')}>
            {PLAY_STATUSES.map((st) => (
              <Option
                key={st}
                id={id('status', st)}
                control={
                  <Checkbox
                    id={id('status', st)}
                    name="status"
                    value={st}
                    checked={(f.statuses ?? []).includes(st)}
                    onCheckedChange={() => toggleStatus(st)}
                  />
                }
                label={t(`player.statusOptions.${st}`)}
                count={n.format(facets.statuses?.get(st) ?? 0)}
              />
            ))}
          </Group>
        )}
        {library && (
          <Group legend={t('filters.achievements')}>
            {achievements.map((v) => (
              <Option
                key={v}
                id={id('ach', v)}
                control={
                  <Checkbox
                    id={id('ach', v)}
                    name="achievements"
                    value={v}
                    checked={(f.achievements ?? []).includes(v)}
                    onCheckedChange={() => toggleAchievement(v)}
                  />
                }
                label={t(`filters.ach.${v}`)}
                count={n.format(facets.achievements?.get(v) ?? 0)}
              />
            ))}
          </Group>
        )}
        {library && (
          <Group legend={t('filters.integrity')}>
            {integrity.map((v) => (
              <Option
                key={v}
                id={id('int', v)}
                control={
                  <Checkbox
                    id={id('int', v)}
                    name="integrity"
                    value={v}
                    checked={(f.integrity ?? []).includes(v)}
                    onCheckedChange={() => toggleIntegrity(v)}
                  />
                }
                label={t(`filters.int.${v}`)}
                count={n.format(facets.integrity?.get(v) ?? 0)}
              />
            ))}
          </Group>
        )}
        <Group legend={t('filters.systems')}>
          {view.systems
            .filter((s) => s.roms > 0)
            .map((s) => (
              <Option
                key={s.index}
                id={id('system', s.index)}
                control={
                  <Checkbox
                    id={id('system', s.index)}
                    name="system"
                    value={s.folder}
                    checked={f.systems.includes(s.index)}
                    onCheckedChange={() => toggleSystem(s.index)}
                  />
                }
                icon={<SystemIcon systemId={s.system_id} size={16} />}
                label={s.name}
                count={n.format(facets.systems.get(s.index) ?? 0)}
              />
            ))}
        </Group>
        <Group legend={t('filters.exts')}>
          {exts.map((x) => (
            <Option
              key={x}
              id={id('ext', x)}
              control={
                <Checkbox
                  id={id('ext', x)}
                  name="extension"
                  value={x}
                  checked={f.exts.includes(x)}
                  onCheckedChange={() => toggleExt(x)}
                />
              }
              label={x === '' ? t('filters.noExt') : `.${x}`}
              count={n.format(facets.exts.get(x) ?? 0)}
            />
          ))}
        </Group>
        <Group legend={t('filters.regions')}>
          {regions.map((r) => (
            <Option
              key={r}
              id={id('region', r)}
              control={
                <Checkbox
                  id={id('region', r)}
                  name="region"
                  value={r}
                  checked={f.regions.includes(r)}
                  onCheckedChange={() => toggleRegion(r)}
                />
              }
              label={t(`regions.${r}`)}
              count={n.format(facets.regions.get(r) ?? 0)}
            />
          ))}
        </Group>
        <Group legend={t('filters.date')}>
          <Field>
            <FieldLabel>{t('filters.from')}</FieldLabel>
            <FieldControl>
              <Input
                type="date"
                name="modified-from"
                size="sm"
                value={toDateInput(f.modifiedFrom)}
                onChange={(e) =>
                  setDates(dayStart(e.target.value), f.modifiedTo)
                }
              />
            </FieldControl>
          </Field>
          <Field>
            <FieldLabel>{t('filters.to')}</FieldLabel>
            <FieldControl>
              <Input
                type="date"
                name="modified-to"
                size="sm"
                value={toDateInput(f.modifiedTo)}
                onChange={(e) =>
                  setDates(f.modifiedFrom, dayEnd(e.target.value))
                }
              />
            </FieldControl>
          </Field>
        </Group>
        <Group legend={t('filters.size')}>
          <SizeField
            name="size-min"
            label={t('filters.min')}
            bytes={f.sizeMin}
            onChange={(b) => setSizes(b, f.sizeMax)}
          />
          <SizeField
            name="size-max"
            label={t('filters.max')}
            bytes={f.sizeMax}
            onChange={(b) => setSizes(f.sizeMin, b)}
          />
        </Group>
      </form>
      <Button variant="outline" onClick={clear}>
        {t('filters.clear')}
      </Button>
      {view.library && (
        // A library keeps a filter as a smart collection (§9.5).
        <Button
          variant="ghost"
          onClick={() => {
            const { rule, dropped } = filtersToRule(f, view);
            useCollectionsUiStore
              .getState()
              .open({ kind: 'rules', rule, dropped });
          }}
        >
          {t('filters.saveAsCollection')}
        </Button>
      )}
    </section>
  );
}
