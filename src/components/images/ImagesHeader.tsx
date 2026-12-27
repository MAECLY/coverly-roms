import { Search } from 'lucide-react';
import {
  useContext,
  useDeferredValue,
  useEffect,
  useState,
  type RefObject,
} from 'react';

import { ServiceStatusButton } from '@/components/integrations/ServiceStatusButton';
import { Input } from '@/components/ui/input';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@/components/ui/toggle-group';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { LibraryView } from '@/ipc/types';
import type { ImageScope } from '@/lib/images';
import { useImagesStore, type ImagesTab } from '@/stores/imagesStore';

import { sourceOf } from './labels';
import { useShownImages } from './useShownImages';

/** The bar of «Imágenes», where the library has its own. */
export function ImagesHeader({
  view,
  searchRef,
}: {
  view: LibraryView;
  searchRef: RefObject<HTMLInputElement | null>;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = new Intl.NumberFormat(locale);
  const { shown, games } = useShownImages(view);
  const { tab, filters, loading, setTab, setFilters } = useImagesStore();
  // The field answers at once; the images follow when they can.
  const [text, setText] = useState(filters.search);
  const search = useDeferredValue(text);
  useEffect(() => setFilters({ search }), [search, setFilters]);
  const [cleared, setCleared] = useState(filters.search);
  if (cleared !== filters.search) {
    setCleared(filters.search);
    // «Quitar los filtros» empties the field too.
    if (filters.search === '' && search !== '') setText('');
  }
  return (
    <header className="toolbar images-bar">
      <div className="toolbar-title">
        <h1 className="toolbar-name truncate">{t('images.title')}</h1>
        <span
          className="toolbar-subtitle text-caption text-cr-text-secondary"
          role="status"
        >
          <span className="truncate">
            {loading
              ? t('images.loading')
              : t('images.count', {
                  images:
                    shown.length === 1
                      ? t('images.nOne')
                      : t('images.n', { n: n.format(shown.length) }),
                  games:
                    games.length === 1
                      ? t('images.gamesOne')
                      : t('images.games', { n: n.format(games.length) }),
                })}
          </span>
        </span>
      </div>
      <div className="images-bar__end">
        <SegmentedControl
          value={tab}
          onValueChange={(v) => setTab(v as ImagesTab)}
          aria-label={t('images.view')}
        >
          <SegmentedControlItem value="wall">
            {t('images.wall')}
          </SegmentedControlItem>
          <SegmentedControlItem value="games">
            {t('images.byGame')}
          </SegmentedControlItem>
        </SegmentedControl>
        <SegmentedControl
          value={filters.scope}
          onValueChange={(v) => setFilters({ scope: v as ImageScope })}
          aria-label={t('images.which')}
        >
          <SegmentedControlItem value="mine">
            {t('images.mine')}
          </SegmentedControlItem>
          <SegmentedControlItem value="all">
            {t('images.all')}
          </SegmentedControlItem>
        </SegmentedControl>
        <div className="images-bar__search">
          <Search
            aria-hidden
            className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-cr-text-secondary"
          />
          <Input
            ref={searchRef}
            type="search"
            className="pl-8"
            value={text}
            placeholder={t('images.find')}
            aria-label={t('images.find')}
            onChange={(e) => setText(e.target.value)}
          />
        </div>
      </div>
    </header>
  );
}

/** Where the images on screen came from, in the status bar's place. */
export function ImagesStatus({ view }: { view: LibraryView }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = new Intl.NumberFormat(locale);
  const { shown } = useShownImages(view);
  const counts = new Map<string, number>();
  for (const i of shown) {
    const name = sourceOf(t, i);
    counts.set(name, (counts.get(name) ?? 0) + 1);
  }
  return (
    <footer className="status-bar">
      <span className="images-sources">
        {[...counts]
          .sort((a, b) => b[1] - a[1])
          .map(([name, k]) => (
            <span key={name}>
              {name} <span className="mono">{n.format(k)}</span>
            </span>
          ))}
      </span>
      <span className="status-bar__end">
        <ServiceStatusButton />
      </span>
    </footer>
  );
}
