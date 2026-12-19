import { ExternalLink, Pencil, Undo2 } from 'lucide-react';
import { useEffect, useId, useRef, useState, type FormEvent } from 'react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import type { ExtIdView, GameIdKind } from '@/ipc/types';
import { ID_KIND_NAMES, SOURCE_NAMES, validExtId } from '@/lib/sheet';

import { Tip } from '../Tip';

function IdEditor({
  kind,
  value,
  busy,
  onSave,
  onCancel,
}: {
  kind: GameIdKind;
  value: string | null;
  busy: boolean;
  onSave(value: string): Promise<boolean>;
  onCancel(): void;
}) {
  const t = useT();
  const errId = useId();
  const site = ID_KIND_NAMES[kind];
  const [text, setText] = useState(value ?? '');
  const [bad, setBad] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.focus(), []);
  async function save(e: FormEvent) {
    e.preventDefault();
    const checked = validExtId(kind, text);
    if (!checked) {
      setBad(true);
      input.current?.focus();
      return;
    }
    await onSave(checked);
  }
  return (
    <form className="sheet-editor" onSubmit={(e) => void save(e)}>
      <Input
        ref={input}
        size="sm"
        mono
        aria-label={t('sheet.extId.value', { site })}
        aria-invalid={bad || undefined}
        aria-describedby={bad ? errId : undefined}
        value={text}
        disabled={busy}
        onChange={(e) => {
          setBad(false);
          setText(e.target.value);
        }}
        onKeyDown={(e) => {
          if (e.key === 'Escape') {
            e.preventDefault();
            e.stopPropagation();
            onCancel();
          }
        }}
      />
      {bad && (
        <p id={errId} role="alert" className="sheet-editor__error">
          {t('sheet.extId.invalid', { site })}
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

function IdRow({
  id,
  editable,
  busy,
  onSave,
  onRevert,
}: {
  id: ExtIdView;
  editable: boolean;
  busy: boolean;
  onSave(value: string): Promise<boolean>;
  onRevert(): Promise<boolean>;
}) {
  const t = useT();
  const site = ID_KIND_NAMES[id.kind];
  const [editing, setEditing] = useState(false);
  const pencil = useRef<HTMLButtonElement>(null);
  const was = useRef(false);
  useEffect(() => {
    if (was.current && !editing) pencil.current?.focus();
    was.current = editing;
  }, [editing]);
  const origin = id.edited
    ? t('sheet.origin.user')
    : id.origin && id.origin !== 'scan' && id.origin !== 'user'
      ? SOURCE_NAMES[id.origin]
      : null;
  return (
    <div className="sheet-row" data-kind={id.kind}>
      <dt className="sheet-row__label">{site}</dt>
      <dd className="sheet-row__value">
        {editing ? (
          <IdEditor
            kind={id.kind}
            value={id.value}
            busy={busy}
            onSave={async (v) => {
              const ok = await onSave(v);
              if (ok) setEditing(false);
              return ok;
            }}
            onCancel={() => setEditing(false)}
          />
        ) : (
          <>
            <span className="sheet-row__text sheet-id__value">
              {id.value ?? <span className="text-cr-text-secondary">—</span>}
            </span>
            <span className="sheet-row__meta">
              {origin && (
                <span
                  className={
                    id.edited
                      ? 'sheet-origin sheet-origin--user'
                      : 'sheet-origin'
                  }
                >
                  {origin}
                </span>
              )}
              {id.link && id.value && (
                <Tip content={t('sheet.extId.open', { site })}>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    className="sheet-row__action"
                    aria-label={t('sheet.extId.open', { site })}
                    onClick={() =>
                      void getBackend().then((b) =>
                        b.openExtId(id.kind, id.value!),
                      )
                    }
                  >
                    <ExternalLink aria-hidden />
                  </Button>
                </Tip>
              )}
              {editable &&
                (id.value ? (
                  <Tip content={t('sheet.extId.edit', { site })}>
                    <Button
                      ref={pencil}
                      variant="ghost"
                      size="icon-sm"
                      className="sheet-row__action"
                      aria-label={t('sheet.extId.edit', { site })}
                      disabled={busy}
                      onClick={() => setEditing(true)}
                    >
                      <Pencil aria-hidden />
                    </Button>
                  </Tip>
                ) : (
                  <Button
                    ref={pencil}
                    variant="ghost"
                    size="sm"
                    aria-label={t('sheet.addIn', { field: site })}
                    disabled={busy}
                    onClick={() => setEditing(true)}
                  >
                    {t('sheet.add')}
                  </Button>
                ))}
              {editable && id.edited && (
                <Tip content={t('sheet.removeMine')}>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    className="sheet-row__action"
                    aria-label={t('sheet.removeMine')}
                    disabled={busy}
                    onClick={() => void onRevert()}
                  >
                    <Undo2 aria-hidden />
                  </Button>
                </Tip>
              )}
            </span>
          </>
        )}
      </dd>
    </div>
  );
}

/**
 * «Ids externos» (tanda B §8.3): one row per provider with the id, where
 * it came from, «Abrir en {sitio}» when the provider has a public game
 * page (the URL is built in Rust) and an inline editor checked with the
 * provider's id shape before anything is sent.
 */
export function ExtIdsBlock({
  ids,
  editable,
  busy,
  onSave,
  onRevert,
}: {
  ids: ExtIdView[];
  editable: boolean;
  busy: boolean;
  onSave(kind: GameIdKind, value: string): Promise<boolean>;
  onRevert(kind: GameIdKind): Promise<boolean>;
}) {
  return (
    <dl className="sheet-rows sheet-ids">
      {ids.map((id) => (
        <IdRow
          key={id.kind}
          id={id}
          editable={editable}
          busy={busy}
          onSave={(v) => onSave(id.kind, v)}
          onRevert={() => onRevert(id.kind)}
        />
      ))}
    </dl>
  );
}
