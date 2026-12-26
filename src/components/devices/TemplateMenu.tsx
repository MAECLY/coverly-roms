/**
 * «Plantilla» (devices spec V26 and §11.5): a few answers with a name, to
 * start from. What changes is seen before it is applied, and the games that
 * were chosen are the same.
 */
import { ChevronDown } from 'lucide-react';
import { useContext, useId, useState, type JSX } from 'react';

import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { useReturnFocus } from '@/components/ui/useReturnFocus';
import { LocaleContext } from '@/i18n/core';
import { useT, type TFunction } from '@/i18n/useT';
import { errorKey, type BackendError } from '@/ipc/errors';
import type {
  DeviceTake,
  DeviceTemplate,
  DeviceTemplateExceptions,
} from '@/ipc/types';
import { partText, whoText } from '@/lib/deviceChoice';
import { useDeviceAnswersStore } from '@/stores/deviceAnswersStore';

const nameOf = (t: TFunction, of: DeviceTemplate) =>
  of.built_in ? t(`devices.goes.template.${of.id}.name`) : of.name;

/** The window says what went wrong: the panel behind does not repeat it. */
function takeError(): BackendError | null {
  const { error } = useDeviceAnswersStore.getState();
  useDeviceAnswersStore.setState({ error: null });
  return error;
}

export function TemplateMenu({ name }: { name: string }): JSX.Element {
  const t = useT();
  const say = (key: string) => t(`devices.goes.template.${key}`);
  const offers = useDeviceAnswersStore((s) => s.templates);
  /** The template that is seen, or `new`. */
  const [open, setOpen] = useState<string | null>(null);
  const seen = offers?.templates.find((o) => o.id === open);
  const close = () => setOpen(null);
  const item = (o: DeviceTemplate) => (
    <DropdownMenuItem key={o.id} onSelect={() => setOpen(o.id)}>
      <span className="max-w-[18rem] truncate">{nameOf(t, o)}</span>
    </DropdownMenuItem>
  );
  const own = offers?.templates.filter((o) => !o.built_in) ?? [];
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button size="sm" disabled={!offers}>
            {say('open')}
            <ChevronDown aria-hidden />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          {offers?.templates.filter((o) => o.built_in).map(item)}
          {own.length > 0 && <DropdownMenuSeparator />}
          {own.map(item)}
          <DropdownMenuSeparator />
          <DropdownMenuItem onSelect={() => setOpen('new')}>
            {say('save')}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      {open === 'new' && <SaveDialog name={name} onClose={close} />}
      {seen && offers && (
        <ApplyDialog
          template={seen}
          exceptions={offers.exceptions}
          name={name}
          onClose={close}
        />
      )}
    </>
  );
}

function Wrong({ error }: { error: BackendError | null }): JSX.Element | null {
  const t = useT();
  if (!error) return null;
  return (
    <Alert variant="danger">
      {t(errorKey(error.code), { detail: error.detail ?? '' })}
    </Alert>
  );
}

function ApplyDialog({
  template,
  exceptions,
  name,
  onClose,
}: {
  template: DeviceTemplate;
  exceptions: DeviceTemplateExceptions;
  name: string;
  onClose(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const say = (key: string, vars = {}) =>
    t(`devices.goes.template.${key}`, vars);
  const id = useId();
  const onCloseAutoFocus = useReturnFocus();
  const saving = useDeviceAnswersStore((s) => s.saving);
  const [drop, setDrop] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [error, setError] = useState<BackendError | null>(null);
  const { applyTemplate, deleteTemplate } = useDeviceAnswersStore.getState();
  const title = nameOf(t, template);
  const { changes } = template;
  const who = whoText(t, exceptions.systems.length, exceptions.games, locale);
  const demos = changes.find((c) => c.part === 'demo');
  const take = (part: string, value: DeviceTake) =>
    t(
      `devices.goes.take.${part === 'updates' && value === 'all' ? 'every' : value}`,
    );
  async function run(what: Promise<boolean>) {
    setError(null);
    if (await what) onClose();
    else setError(takeError());
  }
  return (
    <Dialog open onOpenChange={(open) => !open && !saving && onClose()}>
      <DialogContent size="md" onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle className="pr-8">
            {deleting ? say('deleteTitle', { title }) : say('title', { title })}
          </DialogTitle>
          <DialogDescription>
            {deleting
              ? say('deleteHint')
              : template.built_in
                ? say(`${template.id}.hint`)
                : say('ownHint')}
          </DialogDescription>
        </DialogHeader>
        <DialogBody className="goes-template">
          {!deleting && (
            <>
              {changes.length === 0 ? (
                <p>{say('same', { name })}</p>
              ) : (
                <div role="group" aria-labelledby={`${id}-changes`}>
                  <h3 id={`${id}-changes`}>{say('changes', { name })}</h3>
                  <ul className="goes-template__changes">
                    {changes.map((c) => (
                      <li key={c.part}>
                        <span>{partText(t, c.part)}</span>
                        <span>
                          {say('change', {
                            before: take(c.part, c.before),
                            after: take(c.part, c.after),
                          })}
                        </span>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
              {who !== '' && (
                <label className="goes-template__drop">
                  <Checkbox
                    aria-describedby={`${id}-who`}
                    checked={drop}
                    onCheckedChange={(on) => setDrop(on === true)}
                  />
                  <span>
                    {say('drop')}
                    <span id={`${id}-who`} className="goes__why">
                      {say(drop ? 'dropped' : 'kept', { who, name })}
                    </span>
                  </span>
                </label>
              )}
              <p className="device-note">
                {say('safe', { name })}
                {demos &&
                  ` ${say(demos.after === 'no' ? 'demosStop' : 'demosGo')}`}
              </p>
            </>
          )}
          <Wrong error={error} />
        </DialogBody>
        <DialogFooter>
          {!template.built_in && !deleting && (
            <Button
              variant="ghost"
              className="mr-auto"
              disabled={saving}
              onClick={() => setDeleting(true)}
            >
              {say('delete')}
            </Button>
          )}
          <Button
            disabled={saving}
            onClick={deleting ? () => setDeleting(false) : onClose}
          >
            {t('devices.form.cancel')}
          </Button>
          {deleting ? (
            <Button
              variant="destructive"
              loading={saving}
              disabled={saving}
              onClick={() => void run(deleteTemplate(template.id))}
            >
              {say('delete')}
            </Button>
          ) : (
            <Button
              variant="primary"
              loading={saving}
              disabled={saving || (changes.length === 0 && !drop)}
              onClick={() => void run(applyTemplate(template.id, drop))}
            >
              {say('apply')}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function SaveDialog({
  name,
  onClose,
}: {
  name: string;
  onClose(): void;
}): JSX.Element {
  const t = useT();
  const say = (key: string, vars = {}) =>
    t(`devices.goes.template.${key}`, vars);
  const id = useId();
  const onCloseAutoFocus = useReturnFocus();
  const saving = useDeviceAnswersStore((s) => s.saving);
  const [text, setText] = useState('');
  const [error, setError] = useState<BackendError | null>(null);
  async function save() {
    setError(null);
    if (await useDeviceAnswersStore.getState().saveTemplate(text.trim()))
      onClose();
    else setError(takeError());
  }
  return (
    <Dialog open onOpenChange={(open) => !open && !saving && onClose()}>
      <DialogContent size="md" onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle className="pr-8">{say('saveTitle')}</DialogTitle>
          <DialogDescription>{say('saveHint', { name })}</DialogDescription>
        </DialogHeader>
        <form
          className="contents"
          onSubmit={(e) => {
            e.preventDefault();
            if (text.trim() !== '' && !saving) void save();
          }}
        >
          <DialogBody className="goes-template">
            <div className="device-field">
              <label htmlFor={id}>{t('devices.form.name')}</label>
              <Input
                id={id}
                value={text}
                maxLength={60}
                aria-invalid={error?.code === 'device-template-exists'}
                onChange={(e) => setText(e.target.value)}
              />
            </div>
            <Wrong error={error} />
          </DialogBody>
          <DialogFooter>
            <Button type="button" disabled={saving} onClick={onClose}>
              {t('devices.form.cancel')}
            </Button>
            <Button
              type="submit"
              variant="primary"
              loading={saving}
              disabled={saving || text.trim() === ''}
            >
              {t('devices.settings.save')}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
