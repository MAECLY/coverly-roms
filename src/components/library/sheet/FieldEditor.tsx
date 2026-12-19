import {
  useEffect,
  useId,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
} from 'react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import { useT } from '@/i18n/useT';
import type { FieldId, FieldValueView } from '@/ipc/types';
import { FIELD_KIND, validValue } from '@/lib/sheet';

/** The editor's text boxes for one value kind. */
interface Draft {
  a: string;
  b: string;
}

function draftOf(v: FieldValueView | null): Draft {
  if (!v) return { a: '', b: '' };
  switch (v.kind) {
    case 'text':
      return { a: v.text, b: '' };
    case 'list':
      return { a: v.items.join(', '), b: '' };
    case 'date':
      return { a: v.date, b: '' };
    case 'players':
      return { a: String(v.min), b: String(v.max) };
    case 'score':
      return { a: String(v.score), b: '' };
    case 'series':
      return { a: v.name, b: v.number ?? '' };
  }
}

/** Whole numbers only: `''`, `1.5` and `2e3` are not players or scores. */
const whole = (s: string) => (/^\d{1,4}$/.test(s.trim()) ? Number(s) : NaN);

function valueOf(field: FieldId, d: Draft): FieldValueView {
  switch (FIELD_KIND[field]) {
    case 'text':
      return { kind: 'text', text: d.a };
    case 'list':
      return { kind: 'list', items: d.a.split(',') };
    case 'date':
      return { kind: 'date', date: d.a.trim() };
    case 'players': {
      const min = whole(d.a);
      // One box filled: a fixed count (`2` → 2–2).
      const max = d.b.trim() === '' ? min : whole(d.b);
      return { kind: 'players', min, max };
    }
    case 'score':
      return { kind: 'score', score: whole(d.a) };
    case 'series':
      return d.b.trim()
        ? { kind: 'series', name: d.a, number: d.b }
        : { kind: 'series', name: d.a };
  }
}

/**
 * One field edited in place (spec §8.1): the row's value becomes inputs,
 * Enter or «Guardar» saves, Escape or «Cancelar» restores. Lists are typed
 * comma-separated. The value is checked with Rust's rules before it is
 * sent; Rust checks it again.
 */
export function FieldEditor({
  field,
  qualifier,
  label,
  value,
  busy,
  onSave,
  onCancel,
}: {
  field: FieldId;
  qualifier: string;
  /** The field's name, for the inputs and the error. */
  label: string;
  value: FieldValueView | null;
  busy: boolean;
  onSave(value: FieldValueView): Promise<boolean>;
  onCancel(): void;
}) {
  const t = useT();
  const id = useId();
  const [draft, setDraft] = useState<Draft>(() => draftOf(value));
  const [bad, setBad] = useState(false);
  const first = useRef<HTMLInputElement & HTMLTextAreaElement>(null);
  const kind = FIELD_KIND[field];
  // The first input takes the focus as the row opens (it replaces the
  // «Editar» button that had it).
  useEffect(() => first.current?.focus(), []);
  const hintKey =
    kind === 'list'
      ? 'sheet.hint.list'
      : kind === 'date'
        ? 'sheet.hint.date'
        : kind === 'players'
          ? 'sheet.hint.players'
          : kind === 'score'
            ? 'sheet.hint.score'
            : null;
  const hintId = `${id}-hint`;
  const errId = `${id}-err`;
  const described = [hintKey ? hintId : null, bad ? errId : null]
    .filter(Boolean)
    .join(' ');

  async function save(e?: FormEvent) {
    e?.preventDefault();
    const checked = validValue(field, qualifier, valueOf(field, draft));
    if (!checked) {
      setBad(true);
      first.current?.focus();
      return;
    }
    setBad(false);
    await onSave(checked);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onCancel();
    }
  }

  const set = (k: keyof Draft) => (s: string) => {
    setBad(false);
    setDraft((d) => ({ ...d, [k]: s }));
  };
  const common = {
    'aria-invalid': bad || undefined,
    'aria-describedby': described || undefined,
    disabled: busy,
    onKeyDown: onKey,
  } as const;

  return (
    <form className="sheet-editor" onSubmit={(e) => void save(e)}>
      <div className="sheet-editor__inputs">
        {field === 'description' ? (
          <Textarea
            ref={first}
            rows={5}
            aria-label={label}
            value={draft.a}
            onChange={(e) => set('a')(e.target.value)}
            {...common}
            onKeyDown={(e) => {
              // A new line in a description is Shift+Enter; Enter saves.
              if (e.key === 'Enter' && !e.shiftKey) void save(e);
              else onKey(e);
            }}
          />
        ) : kind === 'players' ? (
          <>
            <Input
              ref={first}
              size="sm"
              mono
              inputMode="numeric"
              className="sheet-editor__num"
              aria-label={t('sheet.playersMin')}
              value={draft.a}
              onChange={(e) => set('a')(e.target.value)}
              {...common}
            />
            <span aria-hidden>–</span>
            <Input
              size="sm"
              mono
              inputMode="numeric"
              className="sheet-editor__num"
              aria-label={t('sheet.playersMax')}
              value={draft.b}
              onChange={(e) => set('b')(e.target.value)}
              {...common}
            />
          </>
        ) : kind === 'series' ? (
          <>
            <Input
              ref={first}
              size="sm"
              aria-label={t('sheet.seriesName')}
              value={draft.a}
              onChange={(e) => set('a')(e.target.value)}
              {...common}
            />
            <Input
              size="sm"
              className="sheet-editor__num"
              aria-label={t('sheet.hint.seriesNumber')}
              placeholder={t('sheet.hint.seriesNumber')}
              value={draft.b}
              onChange={(e) => set('b')(e.target.value)}
              {...common}
            />
          </>
        ) : (
          <Input
            ref={first}
            size="sm"
            mono={kind === 'date' || kind === 'score'}
            inputMode={kind === 'score' ? 'numeric' : undefined}
            aria-label={label}
            value={draft.a}
            onChange={(e) => set('a')(e.target.value)}
            {...common}
          />
        )}
      </div>
      {hintKey && (
        <p id={hintId} className="sheet-editor__hint">
          {t(hintKey)}
        </p>
      )}
      {bad && (
        <p id={errId} role="alert" className="sheet-editor__error">
          {t('errors.bad-field', { field: label })}
        </p>
      )}
      <div className="sheet-editor__actions">
        <Button type="submit" size="sm" variant="primary" disabled={busy}>
          {t('sheet.save')}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={onCancel}>
          {t('sheet.cancel')}
        </Button>
      </div>
    </form>
  );
}
