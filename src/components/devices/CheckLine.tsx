import { useId, type JSX } from 'react';

import { Checkbox } from '@/components/ui/checkbox';

/** A tick, what it does, and what comes of it. */
export function CheckLine({
  label,
  hint,
  checked,
  disabled = false,
  onChange,
}: {
  label: string;
  hint?: string | null;
  checked: boolean;
  disabled?: boolean;
  onChange(checked: boolean): void;
}): JSX.Element {
  const id = useId();
  return (
    <div className="device-check">
      <Checkbox
        id={id}
        checked={checked}
        disabled={disabled}
        aria-describedby={hint ? `${id}-hint` : undefined}
        onCheckedChange={(v) => onChange(v === true)}
      />
      <label htmlFor={id}>{label}</label>
      {hint && (
        <p id={`${id}-hint`} className="device-note">
          {hint}
        </p>
      )}
    </div>
  );
}
