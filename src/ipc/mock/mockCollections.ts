/**
 * Collections in the mock backend (tanda 3.3 §7.1), like Rust's store:
 * Favoritos and Ocultos, manual and smart collections by game id, the
 * Vitrina's shelves, one undo per change and the offline refusal.
 * `?mockCollections=none | some | many` picks the start (default
 * `some`: Favoritos 3, Ocultos 1, two manual, one smart; `many`: 60).
 */
import type { Backend } from '../backend';
import type {
  CollectionChange,
  CollectionExportFormat,
  CollectionRule,
  CollectionSort,
  CollectionView,
  CollectionsView,
  GameFactsView,
  ImportItemView,
  ImportPreviewView,
  ShelfView,
} from '../collectionTypes';
import { COLLECTION_COLORS, COLLECTION_ICONS } from '../collectionTypes';
import { BackendError } from '../errors';
import type { EntryView, LibraryView } from '../types';
import { mockHash } from './mockLibraryDb';

export type MockCollectionsScenario = 'none' | 'some' | 'many';

export function readMockCollections(): MockCollectionsScenario {
  try {
    const v = new URLSearchParams(window.location.search).get(
      'mockCollections',
    );
    return v === 'none' || v === 'many' ? v : 'some';
  } catch {
    return 'some';
  }
}

export interface MockCollectionsHost {
  /** The open library view (library mode), or `null`. */
  view(): LibraryView | null;
  /** There is one, open or not. */
  exists(): boolean;
}

export type MockCollectionsApi = Pick<
  Backend,
  | 'libraryCollections'
  | 'libraryGameFacts'
  | 'createCollection'
  | 'updateCollection'
  | 'deleteCollection'
  | 'setCollectionMembers'
  | 'orderCollection'
  | 'orderCollections'
  | 'convertCollection'
  | 'setShowcaseShelves'
  | 'undoCollectionChange'
  | 'exportCollections'
  | 'exportConflicts'
  | 'previewCollectionImport'
  | 'applyCollectionImport'
  | 'locationCollectionCount'
>;

const NAME_ASC: CollectionSort = { field: 'name', dir: 'asc' };
const KEEP_UNDO = 50;
const MAX_NAME = 64;

function norm(name: string): string {
  return name.trim().normalize('NFC').toLowerCase();
}

function clone<T>(v: T): T {
  return JSON.parse(JSON.stringify(v)) as T;
}

interface State {
  collections: CollectionView[];
  shelves: ShelfView[];
}

export function createMockCollections(
  host: MockCollectionsHost,
  scenario: MockCollectionsScenario = readMockCollections(),
): MockCollectionsApi {
  let state: State | null = null;
  let nextId = 1;
  let nextUndo = 1;
  const undo = new Map<number, State>();
  /** Files a mock export wrote (an existing one is never replaced). */
  const written = new Set<string>();
  const previews = new Map<
    string,
    { at: number; preview: ImportPreviewView }
  >();

  function entries(): EntryView[] {
    return host.view()?.entries ?? [];
  }

  function requireLibrary(): void {
    if (!host.view()?.library) throw new BackendError('no-library');
  }

  function seed(): State {
    const games = entries()
      .map((e) => e.game_id)
      .filter((g): g is string => Boolean(g));
    const pick = (from: number, n: number) => games.slice(from, from + n);
    const system = (
      key: 'favorites' | 'hidden',
      pos: number,
      members: string[],
    ) =>
      ({
        id: `c-${key}`,
        kind: 'system',
        system_key: key,
        name: '',
        sort: NAME_ASC,
        pinned: false,
        position: pos,
        members,
      }) satisfies CollectionView;
    const s: State = {
      collections: [
        system('favorites', 0, scenario === 'none' ? [] : pick(0, 3)),
        system('hidden', 1, scenario === 'none' ? [] : pick(3, 1)),
      ],
      shelves: [
        {
          key: 'continue',
          sort: { field: 'last-played', dir: 'desc' },
          position: 0,
        },
        { key: 'recent', sort: { field: 'added', dir: 'desc' }, position: 1 },
        { key: 'favorites', sort: NAME_ASC, position: 2 },
        { key: 'missing-cover', sort: NAME_ASC, position: 3 },
      ],
    };
    if (scenario !== 'none') {
      s.collections.push(
        {
          id: 'c-rpg',
          kind: 'manual',
          name: 'RPG pendientes',
          icon: 'trophy',
          color: 'chart-2',
          sort: { field: 'manual', dir: 'asc' },
          pinned: true,
          position: 2,
          members: pick(5, 8),
        },
        {
          id: 'c-anbernic',
          kind: 'manual',
          name: 'Para la Anbernic',
          icon: 'gamepad-2',
          color: 'chart-1',
          sort: NAME_ASC,
          pinned: false,
          position: 3,
          members: pick(20, 14),
        },
        {
          id: 'c-snes-nocover',
          kind: 'smart',
          name: 'SNES sin portada',
          sort: NAME_ASC,
          rule: {
            v: 1,
            all: [
              { field: 'system', in: ['snes'] },
              { field: 'art', in: ['missing-cover'] },
            ],
          },
          pinned: false,
          position: 4,
        },
      );
      s.shelves.push({
        key: 'c:c-rpg',
        collection_id: 'c-rpg',
        sort: { field: 'manual', dir: 'asc' },
        position: 4,
      });
    }
    if (scenario === 'many') {
      for (let i = 0; i < 55; i += 1) {
        s.collections.push({
          id: `c-many-${i}`,
          kind: 'manual',
          name: `Colección ${String(i + 1).padStart(2, '0')}`,
          icon: COLLECTION_ICONS[i % COLLECTION_ICONS.length]!,
          color: COLLECTION_COLORS[i % COLLECTION_COLORS.length]!,
          sort: NAME_ASC,
          pinned: false,
          position: 5 + i,
          members: pick((i * 7) % Math.max(1, games.length), 1 + (i % 6)),
        });
      }
    }
    return s;
  }

  function st(): State {
    requireLibrary();
    state ??= seed();
    return state;
  }

  function view(s = st()): CollectionsView {
    return {
      collections: clone(
        [...s.collections].sort((a, b) => a.position - b.position),
      ),
      shelves: clone([...s.shelves].sort((a, b) => a.position - b.position)),
    };
  }

  function change(): number {
    const id = nextUndo;
    nextUndo += 1;
    undo.set(id, clone(st()));
    while (undo.size > KEEP_UNDO) undo.delete(Math.min(...undo.keys()));
    return id;
  }

  function changed(undoId: number): CollectionChange {
    return { view: view(), undo: undoId };
  }

  /** The files an export asks for, before a free «name (n)» is picked. */
  function exportFiles(
    ids: string[],
    format: CollectionExportFormat,
    dest: string,
  ): string[] {
    return ids.map((id) => {
      const c = find(id);
      const name =
        c.name || (c.system_key === 'hidden' ? 'Ocultos' : 'Favoritos');
      return format === 'json'
        ? `${dest}/coverly-collections.json`
        : format === 'esde'
          ? `${dest}/custom-${name}.cfg`
          : `${dest}/${name}.lpl`;
    });
  }

  function find(id: string): CollectionView {
    const c = st().collections.find((x) => x.id === id);
    if (!c) throw new BackendError('unknown-collection');
    return c;
  }

  function checkName(name: string, except?: string): string {
    const t = name.trim();
    if (!t || [...t].length > MAX_NAME || /\p{Cc}/u.test(t)) {
      throw new BackendError('bad-collection-name');
    }
    if (
      st().collections.some(
        (c) =>
          c.kind !== 'system' && c.id !== except && norm(c.name) === norm(t),
      )
    ) {
      throw new BackendError('collection-exists');
    }
    return t;
  }

  function checkStyle(icon?: string | null, color?: string | null) {
    if (icon && !(COLLECTION_ICONS as readonly string[]).includes(icon))
      throw new BackendError('bad-collection-style');
    if (color && !(COLLECTION_COLORS as readonly string[]).includes(color))
      throw new BackendError('bad-collection-style');
  }

  function checkRule(rule: CollectionRule | undefined) {
    if (
      !rule ||
      rule.v !== 1 ||
      !Array.isArray(rule.all) ||
      rule.all.length > 12
    )
      throw new BackendError('bad-rule', 'not a rule');
  }

  /** Like Rust (K8): a change to a game whose drive is away is refused. */
  function checkOnline(games: readonly string[]) {
    const v = host.view();
    if (!v) return;
    const known = new Map(v.entries.map((e) => [e.game_id, e]));
    for (const g of games) {
      const e = known.get(g);
      if (!e) throw new BackendError('unknown-game', g);
      const loc = v.locations[e.location ?? 0];
      if (loc && loc.state !== 'online')
        throw new BackendError('location-offline', loc.label);
    }
  }

  function syncShelf(c: CollectionView) {
    const s = st();
    const key = `c:${c.id}`;
    const has = s.shelves.some((x) => x.key === key);
    if (c.pinned && c.kind !== 'system' && !has) {
      s.shelves.push({
        key,
        collection_id: c.id,
        sort: c.sort,
        position: s.shelves.length,
      });
    } else if (!c.pinned && has) {
      s.shelves = s.shelves
        .filter((x) => x.key !== key)
        .map((x, i) => ({ ...x, position: i }));
    }
  }

  const api: MockCollectionsApi = {
    async libraryCollections() {
      // Like Rust: it is in the database, whatever is open.
      if (!host.view() && host.exists()) return view(state ?? seed());
      return view();
    },
    async libraryGameFacts() {
      requireLibrary();
      const facts: Record<string, GameFactsView> = {};
      const genres = ['RPG', 'Plataformas', 'Acción', 'Puzle', 'Carreras'];
      entries().forEach((e, i) => {
        if (!e.game_id || i % 3 === 2) return;
        const h = mockHash(e.game_id);
        facts[e.game_id] = {
          genres: [genres[h % genres.length]!],
          year: 1985 + (h % 25),
          players: 1 + (h % 4),
          languages: h % 2 ? ['en'] : ['en', 'ja'],
        };
      });
      return facts;
    },
    async createCollection(req) {
      const name = checkName(req.name);
      checkStyle(req.icon, req.color);
      if (req.kind === 'smart') checkRule(req.rule);
      const games = req.kind === 'manual' ? [...new Set(req.games ?? [])] : [];
      checkOnline(games);
      const u = change();
      const s = st();
      const id = `c-new-${nextId++}`;
      s.collections.push({
        id,
        kind: req.kind,
        name,
        ...(req.icon ? { icon: req.icon } : {}),
        ...(req.color ? { color: req.color } : {}),
        sort: NAME_ASC,
        ...(req.kind === 'smart'
          ? { rule: clone(req.rule!) }
          : { members: games }),
        pinned: false,
        position: Math.max(1, ...s.collections.map((c) => c.position)) + 1,
      });
      return changed(u);
    },
    async updateCollection(id, patch) {
      const c = find(id);
      if (c.kind === 'system' && (patch.name !== undefined || patch.rule))
        throw new BackendError('system-collection');
      if (patch.rule && c.kind !== 'smart') throw new BackendError('not-smart');
      if (patch.sort?.field === 'manual' && c.kind === 'smart')
        throw new BackendError('not-manual');
      const name =
        patch.name !== undefined ? checkName(patch.name, id) : undefined;
      checkStyle(patch.icon, patch.color);
      if (patch.rule) checkRule(patch.rule);
      const u = change();
      if (name !== undefined) c.name = name;
      for (const k of ['icon', 'color', 'cover_game_id'] as const) {
        const v = patch[k];
        if (v === null) delete c[k];
        else if (v !== undefined) c[k] = v;
      }
      if (patch.rule) c.rule = clone(patch.rule);
      if (patch.sort) c.sort = patch.sort;
      if (patch.pinned !== undefined && c.kind !== 'system') {
        c.pinned = patch.pinned;
        syncShelf(c);
      }
      return changed(u);
    },
    async deleteCollection(id) {
      const c = find(id);
      if (c.kind === 'system') throw new BackendError('system-collection');
      const u = change();
      const s = st();
      s.collections = s.collections.filter((x) => x.id !== id);
      s.shelves = s.shelves
        .filter((x) => x.collection_id !== id)
        .map((x, i) => ({ ...x, position: i }));
      return changed(u);
    },
    async setCollectionMembers(id, add, remove) {
      const c = find(id);
      if (c.kind === 'smart') throw new BackendError('not-manual');
      checkOnline([...add, ...remove]);
      const u = change();
      const members = (c.members ?? []).filter((g) => !remove.includes(g));
      for (const g of add) if (!members.includes(g)) members.push(g);
      c.members = members;
      return changed(u);
    },
    async orderCollection(id, games) {
      const c = find(id);
      if (c.kind !== 'manual') throw new BackendError('not-manual');
      const u = change();
      const rest = (c.members ?? []).filter((g) => !games.includes(g));
      c.members = [...games.filter((g) => c.members?.includes(g)), ...rest];
      return changed(u);
    },
    async orderCollections(ids) {
      const u = change();
      const s = st();
      ids.forEach((id, i) => {
        const c = s.collections.find((x) => x.id === id && x.kind !== 'system');
        if (c) c.position = 2 + i;
      });
      return changed(u);
    },
    async convertCollection(id, games) {
      const c = find(id);
      if (c.kind !== 'smart') throw new BackendError('not-smart');
      const u = change();
      c.kind = 'manual';
      delete c.rule;
      c.members = [...new Set(games)];
      return changed(u);
    },
    async setShowcaseShelves(shelves) {
      const s = st();
      const seen = new Set<string>();
      for (const sh of shelves) {
        if (seen.has(sh.key)) throw new BackendError('bad-shelf');
        seen.add(sh.key);
        const builtin = [
          'continue',
          'recent',
          'favorites',
          'missing-cover',
        ].includes(sh.key);
        const coll = sh.key.startsWith('c:')
          ? s.collections.find((c) => `c:${c.id}` === sh.key)
          : undefined;
        if (!builtin && (!coll || coll.kind === 'system'))
          throw new BackendError('bad-shelf');
        if (sh.sort.field === 'manual' && coll?.kind !== 'manual')
          throw new BackendError('bad-shelf');
      }
      const u = change();
      s.shelves = shelves.map((sh, i) => ({
        key: sh.key,
        ...(sh.key.startsWith('c:') ? { collection_id: sh.key.slice(2) } : {}),
        sort: sh.sort,
        position: i,
      }));
      for (const c of s.collections) {
        if (c.kind === 'system') continue;
        c.pinned = seen.has(`c:${c.id}`);
      }
      return changed(u);
    },
    async undoCollectionChange(id) {
      const before = undo.get(id);
      if (!before) throw new BackendError('undo-expired');
      undo.delete(id);
      state = clone({
        collections: before.collections,
        shelves: before.shelves,
      });
      return view();
    },
    async exportConflicts(ids, format, dest) {
      return [...new Set(exportFiles(ids, format, dest))].filter((f) =>
        written.has(f),
      );
    },
    async exportCollections(ids, format, dest, options) {
      for (const id of ids) find(id);
      const v = host.view();
      const files = exportFiles(ids, format, dest);
      let games = 0;
      let offline = 0;
      for (const id of ids) {
        for (const g of find(id).members ?? []) {
          const e = v?.entries.find((x) => x.game_id === g);
          const loc = e ? v?.locations[e.location ?? 0] : undefined;
          if (format !== 'json' && loc && loc.state !== 'online') offline += 1;
          else games += 1;
        }
      }
      // Like Rust: a file already written is kept; the export takes the
      // first free «name (n).ext».
      let renamed = 0;
      const out = [...new Set(files)].map((f) => {
        if (!written.has(f) || options?.overwrite) {
          written.add(f);
          return f;
        }
        renamed += 1;
        const dot = f.lastIndexOf('.');
        let n = 2;
        let next = `${f.slice(0, dot)} (${n})${f.slice(dot)}`;
        while (written.has(next)) {
          n += 1;
          next = `${f.slice(0, dot)} (${n})${f.slice(dot)}`;
        }
        written.add(next);
        return next;
      });
      return {
        files: out,
        games,
        skipped_offline: offline,
        skipped_no_folder: 0,
        skipped_bad_path: 0,
        renamed,
      };
    },
    async previewCollectionImport(path, format) {
      requireLibrary();
      const es = entries().filter((e) => e.game_id);
      if (!/\.(lpl|cfg|json|xml)$/i.test(path))
        throw new BackendError('import-format', 'not a collections file');
      const favorites =
        format === 'retroarch-favorites' || format === 'esde-favorites';
      const base = path
        .split('/')
        .pop()!
        .replace(/\.[^.]+$/, '')
        .replace(/^custom-/, '');
      const taken = st().collections.some((c) => norm(c.name) === norm(base));
      const items = es.slice(10, 16).map((e, i) => ({
        label: e.name,
        path: `/userdata/roms/${e.rel_path}`,
        game_id: e.game_id!,
        method: (['id', 'hash', 'path', 'name', 'path', 'name'] as const)[i]!,
        ticked: i !== 3 && i !== 5,
        title: e.name,
      }));
      const all: ImportItemView[] = [
        ...items,
        {
          label: 'Juego que no está (USA)',
          path: '/userdata/roms/snes/Juego que no está (USA).sfc',
          ticked: false,
        },
      ];
      const preview: ImportPreviewView = {
        token: `mock-import-${nextId++}`,
        collections: [
          {
            name: favorites ? '' : base,
            ...(favorites
              ? { system_key: 'favorites' as const }
              : { final_name: taken ? `${base} (2)` : base }),
            smart: false,
            items: all,
            skipped: 0,
          },
        ],
        skipped: 0,
      };
      previews.set(preview.token, { at: Date.now(), preview });
      return clone(preview);
    },
    async applyCollectionImport(token, targets) {
      const kept = previews.get(token);
      previews.delete(token);
      if (!kept || Date.now() - kept.at > 10 * 60_000)
        throw new BackendError('import-expired');
      let last = 0;
      for (const t of targets) {
        const list = kept.preview.collections[t.index];
        if (!list) throw new BackendError('bad-request', `no list ${t.index}`);
        const ids = list.items
          .map((i) => i.game_id)
          .filter((g): g is string => Boolean(g) && !t.exclude.includes(g!));
        checkOnline(ids);
        if (t.into) {
          last = (await api.setCollectionMembers(t.into, ids, [])).undo;
        } else if (list.system_key) {
          last = (
            await api.setCollectionMembers(`c-${list.system_key}`, ids, [])
          ).undo;
        } else {
          last = (
            await api.createCollection({
              name: list.final_name ?? list.name,
              kind: 'manual',
              games: ids,
            })
          ).undo;
        }
      }
      return changed(last);
    },
    async locationCollectionCount(id) {
      const v = host.view();
      if (!v) return 0;
      const index = v.locations.findIndex((l) => l.id === id);
      const games = new Set(
        v.entries
          .filter((e) => (e.location ?? 0) === index && e.game_id)
          .map((e) => e.game_id!),
      );
      return st().collections.filter((c) =>
        (c.members ?? []).some((g) => games.has(g)),
      ).length;
    },
  };
  return api;
}
