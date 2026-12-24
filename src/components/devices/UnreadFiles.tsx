/** The files whose content the last read could not learn. */
import { useContext, useState, type JSX } from 'react';

import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { counted } from '@/lib/storage';

/** Paths listed, at most: a failing card can have thousands. */
const SHOWN = 100;

export function UnreadFiles({
  of,
  files,
}: {
  of: 'card' | 'library';
  files: string[];
}): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [listed, setListed] = useState(false);
  if (files.length === 0) return null;
  const more = files.length - SHOWN;
  return (
    <Alert variant="warning">
      <p className="m-0">
        {counted(t, `devices.unread.${of}`, files.length, locale)}
      </p>
      {listed && (
        <ul className="m-0 list-none p-0 font-mono text-caption">
          {files.slice(0, SHOWN).map((f) => (
            <li key={f} className="break-all">
              {f}
            </li>
          ))}
          {more > 0 && (
            <li>{counted(t, 'devices.unread.more', more, locale)}</li>
          )}
        </ul>
      )}
      <div className="mt-1.5">
        <Button
          size="sm"
          variant="outline"
          aria-expanded={listed}
          onClick={() => setListed((v) => !v)}
        >
          {t(listed ? 'devices.unread.hide' : 'devices.unread.see')}
        </Button>
      </div>
    </Alert>
  );
}
