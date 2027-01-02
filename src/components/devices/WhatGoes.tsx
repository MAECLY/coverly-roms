/**
 * «Qué se lleva» (devices spec §11.5): what a device says of everything
 * that goes on it. Games answer apart in the panel and in their sheet.
 */
import { ChevronDown, ChevronRight } from 'lucide-react';
import {
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  type JSX,
  type ReactNode,
} from 'react';

import { CheckLine } from '@/components/devices/CheckLine';
import { FollowDialog } from '@/components/devices/FollowDialog';
import { Matrix } from '@/components/devices/Matrix';
import { SpaceBar } from '@/components/devices/SpaceBar';
import { TemplateMenu } from '@/components/devices/TemplateMenu';
import { Alert } from '@/components/ui/alert';
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { NativeSelect } from '@/components/ui/select';
import { useReturnFocus } from '@/components/ui/useReturnFocus';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { errorKey } from '@/ipc/errors';
import type {
  DeviceCard,
  DeviceOwnAnswer,
  DeviceResolved,
  DeviceSpace,
  DeviceSystemAnswers,
  DeviceSystemEmulator,
} from '@/ipc/types';
import {
  collectionName,
  MATRIX_PARTS,
  ownText,
  partText,
} from '@/lib/deviceChoice';
import { counted } from '@/lib/storage';
import { useDeviceAnswersStore } from '@/stores/deviceAnswersStore';
import type { OpenRows } from '@/stores/devicesStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

/** The games with their own answer are listed so many at a time. */
const PAGE = 50;

export function WhatGoes({
  device,
  rows,
}: {
  device: DeviceCard;
  rows: OpenRows | null;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const say = (key: string, vars = {}) => t(`devices.goes.${key}`, vars);
  const { answers, saving, whole, error } = useDeviceAnswersStore();
  const store = useDeviceAnswersStore.getState;
  const [following, setFollowing] = useState(false);
  const [extras, setExtras] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const id = useId();
  const name = device.nickname;
  /** Which of the own answers was taken away, by its place. */
  const gone = useRef<number | null>(null);
  const ownList = answers;
  // Its button goes when it is stored: the keys pass to the next one.
  useEffect(() => {
    if (gone.current === null || !ownList) return;
    const at = gone.current;
    gone.current = null;
    if (document.activeElement !== document.body) return;
    const backs = heading.current
      ?.closest('.goes')
      ?.querySelectorAll<HTMLElement>('.goes__own button');
    (backs?.[Math.min(at, backs.length - 1)] ?? heading.current)?.focus();
  }, [ownList]);

  useEffect(() => {
    void store().open(device.id);
    heading.current?.focus();
    return () => store().close();
  }, [device.id, store]);

  const followed = rows?.followed ?? [];
  const saidBySystem = (answers?.systems ?? []).filter(
    (s) => !s.goes || s.own.length > 0,
  );
  const isExtra = (part: string) => part.startsWith('extras:');
  const inMatrix = (part: string) =>
    (MATRIX_PARTS as readonly string[]).includes(part);
  const line = ([part, says]: [string, DeviceResolved]) => (
    <PartLine key={part} part={part} says={says} />
  );

  return (
    <section aria-labelledby={`${id}-title`} className="goes">
      <div className="goes__head">
        <h2 id={`${id}-title`} ref={heading} tabIndex={-1}>
          {say('title')}
        </h2>
        <TemplateMenu name={name} />
      </div>
      {error && (
        <Alert variant="danger">
          {t(errorKey(error.code), { detail: error.detail ?? '' })}
        </Alert>
      )}
      {answers && (
        <>
          <div className="goes__which">
            <h3 id={`${id}-which`}>{say('which')}</h3>
            <RadioGroup
              orientation="horizontal"
              aria-labelledby={`${id}-which`}
              value={answers.take_all ? 'whole' : 'chosen'}
              onValueChange={(v) =>
                void (v === 'whole'
                  ? store().askWhole()
                  : store().takeWhole(false))
              }
            >
              {(['chosen', 'whole'] as const).map((v) => (
                <span key={v} className="flex items-center gap-2">
                  <RadioGroupItem id={`${id}-${v}`} value={v} />
                  <label htmlFor={`${id}-${v}`}>{say(v)}</label>
                </span>
              ))}
            </RadioGroup>
            {answers.take_all && (
              <p className="device-note">{say('wholeHint', { name })}</p>
            )}
            <h3>{say('follows')}</h3>
            <p className="goes__follows">
              <span>
                {followed.length === 0
                  ? say('followsNone')
                  : new Intl.ListFormat(locale).format(
                      followed.map((c) => collectionName(t, c)),
                    )}
              </span>
              <Button
                size="sm"
                disabled={!rows}
                onClick={() => setFollowing(true)}
              >
                {say('change')}
              </Button>
            </p>
          </div>

          <div role="group" aria-labelledby={`${id}-each`}>
            <h3 id={`${id}-each`}>{say('each')}</h3>
            <Matrix device={device} answers={answers} rows={rows} />
            <CheckLine
              label={say('ra')}
              hint={say('raHint')}
              checked={answers.prefer_ra}
              onChange={(on) => void store().preferRa(on)}
            />
          </div>

          <div role="group" aria-labelledby={`${id}-later`}>
            <h3 id={`${id}-later`}>{say('later')}</h3>
            <p className="device-note">{say('notYet')}</p>
            <div className="goes__lines">
              {answers.parts
                .filter(([p]) => !isExtra(p) && !inMatrix(p))
                .map(line)}
              <div className="goes__line">
                <Button
                  variant="ghost"
                  size="sm"
                  className="goes__extras"
                  aria-expanded={extras}
                  onClick={() => setExtras((v) => !v)}
                >
                  {extras ? (
                    <ChevronDown aria-hidden />
                  ) : (
                    <ChevronRight aria-hidden />
                  )}
                  {say('extras')}
                </Button>
              </div>
              {extras && answers.parts.filter(([p]) => isExtra(p)).map(line)}
              <Dash name={say('saves')}>{say('savesLater')}</Dash>
            </div>
          </div>

          {answers.emulators.length > 0 && (
            <div role="group" aria-labelledby={`${id}-emulators`}>
              <h3 id={`${id}-emulators`}>{say('emulators')}</h3>
              <div className="goes__lines">
                {answers.emulators.map((s) => (
                  <EmulatorLine key={s.system_id} system={s} device={device} />
                ))}
              </div>
            </div>
          )}

          {(answers.own.length > 0 || saidBySystem.length > 0) && (
            <OwnAnswers
              own={answers.own}
              systems={saidBySystem}
              name={name}
              onForget={(at) => {
                gone.current = at;
              }}
            />
          )}
        </>
      )}
      {!answers && !error && (
        <div
          role="status"
          aria-label={t('devices.loading')}
          className="storage-skeleton"
        >
          <span />
          <span />
          <span />
        </div>
      )}
      <span role="status" className="sr-only">
        {saving ? say('saving') : ''}
      </span>
      {whole && rows && <AskWhole space={whole} device={device} rows={rows} />}
      {following && (
        <FollowDialog
          name={name}
          followed={followed.map((c) => c.id)}
          onClose={() => setFollowing(false)}
        />
      )}
    </section>
  );
}

/** One part: whether it goes, who said so, and the way back. */
function PartLine({
  part,
  says,
}: {
  part: string;
  says: DeviceResolved;
}): JSX.Element {
  const t = useT();
  const say = (key: string, vars = {}) => t(`devices.goes.${key}`, vars);
  const { say: answer } = useDeviceAnswersStore.getState();
  const name = partText(t, part);
  const tick = useRef<HTMLButtonElement>(null);
  const own = says.from === 'device';
  const from = say(own ? 'from.device' : 'from.normal');
  const on = says.take !== 'no';
  const label = (value: string) =>
    say('name', { part: name, value: say(`take.${value}`), from });
  return (
    <div className="goes__line" data-own={own || undefined}>
      <Checkbox
        ref={tick}
        aria-label={label(says.take)}
        checked={on}
        onCheckedChange={() => void answer(part, on ? 'no' : 'all')}
      />
      <span className="goes__part">{name}</span>
      <span className="goes__value">{say(`take.${says.take}`)}</span>
      <span className="goes__from">{from}</span>
      {own && (
        <Button
          variant="link"
          size="sm"
          aria-label={say('backOf', { part: name })}
          onClick={() => {
            // It goes when it is stored.
            tick.current?.focus();
            void answer(part, null);
          }}
        >
          {say('back')}
        </Button>
      )}
    </div>
  );
}

/** What cannot be chosen, and why. */
function Dash({
  name,
  children,
}: {
  name: string;
  children: ReactNode;
}): JSX.Element {
  return (
    <div className="goes__line">
      <span aria-hidden className="choice-all__dash">
        –
      </span>
      <span className="goes__part">{name}</span>
      <span className="goes__why">{children}</span>
    </div>
  );
}

function EmulatorLine({
  system: s,
  device,
}: {
  system: DeviceSystemEmulator;
  device: DeviceCard;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const system = useMyLibraryStore(
    (l) => l.systemNames[s.system_id] ?? s.system_id,
  );
  return (
    <div className="goes__line goes__line--emulator">
      <span className="goes__part">{system}</span>
      <NativeSelect
        size="sm"
        className="w-[12rem]"
        aria-label={t('devices.goes.emulatorOf', { system })}
        value={s.said ?? ''}
        onChange={(e) =>
          void useDeviceAnswersStore
            .getState()
            .sayEmulator(device, s.system_id, e.target.value || null)
        }
      >
        <option value="">{t('devices.goes.emulatorNone')}</option>
        {s.may_be.map(([id, name]) => (
          <option key={id} value={id}>
            {name}
          </option>
        ))}
      </NativeSelect>
      {s.games > 0 && (
        <span className="goes__why">
          {counted(t, 'devices.goes.waiting', s.games, locale)}
        </span>
      )}
    </div>
  );
}

function OwnAnswers({
  own,
  systems,
  name,
  onForget,
}: {
  own: readonly DeviceOwnAnswer[];
  systems: readonly DeviceSystemAnswers[];
  name: string;
  onForget(at: number): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [shown, setShown] = useState(0);
  const names = useMyLibraryStore((l) => l.systemNames);
  const { forget, forgetSystem } = useDeviceAnswersStore.getState();
  // The systems first: each one is for many games.
  const all = [
    ...systems.map((s) => ({
      key: `system:${s.system_id}`,
      title: names[s.system_id] ?? s.system_id,
      text: ownText(t, { refused: !s.goes, parts: s.own, items: 0 }, locale),
      back: () => forgetSystem(s.system_id),
    })),
    ...own.map((o) => ({
      key: o.id,
      title: o.title,
      text: ownText(t, o, locale),
      back: () => forget(o.id),
    })),
  ];
  const title =
    systems.length === 0
      ? counted(t, 'devices.panel.own', own.length, locale)
      : t('devices.goes.ownOf', {
          who: new Intl.ListFormat(locale).format([
            ...(own.length > 0
              ? [counted(t, 'devices.goes.ownGames', own.length, locale)]
              : []),
            counted(t, 'devices.goes.ownSystems', systems.length, locale),
          ]),
        });
  const left = all.length - shown;
  return (
    <div>
      <p className="choice-panel__own">
        <span>{title}</span>
        <Button
          variant="link"
          size="sm"
          aria-expanded={shown > 0}
          onClick={() => setShown(shown > 0 ? 0 : PAGE)}
        >
          {shown > 0
            ? t('devices.goes.hide')
            : counted(t, 'devices.panel.see', all.length, locale)}
        </Button>
      </p>
      {shown > 0 && (
        <ul aria-label={title} className="goes__own">
          {all.slice(0, shown).map((o, at) => (
            <li key={o.key}>
              <span className="truncate">{o.title}</span>
              <span className="goes__why">{o.text}</span>
              <Button
                variant="link"
                size="sm"
                aria-label={t('devices.goes.asDeviceOf', {
                  title: o.title,
                  name,
                })}
                onClick={() => {
                  onForget(at);
                  void o.back();
                }}
              >
                {t('devices.goes.asDevice', { name })}
              </Button>
            </li>
          ))}
        </ul>
      )}
      {shown > 0 && left > 0 && (
        <Button size="sm" onClick={() => setShown(shown + PAGE)}>
          {t('devices.goes.more', { n: Math.min(PAGE, left) })}
        </Button>
      )}
    </div>
  );
}

function AskWhole({
  space,
  device,
  rows,
}: {
  space: DeviceSpace;
  device: DeviceCard;
  rows: OpenRows;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const onCloseAutoFocus = useReturnFocus();
  const { takeWhole, cancelWhole } = useDeviceAnswersStore.getState();
  return (
    <AlertDialog open onOpenChange={(open) => !open && cancelWhole()}>
      <AlertDialogContent onCloseAutoFocus={onCloseAutoFocus}>
        <AlertDialogHeader>
          <AlertDialogTitle>{t('devices.goes.ask.title')}</AlertDialogTitle>
          <AlertDialogDescription>
            {t('devices.goes.ask.body', { name: device.nickname })}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <p className="m-0 text-ui">
          {counted(t, 'devices.goes.ask.games', space.games, locale)}
        </p>
        <SpaceBar
          space={space}
          device={device}
          chosen={1}
          followed={rows.followed}
        />
        <AlertDialogFooter>
          <AlertDialogCancel>{t('devices.form.cancel')}</AlertDialogCancel>
          <AlertDialogAction onClick={() => void takeWhole(true)}>
            {t('devices.goes.ask.confirm')}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

/** The bar stays in view while what goes is being said. */
export function WhatGoesFoot({
  device,
  rows,
}: {
  device: DeviceCard;
  rows: OpenRows;
}): JSX.Element {
  const saving = useDeviceAnswersStore((s) => s.saving);
  return (
    <div className="device-foot goes-foot">
      <SpaceBar
        space={rows.space}
        device={device}
        chosen={rows.chosen}
        followed={rows.followed}
        busy={saving}
      />
    </div>
  );
}
