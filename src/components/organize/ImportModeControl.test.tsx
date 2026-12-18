import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';

import { ImportModeControl } from './ImportModeControl';

describe('ImportModeControl', () => {
  it('copies by default and notes a move in its own words', async () => {
    const onChange = vi.fn();
    const { rerender } = render(
      <I18nProvider locale="en">
        <ImportModeControl
          mode="copy"
          source="/Volumes/ANBERNIC"
          moveAllowed
          onChange={onChange}
        />
      </I18nProvider>,
    );
    expect(
      screen.getByRole('radio', { name: 'Copy: the source stays as it is' }),
    ).toBeChecked();
    expect(screen.queryByText(/Files will be moved/)).toBeNull();
    await userEvent.click(
      screen.getByRole('radio', { name: 'Move: files leave the source' }),
    );
    expect(onChange).toHaveBeenCalledWith('move');
    rerender(
      <I18nProvider locale="en">
        <ImportModeControl
          mode="move"
          source="/Volumes/ANBERNIC"
          moveAllowed
          onChange={onChange}
        />
      </I18nProvider>,
    );
    expect(
      screen.getByText(
        'Files will be moved from /Volumes/ANBERNIC. You can undo it from the history.',
      ),
    ).toBeInTheDocument();
  });

  it('cannot move out of a read-only source', () => {
    render(
      <I18nProvider locale="en">
        <ImportModeControl
          mode="copy"
          source="/Volumes/RO"
          moveAllowed={false}
          onChange={vi.fn()}
        />
      </I18nProvider>,
    );
    expect(
      screen.getByRole('radio', { name: 'Move: files leave the source' }),
    ).toBeDisabled();
  });
});
