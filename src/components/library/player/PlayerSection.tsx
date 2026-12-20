import { Download, MoreHorizontal, Pencil } from 'lucide-react';
import { useContext, useId, useState, type JSX, type ReactNode } from 'react';

import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@/components/ui/toggle-group';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import {
  PLAY_STATUSES,
  type PlayerField,
  type PlayerFieldView,
  type PlaySource,
  type PlayStatus,
} from '@/ipc/playerTypes';
import { formatDate } from '@/lib/format';
import {
  formatPlayTime,
  fromLocalDate,
  localDate,
  playedAgo,
} from '@/lib/playTime';

import { Tip } from '../Tip';
import { PlayTimeField } from './PlayTimeField';
import { RatingStars } from './RatingStars';
import type { GamePlayer } from './useGamePlayer';

/** The longest note (Rust refuses longer). */
const MAX_NOTES = 4000;

const LABEL: Record<PlayerField, string> = {
  status: 'player.status',
  rating: 'player.rating',
  notes: 'player.notes',
  play_time: 'player.playTime',
  last_played: 'player.lastPlayed',
  play_count: 'player.playCount',
};

/** Where a player value came from: «Editado por ti» reads strongest. */
function SourceBadge({ source }: { source: PlaySource | undefined }) {
  const t = useT();
  if (!source) return null;
  return (
    <span
      className={
        source === 'user' ? 'sheet-origin sheet-origin--user' : 'sheet-origin'
      }
    >
      {source === 'user' && (
        <Pencil aria-hidden className="sheet-origin__icon" />
      )}
      {t(`player.source.${source}`)}
    </span>
  );
}

/** A value as a sentence: status, stars, time, date, count, note. */
function useValueText() {
  const t = useT();
  const locale = useContext(LocaleContext);
  return (field: PlayerField, value: unknown): string => {
    if (value === null || value === undefined) return '';
    switch (field) {
      case 'status':
        return t(`player.statusOptions.${String(value)}`);
      case 'rating':
        return Number(value) === 1
          ? t('player.ratingValueOne')
          : t('player.ratingValue', { count: Number(value) });
      case 'play_time':
        return t('player.hours', { time: formatPlayTime(Number(value)) });
      case 'last_played':
        return formatDate(Number(value), locale);
      case 'play_count':
        return Number(value) === 1
          ? t('playImport.timesOne')
          : t('playImport.times', { count: Number(value) });
      case 'notes':
        return String(value);
    }
  };
}

/**
 * «Jugador» (tanda C §8.2): status, rating, play time, last played, play
 * count and notes, each with where it came from. The person's value wins
 * («Editado por ti»); each row's «⋯» empties it, goes back to the source
 * underneath or lists the other sources' values. A game whose drive is
 * away shows it all read-only, with the reason.
 */
export function PlayerSection({
  state,
  onImport,
  headingLevel = 4,
}: {
  state: GamePlayer;
  /** «Importar tiempo…» (the play import dialog). */
  onImport?: (() => void) | undefined;
  headingLevel?: 3 | 4;
}): JSX.Element | null {
  const t = useT();
  const id = useId();
  const locale = useContext(LocaleContext);
  const text = useValueText();
  const { player, busy, setField } = state;
  const [editing, setEditing] = useState<PlayerField | null>(null);
  // «hace 3 días» counts from when the section opened.
  const [now] = useState(() => Math.floor(Date.now() / 1000));
  if (!player) return null;
  const editable = player.editable;
  const of = (f: PlayerField): PlayerFieldView =>
    player.fields.find((x) => x.field === f) ?? {
      field: f,
      value: null,
      others: [],
    };
  const Heading = headingLevel === 3 ? 'h3' : 'h4';

  const row = (
    f: PlayerField,
    value: ReactNode,
    opts: { edit?: boolean } = {},
  ) => {
    const view = of(f);
    const labelId = `${id}-${f}`;
    return (
      <div key={f} className="sheet-row player-row" data-field={f}>
        <dt id={labelId} className="sheet-row__label">
          {t(LABEL[f])}
        </dt>
        <dd className="sheet-row__value">
          <div className="sheet-row__text player-row__value">{value}</div>
          <span className="sheet-row__meta">
            <SourceBadge source={view.source} />
            <RowMenu
              view={view}
              label={t(LABEL[f])}
              editable={editable && !busy}
              canEdit={opts.edit === true}
              text={text}
              onEdit={() => setEditing(f)}
              onClear={() => void setField(f, null, 'clear')}
              onRevert={() => void setField(f, null, 'revert')}
            />
          </span>
        </dd>
      </div>
    );
  };

  const status = of('status');
  const rating = of('rating');
  const time = of('play_time');
  const last = of('last_played');
  const count = of('play_count');
  const notes = of('notes');
  const timeValue = typeof time.value === 'number' ? time.value : null;
  const lastValue = typeof last.value === 'number' ? last.value : null;

  return (
    <section className="player-sec" aria-labelledby={`${id}-h`}>
      <div className="player-sec__head">
        <Heading
          id={`${id}-h`}
          className={headingLevel === 3 ? 'game-sheet__h m-0' : 'player-sec__h'}
        >
          {t('player.title')}
        </Heading>
        {onImport && (
          <Button variant="ghost" size="sm" onClick={onImport}>
            <Download aria-hidden />
            {t('playImport.open')}
          </Button>
        )}
      </div>
      {!editable && player.offline_volume && (
        <p className="sheet-readonly" role="note">
          {t('player.offline', { volume: player.offline_volume })}
        </p>
      )}
      <dl className="sheet-rows player-rows">
        {row(
          'status',
          <SegmentedControl
            size="sm"
            className="player-status"
            aria-labelledby={`${id}-status`}
            value={
              typeof status.value === 'string' ? status.value : 'not-played'
            }
            disabled={!editable || busy}
            onValueChange={(v) => void setField('status', v as PlayStatus)}
          >
            {PLAY_STATUSES.map((s) => (
              <SegmentedControlItem key={s} value={s} className="flex-1">
                {t(`player.statusOptions.${s}`)}
              </SegmentedControlItem>
            ))}
          </SegmentedControl>,
        )}
        {row(
          'rating',
          <RatingStars
            labelledBy={`${id}-rating`}
            value={typeof rating.value === 'number' ? rating.value : null}
            disabled={!editable || busy}
            onChange={(n) =>
              void (n === null
                ? setField('rating', null, 'clear')
                : setField('rating', n))
            }
          />,
        )}
        {row(
          'play_time',
          editing === 'play_time' ? (
            <PlayTimeField
              label={t('player.playTime')}
              seconds={timeValue}
              busy={busy}
              onSave={async (s) => {
                const ok = await setField('play_time', s);
                if (ok) setEditing(null);
                return ok;
              }}
              onCancel={() => setEditing(null)}
            />
          ) : (
            <span className="player-row__num">
              {timeValue === null ? (
                <span className="player-row__empty">—</span>
              ) : (
                text('play_time', timeValue)
              )}
            </span>
          ),
          { edit: true },
        )}
        {row(
          'last_played',
          editing === 'last_played' ? (
            <DateField
              label={t('player.lastPlayed')}
              value={lastValue}
              busy={busy}
              onSave={async (at) => {
                const ok = await setField('last_played', at);
                if (ok) setEditing(null);
                return ok;
              }}
              onCancel={() => setEditing(null)}
            />
          ) : lastValue === null ? (
            <span className="player-row__empty">—</span>
          ) : (
            <Tip content={formatDate(lastValue, locale)}>
              <span className="player-row__num">
                {playedAgo(lastValue, now, locale)}
              </span>
            </Tip>
          ),
          { edit: true },
        )}
        {count.value !== null &&
          row(
            'play_count',
            <span className="player-row__num">
              {text('play_count', count.value)}
            </span>,
          )}
      </dl>
      <NotesField
        key={typeof notes.value === 'string' ? notes.value : ''}
        label={t('player.notes')}
        value={typeof notes.value === 'string' ? notes.value : ''}
        source={notes.source}
        editable={editable && !busy}
        onSave={(v) =>
          v.trim() === ''
            ? setField(
                'notes',
                null,
                notes.source === 'user' ? 'revert' : 'clear',
              )
            : setField('notes', v)
        }
      />
    </section>
  );
}

/** A row's «⋯»: Editar, Vaciar, Volver a {fuente} and the other values. */
function RowMenu({
  view,
  label,
  editable,
  canEdit,
  text,
  onEdit,
  onClear,
  onRevert,
}: {
  view: PlayerFieldView;
  label: string;
  editable: boolean;
  canEdit: boolean;
  text: (field: PlayerField, value: unknown) => string;
  onEdit(): void;
  onClear(): void;
  onRevert(): void;
}) {
  const t = useT();
  const behind = view.source === 'user' ? view.others[0] : undefined;
  const others = view.others.filter((o) => o.value !== null);
  const hasValue = view.value !== null;
  if (!editable && others.length === 0) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          className="sheet-row__action"
          aria-label={t('player.rowMenu', { field: label })}
        >
          <MoreHorizontal aria-hidden />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        {editable && canEdit && (
          <DropdownMenuItem onSelect={onEdit}>
            {t('player.edit')}
          </DropdownMenuItem>
        )}
        {editable && hasValue && (
          <DropdownMenuItem onSelect={onClear}>
            {t('player.clear')}
          </DropdownMenuItem>
        )}
        {editable && view.source === 'user' && (
          <DropdownMenuItem onSelect={onRevert}>
            {behind
              ? t('player.revertTo', {
                  source: t(`player.source.${behind.source}`),
                })
              : t('player.forget')}
          </DropdownMenuItem>
        )}
        {others.length > 0 && (
          <>
            {editable && <DropdownMenuSeparator />}
            <DropdownMenuLabel>{t('player.others')}</DropdownMenuLabel>
            {others.map((o) => (
              <DropdownMenuItem key={o.source} disabled>
                {t(`player.source.${o.source}`)}: {text(view.field, o.value)}
              </DropdownMenuItem>
            ))}
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** «Última vez» as a date; saved as that day's local midnight. */
function DateField({
  label,
  value,
  busy,
  onSave,
  onCancel,
}: {
  label: string;
  value: number | null;
  busy: boolean;
  onSave(at: number): Promise<boolean>;
  onCancel(): void;
}) {
  const t = useT();
  const [text, setText] = useState(value === null ? '' : localDate(value));
  const [today] = useState(() => localDate(Math.floor(Date.now() / 1000)));
  const at = fromLocalDate(text);
  return (
    <form
      className="sheet-editor"
      onSubmit={(e) => {
        e.preventDefault();
        if (at !== null) void onSave(at);
      }}
    >
      <div className="sheet-editor__inputs">
        <Input
          size="sm"
          type="date"
          // eslint-disable-next-line jsx-a11y/no-autofocus -- opened to pick the date
          autoFocus
          aria-label={label}
          max={today}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === 'Escape') {
              e.preventDefault();
              onCancel();
            }
          }}
        />
      </div>
      <div className="sheet-editor__actions">
        <Button
          type="submit"
          size="sm"
          variant="primary"
          disabled={busy || at === null}
        >
          {t('player.save')}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={onCancel}>
          {t('player.cancel')}
        </Button>
      </div>
    </form>
  );
}

/** «Notas»: saved when the field loses the focus or on ⌘↩ / Ctrl+↩. */
function NotesField({
  label,
  value,
  source,
  editable,
  onSave,
}: {
  label: string;
  value: string;
  source: PlaySource | undefined;
  editable: boolean;
  onSave(value: string): Promise<boolean>;
}) {
  const t = useT();
  const id = useId();
  // Keyed by the saved value: a new value starts a new draft.
  const [draft, setDraft] = useState(value);
  const save = () => {
    if (draft.trim() === value.trim()) return;
    void onSave(draft);
  };
  return (
    <div className="player-notes">
      <div className="player-notes__head">
        <label htmlFor={`${id}-notes`} className="player-notes__label">
          {label}
        </label>
        <SourceBadge source={source} />
      </div>
      <Textarea
        id={`${id}-notes`}
        rows={3}
        maxLength={MAX_NOTES}
        readOnly={!editable}
        placeholder={editable ? t('player.notesPlaceholder') : undefined}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={save}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
            e.preventDefault();
            save();
          } else if (e.key === 'Escape') {
            e.preventDefault();
            setDraft(value);
          }
        }}
      />
    </div>
  );
}
