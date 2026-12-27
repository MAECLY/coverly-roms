import {
  Check,
  CircleDashed,
  CircleSlash,
  Clock,
  KeyRound,
  TriangleAlert,
  WifiOff,
  type LucideIcon,
} from 'lucide-react';
import type { JSX } from 'react';

import { Spinner } from '@/components/ui/spinner';
import type { ServiceIcon as Name } from '@/lib/services';

/** One shape per meaning; the dashed circle is only «nobody was asked». */
const ICON: Record<Name, LucideIcon> = {
  warning: TriangleAlert,
  offline: WifiOff,
  key: KeyRound,
  clock: Clock,
  check: Check,
  unchecked: CircleDashed,
  off: CircleSlash,
};

export function ServiceIcon({
  icon,
}: {
  icon: Name | 'checking';
}): JSX.Element {
  if (icon === 'checking')
    return <Spinner size="sm" decorative className="service-icon" />;
  const Icon = ICON[icon];
  return <Icon aria-hidden className="service-icon" data-icon={icon} />;
}
