import type { JSX } from 'react';

import { SystemIcon } from '@/components/system/SystemIcon';
import { HANDHELD } from '@/lib/devices';

/** A device's own drawing, or the silhouette of a system. The first is
 * ours, in the 3:2 box of the others. */
export function DeviceIcon({
  icon,
  size = 18,
}: {
  icon: string;
  size?: number;
}): JSX.Element {
  if (icon !== HANDHELD) return <SystemIcon systemId={icon} size={size} />;
  return (
    <svg
      aria-hidden
      className="system-icon"
      viewBox="0 0 60 40"
      fill="currentColor"
      style={{ width: size * 1.5, height: size }}
    >
      <path
        fillRule="evenodd"
        d="M9 4h42a8 8 0 0 1 8 8v16a8 8 0 0 1-8 8H9a8 8 0 0 1-8-8V12a8 8 0 0 1 8-8Zm9 5a1.5 1.5 0 0 0-1.5 1.5v19A1.5 1.5 0 0 0 18 31h24a1.5 1.5 0 0 0 1.5-1.5v-19A1.5 1.5 0 0 0 42 9H18ZM7.5 12.5v2.5H5v3h2.5v2.5h3V18H13v-3h-2.5v-2.5h-3ZM9 24.5a2.75 2.75 0 1 0 0 5.5 2.75 2.75 0 0 0 0-5.5Zm42 0a2.75 2.75 0 1 0 0 5.5 2.75 2.75 0 0 0 0-5.5Zm-2-10a1.9 1.9 0 1 0 0 3.8 1.9 1.9 0 0 0 0-3.8Zm4-3.5a1.9 1.9 0 1 0 0 3.8 1.9 1.9 0 0 0 0-3.8Z"
      />
    </svg>
  );
}
