/**
 * Tags, variant labels, player state and play import in the mock backend
 * (tanda C §7.1), like Rust's store: tags by id with one undo per change,
 * the person's value of a field wins, variants from the file name unless
 * corrected, a play-import preview kept ten minutes, and the offline
 * refusal. `?mockPlay=none | some` picks the start (default `some`: a few
 * tags, a handful of games with play data, one completed, one hack).
 */
import type { Backend } from '../backend';
import type { GameFactsView } from '../collectionTypes';
import { BackendError } from '../errors';
import type {
  PlayerField,
  PlayerFieldView,
  PlayerView,
  PlayFactsView,
  PlayItemView,
  PlayPreviewView,
  PlaySource,
  PlayStatus,
  TagView,
  VariantKey,
  VariantsView,
} from '../playerTypes';
import { PLAY_STATUSES, PLAYER_FIELDS, VARIANTS } from '../playerTypes';
import type { EntryView, LibraryView } from '../types';

export type MockPlayScenario = 'none' | 'some';

export function readMockPlay(): MockPlayScenario {
  try {
    const v = new URLSearchParams(window.location.search).get('mockPlay');
    return v === 'none' ? 'none' : 'some';
  } catch {
    return 'some';
  }
}

export interface MockPlayerHost {
  /** The open library view (library mode), or `null`. */
  view(): LibraryView | null;
}

export type MockPlayerApi = Pick<
  Backend,
  | 'libraryTags'
  | 'createTag'
  | 'renameTag'
  | 'deleteTag'
  | 'tagGames'
  | 'undoTagChange'
  | 'gamePlayer'
  | 'setPlayerField'
  | 'gameVariants'
  | 'setGameVariants'
  | 'previewPlayImport'
  | 'applyPlayImport'
  | 'undoPlayImport'
> & {
  /** The tanda C facts of every game, merged into `libraryGameFacts`. */
  facts(): Record<string, Pick<GameFactsView, 'tags' | 'variants' | 'play'>>;
};

const KEEP_UNDO = 50;
const MAX_TAG_CHARS = 40;
const DAY = 86_400;

type Value = string | number | null;
/** game → field → source → value (`null` = the person emptied it). */
type PlayRows = Record<
  string,
  Partial<Record<PlayerField, Partial<Record<PlaySource, Value>>>>
>;

interface State {
  tags: { id: string; name: string }[];
  /** game → tag ids. */
  gameTags: Record<string, string[]>;
  /** game → the person's variant list. */
  userVariants: Record<string, VariantKey[]>;
  play: PlayRows;
}

function norm(name: string): string {
  return name.trim().normalize('NFC').toLowerCase();
}

function clone<T>(v: T): T {
  return JSON.parse(JSON.stringify(v)) as T;
}

/** The labels a file name says (C5), like Rust's `variants_of_name`. */
export function mockScanVariants(name: string): VariantKey[] {
  const out = new Set<VariantKey>();
  const groups = [...name.matchAll(/[([]([^)\]]+)[)\]]/g)].map((m) =>
    m[1]!.trim().toLowerCase(),
  );
  for (const g of groups) {
    if (/^beta( \d+)?$/.test(g)) out.add('beta');
    else if (/^(demo|sample|kiosk)/.test(g)) out.add('demo');
    else if (/^proto/.test(g)) out.add('prototype');
    else if (/^(t[-+ ]|tr )/.test(g) || g === 't') out.add('translation');
    else if (g === 'hack' || /^h[ -]/.test(g)) out.add('hack');
    else if (g === 'unl' || g === 'unlicensed' || g === 'pirate')
      out.add('unlicensed');
    else if (g === 'bios' || g === 'program' || g === 'test program')
      out.add('not-game');
  }
  return VARIANTS.filter((v) => out.has(v));
}

export function createMockPlayer(
  host: MockPlayerHost,
  scenario: MockPlayScenario = readMockPlay(),
  now: () => number = () => Math.floor(Date.now() / 1000),
): MockPlayerApi {
  let state: State | null = null;
  let nextId = 1;
  let nextUndo = 1;
  const undo = new Map<number, State>();
  const previews = new Map<
    string,
    { at: number; items: PlayItemView[]; source: PlaySource }
  >();

  function entries(): EntryView[] {
    return host.view()?.entries ?? [];
  }

  function requireLibrary(): void {
    if (!host.view()?.library) throw new BackendError('no-library');
  }

  function seed(): State {
    const s: State = { tags: [], gameTags: {}, userVariants: {}, play: {} };
    if (scenario === 'none') return s;
    const games = entries()
      .map((e) => e.game_id)
      .filter((g): g is string => Boolean(g));
    s.tags = [
      { id: 't-hard', name: 'difícil' },
      { id: 't-ana', name: 'con Ana' },
      { id: 't-multi', name: 'multijugador' },
      { id: 't-retro', name: 'para la portátil' },
    ];
    games.slice(0, 12).forEach((g, i) => {
      const t = ['t-hard'];
      if (i % 3 === 0) t.push('t-ana');
      if (i % 4 === 1) t.push('t-multi');
      s.gameTags[g] = t;
    });
    const t = now();
    const ago = [2, 3, 7, 12, 30, 45, 90, 200];
    games.slice(0, 8).forEach((g, i) => {
      s.play[g] = {
        last_played: {
          [i % 2 ? 'esde' : 'retroarch']: t - ago[i]! * DAY - 3600 * i,
        },
        play_time: { retroarch: 1800 * (i + 1) + 600 * (i % 3) },
        ...(i % 2 ? { play_count: { esde: 2 + i } } : {}),
      };
    });
    const first = games[0];
    if (first) {
      s.play[first]!.status = { user: 'completed' };
      s.play[first]!.rating = { user: 5 };
      s.play[first]!.notes = { user: 'Me quedé en el jefe del agua.' };
    }
    const second = games[2];
    if (second) s.play[second]!.rating = { user: 4 };
    return s;
  }

  function st(): State {
    requireLibrary();
    state ??= seed();
    return state;
  }

  function entryOf(game: string): EntryView {
    const e = entries().find((x) => x.game_id === game);
    if (!e) throw new BackendError('unknown-game', game);
    return e;
  }

  function offlineVolume(game: string): string | undefined {
    const v = host.view();
    const e = entryOf(game);
    const loc = v?.locations[e.location ?? 0];
    return loc && loc.state !== 'online' ? loc.label : undefined;
  }

  function checkOnline(games: readonly string[]): void {
    for (const g of games) {
      const off = offlineVolume(g);
      if (off !== undefined) throw new BackendError('location-offline', off);
    }
  }

  function change(): number {
    const id = nextUndo;
    nextUndo += 1;
    undo.set(id, clone(st()));
    while (undo.size > KEEP_UNDO) undo.delete(Math.min(...undo.keys()));
    return id;
  }

  function tagList(): TagView[] {
    return [...st().tags].sort((a, b) =>
      norm(a.name).localeCompare(norm(b.name)),
    );
  }

  function checkTagName(name: string, except?: string): string {
    const t = name.trim().normalize('NFC');
    if (!t || [...t].length > MAX_TAG_CHARS || /\p{Cc}/u.test(t))
      throw new BackendError('bad-tag-name');
    if (st().tags.some((x) => x.id !== except && norm(x.name) === norm(t)))
      throw new BackendError('tag-exists');
    return t;
  }

  function tagById(id: string) {
    const t = st().tags.find((x) => x.id === id);
    if (!t) throw new BackendError('unknown-tag');
    return t;
  }

  /** The value of one field and its source (C8). */
  function resolveField(rows: Partial<Record<PlaySource, Value>> | undefined): {
    value: Value;
    source?: PlaySource;
  } {
    if (!rows) return { value: null };
    if ('user' in rows) return { value: rows.user ?? null, source: 'user' };
    let best: { value: Value; source?: PlaySource } = { value: null };
    for (const src of ['retroarch', 'retroarch-history', 'esde'] as const) {
      const v = rows[src];
      if (
        typeof v === 'number' &&
        (best.value === null || v > (best.value as number))
      )
        best = { value: v, source: src };
      else if (typeof v === 'string' && best.value === null)
        best = { value: v, source: src };
    }
    return best;
  }

  function playerFields(game: string): PlayerFieldView[] {
    const rows = st().play[game] ?? {};
    return PLAYER_FIELDS.map((field) => {
      const r = resolveField(rows[field]);
      let value = r.value;
      let source = r.source;
      if (field === 'status' && value === null) {
        const num = (f: PlayerField) => {
          const v = resolveField(rows[f]).value;
          return typeof v === 'number' ? v : 0;
        };
        const evidence =
          resolveField(rows.last_played).value !== null ||
          num('play_time') > 0 ||
          num('play_count') > 0;
        const from = (['retroarch', 'retroarch-history', 'esde'] as const).find(
          (s) =>
            rows.last_played?.[s] != null ||
            rows.play_time?.[s] != null ||
            rows.play_count?.[s] != null,
        );
        value = evidence && source !== 'user' ? 'played' : 'not-played';
        if (source !== 'user') source = evidence ? from : undefined;
      }
      const others = Object.entries(rows[field] ?? {})
        .filter(([s, v]) => s !== source && v !== null)
        .map(([s, v]) => ({ source: s as PlaySource, value: v }));
      return {
        field,
        value,
        ...(source ? { source } : {}),
        others,
      };
    });
  }

  function playerView(game: string): PlayerView {
    entryOf(game);
    const off = offlineVolume(game);
    return {
      fields: playerFields(game),
      editable: off === undefined,
      ...(off !== undefined ? { offline_volume: off } : {}),
    };
  }

  function variantsView(game: string): VariantsView {
    const scan = mockScanVariants(entryOf(game).name);
    const user = st().userVariants[game];
    if (user)
      return {
        variants: [...user],
        source: 'user',
        others: [{ source: 'scan', variants: scan }],
      };
    return { variants: scan, source: 'scan', others: [] };
  }

  function validValue(field: PlayerField, v: unknown): boolean {
    switch (field) {
      case 'status':
        return (PLAY_STATUSES as readonly unknown[]).includes(v);
      case 'rating':
        return Number.isInteger(v) && (v as number) >= 1 && (v as number) <= 5;
      case 'notes':
        return (
          typeof v === 'string' && v.trim() !== '' && [...v].length <= 4000
        );
      case 'play_time':
        return (
          Number.isInteger(v) &&
          (v as number) >= 0 &&
          (v as number) <= 360_000_000
        );
      case 'last_played':
        return (
          Number.isInteger(v) &&
          (v as number) >= 0 &&
          (v as number) <= 4_102_444_800
        );
      case 'play_count':
        return (
          Number.isInteger(v) &&
          (v as number) >= 0 &&
          (v as number) <= 1_000_000
        );
    }
  }

  const api: MockPlayerApi = {
    facts() {
      if (!host.view()?.library) return {};
      const out: Record<
        string,
        Pick<GameFactsView, 'tags' | 'variants' | 'play'>
      > = {};
      for (const e of entries()) {
        const g = e.game_id;
        if (!g) continue;
        const f: Pick<GameFactsView, 'tags' | 'variants' | 'play'> = {};
        const tags = st().gameTags[g];
        if (tags?.length) f.tags = [...tags];
        const variants = variantsView(g).variants;
        if (variants.length) f.variants = variants;
        if (st().play[g]) {
          const fields = playerFields(g);
          const get = (k: PlayerField) =>
            fields.find((x) => x.field === k)?.value;
          const play: PlayFactsView = {
            status: (get('status') as PlayStatus) ?? 'not-played',
          };
          const n = (k: PlayerField) => {
            const v = get(k);
            return typeof v === 'number' ? v : undefined;
          };
          for (const [k, key] of [
            ['rating', 'rating'],
            ['last_played', 'last_played'],
            ['play_time', 'play_time'],
            ['play_count', 'play_count'],
          ] as const) {
            const v = n(k);
            if (v !== undefined) play[key] = v;
          }
          f.play = play;
        }
        if (Object.keys(f).length) out[g] = f;
      }
      return out;
    },
    async libraryTags() {
      return tagList();
    },
    async createTag(name) {
      const t = name.trim().normalize('NFC');
      const existing = st().tags.find((x) => norm(x.name) === norm(t));
      if (existing) return { tags: tagList(), undo: 0 };
      const clean = checkTagName(name);
      const u = change();
      st().tags.push({ id: `t-new-${nextId++}`, name: clean });
      return { tags: tagList(), undo: u };
    },
    async renameTag(id, name) {
      tagById(id);
      const clean = checkTagName(name, id);
      const u = change();
      tagById(id).name = clean;
      return { tags: tagList(), undo: u };
    },
    async deleteTag(id) {
      tagById(id);
      const u = change();
      const s = st();
      s.tags = s.tags.filter((t) => t.id !== id);
      for (const g of Object.keys(s.gameTags))
        s.gameTags[g] = s.gameTags[g]!.filter((t) => t !== id);
      return { tags: tagList(), undo: u };
    },
    async tagGames(games, add, remove) {
      for (const g of games) entryOf(g);
      for (const r of remove) tagById(r);
      const names = add.map((n) => {
        const t = n.trim().normalize('NFC');
        if (!t || [...t].length > MAX_TAG_CHARS || /\p{Cc}/u.test(t))
          throw new BackendError('bad-tag-name');
        return t;
      });
      checkOnline(games);
      const u = change();
      const s = st();
      const ids = names.map((n) => {
        const found = s.tags.find((t) => norm(t.name) === norm(n));
        if (found) return found.id;
        const id = `t-new-${nextId++}`;
        s.tags.push({ id, name: n });
        return id;
      });
      for (const g of games) {
        const have = (s.gameTags[g] ?? []).filter((t) => !remove.includes(t));
        for (const id of ids) if (!have.includes(id)) have.push(id);
        if (have.length > 32) {
          state = undo.get(u)!;
          undo.delete(u);
          throw new BackendError('too-many-tags');
        }
        s.gameTags[g] = have;
      }
      return { tags: tagList(), undo: u };
    },
    async undoTagChange(id) {
      const before = undo.get(id);
      if (!before) throw new BackendError('undo-expired');
      undo.delete(id);
      const s = st();
      s.tags = clone(before.tags);
      s.gameTags = clone(before.gameTags);
      return tagList();
    },
    async gamePlayer(game) {
      st();
      return playerView(game);
    },
    async setPlayerField(game, field, value, mode) {
      st();
      entryOf(game);
      if (!(PLAYER_FIELDS as readonly string[]).includes(field))
        throw new BackendError('bad-play-value');
      if (mode === 'set' && !validValue(field, value))
        throw new BackendError('bad-play-value');
      checkOnline([game]);
      const rows = (st().play[game] ??= {});
      const f = (rows[field] ??= {});
      if (mode === 'set') {
        f.user =
          field === 'notes' ? (value as string).trim() : (value as Value);
      } else if (mode === 'clear') {
        f.user = null;
      } else {
        delete f.user;
      }
      return playerView(game);
    },
    async gameVariants(game) {
      st();
      return variantsView(game);
    },
    async setGameVariants(game, variants) {
      st();
      entryOf(game);
      if (variants)
        for (const v of variants)
          if (!(VARIANTS as readonly string[]).includes(v))
            throw new BackendError('bad-variant');
      checkOnline([game]);
      if (variants)
        st().userVariants[game] = VARIANTS.filter((v) => variants.includes(v));
      else delete st().userVariants[game];
      return variantsView(game);
    },
    async previewPlayImport(kind, path, utcOffsetMinutes) {
      requireLibrary();
      if (
        !Number.isInteger(utcOffsetMinutes) ||
        Math.abs(utcOffsetMinutes) > 840
      )
        throw new BackendError('bad-play-value');
      if (/(^|\/)(prod|title)\.keys$|\.rap$|keys\.txt$/i.test(path))
        throw new BackendError('import-format', 'key or licence file');
      if (kind === 'retroarch-history' && !/\.lpl$/i.test(path))
        throw new BackendError('import-format', 'not a playlist');
      const t = now();
      const es = entries().filter((e) => e.game_id);
      const methods =
        kind === 'retroarch-logs'
          ? (['name'] as const)
          : (['path', 'path', 'hash', 'name'] as const);
      const items: PlayItemView[] = es.slice(8, 20).map((e, i) => {
        const method = methods[i % methods.length]!;
        const off = offlineVolume(e.game_id!);
        return {
          label: e.name,
          ...(kind === 'retroarch-logs'
            ? {}
            : { path: `./${e.rel_path.split('/').pop()}` }),
          game_id: e.game_id!,
          title: e.name,
          method,
          ticked: method !== 'name',
          ...(off !== undefined ? { offline: true as const } : {}),
          ...(kind === 'retroarch-history'
            ? { history_rank: i }
            : {
                play_time: 1200 * (i + 1),
                last_played: t - (i + 1) * 2 * DAY,
                ...(kind === 'esde' ? { play_count: 1 + (i % 5) } : {}),
              }),
        };
      });
      items.push({
        label: 'Juego que no está (USA)',
        ticked: false,
        ...(kind === 'retroarch-history'
          ? { history_rank: 12 }
          : { play_time: 600 }),
      });
      const token = `mock-play-${nextId++}`;
      const source: PlaySource =
        kind === 'retroarch-logs'
          ? 'retroarch'
          : kind === 'retroarch-history'
            ? 'retroarch-history'
            : 'esde';
      previews.set(token, { at: Date.now(), items, source });
      const preview: PlayPreviewView = {
        token,
        items: clone(items),
        skipped: kind === 'esde' ? 2 : 0,
        offline: items.filter((i) => i.game_id && i.offline).length,
        ...(kind !== 'retroarch-history'
          ? { local_time_note: true as const }
          : {}),
      };
      return preview;
    },
    async applyPlayImport(token, exclude, include) {
      const kept = previews.get(token);
      previews.delete(token);
      if (!kept || Date.now() - kept.at > 10 * 60_000)
        throw new BackendError('import-expired');
      const u = change();
      let applied = 0;
      let offline = 0;
      for (const i of kept.items) {
        if (!i.game_id) continue;
        if (!(i.ticked || include.includes(i.game_id))) continue;
        if (exclude.includes(i.game_id)) continue;
        if (i.offline) {
          offline += 1;
          continue;
        }
        const rows = (st().play[i.game_id] ??= {});
        const put = (f: PlayerField, v: Value | undefined) => {
          if (v === undefined) return;
          (rows[f] ??= {})[kept.source] = v;
        };
        put('play_time', i.play_time);
        put('last_played', i.last_played);
        put('play_count', i.play_count);
        if (kept.source === 'retroarch-history') put('status', 'played');
        applied += 1;
      }
      return { applied, offline_skipped: offline, undo: u };
    },
    async undoPlayImport(id) {
      const before = undo.get(id);
      if (!before) throw new BackendError('undo-expired');
      undo.delete(id);
      st().play = clone(before.play);
    },
  };
  return api;
}
