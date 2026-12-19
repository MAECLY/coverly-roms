// The first-run guide and the empty states must never point anywhere to
// get games, emulators or keys (library A.2 hard rule): no URL, no domain.
import { describe, expect, it } from 'vitest';

import en from '../../locales/en/ui.json';
import es from '../../locales/es/ui.json';

type Node = string | { [key: string]: Node };

function strings(node: Node | undefined, prefix: string): [string, string][] {
  if (node === undefined) return [];
  if (typeof node === 'string') return [[prefix, node]];
  return Object.entries(node).flatMap(([k, v]) =>
    strings(v, prefix ? `${prefix}.${k}` : k),
  );
}

function at(catalog: Node, path: string): Node | undefined {
  let node: Node | undefined = catalog;
  for (const part of path.split('.')) {
    if (node === undefined || typeof node === 'string') return undefined;
    node = node[part];
  }
  return node;
}

const SECTIONS = ['onboard', 'library.emptySystem', 'updatePath'];
const LINK = /(https?:\/\/|www\.|\b[a-z0-9-]+\.(com|org|net|io|xyz|to)\b)/i;

describe('first-run copy', () => {
  for (const [lang, catalog] of [
    ['es', es],
    ['en', en],
  ] as const)
    it(`has_no_links_or_sites_${lang}`, () => {
      const all = SECTIONS.flatMap((s) => strings(at(catalog as Node, s), s));
      expect(all.length).toBeGreaterThan(20);
      expect(all.filter(([, v]) => LINK.test(v))).toEqual([]);
    });
});

// The group of systems that bring their own engine or virtual console
// (Doom, ScummVM, PICO-8, TIC-80…) has one name everywhere, the one the
// research picked (docs/02-research/engine-group-names.md).
describe('engine group name', () => {
  const want = {
    es: 'Motores y consolas de fantasía',
    en: 'Engines and fantasy consoles',
  } as const;
  for (const [lang, catalog] of [
    ['es', es],
    ['en', en],
  ] as const)
    it(`is_the_same_in_onboarding_and_systems_${lang}`, () => {
      expect(at(catalog as Node, 'onboard.family.engine')).toBe(want[lang]);
      expect(at(catalog as Node, 'systems.family.engine')).toBe(want[lang]);
    });
});
