import { Check, ImageIcon, X } from 'lucide-react';
import {
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  type FormEvent,
} from 'react';

import { SystemLabel } from '@/components/system/SystemLabel';
import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { NativeSelect } from '@/components/ui/select';
import { Spinner } from '@/components/ui/spinner';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { Game } from '@/lib/games';
import { errorKey } from '@/ipc/errors';
import {
  BOX_MEDIA,
  type EntryView,
  type LibraryView,
  type Media,
  type SheetFieldView,
} from '@/ipc/types';
import { MAIN_MEDIA, countBox } from '@/lib/artGroups';
import { artMark } from '@/lib/artMarks';
import { AGE_RATING_ORGS, validValue } from '@/lib/sheet';
import { useReducedMotion } from '@/lib/useReducedMotion';
import { useSettingsStore } from '@/stores/settingsStore';
import { useSheetStore } from '@/stores/sheetStore';

import { HeroImage } from '../HeroImage';
import { GameLibraryBlock } from '../player/GameLibraryBlock';
import { AchievementsBlock } from './AchievementsBlock';
import { DevicesBlock } from './DevicesBlock';
import { IntegrityBlock } from './IntegrityBlock';
import { ReadonlyNote } from './SheetSection';
import { SheetField } from './SheetField';
import { SheetNotes } from './SheetNotes';
import { ExtIdsBlock } from './ExtIdsBlock';
import { useGameSheet } from './useGameSheet';
import { useSheetArt } from './useSheetArt';

/** «Añadir clasificación»: an organisation not on the sheet yet, and its
 * rating. */
function AddRating({
  taken,
  busy,
  onSave,
}: {
  taken: ReadonlySet<string>;
  busy: boolean;
  onSave(org: string, rating: string): Promise<boolean>;
}) {
  const t = useT();
  const id = useId();
  const free = AGE_RATING_ORGS.filter((o) => !taken.has(o));
  const [open, setOpen] = useState(false);
  const [org, setOrg] = useState<string>(free[0] ?? '');
  const [rating, setRating] = useState('');
  const [bad, setBad] = useState(false);
  if (free.length === 0) return null;
  if (!open)
    return (
      <Button
        variant="ghost"
        size="sm"
        className="game-sheet__add"
        onClick={() => setOpen(true)}
      >
        {t('sheet.addRating')}
      </Button>
    );
  async function save(e: FormEvent) {
    e.preventDefault();
    const v = validValue('age-rating', org, { kind: 'text', text: rating });
    if (!v || v.kind !== 'text') {
      setBad(true);
      return;
    }
    if (await onSave(org, v.text)) {
      setOpen(false);
      setRating('');
    }
  }
  return (
    <form
      className="sheet-editor game-sheet__rating"
      onSubmit={(e) => void save(e)}
    >
      <div className="sheet-editor__inputs">
        <NativeSelect
          size="sm"
          aria-label={t('sheet.ratingOrg')}
          value={org}
          onChange={(e) => setOrg(e.target.value)}
        >
          {free.map((o) => (
            <option key={o} value={o}>
              {o.toUpperCase()}
            </option>
          ))}
        </NativeSelect>
        <Input
          size="sm"
          aria-label={t('sheet.ratingValue')}
          aria-invalid={bad || undefined}
          aria-describedby={bad ? `${id}-err` : undefined}
          value={rating}
          onChange={(e) => {
            setBad(false);
            setRating(e.target.value);
          }}
        />
      </div>
      {bad && (
        <p id={`${id}-err`} role="alert" className="sheet-editor__error">
          {t('errors.bad-field')}
        </p>
      )}
      <div className="sheet-editor__actions">
        <Button type="submit" size="sm" variant="primary" disabled={busy}>
          {t('sheet.save')}
        </Button>
        <Button
          type="button"
          size="sm"
          variant="ghost"
          onClick={() => setOpen(false)}
        >
          {t('sheet.cancel')}
        </Button>
      </div>
    </form>
  );
}

/**
 * The whole sheet over the library's central area (tanda B §8.3): the
 * background bleeding to the edges with only the logo on it, then the
 * cover, the title in Archivo, and the facts in two columns that stack
 * when the area is narrow. A `region`, not a modal: the sidebar and panel
 * stay usable. Escape or «Cerrar» close it.
 */
export function GameSheet({
  view,
  entry,
  game,
  onClose,
  onEditArt,
}: {
  view: LibraryView;
  entry: EntryView;
  /** The one it belongs to, with its other revisions. */
  game?: Game | undefined;
  onClose(): void;
  /** «Editar arte» on a slot: the panel's art workspace on it. */
  onEditArt(media: Media): void;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const uiLang = locale.slice(0, 2);
  const generation = view.generation;
  const { sheet, loading, busy, error } = useGameSheet(generation, entry.id);
  const store = useSheetStore.getState;
  const location = view.library
    ? (view.locations[entry.location ?? 0] ?? null)
    : null;
  const away = location !== null && location.state !== 'online';
  const editable = !away && (sheet?.editable ?? false);
  const system = view.systems[entry.system];

  const kept = new Set(
    (sheet?.kept_art ?? []).filter((k) => k.stored).map((k) => k.slot),
  );
  const animatedOn = useSettingsStore(
    (s) => s.settings?.sources.steamgriddb.animated ?? false,
  );
  const crop = useSettingsStore(
    (s) => s.settings?.art.backgrounds === 'crop-16x9',
  );
  const reduce = useReducedMotion();
  const still = !animatedOn || reduce;
  const has = (m: Media) => {
    const mark = artMark(entry, m);
    return (!away && (mark === 'present' || mark === 'kept')) || kept.has(m);
  };
  const background = useSheetArt(generation, entry, 'background', {
    away,
    kept: kept.has('background'),
    still,
  });
  const logo = useSheetArt(generation, entry, 'logo', {
    away,
    kept: kept.has('logo'),
    still,
  });
  const cover = useSheetArt(generation, entry, 'cover', {
    away,
    kept: kept.has('cover'),
    still: true,
  });

  const heading = useRef<HTMLHeadingElement>(null);
  const root = useRef<HTMLElement>(null);
  // Escape inside the sheet closes it, unless an editor used it first
  // (they cancel themselves and mark the event handled).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented) return;
      if (!(e.target instanceof Node) || !root.current?.contains(e.target))
        return;
      e.preventDefault();
      onClose();
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [onClose]);
  useEffect(() => {
    heading.current?.focus();
  }, [entry.id]);

  const fields = sheet?.fields ?? [];
  const titleValue = fields.find((f) => f.field === 'title')?.value;
  const title = titleValue?.kind === 'text' ? titleValue.text : entry.name;
  // A description with no language yet is added in the UI's.
  const descriptions = fields
    .filter((f) => f.field === 'description')
    .map((f) => (f.qualifier ? f : { ...f, qualifier: uiLang }));
  const mainDescription =
    descriptions.find((f) => f.qualifier === uiLang) ??
    descriptions.find((f) => f.qualifier === 'en') ??
    descriptions[0];
  const otherDescriptions = descriptions.filter(
    (f) => f !== mainDescription && f.value !== null,
  );
  const dates = fields.filter((f) => f.field === 'release-date');
  const ratings = fields.filter(
    (f) => f.field === 'age-rating' && f.qualifier !== '',
  );
  const facts = fields.filter(
    (f) =>
      f.field !== 'description' &&
      f.field !== 'release-date' &&
      f.field !== 'age-rating',
  );

  const row = (f: SheetFieldView) => (
    <div
      key={`${f.field}:${f.qualifier}`}
      className="sheet-row"
      data-field={f.field}
    >
      <SheetField
        field={f}
        fold={false}
        editable={editable}
        busy={busy !== null}
        onSave={(v) =>
          store().setField(generation, entry.id, f.field, f.qualifier, v)
        }
        onRevert={() =>
          store().revertField(generation, entry.id, f.field, f.qualifier)
        }
      />
    </div>
  );

  const headingId = 'game-sheet-title';
  const boxCount = countBox((m) => kept.has(m) || has(m));
  const artSlot = (m: Media) => {
    const state = kept.has(m) ? 'kept' : has(m) ? 'present' : 'none';
    const name = t(`art.media.${m}`);
    return (
      <li key={m}>
        <button
          type="button"
          className="game-sheet__slot"
          data-state={state}
          disabled={away}
          aria-label={`${t('sheet.editArtSlot', { slot: name })}, ${t(`sheet.artState.${state}`)}`}
          onClick={() => onEditArt(m)}
        >
          {state === 'none' ? (
            <ImageIcon aria-hidden className="game-sheet__slot-icon" />
          ) : (
            <Check aria-hidden className="game-sheet__slot-icon" />
          )}
          <span>{name}</span>
        </button>
      </li>
    );
  };

  return (
    <section
      ref={root}
      className="game-sheet"
      aria-labelledby={headingId}
      data-hero={has('background') ? 'true' : undefined}
    >
      <Button
        variant="secondary"
        size="sm"
        className="game-sheet__close"
        onClick={onClose}
      >
        <X aria-hidden />
        {t('sheet.close')}
      </Button>
      {has('background') && (
        <HeroImage
          background={background}
          logo={logo}
          hasLogo={has('logo')}
          crop={crop}
          still={still}
          variant="sheet"
        />
      )}
      <header className="game-sheet__head">
        {has('cover') && (
          <div className="game-sheet__cover">
            {cover && <img src={cover} alt="" draggable={false} />}
          </div>
        )}
        <div className="game-sheet__titles">
          <h2
            id={headingId}
            ref={heading}
            tabIndex={-1}
            className="game-sheet__title"
          >
            {title}
          </h2>
          <p className="game-sheet__sub">
            <SystemLabel
              systemId={system?.system_id ?? null}
              name={system?.name ?? ''}
              size={20}
            />
            {sheet?.serial && (
              <span className="game-sheet__code" title={t('sheet.serial')}>
                {sheet.serial}
              </span>
            )}
            {sheet?.title_id && (
              <span className="game-sheet__code" title={t('sheet.titleId')}>
                {sheet.title_id}
              </span>
            )}
          </p>
          {sheet && (
            <SheetNotes
              sheet={sheet}
              editable={editable}
              refreshing={busy === 'refresh'}
              onRefresh={() => void store().refresh(generation, entry.id)}
            />
          )}
        </div>
      </header>
      {away && location && (
        <ReadonlyNote reason="offline" location={location} />
      )}
      {sheet?.readonly_reason && !away && (
        <ReadonlyNote reason={sheet.readonly_reason} location={location} />
      )}
      {error && (
        <Alert variant="danger" className="game-sheet__error">
          {t(errorKey(error.code), { detail: error.detail ?? '' })}
        </Alert>
      )}
      {!sheet && loading && (
        <p className="sheet-loading" role="status">
          <Spinner size="sm" decorative /> {t('sheet.loading')}
        </p>
      )}
      {sheet && (
        <div className="game-sheet__body">
          <div className="game-sheet__prose">
            {mainDescription && (
              <dl className="sheet-rows">{row(mainDescription)}</dl>
            )}
            {otherDescriptions.length > 0 && (
              <details className="game-sheet__more">
                <summary>{t('sheet.otherDescriptions')}</summary>
                <dl className="sheet-rows">{otherDescriptions.map(row)}</dl>
              </details>
            )}
            <h3 className="game-sheet__h">{t('sheet.extIds')}</h3>
            <ExtIdsBlock
              ids={sheet.ext_ids}
              editable={editable}
              busy={busy !== null}
              onSave={(kind, v) =>
                store().setExtId(generation, entry.id, kind, v)
              }
              onRevert={(kind) =>
                store().revertExtId(generation, entry.id, kind)
              }
            />
            <h3 className="game-sheet__h">{t('sheet.art')}</h3>
            <ul className="game-sheet__art">{MAIN_MEDIA.map(artSlot)}</ul>
            <details
              className="game-sheet__more game-sheet__more--art"
              open={boxCount > 0}
            >
              <summary>
                {t('settings.art.boxGroup')}{' '}
                {t('settings.art.boxGroupCount', {
                  n: boxCount,
                  total: BOX_MEDIA.length,
                })}
              </summary>
              <ul className="game-sheet__art">{BOX_MEDIA.map(artSlot)}</ul>
            </details>
          </div>
          <div className="game-sheet__facts">
            <h3 className="game-sheet__h">{t('sheet.facts')}</h3>
            <dl className="sheet-rows">
              {facts
                .filter((f) => f.field === 'title' || f.field === 'sort-title')
                .map(row)}
              {dates[0] && row(dates[0])}
              {facts
                .filter((f) => f.field !== 'title' && f.field !== 'sort-title')
                .map(row)}
              {ratings.map(row)}
            </dl>
            {dates.length > 1 && (
              <details className="game-sheet__more">
                <summary>{t('sheet.otherDates')}</summary>
                <dl className="sheet-rows">{dates.slice(1).map(row)}</dl>
              </details>
            )}
            {editable && (
              <AddRating
                taken={new Set(ratings.map((r) => r.qualifier))}
                busy={busy !== null}
                onSave={(org, rating) =>
                  store().setField(generation, entry.id, 'age-rating', org, {
                    kind: 'text',
                    text: rating,
                  })
                }
              />
            )}
            <GameLibraryBlock view={view} entry={entry} headingLevel={3} />
            {view.library && entry.game_id && (
              <DevicesBlock
                key={entry.game_id}
                gameId={entry.game_id}
                others={(game?.revisions ?? []).flatMap((r) =>
                  r.id === entry.id ? [] : (r.game_id ?? []),
                )}
              />
            )}
            <AchievementsBlock view={view} entry={entry} headingLevel={3} />
            <IntegrityBlock view={view} entry={entry} headingLevel={3} />
          </div>
        </div>
      )}
    </section>
  );
}
