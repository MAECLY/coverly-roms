import { CircleAlert, CircleCheck, X } from 'lucide-react';
import { useContext, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { useDeviceCopyStore } from '@/stores/deviceCopyStore';
import { useNavStore } from '@/stores/navStore';

import { copyText, endedWell } from './copyText';

import '@/components/storage/storage.css';

/** How the copy goes, while its panel is closed. */
export function CopyLine({ className }: { className: string }): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const view = useDeviceCopyStore((s) => s.view)!;
  const n = new Intl.NumberFormat(locale);
  const ended = view.state === 'ended';
  const well = ended && endedWell(view);
  const ejected = useDeviceCopyStore((s) => s.ejected === view.id);
  const Icon = well ? CircleCheck : CircleAlert;
  return (
    <div role="status" className={className}>
      {ended ? (
        <Icon
          aria-hidden
          className={`size-4 shrink-0 ${well ? 'text-cr-success' : 'text-cr-manila-text'}`}
        />
      ) : (
        <Spinner size="sm" decorative />
      )}
      <span className="truncate">{copyText(t, view, locale, { ejected })}</span>
      {!ended && view.game > 0 && (
        // Not read out on every game.
        <span aria-hidden className="tabular-nums text-cr-text-secondary">
          {t('devices.copy.count', {
            n: n.format(view.game),
            total: n.format(view.games),
          })}
        </span>
      )}
      <Button
        size="sm"
        onClick={() => {
          useNavStore.getState().openDevice(view.id);
          useDeviceCopyStore.getState().show(view.id);
        }}
      >
        {t('devices.copy.show')}
      </Button>
      {ended && (
        <Button
          size="icon-sm"
          variant="ghost"
          aria-label={t('devices.copy.dismiss')}
          onClick={() => useDeviceCopyStore.getState().dismiss()}
        >
          <X aria-hidden />
        </Button>
      )}
    </div>
  );
}

/** Over whatever screen shows; the one of a device has its own line. */
export function CopyHost(): JSX.Element | null {
  const view = useDeviceCopyStore((s) => s.view);
  const screen = useNavStore((s) => s.screen);
  return view && screen !== 'device' ? (
    <CopyLine className="storage-job" />
  ) : null;
}
