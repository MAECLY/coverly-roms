import { CircleHelp, Plug, Unplug } from 'lucide-react';
import type { JSX } from 'react';

import { Spinner } from '@/components/ui/spinner';
import { useT } from '@/i18n/useT';
import type { DeviceState as State } from '@/ipc/types';

const ICONS = {
  connected: Plug,
  offline: Unplug,
  'needs-answer': CircleHelp,
} as const;

/** The state, always written; its glyph only goes with it. */
export function DeviceState({
  state,
  copying = false,
}: {
  state: State;
  copying?: boolean;
}): JSX.Element {
  const t = useT();
  const Icon = copying || state === 'reading' ? null : ICONS[state];
  return (
    <span className="device-state">
      {Icon ? <Icon aria-hidden /> : <Spinner size="sm" decorative />}
      {t(`devices.state.${copying ? 'copying' : state}`)}
    </span>
  );
}
