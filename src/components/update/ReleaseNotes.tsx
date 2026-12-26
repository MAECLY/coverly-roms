import { Fragment, useMemo, type ReactNode } from 'react';

import { cn } from '@/lib/utils';

import {
  parseBlocks,
  parseInline,
  type Inline,
  type ListBlock,
} from './releaseNotesMarkdown';

function inline(parts: Inline[]): ReactNode {
  return parts.map((p, i) => {
    switch (p.kind) {
      case 'text':
        return <Fragment key={i}>{p.text}</Fragment>;
      case 'code':
        return (
          <code key={i} className="text-cr-text">
            {p.text}
          </code>
        );
      case 'strong':
        return (
          <strong key={i} className="font-semibold text-cr-text">
            {inline(p.children)}
          </strong>
        );
      case 'em':
        return <em key={i}>{inline(p.children)}</em>;
    }
  });
}

function List({ list, nested = false }: { list: ListBlock; nested?: boolean }) {
  const Tag = list.start === null ? 'ul' : 'ol';
  return (
    <Tag
      start={list.start ?? undefined}
      className={cn(
        'm-0 grid gap-1.5 pl-5 marker:text-cr-text-secondary',
        list.start === null ? 'list-disc' : 'list-decimal',
        nested && 'mt-1.5',
      )}
    >
      {list.items.map((item, i) => (
        <li key={i}>
          {inline(parseInline(item.text))}
          {item.lists.map((l, j) => (
            <List key={j} list={l} nested />
          ))}
        </li>
      ))}
    </Tag>
  );
}

/** What's new in a version, from its section of CHANGELOG.md. */
export function ReleaseNotes({ text }: { text: string }) {
  const blocks = useMemo(() => parseBlocks(text), [text]);
  return (
    <div className="grid max-w-[75ch] gap-2 px-3 py-2.5 text-ui text-cr-text-secondary [overflow-wrap:anywhere]">
      {blocks.map((b, i) => {
        switch (b.kind) {
          case 'heading': {
            // Below the title of the section that shows the notes (h2).
            const Tag = b.level <= 3 ? 'h3' : 'h4';
            return (
              <Tag
                key={i}
                className="m-0 mt-2 text-ui font-semibold text-cr-text first:mt-0"
              >
                {inline(parseInline(b.text))}
              </Tag>
            );
          }
          case 'paragraph':
            return (
              <p key={i} className="m-0">
                {inline(parseInline(b.text))}
              </p>
            );
          case 'code':
            return (
              <pre key={i} className="m-0 whitespace-pre-wrap text-cr-text">
                {b.text}
              </pre>
            );
          case 'list':
            return <List key={i} list={b} />;
        }
      })}
    </div>
  );
}
