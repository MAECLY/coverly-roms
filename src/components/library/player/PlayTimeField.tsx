import { useId, useState, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { useT } from '@/i18n/useT';
import { formatPlayTime, parsePlayTime } from '@/lib/playTime';

/**
 * Editing «Tiempo» (tanda C §8.2): hours and minutes as `H:MM` (seconds
 * allowed, `H:MM:SS`). Enter saves, Escape cancels; a time that does not
 * read says how to write it.
 */
export function PlayTimeField({
  label,
  seconds,
  busy,
  onSave,
  onCancel,
}: {
  label: string;
  seconds: number | null;
  busy: boolean;
  onSave(seconds: number): Promise<boolean>;
  onCancel(): void;
}): JSX.Element {
  const t = useT();
  const id = useId();
  const [text, setText] = useState(
    seconds === null ? '' : formatPlayTime(seconds),
  );
  const [bad, setBad] = useState(false);

  async function save() {
    const value = parsePlayTime(text);
    if (value === null) {
      setBad(true);
      return;
    }
    await onSave(value);
  }

  return (
    <form
      className="sheet-editor"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <div className="sheet-editor__inputs">
        <Input
          size="sm"
          className="player-time__input"
          // eslint-disable-next-line jsx-a11y/no-autofocus -- opened to type the time
          autoFocus
          inputMode="numeric"
          aria-label={label}
          aria-invalid={bad || undefined}
          aria-describedby={`${id}-hint`}
          placeholder="12:30"
          value={text}
          onChange={(e) => {
            setText(e.target.value);
            setBad(false);
          }}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === 'Escape') {
              e.preventDefault();
              onCancel();
            }
          }}
        />
      </div>
      <p
        id={`${id}-hint`}
        role={bad ? 'alert' : undefined}
        className={bad ? 'sheet-editor__error' : 'sheet-editor__hint'}
      >
        {t('player.playTimeHint', { example: '12:30' })}
      </p>
      <div className="sheet-editor__actions">
        <Button type="submit" size="sm" variant="primary" disabled={busy}>
          {t('player.save')}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={onCancel}>
          {t('player.cancel')}
        </Button>
      </div>
    </form>
  );
}
