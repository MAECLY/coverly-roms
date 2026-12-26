/**
 * The part of Markdown that CHANGELOG.md uses, since its section is what the
 * updater shows: titles, paragraphs, nested lists, code, bold and italics.
 * Anything else stays as the text it is, so no word is ever lost.
 */
export type Block =
  | { kind: 'heading'; level: number; text: string }
  | { kind: 'paragraph'; text: string }
  | { kind: 'code'; text: string }
  | ListBlock;
export interface ListBlock {
  kind: 'list';
  /** The first number of a numbered list; null for one with bullets. */
  start: number | null;
  items: ListItem[];
}
export interface ListItem {
  text: string;
  lists: ListBlock[];
}
export type Inline =
  | { kind: 'text' | 'code'; text: string }
  | { kind: 'strong' | 'em'; children: Inline[] };

const HEADING = /^ {0,3}(#{1,6})\s+(.*?)\s*#*\s*$/;
const ITEM = /^(\s*)(?:[-*+]|(\d{1,9})[.)])\s+(.*)$/;
const FENCE = /^\s*```/;

export function parseBlocks(source: string): Block[] {
  const blocks: Block[] = [];
  /** The lists still open, from the outer one to the inner one. */
  let open: { indent: number; list: ListBlock }[] = [];
  /** What a line without a mark of its own goes on with. */
  let last: { text: string } | null = null;
  let fence: string[] | null = null;
  const endFence = () => {
    if (fence) blocks.push({ kind: 'code', text: fence.join('\n') });
    fence = null;
  };

  for (const line of source.split(/\r?\n/)) {
    if (FENCE.test(line)) {
      if (fence) endFence();
      else fence = [];
      open = [];
      last = null;
      continue;
    }
    if (fence) {
      (fence as string[]).push(line);
      continue;
    }
    if (!line.trim()) {
      last = null;
      continue;
    }
    const heading = HEADING.exec(line);
    if (heading) {
      blocks.push({
        kind: 'heading',
        level: heading[1]!.length,
        text: heading[2]!,
      });
      open = [];
      last = null;
      continue;
    }
    const item = ITEM.exec(line);
    if (item) {
      const indent = item[1]!.length;
      while (open.length && open[open.length - 1]!.indent > indent) open.pop();
      let top = open[open.length - 1];
      if (!top || top.indent < indent) {
        const list: ListBlock = {
          kind: 'list',
          start: item[2] === undefined ? null : Number(item[2]),
          items: [],
        };
        const parent = top?.list.items[top.list.items.length - 1];
        if (parent) parent.lists.push(list);
        else blocks.push(list);
        top = { indent, list };
        open.push(top);
      }
      const added: ListItem = { text: item[3]!, lists: [] };
      top.list.items.push(added);
      last = added;
      continue;
    }
    if (last) {
      last.text += ` ${line.trim()}`;
      continue;
    }
    open = [];
    const paragraph = { kind: 'paragraph' as const, text: line.trim() };
    blocks.push(paragraph);
    last = paragraph;
  }
  endFence();
  return blocks;
}

// Code first: the signs inside it are not marks. A link keeps only its text,
// because the app opens no address that comes from outside. No lookbehind: the
// WebKit of an old macOS refuses the whole file over one.
const INLINE =
  /(`+)([^`]|[^`].*?[^`])\1(?!`)|\*\*(\S|\S.*?\S)\*\*|(^|[^\w*`])\*([^\s*]|[^\s*][^*]*[^\s*])\*(?![\w*])|\[([^\]]+)\]\([^()\s]+\)/g;

export function parseInline(source: string): Inline[] {
  const out: Inline[] = [];
  let at = 0;
  for (const m of source.matchAll(INLINE)) {
    // Italics also match the character before them, which is plain text.
    const start = m.index + (m[4]?.length ?? 0);
    if (start > at) out.push({ kind: 'text', text: source.slice(at, start) });
    at = m.index + m[0].length;
    if (m[2] !== undefined)
      out.push({ kind: 'code', text: m[2].replace(/^ (.+) $/, '$1') });
    else if (m[3] !== undefined)
      out.push({ kind: 'strong', children: parseInline(m[3]) });
    else if (m[5] !== undefined)
      out.push({ kind: 'em', children: parseInline(m[5]) });
    else out.push(...parseInline(m[6]!));
  }
  if (at < source.length) out.push({ kind: 'text', text: source.slice(at) });
  return out;
}
