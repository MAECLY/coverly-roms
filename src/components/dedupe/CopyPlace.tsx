import type { JSX } from 'react';

import { useMemberPlace } from '@/components/dedupe/planLocations';
import type { MemberView } from '@/ipc/dedupeTypes';

/** The location a copy is in, when the plan looks at more than one. */
export function CopyPlace({
  member,
}: {
  member: MemberView;
}): JSX.Element | null {
  const { label } = useMemberPlace(member);
  return label ? <span className="dup-row__place">{label}</span> : null;
}
