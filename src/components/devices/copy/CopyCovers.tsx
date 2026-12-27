import { Image } from 'lucide-react';
import { useContext, useId, type JSX } from 'react';

import { Alert } from '@/components/ui/alert';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceCopyPlan } from '@/ipc/types';
import { counted } from '@/lib/storage';
import { useDeviceCopyStore } from '@/stores/deviceCopyStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { CheckLine } from '../CheckLine';
import { picturesText, systemsText } from './copyText';

/** What happens with the covers of the games: how many go, which ones stay
 * out and why, and the ones that go only if the user says so. */
export function CopyCovers({
  plan,
  alone,
}: {
  plan: DeviceCopyPlan['plan'];
  /** No game goes: how many covers do is said above. */
  alone: boolean;
}): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const names = useMyLibraryStore((s) => s.systemNames);
  const { art, lists, bad_lists: bad, unsaved_lists: unsaved } = plan;
  const all = useDeviceCopyStore((s) => s.allCovers);
  const say = (key: string, vars = {}) => t(`devices.copy.covers.${key}`, vars);
  const count = (key: 'taken' | 'without' | 'offered') =>
    art[key] > 0
      ? counted(t, `devices.copy.covers.${key}`, art[key], locale)
      : null;
  const go = art.covers + art.others;
  const asks = art.offered > 0 || all;
  const says = go + art.taken + art.without + bad.length + unsaved.length > 0;
  if (!says && !asks && art.none === null) return null;
  return (
    <section aria-labelledby={id} className="copy-covers">
      <Image aria-hidden size={18} />
      <div>
        <h3 id={id}>{say('title')}</h3>
        {art.none ? (
          <p>{say(`none.${art.none}`)}</p>
        ) : (
          <>
            {go > 0 && !alone && (
              <p>
                <strong>
                  {say(go === 1 ? 'goOne' : 'go', {
                    what: picturesText(t, art, locale),
                  })}
                </strong>
              </p>
            )}
            {lists.length > 0 && <p>{say('list')}</p>}
            {plan.console_unseen && (
              <Alert variant="warning">{say('consoleUnseen')}</Alert>
            )}
            {unsaved.length > 0 && (
              <Alert variant="warning">
                {say('unsavedList', {
                  systems: systemsText(unsaved, names, locale),
                })}
              </Alert>
            )}
            {bad.length > 0 && (
              <p>
                {say('badList', { systems: systemsText(bad, names, locale) })}
              </p>
            )}
            {(['taken', 'without'] as const).map(
              (k) => count(k) && <p key={k}>{count(k)}</p>,
            )}
            {asks && (
              <CheckLine
                label={say('missing')}
                hint={count('offered')}
                checked={all}
                onChange={(on) =>
                  void useDeviceCopyStore.getState().setAllCovers(on)
                }
              />
            )}
          </>
        )}
      </div>
    </section>
  );
}
