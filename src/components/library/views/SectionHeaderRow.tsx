import {
  useContext,
  type CSSProperties,
  type JSX,
  type ReactNode,
} from 'react';

import { Star, Unplug } from 'lucide-react';

import { SystemIcon } from '@/components/system/SystemIcon';
import { useSystemNote } from '@/hooks/useSystemNote';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { sectionLabel, type Section } from '@/lib/grouping';
import { shownPath } from '@/lib/shownPath';
import { cn } from '@/lib/utils';
import { useLibraryStore } from '@/stores/libraryStore';

/** Every view draws its section header rows this tall (spec §B.7). */
export const SECTION_ROW_H = 32;

export interface SectionHeaderRowProps {
  section: Section;
  /** Columns the header spans (`aria-colspan`). */
  colSpan: number;
  /** 0-based row index; `aria-rowindex` is 1-based. */
  rowIndex: number;
  style: CSSProperties;
  /** The header stuck to the top of the view. */
  sticky?: boolean;
  /** Drawn at the trailing end of the rule (Shelves' "See all"). */
  children?: ReactNode;
  /** Its place in a treegrid (Details, addon views §8.4): level 1. */
  tree?: { setsize: number; posinset: number } | undefined;
}

/** The shelf rule (brand §2): a group label with its count, on a 1px line
 *  with a 3px Buckram cap at the leading edge. A row holding one rowheader,
 *  never a rowheader row (spec §B.8). */
export function SectionHeaderRow({
  section,
  colSpan,
  rowIndex,
  style,
  sticky = false,
  children,
  tree,
}: SectionHeaderRowProps): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const group = sectionLabel(section, t);
  // Spoken and shown the same way ("1,204", "1.204").
  const count = section.count.toLocaleString(locale);
  // Once per shelf, after the name, as part of its name (systems batch 3
  // §9.1): «Sin emulador» or «Solo en PC; no funciona en portátiles ARM»,
  // a fact about the world, so no box and no warning colour.
  const kind = useSystemNote(section.systemId);
  // A location section (library A.2 §24.1): star for the main one, its
  // path, and «No conectada» with the whole header muted when away.
  const location = useLibraryStore((s) =>
    section.locationIndex === undefined
      ? undefined
      : s.view?.locations[section.locationIndex],
  );
  const away = location !== undefined && location.state !== 'online';
  const note = kind
    ? t(`systems.${kind}`)
    : away
      ? t('library.locationOffline')
      : null;
  // Heard with a comma where the eye gets the hidden dot: «Taito Type X,
  // Solo en PC…», never «Taito Type X Solo en PC» run together.
  return (
    <div
      role="row"
      aria-rowindex={rowIndex + 1}
      aria-level={tree ? 1 : undefined}
      aria-setsize={tree?.setsize}
      aria-posinset={tree?.posinset}
      className={cn(
        'section-row',
        sticky && 'section-row--sticky',
        away && 'section-row--away',
      )}
      style={style}
    >
      <div
        role="rowheader"
        aria-colspan={colSpan}
        aria-label={t('layouts.groupCount', {
          group: note ? `${group}, ${note}` : group,
          n: count,
        })}
        className="section-row__label"
      >
        {section.systemId !== undefined && (
          <SystemIcon systemId={section.systemId} size={20} />
        )}
        {location &&
          (away ? (
            <Unplug aria-hidden className="section-row__loc-icon" />
          ) : location.main ? (
            <Star
              aria-hidden
              className="section-row__loc-icon section-row__loc-icon--main"
            />
          ) : null)}
        {/* The note rides in the name's ellipsis run: a narrow shelf cuts
            the note («· Sin emulador», «· Solo en PC…») first, never the name down to nothing. */}
        <span className="section-row__name">
          {group}
          {note && (
            <>
              {' '}
              <span aria-hidden className="section-row__note">
                ·
              </span>{' '}
              <span className="section-row__note">{note}</span>
            </>
          )}
        </span>
        {location && (
          <span className="section-row__path" title={shownPath(location.path)}>
            {shownPath(location.path)}
          </span>
        )}
        <span className="section-row__count">{count}</span>
        {children}
      </div>
    </div>
  );
}
