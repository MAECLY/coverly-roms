import { Pencil, Undo2 } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

import { Button } from '@/components/ui/button';
import { useT } from '@/i18n/useT';
import type { FieldValueView, SheetFieldView } from '@/ipc/types';
import { SOURCE_NAMES, sourceBehind } from '@/lib/sheet';

import { Tip } from '../Tip';
import { FieldEditor } from './FieldEditor';
import { useFieldLabel, useFieldText } from './fieldLabel';
import { OriginBadge } from './OriginBadge';

/**
 * One fact of the sheet as a `dt`/`dd` pair (spec §8.2): the value, where
 * it came from, «Editar {campo}» and, on the person's own value, «Volver a
 * {fuente}» (or «Quitar tu valor» when no source has one). A description
 * longer than four lines folds behind «Mostrar más».
 */
export function SheetField({
  field,
  editable,
  busy,
  onSave,
  onRevert,
  fold = true,
}: {
  field: SheetFieldView;
  /** A long description folds behind «Mostrar más» (the panel). */
  fold?: boolean;
  editable: boolean;
  busy: boolean;
  onSave(value: FieldValueView): Promise<boolean>;
  onRevert(): Promise<boolean>;
}) {
  const t = useT();
  const labelOf = useFieldLabel();
  const textOf = useFieldText();
  const [editing, setEditing] = useState(false);
  const pencil = useRef<HTMLButtonElement>(null);
  const wasEditing = useRef(false);
  // Saving or cancelling hands the focus back to «Editar».
  useEffect(() => {
    if (wasEditing.current && !editing) pencil.current?.focus();
    wasEditing.current = editing;
  }, [editing]);
  const [open, setOpen] = useState(false);
  const label = labelOf(field);
  const behind = field.edited ? sourceBehind(field) : null;
  const long =
    fold &&
    field.field === 'description' &&
    field.value?.kind === 'text' &&
    field.value.text.length > 220;

  if (editing)
    return (
      <>
        <dt className="sheet-row__label">{label}</dt>
        <dd className="sheet-row__value sheet-row__value--editing">
          <FieldEditor
            field={field.field}
            qualifier={field.qualifier}
            label={label}
            value={field.value}
            busy={busy}
            onSave={async (v) => {
              const ok = await onSave(v);
              if (ok) setEditing(false);
              return ok;
            }}
            onCancel={() => setEditing(false)}
          />
        </dd>
      </>
    );

  const revertLabel = behind
    ? t('sheet.revertTo', { source: SOURCE_NAMES[behind.source] })
    : t('sheet.removeMine');

  return (
    <>
      <dt className="sheet-row__label">{label}</dt>
      <dd
        className="sheet-row__value"
        data-edited={field.edited ? 'true' : undefined}
      >
        <span
          className="sheet-row__text"
          data-field={field.field}
          data-folded={long && !open ? 'true' : undefined}
        >
          {field.value ? (
            textOf(field)
          ) : (
            <span className="text-cr-text-secondary">
              {field.edited ? t('sheet.emptyByChoice') : '—'}
            </span>
          )}
        </span>
        {long && (
          <button
            type="button"
            className="sheet-row__more"
            aria-expanded={open}
            onClick={() => setOpen((o) => !o)}
          >
            {open ? t('sheet.showLess') : t('sheet.showMore')}
          </button>
        )}
        <span className="sheet-row__meta">
          <OriginBadge field={field} />
          {editable && (
            <>
              {field.value === null && !field.edited ? (
                <Button
                  ref={pencil}
                  variant="ghost"
                  size="sm"
                  aria-label={t('sheet.addIn', { field: label })}
                  disabled={busy}
                  onClick={() => setEditing(true)}
                >
                  {t('sheet.add')}
                </Button>
              ) : (
                <Tip content={t('sheet.edit', { field: label })}>
                  <Button
                    ref={pencil}
                    variant="ghost"
                    size="icon-sm"
                    className="sheet-row__action"
                    aria-label={t('sheet.edit', { field: label })}
                    disabled={busy}
                    onClick={() => setEditing(true)}
                  >
                    <Pencil aria-hidden />
                  </Button>
                </Tip>
              )}
              {field.edited && (
                <Tip content={revertLabel}>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    className="sheet-row__action"
                    aria-label={revertLabel}
                    disabled={busy}
                    onClick={() => void onRevert()}
                  >
                    <Undo2 aria-hidden />
                  </Button>
                </Tip>
              )}
            </>
          )}
        </span>
      </dd>
    </>
  );
}
