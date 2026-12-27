import { ChevronRight } from 'lucide-react';
import { useContext, useId, useState, type JSX } from 'react';

import { Button } from '@/components/ui/button';

import { LocaleContext } from '@/i18n/core';
import {
  integration,
  integrationDomId,
  integrationName,
} from '@/lib/integrations';
import {
  actionOf,
  attention,
  checkableNow,
  CONNECTION,
  effectOf,
  nameOf,
  notInUse,
  purposeOf,
  rest,
  wordOf,
  type Service,
  type ServiceAction,
  type Texts,
} from '@/lib/services';
import { cn, focusRing } from '@/lib/utils';
import { useIntegrationsStore } from '@/stores/integrationsStore';
import { useNavStore } from '@/stores/navStore';
import { useUpdateStore } from '@/stores/updateStore';

import { ServiceIcon } from './ServiceIcon';
import { connectionTargets } from './useServiceCheck';

const K = 'integrations.status';

/** A notice that was solved while the panel is open: it stays in its
 * place, in the good tone, until the panel closes. */
function solved(id: string, services: readonly Service[]): Service | null {
  if (id !== CONNECTION)
    return services.find((s) => s.id === id && s.group === 'on') ?? null;
  return {
    id,
    kind: 'ok',
    past: false,
    tone: 'good',
    icon: 'check',
    group: 'on',
    status: { state: 'ok' },
  };
}

/** What the services panel says (integration status spec §3.3). */
export function ServiceStatusPanel({
  titleId,
  openerId,
  services,
  texts,
  onCheck,
  onOpenSettings,
}: {
  titleId: string;
  /** The item of the bar: where the focus comes back from Settings. */
  openerId: string;
  services: readonly Service[];
  texts: Texts;
  onCheck: (ids: string[]) => void;
  onOpenSettings?: (() => void) | undefined;
}): JSX.Element {
  const { t } = texts;
  const locale = useContext(LocaleContext);
  const busy = useIntegrationsStore((s) => s.busy);
  const checking = useIntegrationsStore((s) => s.checking);
  const noteId = useId();

  // The notices keep their place while the panel is open.
  const blocks = attention(services);
  const [kept, setKept] = useState<readonly string[]>([]);
  const fresh = blocks.filter((s) => !kept.includes(s.id)).map((s) => s.id);
  if (fresh.length > 0) setKept([...kept, ...fresh]);
  const shown = kept.flatMap((id) => {
    const s = blocks.find((b) => b.id === id) ?? solved(id, services);
    return s ? [s] : [];
  });
  const offline = blocks.some((s) => s.id === CONNECTION);
  const others = rest(services).filter(
    (s) => !shown.some((b) => b.id === s.id),
  );
  const off = notInUse(services);
  const targets = checkableNow(services);
  const list = new Intl.ListFormat(locale, { type: 'conjunction' });

  const details = (id: string) => {
    onOpenSettings?.();
    const card = integration(id);
    useNavStore
      .getState()
      .openSettings(
        'integrations',
        card ? { focus: integrationDomId(card.id) } : undefined,
      );
  };
  const act = (s: Service, action: ServiceAction) => {
    if (action === 'check') return onCheck([s.id]);
    if (action !== 'update') return details(s.id);
    void useUpdateStore.getState().check('manual');
    details('updates');
  };

  return (
    <>
      <h2 id={titleId} className="service-panel__title">
        {t(`${K}.button`)}
      </h2>
      <div className="service-panel__body">
        {shown.map((s) => (
          <Notice
            key={s.id}
            service={s}
            services={services}
            texts={texts}
            busy={busy}
            asking={
              checking !== null && (s.id === CONNECTION || s.id === checking)
            }
            openerId={openerId}
            onAct={act}
          />
        ))}
        {others.length > 0 && (
          <section aria-labelledby={`${titleId}-others`}>
            <h3 id={`${titleId}-others`} className="service-panel__group">
              {t(
                `${K}.group.${offline ? 'known' : shown.length > 0 ? 'others' : 'on'}`,
              )}
            </h3>
            <ul>
              {others.map((s) => (
                <li key={s.id}>
                  <button
                    type="button"
                    data-settings-via={openerId}
                    className={cn('service-row', focusRing)}
                    data-tone={s.tone}
                    onClick={() => details(s.id)}
                  >
                    <ServiceIcon
                      icon={checking === s.id ? 'checking' : s.icon}
                    />
                    <span className="service-row__name">
                      {nameOf(s.id, texts)}
                    </span>{' '}
                    <span className="service-row__state">
                      {checking === s.id
                        ? t(`${K}.checking`)
                        : wordOf(s, texts)}
                      <ChevronRight aria-hidden />
                    </span>{' '}
                    <span className="service-row__text">
                      {purposeOf(s.id, texts)}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          </section>
        )}
        {off.length > 0 && (
          <details className="service-panel__off">
            <summary className={focusRing}>
              {t(`${K}.group.off`, { n: off.length })}
            </summary>
            <ul>
              {off.map((s) => (
                <li key={s.id}>
                  <span>{nameOf(s.id, texts)}</span>{' '}
                  <span className="text-cr-text-secondary">
                    {wordOf(s, texts)}
                  </span>
                </li>
              ))}
            </ul>
          </details>
        )}
      </div>
      <div className="service-panel__footer">
        <p id={noteId}>
          {targets.length > 0
            ? t(`${K}.footer.note`, {
                names: list.format(
                  targets.map((id) => integrationName(integration(id)!, t)),
                ),
              })
            : t(`${K}.footer.none`)}
        </p>
        {targets.length > 0 && (
          <Button
            size="sm"
            variant="outline"
            aria-describedby={noteId}
            aria-disabled={busy || undefined}
            className="aria-disabled:opacity-60"
            onClick={() => {
              if (!busy) onCheck(targets);
            }}
          >
            {t(`${K}.footer.check`)}
          </Button>
        )}
        <Button
          size="sm"
          variant="link"
          className="px-0"
          data-settings-via={openerId}
          onClick={() => {
            onOpenSettings?.();
            useNavStore.getState().openSettings('integrations');
          }}
        >
          {t(`${K}.footer.all`)}
        </Button>
      </div>
    </>
  );
}

/** One thing to look at: what it is, since when, what it affects, and the
 * one button that can change it. */
function Notice({
  service: s,
  services,
  texts,
  busy,
  asking,
  openerId,
  onAct,
}: {
  service: Service;
  services: readonly Service[];
  texts: Texts;
  busy: boolean;
  asking: boolean;
  openerId: string;
  onAct: (s: Service, action: ServiceAction) => void;
}): JSX.Element {
  const { t } = texts;
  const nameId = useId();
  const good = s.group === 'on';
  const net = s.id === CONNECTION;
  const name =
    net && good ? t(`${K}.name.connectionBack`) : nameOf(s.id, texts);
  const action =
    net && connectionTargets(services).length === 0 ? null : actionOf(s);
  const check = action === 'check';
  const word = asking
    ? t(`${K}.checking`)
    : net
      ? good
        ? t(`${K}.word.back`)
        : null
      : wordOf(s, texts);
  return (
    <div
      role="group"
      aria-labelledby={nameId}
      className="service-row service-notice"
      data-tone={good ? 'good' : s.tone}
    >
      <ServiceIcon icon={asking ? 'checking' : s.icon} />
      <span id={nameId} className="service-row__name">
        {name}
      </span>{' '}
      <span className="service-row__state">{word}</span>{' '}
      <span className="service-row__text">
        {good
          ? net
            ? null
            : purposeOf(s.id, texts)
          : effectOf(s, services, texts)}
      </span>
      {action && (
        <Button
          size="sm"
          variant="outline"
          className="service-notice__action aria-disabled:opacity-60"
          aria-label={t(`${K}.action.for`, {
            action: t(`${K}.action.${action}`),
            name,
          })}
          aria-disabled={(check && busy) || undefined}
          {...(!check && { 'data-settings-via': openerId })}
          onClick={() => {
            if (!(check && busy)) onAct(s, action);
          }}
        >
          {t(`${K}.action.${action}`)}
        </Button>
      )}
    </div>
  );
}
