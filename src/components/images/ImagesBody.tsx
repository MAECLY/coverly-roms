import {
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  type ReactNode,
} from 'react';

import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { EmptyState } from '@/components/ui/empty-state';
import { NativeSelect } from '@/components/ui/select';
import { Slider } from '@/components/ui/slider';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { errorKey } from '@/ipc/errors';
import { MEDIA, type LibraryView, type Media } from '@/ipc/types';
import {
  NO_FILTERS,
  SETTLE_MS,
  countBy,
  gameColumns,
  imageKey,
  placesOf,
  sourceKey,
  type ImageGroup,
} from '@/lib/images';
import { MAX_SIZE, MIN_SIZE, useImagesStore } from '@/stores/imagesStore';

import { ImagesByGame } from './ImagesByGame';
import { ImagesViewer } from './ImagesViewer';
import { ImagesWall } from './ImagesWall';
import { imageSource } from './labels';
import { focusScreen } from './useFocusBack';
import { useShownImages } from './useShownImages';

const GROUPS: readonly ImageGroup[] = ['day', 'game', 'type', 'none'];

function Pick({
  label,
  value,
  onChange,
  children,
}: {
  label: string;
  value: string;
  onChange(value: string): void;
  children: ReactNode;
}) {
  const id = useId();
  return (
    <span className="images-pick">
      <label htmlFor={id}>{label}</label>
      <NativeSelect
        id={id}
        size="sm"
        className="w-auto"
        value={value}
        onChange={(e) => onChange(e.target.value)}
      >
        {children}
      </NativeSelect>
    </span>
  );
}

/**
 * «Imágenes»: every image of the library, all together («Mural») or a row
 * per game («Por juego»), with its filters and the viewer.
 */
export function ImagesBody({
  view,
  artTypes,
  onOpenArt,
  onOpenGame,
}: {
  view: LibraryView;
  /** The types on in Ajustes › Arte that this layout stores. */
  artTypes: readonly Media[];
  /** Opens the game's panel at a slot, which looks for images. */
  onOpenArt(entry: number, slot: Media): void;
  onOpenGame(entry: number): void;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = new Intl.NumberFormat(locale);
  const { all, byKey, shown, games, groups, inOrder } = useShownImages(view);
  const store = useImagesStore();
  const { filters, setFilters, tab, group, size, loading, error } = store;
  const { current, setCurrent, setSystems, focusAsked, focusGiven } = store;

  // The list, and again when the art of the library changes or a drive
  // comes or goes.
  const { refresh } = store;
  const { generation, entries, systems: known } = view;
  const places = placesOf(view);
  useEffect(() => {
    const now = useImagesStore.getState();
    const fresh = now.generation !== generation || now.images.length === 0;
    const timer = setTimeout(
      () => void refresh(generation),
      fresh ? 0 : SETTLE_MS,
    );
    return () => clearTimeout(timer);
  }, [refresh, generation, entries, places]);

  // Another reading of the library may number its systems otherwise.
  useLayoutEffect(
    () => setSystems(known.map((s) => s.system_id ?? s.folder)),
    [setSystems, known],
  );
  // A filter of what is not in the list any more would hide the rest.
  const listed = store.generation === generation && !loading && !error;
  useEffect(() => {
    if (!listed) return;
    const { system, source } = filters;
    if (system !== null && !all.some((i) => i.system === system))
      setFilters({ system: null });
    if (source !== null && !all.some((i) => sourceKey(i) === source))
      setFilters({ source: null });
  }, [listed, all, filters, setFilters]);
  // With images, the list itself gives the focus back.
  useEffect(() => {
    if (!focusAsked || !listed || shown.length > 0) return;
    focusScreen();
    focusGiven();
  }, [focusAsked, focusGiven, listed, shown]);

  const byId = useMemo(() => new Map(entries.map((e) => [e.id, e])), [entries]);
  const columns = useMemo(
    () => gameColumns(shown, artTypes, filters.slot),
    [shown, artTypes, filters.slot],
  );
  const types = countBy(all, filters, 'slot', (i) => i.slot);
  const systems = countBy(all, filters, 'system', (i) => i.system);
  const sources = countBy(all, filters, 'source', sourceKey);
  const total = [...types.values()].reduce((s, k) => s + k, 0);
  const none = Object.entries(NO_FILTERS).every(
    ([k, v]) => filters[k as keyof typeof filters] === v,
  );
  const open = (image: { key: string }) => {
    setCurrent(image.key);
    store.view(image.key);
  };
  const search = (entry: number, slot: Media) => {
    setCurrent(imageKey(entry, slot));
    onOpenArt(entry, slot);
  };
  const chip = (value: string, label: string, count: number) => (
    <ToggleGroupItem key={value} value={value} className="images-chip">
      {label}
      <span className="mono">{n.format(count)}</span>
    </ToggleGroupItem>
  );

  return (
    <section
      className="images"
      aria-label={t('images.title')}
      // The focus comes here when what had it is gone.
      tabIndex={-1}
    >
      <div className="images-filters">
        <ToggleGroup
          type="single"
          variant="outline"
          size="sm"
          value={filters.slot ?? 'all'}
          onValueChange={(v) => {
            if (v) setFilters({ slot: v === 'all' ? null : (v as Media) });
          }}
          aria-label={t('images.type')}
          className="flex-wrap gap-1"
        >
          {chip('all', t('images.all'), total)}
          {MEDIA.filter((m) => types.has(m) || filters.slot === m).map((m) =>
            chip(m, t(`images.types.${m}`), types.get(m) ?? 0),
          )}
        </ToggleGroup>
        <div className="images-filters__row">
          <Pick
            label={t('images.system')}
            value={String(filters.system ?? '')}
            onChange={(v) =>
              setFilters({ system: v === '' ? null : Number(v) })
            }
          >
            <option value="">{t('images.anySystem')}</option>
            {view.systems.map(
              (s, i) =>
                (systems.has(i) || filters.system === i) && (
                  <option key={i} value={i}>
                    {s.name}
                  </option>
                ),
            )}
          </Pick>
          <Pick
            label={t('images.from')}
            value={filters.source ?? ''}
            onChange={(v) => setFilters({ source: v || null })}
          >
            <option value="">{t('images.anySource')}</option>
            {[
              ...new Set([
                ...sources.keys(),
                ...(filters.source ? [filters.source] : []),
              ]),
            ].map((s) => (
              <option key={s} value={s}>
                {imageSource(t, s)}
              </option>
            ))}
          </Pick>
          {tab === 'wall' && (
            <>
              <Pick
                label={t('images.group')}
                value={group}
                onChange={(v) => store.setGroup(v as ImageGroup)}
              >
                {GROUPS.map((g) => (
                  <option key={g} value={g}>
                    {t(`images.groups.${g}`)}
                  </option>
                ))}
              </Pick>
              <span className="images-pick">
                <span aria-hidden>{t('images.size')}</span>
                <Slider
                  className="w-24"
                  min={MIN_SIZE}
                  max={MAX_SIZE}
                  step={10}
                  value={[size]}
                  onValueChange={([v]) => v && store.setSize(v)}
                  thumbLabel={t('images.size')}
                />
              </span>
            </>
          )}
        </div>
      </div>
      {error && (
        <Alert variant="danger" className="m-4">
          {t(errorKey(error.code), { detail: error.detail ?? '' })}
        </Alert>
      )}
      {!loading && !error && shown.length === 0 && (
        <EmptyState
          title={t(
            none
              ? filters.scope === 'mine' && all.length > 0
                ? 'images.noneMine'
                : 'images.none'
              : 'images.noMatch',
          )}
          description={none ? t('images.noneHint') : undefined}
          actions={
            none ? (
              filters.scope === 'mine' &&
              all.length > 0 && (
                <Button
                  variant="outline"
                  onClick={() => setFilters({ scope: 'all' })}
                >
                  {t('images.seeAll')}
                </Button>
              )
            ) : (
              <Button variant="outline" onClick={() => setFilters(NO_FILTERS)}>
                {t('images.clear')}
              </Button>
            )
          }
        />
      )}
      {shown.length > 0 &&
        (tab === 'wall' ? (
          <ImagesWall
            generation={generation}
            groups={groups}
            by={group}
            size={size}
            current={current}
            onCurrent={setCurrent}
            onOpen={open}
          />
        ) : (
          <ImagesByGame
            generation={generation}
            view={view}
            rows={games}
            columns={columns}
            all={byKey}
            entries={byId}
            current={current}
            onCurrent={setCurrent}
            onOpen={open}
            onSearch={search}
          />
        ))}
      {store.viewing !== null && byKey.has(store.viewing) && (
        <ImagesViewer
          view={view}
          image={byKey.get(store.viewing)!}
          images={inOrder}
          onGo={(key) => {
            setCurrent(key);
            store.view(key);
          }}
          onClose={() => store.view(null)}
          onChange={onOpenArt}
          onOpenGame={onOpenGame}
        />
      )}
    </section>
  );
}
