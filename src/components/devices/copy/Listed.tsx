import { useState, type JSX, type ReactNode } from 'react';

import { Button } from '@/components/ui/button';
import { useT } from '@/i18n/useT';

/** Lines drawn at first, and with each «Ver más». */
const PAGE = 100;

/** Some games, a page at a time. */
export function Games<T>({
  label,
  items,
  row,
}: {
  /** The accessible name of the list. */
  label: string;
  items: readonly T[];
  row(item: T, at: number): ReactNode;
}): JSX.Element {
  const t = useT();
  const [shown, setShown] = useState(PAGE);
  const left = items.length - shown;
  return (
    <>
      <ul aria-label={label} className="copy-list__games">
        {items.slice(0, shown).map((item, at) => (
          <li key={at}>{row(item, at)}</li>
        ))}
      </ul>
      {left > 0 && (
        <Button size="sm" onClick={() => setShown(shown + PAGE)}>
          {t('devices.copy.more', { n: Math.min(PAGE, left) })}
        </Button>
      )}
    </>
  );
}

/** A line that opens a list of games. */
export function Listed<T>({
  title,
  aside,
  label,
  open: first = false,
  items,
  row,
}: {
  title: ReactNode;
  aside?: ReactNode;
  label: string;
  open?: boolean;
  items: readonly T[];
  row(item: T, at: number): ReactNode;
}): JSX.Element {
  const t = useT();
  const [open, setOpen] = useState(first);
  const see = t(`devices.copy.${items.length === 1 ? 'seeOne' : 'see'}`);
  return (
    <div className="copy-list">
      <div className="copy-list__head">
        <span className="min-w-0">{title}</span>
        {aside}
        <Button
          variant="link"
          size="sm"
          aria-expanded={open}
          aria-label={open ? undefined : `${see}: ${label}`}
          onClick={() => setOpen(!open)}
        >
          {open ? t('devices.copy.hide') : see}
        </Button>
      </div>
      {open && <Games label={label} items={items} row={row} />}
    </div>
  );
}
