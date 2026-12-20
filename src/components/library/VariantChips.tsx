import { MoreHorizontal, Pencil } from 'lucide-react';
import { useState, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useT } from '@/i18n/useT';
import {
  VARIANTS,
  type VariantKey,
  type VariantSource,
  type VariantsView,
} from '@/ipc/playerTypes';

/**
 * A game's variant labels (tanda C §8.3): Beta, Demo, Traducción… as
 * quiet chips, with where they came from. «⋯» has «Corregir variantes…»
 * (the seven labels as checkboxes; the person's list then wins whole) and,
 * on the person's list, «Volver a {fuente}». Folder mode shows what the
 * file name says, read-only (`view` with source `scan`, no `onSet`).
 */
export function VariantChips({
  view,
  editable,
  busy = false,
  onSet,
}: {
  view: VariantsView;
  editable: boolean;
  busy?: boolean;
  /** `null` goes back to the sources. Absent: read-only. */
  onSet?: ((variants: VariantKey[] | null) => Promise<boolean>) | undefined;
}): JSX.Element {
  const t = useT();
  const [fixing, setFixing] = useState(false);
  const canChange = editable && onSet !== undefined;
  const sourceLabel = (s: VariantSource) => t(`variants.source.${s}`);
  const behind: VariantSource =
    view.source === 'user' ? (view.others[0]?.source ?? 'scan') : view.source;

  if (fixing && onSet)
    return (
      <VariantEditor
        initial={view.variants}
        busy={busy}
        onSave={async (next) => {
          if (await onSet(next)) setFixing(false);
        }}
        onCancel={() => setFixing(false)}
      />
    );

  return (
    <div className="variant-chips">
      {view.variants.length > 0 ? (
        <ul className="extras-tags variant-chips__list">
          {view.variants.map((v) => (
            <li key={v} className="extras-tag variant-chip" data-variant={v}>
              {t(`variants.${v}`)}
            </li>
          ))}
        </ul>
      ) : (
        <span className="variant-chips__none">
          {view.source === 'user'
            ? t('player.emptyByChoice')
            : t('variants.none')}
        </span>
      )}
      <span className="sheet-row__meta">
        {(view.variants.length > 0 || view.source === 'user') && (
          <span
            className={
              view.source === 'user'
                ? 'sheet-origin sheet-origin--user'
                : 'sheet-origin'
            }
          >
            {view.source === 'user' && (
              <Pencil aria-hidden className="sheet-origin__icon" />
            )}
            {sourceLabel(view.source)}
          </span>
        )}
        {canChange && (
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button
                variant="ghost"
                size="icon-sm"
                className="sheet-row__action"
                aria-label={t('variants.menu')}
                disabled={busy}
              >
                <MoreHorizontal aria-hidden />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem onSelect={() => setFixing(true)}>
                {t('variants.fix')}
              </DropdownMenuItem>
              {view.source === 'user' && (
                <DropdownMenuItem onSelect={() => void onSet(null)}>
                  {t('variants.revertTo', { source: sourceLabel(behind) })}
                </DropdownMenuItem>
              )}
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </span>
    </div>
  );
}

function VariantEditor({
  initial,
  busy,
  onSave,
  onCancel,
}: {
  initial: readonly VariantKey[];
  busy: boolean;
  onSave(next: VariantKey[]): Promise<void>;
  onCancel(): void;
}) {
  const t = useT();
  const [picked, setPicked] = useState<ReadonlySet<VariantKey>>(
    () => new Set(initial),
  );
  return (
    // Escape anywhere in the editor cancels it, as in the sheet's editors.
    // eslint-disable-next-line jsx-a11y/no-noninteractive-element-interactions
    <form
      className="sheet-editor"
      aria-label={t('variants.fix')}
      onSubmit={(e) => {
        e.preventDefault();
        void onSave(VARIANTS.filter((v) => picked.has(v)));
      }}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === 'Escape') {
          e.preventDefault();
          onCancel();
        }
      }}
    >
      <fieldset className="variant-editor">
        <legend className="sr-only">{t('variants.title')}</legend>
        {VARIANTS.map((v, i) => (
          <label key={v} className="variant-editor__opt">
            <Checkbox
              // eslint-disable-next-line jsx-a11y/no-autofocus -- opened to pick labels
              autoFocus={i === 0}
              checked={picked.has(v)}
              onCheckedChange={(on) => {
                const next = new Set(picked);
                if (on === true) next.add(v);
                else next.delete(v);
                setPicked(next);
              }}
            />
            {t(`variants.${v}`)}
          </label>
        ))}
      </fieldset>
      <div className="sheet-editor__actions">
        <Button type="submit" size="sm" variant="primary" disabled={busy}>
          {t('variants.save')}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={onCancel}>
          {t('player.cancel')}
        </Button>
      </div>
    </form>
  );
}
