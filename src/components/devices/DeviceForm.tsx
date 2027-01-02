import { useId, useState, type JSX, type ReactNode } from 'react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { NativeSelect } from '@/components/ui/select';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@/components/ui/toggle-group';
import { useT } from '@/i18n/useT';
import { ANDROID, DEVICE_PROFILES, LINUX, profileName } from '@/lib/devices';
import { shownPath } from '@/lib/shownPath';

import { IconPicker } from './IconPicker';

/** The name and the icon. */
export function NameFields({
  name,
  icon,
  onName,
  onIcon,
}: {
  name: string;
  icon: string;
  onName(name: string): void;
  onIcon(icon: string): void;
}): JSX.Element {
  const t = useT();
  const id = useId();
  return (
    <>
      <div className="device-field">
        <label htmlFor={id}>{t('devices.form.name')}</label>
        <Input
          id={id}
          value={name}
          maxLength={60}
          aria-describedby={`${id}-hint`}
          onChange={(e) => onName(e.target.value)}
        />
        <span id={`${id}-hint`} className="text-cr-text-secondary">
          {t('devices.form.nameHint')}
        </span>
      </div>
      <div className="device-field">
        <span>{t('devices.icon.label')}</span>
        <IconPicker value={icon} onChange={onIcon} />
      </div>
    </>
  );
}

/** «Anbernic» of the list: which of the two it is, is asked. */
const ANY_ANBERNIC = 'anbernic';
type Told = 'yes' | 'no' | 'unknown';

/** «Usa». Anbernic sells consoles with Android and with Linux: choosing it
 * asks which, and null is what it is until there is an answer. */
export function UsesField({
  value,
  android,
  onChange,
  children,
}: {
  value: string | null;
  /** The card has an `Android` folder; undefined: nobody looked. */
  android?: boolean;
  onChange(profile: string | null): void;
  /** Why it is that one. */
  children?: ReactNode;
}): JSX.Element {
  const t = useT();
  const id = useId();
  const [asking, setAsking] = useState(false);
  const [told, setTold] = useState<Told | null>(null);
  const anbernic = value === ANDROID || value === LINUX;
  const others = DEVICE_PROFILES.filter((p) => p !== ANDROID && p !== LINUX);
  const listed = value === null || anbernic || others.includes(value);

  function tell(answer: Told) {
    setTold(answer);
    const runs = answer === 'unknown' ? android : answer === 'yes';
    onChange(runs === undefined ? null : runs ? ANDROID : LINUX);
  }

  return (
    <>
      <div className="device-field">
        <label htmlFor={id}>{t('devices.form.uses')}</label>
        <NativeSelect
          id={id}
          value={value ?? (asking ? ANY_ANBERNIC : '')}
          onChange={(e) => {
            const next = e.target.value;
            setTold(null);
            setAsking(next === ANY_ANBERNIC);
            onChange(next === ANY_ANBERNIC || next === '' ? null : next);
          }}
        >
          {value === null && !asking && (
            <option value="">{t('devices.form.choose')}</option>
          )}
          <option value={ANY_ANBERNIC}>{t('devices.form.anbernic')}</option>
          {anbernic && <option value={value}>{profileName(t, value)}</option>}
          {others.map((p) => (
            <option key={p} value={p}>
              {profileName(t, p)}
            </option>
          ))}
          {!listed && <option value={value}>{profileName(t, value)}</option>}
        </NativeSelect>
        {children && (
          <div className="device-field__wide grid gap-1 text-cr-text-secondary">
            {children}
          </div>
        )}
      </div>
      {asking && (
        <div className="device-field">
          <span />
          <div className="device-field__wide grid justify-items-start gap-2">
            <span id={`${id}-android`} className="font-medium">
              {t('devices.form.android')}
            </span>
            <SegmentedControl
              aria-labelledby={`${id}-android`}
              value={told ?? ''}
              onValueChange={(v) => tell(v as Told)}
            >
              <SegmentedControlItem value="yes">
                {t('devices.form.androidYes')}
              </SegmentedControlItem>
              <SegmentedControlItem value="no">
                {t('devices.form.androidNo')}
              </SegmentedControlItem>
              <SegmentedControlItem value="unknown">
                {t('devices.form.androidUnknown')}
              </SegmentedControlItem>
            </SegmentedControl>
            <p role="status" className="device-note">
              {told !== 'unknown'
                ? t('devices.form.androidHint')
                : android
                  ? t('devices.form.androidSeen')
                  : t('devices.form.androidHow')}
              {told === 'unknown' &&
                android === false &&
                ` ${t('devices.form.androidNone')}`}
            </p>
          </div>
        </div>
      )}
    </>
  );
}

/** A folder with the button that changes it. */
export function FolderField({
  label,
  path,
  change,
  changeLabel,
  onChange,
  note,
  error,
}: {
  label: string;
  path: string;
  change?: string;
  changeLabel?: string;
  onChange?(): void;
  note?: string;
  error?: string | null;
}): JSX.Element {
  return (
    <div className="device-field">
      <span>{label}</span>
      <span className="device-field__path" title={shownPath(path)}>
        {shownPath(path)}
      </span>
      {onChange ? (
        <Button size="sm" aria-label={changeLabel} onClick={onChange}>
          {change}
        </Button>
      ) : (
        note && <span className="text-cr-text-secondary">{note}</span>
      )}
      {error && (
        <span role="alert" className="device-field__wide text-cr-danger">
          {error}
        </span>
      )}
    </div>
  );
}
