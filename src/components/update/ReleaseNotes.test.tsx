import { readFileSync } from 'node:fs';

import { render, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { ReleaseNotes } from './ReleaseNotes';

const show = (text: string) =>
  render(<ReleaseNotes text={text} />).container.firstElementChild!;

describe('ReleaseNotes', () => {
  it('draws the notes of 0.6.2 without any Markdown sign', () => {
    const box = show(
      [
        'One fix, for games that Organize extracts from a `.zip` or `.7z`.',
        '',
        '**If you organized archives with an earlier version:** look in the folder they',
        'came from.',
        '',
        '### Fixed',
        '',
        '- A save or a cover beside an archive that Coverly extracts now goes with the',
        '  game, with its name.',
      ].join('\n'),
    );
    expect(
      screen.getByRole('heading', { name: 'Fixed', level: 3 }),
    ).toBeVisible();
    expect(screen.getByRole('listitem')).toHaveTextContent(
      'A save or a cover beside an archive that Coverly extracts now goes with the game, with its name.',
    );
    expect(screen.getByText('.zip').tagName).toBe('CODE');
    expect(
      screen.getByText('If you organized archives with an earlier version:')
        .tagName,
    ).toBe('STRONG');
    // A line cut at 80 columns is not a line of its own.
    expect(box).toHaveTextContent('look in the folder they came from.');
    expect(box.textContent).not.toMatch(/\*\*|###|`|\n/);
  });

  it('nests lists, and goes back to the outer one', () => {
    show('- One\n  - Inner a\n  - Inner b\n- Two');
    const [outer, inner] = screen.getAllByRole('list');
    expect(outer!.children).toHaveLength(2);
    expect(within(inner!).getAllByRole('listitem')).toHaveLength(2);
    expect(outer!.children[0]).toContainElement(inner!);
  });

  it('keeps a numbered list and its first number', () => {
    show('3. Third\n4. Fourth');
    expect(screen.getByRole('list').tagName).toBe('OL');
    expect(screen.getByRole('list')).toHaveAttribute('start', '3');
  });

  it('shows links by their text and never draws HTML', () => {
    const box = show(
      'See [the guide](https://example.com/a) <img src=x onerror=alert(1)>',
    );
    expect(box.querySelector('a, img')).toBeNull();
    expect(box).toHaveTextContent('See the guide <img src=x onerror=alert(1)>');
  });

  it('leaves signs that close nothing as they are', () => {
    const box = show('2 * 3 * 4, a ` alone and ** open\n\n#hash\n\n-5 degrees');
    expect(box).toHaveTextContent(
      '2 * 3 * 4, a ` alone and ** open#hash-5 degrees',
    );
    expect(box.querySelector('ul, h3, em, strong, code')).toBeNull();
  });

  it('draws italics, and code that holds a backtick', () => {
    const box = show('An (*important*) `` ` `` and a*b*c');
    expect(box.querySelector('em')?.textContent).toBe('important');
    expect(box.querySelector('code')?.textContent).toBe('`');
    expect(box).toHaveTextContent('An (important) ` and a*b*c');
  });

  it('draws a block of code as it was written', () => {
    const box = show('```bash\nmake  check\n# not a title\n```\n\nAfter');
    expect(box.querySelector('pre')?.textContent).toBe(
      'make  check\n# not a title',
    );
    expect(screen.getByText('After').tagName).toBe('P');
  });

  it('draws every section of the changelog without loose signs', () => {
    const sections = readFileSync('CHANGELOG.md', 'utf8')
      .split(/^## \[.*$/m)
      .slice(1);
    expect(sections.length).toBeGreaterThan(5);
    for (const section of sections) {
      const { container, unmount } = render(<ReleaseNotes text={section} />);
      const prose = container.cloneNode(true) as HTMLElement;
      prose.querySelectorAll('code').forEach((c) => c.remove());
      expect(prose.textContent).not.toMatch(/\*\*|`|(^|\n)#{1,6} |\]\(/);
      unmount();
    }
  });
});
