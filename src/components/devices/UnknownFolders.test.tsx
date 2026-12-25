import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, it, vi } from 'vitest';

import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { UnknownFolders } from './UnknownFolders';

it('telling a folder keeps the emulator of the system', async () => {
  useMyLibraryStore.setState({ systemNames: { switch: 'Switch' } });
  const onChange = vi.fn();
  render(
    <UnknownFolders
      folders={['NX']}
      value={[
        {
          system_id: 'switch',
          accepted: null,
          emulator: 'ryujinx',
          folder: null,
        },
      ]}
      onChange={onChange}
      defaultOpen
    />,
  );
  await userEvent.selectOptions(screen.getByRole('combobox'), 'switch');
  expect(onChange).toHaveBeenCalledWith([
    { system_id: 'switch', accepted: null, emulator: 'ryujinx', folder: 'NX' },
  ]);
});
