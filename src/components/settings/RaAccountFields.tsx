import { Check, Eye, EyeOff } from 'lucide-react';
import { useState } from 'react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import { SimpleTooltip } from '@/components/ui/tooltip';
import { useT } from '@/i18n/useT';
import type { IntegrationView } from '@/ipc/types';
import { useSettingsStore } from '@/stores/settingsStore';

import { hintText, settingId } from './Field';

/** The two fields of the RetroAchievements account (spec §8.5): the user
 * name in plain text and the web key masked. Both are sent together by
 * «Guardar y probar»; the key never comes back, and the name is not
 * stored (the keychain keeps the account's id), so the field shows the
 * name of this session's test or stays empty with «Guardado». */
export function RaAccountFields({
  view,
  user,
  secret,
  disabled,
  busy,
  onUser,
  onSecret,
  onSubmit,
  describedBy,
}: {
  view: IntegrationView;
  user: string;
  secret: string;
  disabled: boolean;
  /** A «Guardar y probar» is running: what is sent is what was typed. */
  busy: boolean;
  onUser(v: string): void;
  onSecret(v: string): void;
  /** Enter in either field, when both hold something. */
  onSubmit(): void;
  describedBy?: string | undefined;
}) {
  const t = useT();
  const [shown, setShown] = useState(false);
  const userSet = view.fields.some(
    (f) => f.key === 'retroachievements-user' && f.set,
  );
  const keySet = view.fields.some(
    (f) => f.key === 'retroachievements-api-key' && f.set,
  );
  const userId = 'secret-retroachievements-user';
  const keyId = 'secret-retroachievements-api-key';
  const keyLabel = t('integrations.ra.keyLabel');
  const show = t('integrations.show', { what: keyLabel });
  const ready = Boolean(user.trim() && secret.trim());
  const enter = (e: React.KeyboardEvent) => {
    if (e.key === 'Enter' && ready && !busy) {
      e.preventDefault();
      onSubmit();
    }
  };
  const saved = (on: boolean, input: 'user' | 'api-key', id: string) =>
    on && (
      <p
        id={id}
        className={`${hintText} inline-flex items-center gap-1 [&_svg]:size-3.5 [&_svg]:text-cr-success`}
      >
        <Check aria-hidden />
        {t(`integrations.field.${input}.saved`)}
      </p>
    );
  const describe = (...ids: (string | false | undefined)[]) =>
    ids.filter(Boolean).join(' ') || undefined;

  return (
    <div className="grid max-w-md gap-3">
      <div className="grid gap-1.5">
        <Label
          htmlFor={userId}
          className={disabled ? 'text-cr-text-disabled' : ''}
        >
          {t('integrations.field.user.label')}
        </Label>
        {/* As wide as the key's input beside its «Mostrar» button. */}
        <div className="flex items-center gap-1">
          <Input
            id={userId}
            name="integration-retroachievements-user"
            autoComplete="username"
            spellCheck={false}
            value={user}
            disabled={disabled}
            readOnly={busy}
            aria-describedby={describe(
              describedBy,
              userSet && `${userId}-saved`,
            )}
            onChange={(e) => onUser(e.target.value)}
            onKeyDown={enter}
          />
          <span aria-hidden className="size-8 shrink-0" />
        </div>
        {saved(userSet && !user, 'user', `${userId}-saved`)}
      </div>
      <div className="grid gap-1.5">
        <Label
          htmlFor={keyId}
          className={disabled ? 'text-cr-text-disabled' : ''}
        >
          {keyLabel}
        </Label>
        <div className="flex items-center gap-1">
          <Input
            id={keyId}
            name="integration-retroachievements-api-key"
            type={shown && secret ? 'text' : 'password'}
            mono
            autoComplete="off"
            spellCheck={false}
            value={secret}
            disabled={disabled}
            readOnly={busy}
            aria-describedby={describe(describedBy, keySet && `${keyId}-saved`)}
            onChange={(e) => {
              onSecret(e.target.value);
              if (!e.target.value) setShown(false);
            }}
            onKeyDown={enter}
          />
          <SimpleTooltip content={show}>
            <Button
              variant="ghost"
              size="icon"
              aria-label={show}
              aria-pressed={shown}
              aria-controls={keyId}
              disabled={disabled || !secret}
              onClick={() => setShown((v) => !v)}
            >
              {shown && secret ? <EyeOff aria-hidden /> : <Eye aria-hidden />}
            </Button>
          </SimpleTooltip>
        </div>
        {saved(keySet, 'api-key', `${keyId}-saved`)}
      </div>
    </div>
  );
}

/** «Activar logros» and «Mostrar los iconos de los logros»: the two
 * achievement settings, applied at once. Achievements turn on only with
 * an account stored; they can always be turned off. */
export function RaSwitches({ ready }: { ready: boolean }) {
  const t = useT();
  const a = useSettingsStore((s) => s.settings?.sources.achievements);
  const update = useSettingsStore((s) => s.update);
  const onId = settingId('sources.achievements.retroachievements');
  const badgesId = settingId('sources.achievements.show_badges');
  if (!a) return null;
  const set = (patch: Partial<typeof a>) =>
    void update({ sources: { achievements: { ...a, ...patch } } });
  return (
    <div className="flex flex-wrap items-center gap-x-6 gap-y-2">
      <div className="flex items-center gap-2.5">
        <Switch
          id={onId}
          name="integration-retroachievements-enabled"
          checked={a.retroachievements}
          disabled={!a.retroachievements && !ready}
          onCheckedChange={(on) => set({ retroachievements: on })}
        />
        <Label htmlFor={onId} className="font-normal">
          {t('integrations.ra.enable')}
        </Label>
      </div>
      <div className="flex items-center gap-2.5">
        <Switch
          id={badgesId}
          name="integration-retroachievements-badges"
          checked={a.show_badges}
          onCheckedChange={(on) => set({ show_badges: on })}
        />
        <Label htmlFor={badgesId} className="font-normal">
          {t('integrations.ra.showBadges')}
        </Label>
      </div>
    </div>
  );
}
