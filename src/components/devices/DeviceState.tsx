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
  doing = null,
}: {
  state: State;
  /** What is being done on its card now. */
  doing?: 'copying' | 'removing' | 'changing' | 'bringing' | 'bringBack' | null;
}): JSX.Element {
  const t = useT();
  const Icon = doing !== null || state === 'reading' ? null : ICONS[state];
  return (
    <span className="device-state">
      {Icon ? <Icon aria-hidden /> : <Spinner size="sm" decorative />}
      {t(`devices.state.${doing ?? state}`)}
    </span>
  );
}
