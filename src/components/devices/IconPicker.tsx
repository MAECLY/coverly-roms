import { ChevronDown } from 'lucide-react';
import type { JSX } from 'react';

import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useT } from '@/i18n/useT';
import { DEVICE_ICONS, HANDHELD } from '@/lib/devices';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { DeviceIcon } from './DeviceIcon';

export function IconPicker({
  value,
  onChange,
}: {
  value: string;
  onChange(icon: string): void;
}): JSX.Element {
  const t = useT();
  const names = useMyLibraryStore((s) => s.systemNames);
  const name = (id: string) =>
    id === HANDHELD ? t('devices.icon.handheld') : (names[id] ?? id);
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="outline"
          className="justify-self-start"
          aria-label={`${t('devices.icon.label')}: ${name(value)}`}
        >
          <DeviceIcon icon={value} />
          <ChevronDown aria-hidden />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="max-h-72 overflow-auto">
        <DropdownMenuRadioGroup value={value} onValueChange={onChange}>
          {DEVICE_ICONS.map((id) => (
            <DropdownMenuRadioItem key={id} value={id}>
              <DeviceIcon icon={id} />
              {name(id)}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
