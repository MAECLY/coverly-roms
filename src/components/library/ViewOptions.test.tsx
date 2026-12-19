import { cleanup, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { DEFAULT_SORT } from '@/lib/sort';
import { DEFAULT_PREFS, VIEW_IDS, type ViewId } from '@/lib/viewPrefs';
import { useLibraryStore } from '@/stores/libraryStore';
import { useViewStore } from '@/stores/viewStore';
import { twoLocationView } from '@/test/twoLocations';

import { ViewOptions } from './ViewOptions';

type Control =
  | 'size'
  | 'density'
  | 'thumb'
  | 'art'
  | 'group'
  | 'sort'
  | 'columns'
  | 'inspector';

const EXPECTED: Record<ViewId, Control[]> = {
  covers: ['size', 'art', 'group', 'sort', 'inspector'],
  details: ['density', 'thumb', 'group', 'columns', 'inspector'],
  columns: ['sort'],
  gallery: ['group', 'sort'],
  mounts: ['group', 'sort', 'inspector'],
  shelves: ['size', 'art', 'group', 'sort', 'inspector'],
  showcase: ['size', 'art', 'inspector'],
};

async function open(view: ViewId) {
  useViewStore.getState().setPrefs({ ...DEFAULT_PREFS, view });
  const user = userEvent.setup();
  render(
    <I18nProvider locale="en">
      <ViewOptions />
    </I18nProvider>,
  );
  await user.click(screen.getByRole('button', { name: 'View options' }));
  const dialog = await screen.findByRole('dialog', { name: 'View options' });
  return { user, dialog };
}

function present(dialog: HTMLElement): Control[] {
  const q = within(dialog);
  const found: Control[] = [];
  if (q.queryByRole('slider', { name: 'Size' })) found.push('size');
  if (q.queryByRole('radiogroup', { name: 'Row density' }))
    found.push('density');
  if (q.queryByRole('radiogroup', { name: 'Thumbnail' })) found.push('thumb');
  if (q.queryByRole('radiogroup', { name: 'Art shown' })) found.push('art');
  if (q.queryByRole('combobox', { name: 'Group by' })) found.push('group');
  if (q.queryByRole('combobox', { name: 'Sort by' })) found.push('sort');
  if (q.queryByRole('group', { name: 'Visible columns' }))
    found.push('columns');
  if (q.queryByRole('switch', { name: 'Details pane' }))
    found.push('inspector');
  return found;
}

describe('ViewOptions', () => {
  beforeEach(() => useViewStore.getState().setSort(DEFAULT_SORT));
  afterEach(() => useViewStore.getState().setPrefs(DEFAULT_PREFS));

  it.each(VIEW_IDS)('shows only the controls that apply to %s', async (v) => {
    const { dialog } = await open(v);
    expect(present(dialog)).toEqual(EXPECTED[v]);
  });

  it('moves the size one stop and names the stop', async () => {
    const { user, dialog } = await open('covers');
    const slider = within(dialog).getByRole('slider', { name: 'Size' });
    expect(slider).toHaveAttribute('aria-valuetext', 'Medium');
    slider.focus();
    await user.keyboard('{ArrowRight}');
    expect(useViewStore.getState().prefs.coverSize).toBe('l');
    expect(slider).toHaveAttribute('aria-valuetext', 'Large');
  });

  it('sets the row density in Details', async () => {
    const { user, dialog } = await open('details');
    await user.click(within(dialog).getByRole('radio', { name: 'Compact' }));
    expect(useViewStore.getState().prefs.density).toBe('compact');
  });

  it('details_offers_thumbnail_radio', async () => {
    const { user, dialog } = await open('details');
    const group = within(dialog).getByRole('radiogroup', { name: 'Thumbnail' });
    expect(within(group).getByRole('radio', { name: 'Cover' })).toBeChecked();
    await user.click(within(group).getByRole('radio', { name: 'Wide cover' }));
    expect(useViewStore.getState().prefs.thumb).toBe('wide');
  });

  it('sets the art shown', async () => {
    const { user, dialog } = await open('covers');
    await user.click(
      within(dialog).getByRole('radio', { name: 'Title screen' }),
    );
    expect(useViewStore.getState().prefs.art).toBe('title');
  });

  it('groups by the chosen key', async () => {
    const { user, dialog } = await open('covers');
    await user.selectOptions(
      within(dialog).getByRole('combobox', { name: 'Group by' }),
      'folder',
    );
    expect(useViewStore.getState().prefs.groupBy).toBe('folder');
  });

  it('shows no grouping as System on Shelves, with no None choice', async () => {
    const { dialog } = await open('shelves');
    const select = within(dialog).getByRole('combobox', { name: 'Group by' });
    expect(select).toHaveValue('system');
    expect(
      within(select)
        .getAllByRole('option')
        .map((o) => (o as HTMLOptionElement).value),
    ).not.toContain('none');
  });

  it('puts missing art first on Shelves', async () => {
    const { user, dialog } = await open('shelves');
    await user.click(
      within(dialog).getByRole('button', { name: 'Missing art first' }),
    );
    expect(useViewStore.getState().prefs.groupBy).toBe('art');
    const button = within(dialog).getByRole('button', {
      name: 'Missing art first',
    });
    expect(button).toHaveAttribute('aria-pressed', 'true');
    await user.click(button);
    expect(useViewStore.getState().prefs.groupBy).toBe('system');
    expect(button).toHaveAttribute('aria-pressed', 'false');
  });

  it('sorts by a key and flips the direction', async () => {
    const { user, dialog } = await open('covers');
    await user.selectOptions(
      within(dialog).getByRole('combobox', { name: 'Sort by' }),
      'size',
    );
    expect(useViewStore.getState().sort).toEqual({ key: 'size', dir: 'asc' });
    const dir = within(dialog).getByRole('button', { name: 'Descending' });
    expect(dir).toHaveAttribute('aria-pressed', 'false');
    await user.click(dir);
    expect(useViewStore.getState().sort).toEqual({ key: 'size', dir: 'desc' });
    expect(dir).toHaveAttribute('aria-pressed', 'true');
  });

  it('names a sort chosen from a Details header in the other views', async () => {
    // Versión and Contenido sort from Details' headers only; the sort is
    // kept when the view changes, and the menu must still say it.
    useViewStore.getState().setSort({ key: 'version', dir: 'desc' });
    const { dialog } = await open('covers');
    const select = within(dialog).getByRole<HTMLSelectElement>('combobox', {
      name: 'Sort by',
    });
    expect(select.value).toBe('version');
    expect(select.selectedOptions[0]).toHaveTextContent('Version');
  });

  it('shows, hides and reorders Details columns; the name stays', async () => {
    const { user, dialog } = await open('details');
    const list = within(dialog).getByRole('group', { name: 'Visible columns' });
    expect(within(list).getByRole('checkbox', { name: 'Name' })).toBeDisabled();
    await user.click(within(list).getByRole('checkbox', { name: 'Thumbnail' }));
    expect(useViewStore.getState().prefs.columns[0]?.id).toBe('thumb');
    await user.click(within(list).getByRole('checkbox', { name: 'Size' }));
    const ids = () => useViewStore.getState().prefs.columns.map((c) => c.id);
    expect(ids()).not.toContain('size');
    await user.click(
      within(list).getByRole('button', { name: 'Move System up' }),
    );
    expect(ids().slice(0, 3)).toEqual(['thumb', 'system', 'name']);
    expect(
      within(list).getByRole('button', { name: 'Move Thumbnail up' }),
    ).toHaveAttribute('aria-disabled', 'true');
  });

  it('keeps the columns in a labelled list', async () => {
    const { dialog } = await open('details');
    const group = within(dialog).getByRole('group', {
      name: 'Visible columns',
    });
    const items = within(within(group).getByRole('list')).getAllByRole(
      'listitem',
    );
    expect(items.length).toBeGreaterThan(1);
  });

  it('keeps focus on a column checkbox as it is shown or hidden', async () => {
    const { user, dialog } = await open('details');
    const list = within(dialog).getByRole('group', { name: 'Visible columns' });
    await user.click(within(list).getByRole('checkbox', { name: 'Size' }));
    expect(document.activeElement).toBe(
      within(list).getByRole('checkbox', { name: 'Size' }),
    );
    await user.keyboard(' ');
    expect(useViewStore.getState().prefs.columns.map((c) => c.id)).toContain(
      'size',
    );
    expect(document.activeElement).toBe(
      within(list).getByRole('checkbox', { name: 'Size' }),
    );
  });

  it('keeps focus on a move button that reaches the end', async () => {
    const { user, dialog } = await open('details');
    const list = within(dialog).getByRole('group', { name: 'Visible columns' });
    const first = useViewStore.getState().prefs.columns[1]!.id;
    const up = within(list).getAllByRole('button', { name: /up$/ })[1]!;
    up.focus();
    await user.keyboard('{Enter}');
    expect(useViewStore.getState().prefs.columns[0]?.id).toBe(first);
    expect(document.activeElement).toBe(up);
    expect(up).toHaveAttribute('aria-disabled', 'true');
    await user.keyboard('{Enter}');
    expect(useViewStore.getState().prefs.columns[0]?.id).toBe(first);
  });

  it('docks the inspector', async () => {
    const { user, dialog } = await open('mounts');
    const sw = within(dialog).getByRole('switch', { name: 'Details pane' });
    await user.click(sw);
    expect(useViewStore.getState().prefs.inspector).toBe(true);
    expect(sw).toBeChecked();
  });
});

describe('ViewOptions group by location (library A.2 D47)', () => {
  afterEach(() => {
    useViewStore.getState().reset();
    useLibraryStore.setState({ view: null });
  });

  it('group_by_location_offered_only_with_two_locations', async () => {
    const { dialog } = await open('covers');
    const group = within(dialog).getByRole('combobox', { name: 'Group by' });
    expect(
      within(group).queryByRole('option', { name: 'Location' }),
    ).toBeNull();
    cleanup();
    useLibraryStore.setState({ view: twoLocationView() });
    const again = await open('covers');
    const group2 = within(again.dialog).getByRole('combobox', {
      name: 'Group by',
    });
    expect(
      within(group2).getByRole('option', { name: 'Location' }),
    ).toBeInTheDocument();
  });
});
