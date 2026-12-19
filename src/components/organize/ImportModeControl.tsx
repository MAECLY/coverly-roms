import { TriangleAlert } from 'lucide-react';
import { useId } from 'react';

import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { useT } from '@/i18n/useT';
import type { TransferMode } from '@/ipc/types';

export interface ImportModeControlProps {
  mode: TransferMode;
  /** The folder being imported, named in the move note. */
  source: string;
  /** The backend allows moving out of this source. */
  moveAllowed: boolean;
  disabled?: boolean;
  onChange(mode: TransferMode): void;
}

/**
 * How an import takes the files (library spec D14, §8.4): copying leaves
 * the source as it is (the default); moving empties it, and says so.
 */
export function ImportModeControl({
  mode,
  source,
  moveAllowed,
  disabled = false,
  onChange,
}: ImportModeControlProps) {
  const t = useT();
  const id = useId();
  const options: { value: TransferMode; label: string }[] = [
    { value: 'copy', label: t('organize.import.copy') },
    { value: 'move', label: t('organize.import.move') },
  ];
  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center gap-x-6 gap-y-2">
        <span id={`${id}-how`} className="text-ui font-semibold text-cr-text">
          {t('organize.import.how')}
        </span>
        <RadioGroup
          aria-labelledby={`${id}-how`}
          value={mode}
          disabled={disabled}
          onValueChange={(v) => onChange(v as TransferMode)}
          className="flex flex-wrap gap-x-6 gap-y-2"
        >
          {options.map((o) => (
            <label
              key={o.value}
              className="flex cursor-pointer items-center gap-2 text-ui text-cr-text has-[:disabled]:cursor-not-allowed has-[:disabled]:text-cr-text-disabled"
            >
              <RadioGroupItem
                value={o.value}
                disabled={o.value === 'move' && !moveAllowed}
              />
              {o.label}
            </label>
          ))}
        </RadioGroup>
      </div>
      {mode === 'move' && (
        <p className="m-0 flex items-start gap-2 text-ui text-cr-manila-text">
          <TriangleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
          <span>{t('organize.import.moveNote', { source })}</span>
        </p>
      )}
    </div>
  );
}
