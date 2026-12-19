# Coverly ROMs — Collections and the Showcase (Design Spec, block 3, tanda 3.3)

- **Date:** 2026-12-19
- **Branch:** `feat/library-collections` (worktree `../coverly-roms-library-3-3`), from `origin/main` at `89b8b52e` (tanda B merged, PR #75).
- **Scope:** `TODO.md` §3.3 «Colecciones y vista general de la biblioteca», sections **Base** and **Vitrina** entirely, except «Carpetas de colecciones» (Miguel's decision 1: no folders at first). **Not** the «Más adelante» items. Plus three asks from Miguel (2026-12-19): rename the engines group to «Motores de juego» / «Game engines» (§12.1); `coverly fill` treats uploads and picks without a URL as pinned (§12.2); a TODO follow-up for organise/duplicates rebinding (§12.3).
- **Reads:** `docs/02-research/collections-and-overview.md` (§4 pitfalls, §5 recommendation), `docs/superpowers/specs/2026-12-18-library-a-design.md` (D12 stable game ids), `2026-12-19-library-a2-design.md` (§7 offline rules), `2026-12-19-library-b-design.md` (schema v2, B13/B14 art store and choices, B17 offline read-only, §7.5 CLI style).

## 1. Purpose

The library has one identity, stable game ids, sheets and kept art. It still has no way to say «these are mine»: no favourites, no lists, nothing hidden, no page that shows the library at a glance. Tanda 3.3 adds **collections** (labels a game can carry any number of, manual or defined by a rule, stored in the library database by game id) and the **Vitrina**, a library view made of shelves.

## 2. The owner's asks (verbatim from `TODO.md` §3.3)

Base:

> - [ ] Llevar el id estable del juego (`games.id`) a la interfaz, para que una colección no pierda juegos al volver a escanear, mover o cambiar de disco.
> - [ ] Colecciones manuales: crear, renombrar y borrar con deshacer; color o icono. Añadir desde el menú contextual, desde la selección múltiple («Añadir a colección…» con búsqueda y «Nueva colección…») y arrastrando al lateral.
> - [ ] Colecciones del sistema: **Favoritos** (estrella en la portada y en la ficha) y **Ocultos** (fuera de todas las vistas salvo con «Mostrar ocultos»). No se pueden borrar.
> - [ ] Colecciones inteligentes = un filtro guardado: sistema, género, región, idioma, año, ubicación, jugadores, arte que falta, favorito, estado del jugador (cuando exista). «Y» entre campos, «O» dentro de un campo y «no es», con el número de juegos en vivo mientras se edita. «Guardar este filtro como colección» desde la barra de filtros y «Convertir en manual».
> - [ ] Pestaña «Colecciones» en el lateral y una cuadrícula con todas las colecciones (mosaico de portadas o una portada elegida, número de juegos, icono en las inteligentes).
> - [ ] Agrupar por colección en las vistas que agrupan, con un grupo «Sin colección».
> - [ ] Orden propio por colección (nombre, sistema, año, añadido, última partida o manual); el orden manual, solo en las manuales.

Vitrina:

> - [ ] Un modo de la biblioteca con estantes: «Añadidos recientemente», «Favoritos», «Sin portada» y uno por cada colección fijada; «Seguir jugando» cuando haya estado del jugador. Añadir, quitar y reordenar estantes, cada uno con su orden. Reutiliza la vista «Estantes» y el arte ancho, el fondo y el logo de la tanda B.
> - [ ] Fijar una colección en el lateral.
> - [ ] ~~Carpetas de colecciones, de un solo nivel, solo para agruparlas.~~ (decision 1: not now)
> - [ ] Exportar e importar colecciones: JSON (por id y hash, avisando de lo que no encuentre) y, para frontends, colecciones propias de ES-DE y listas `.lpl` de RetroArch (enlaza con §6).
> - [ ] Importar favoritos de RetroArch y ES-DE a Favoritos, con vista previa y nunca solo.

Miguel's decisions (fixed, `TODO.md` §3.3): (1) no folders of collections at first; (2) a smart collection is never ordered by hand, «Convertir en manual» is offered; (3) hidden games leave every view, search and count unless «Mostrar ocultos»; (4) the Vitrina is not the default view: the last used view opens; (5) name **Vitrina** / **Showcase**; (6) block 4 devices follow collections as a selection source, the device never owns them (recorded only, §13). Miguel (this run): «también debe tenerlas en cuenta la CLI» — the CLI reads and writes collections, smart ones included.

## 3. What the code has today (read for this spec at `89b8b52e`)

| Area | Where | What it does now |
|---|---|---|
| Library DB | `crates/coverly-core/src/library/{mod,schema}.rs` | `SCHEMA_VERSION = 2`; `schema::step(from)` returns `SCHEMA_V1`/`SCHEMA_V2`; `LibraryDb::prepare` backs up (`backup_now`) and `migrate()` loops the steps in one `BEGIN IMMEDIATE` transaction; a newer file is refused (`LibraryDbError::Newer`). `games(id, root_id, system_id, title, rel_path, kind, region, …, first_seen_at, last_seen_at, missing_since)`, `UNIQUE(root_id, rel_path)`; `roots … ON DELETE CASCADE` to games. |
| Game ids | `metadata/store.rs` `LibraryDb::{game_by_location_path, game}` → `GameRow` | One lookup per call; nothing sends ids to the webview. |
| Entries | `src-tauri/src/library/view.rs` `EntryView { id (session index), system, rel_path, dir, name, ext, size, mtime, regions, art, location, content }`; `LibraryView { entries, locations, library, … }` | `id` is a per-open index. Library mode builds the view in `library_db.rs` `open_my_library` from parts (`Part::live` / `Part::snapshot`, `snapshot_part_view`, `mark_kept`) merged by `OpenLibrary::build`. |
| Sheet facts | `metadata::{resolve, sheet::sheet_data}`; table `game_fields` | Resolved per game when a sheet opens; gathered offline only when a sheet is opened (B4), so most games have no rows until then. |
| Filters | `src/lib/filters.ts` `Filters { query, art, systems, exts, regions, modifiedFrom/To, sizeMin/Max, content, locations }`, `matches`, `matchesArt`, `applyFilters`, `FacetField`; `src/stores/filterStore.ts` | AND across fields, OR within a field; no «no es»; system and location by **session index**. |
| Scope | `src/lib/scope.ts` `Scope = all \| orphans \| system \| folder \| location \| date`, `inScope` | The sidebar's choice. |
| Sidebar | `src/components/library/Sidebar.tsx` `Tab = 'folders' \| 'systems' \| 'date' \| 'locations' \| 'all'`, `TABS`, `fitTabs` (one row, overflow under «Más») | No collections. |
| Views | `src/lib/viewPrefs.ts` `ViewId = covers \| details \| columns \| gallery \| mounts \| shelves`, `VIEW_IDS` (⌘1–⌘6), `GroupBy`, `sanitisePrefs`, `remember`, `PrefsFile.last` | The last used view **is already remembered** per library and globally (`file.last`). |
| Shelves | `src/components/library/views/ShelvesView.tsx`, `src/lib/shelves.ts` (`SHELF_LIMIT = 60`, `shelfHeight`), `groupEntries` (`src/lib/grouping.ts`) | One row per group of the current `groupBy`; «Ver los N» cell. Each entry lands in exactly one section today. |
| Sort | `src/lib/sort.ts` `SortKey = library \| name \| system \| size \| mtime \| version \| content` | No «added», no «year». |
| Selection | `src/stores/selectionStore.ts` `{ selectedId, select }` | **Single selection only**; no game context menu anywhere (Details has a header column menu only). |
| Art in the panel | `PanelHero.tsx`, `HeroImage.tsx`, `src/hooks/useArtUrl.ts` | Background + logo (tanda B). |
| Art choices for fill | `fill/mod.rs` `FillEnv::plan` reads `ArtChoices::read(overrides_dir/art-choices.json)` and `Plan::apply_pins`; `library/choices_sync.rs` `mirror_of` mirrors only DB choices of a `KNOWN_SOURCES` source **with a URL** | An upload (`source = "upload"`, `state.rs` `keep_pick`) or a title-search pick without URL lives in the DB (`art_assets.store_sha1`) only: `coverly fill` never sees it, and a fill that replaces art can overwrite it (§12.2). |
| Apply | `jobs/mod.rs` `apply_plan` → `Ctx::apply_item` fetches `chosen` through `sources.iter().find(|s| s.id() == c.source)` and `ArtStore::get(&c.url)` | A candidate whose source is not in `sources` is skipped. |
| CLI | `crates/coverly-cli/src/library.rs` `LibraryCommand { Create, List, Status, Location, AddRoot, Scan, Import, Game }`, `library_dir(flag)`; `library_game.rs` `GameSelect { --game \| --location --path }` | No collections. |
| Engines group | `locales/{es,en}/ui.json` l. 1985 `systems.family.engine` and l. 2654 `onboard.family.engine` = «Motores y consolas de fantasía» / «Engines and fantasy consoles»; tests `src/screens/OrganizeScreen.test.tsx:228`, `src/components/organize/LeftInPlace.test.tsx:92`; decision in `docs/02-research/engine-group-names.md` | Miguel now chooses «Motores de juego». |

## 4. External research (summary; sources in `docs/02-research/collections-and-overview.md`)

- A collection is a **label**, never a copy (Steam, ES-DE, LaunchBox, RomM). Steam loses collections because they live in an opaque cache; ours live in the library DB and its backups.
- Steam's smart rules are AND-only (its most repeated complaint); LaunchBox and RomM do AND across fields and OR within a field; Apple adds nested groups and limits («Más adelante» here).
- Favourites and Hidden are system collections everywhere (Steam, GOG); GOG hides hidden games from search and counts too (decision 3).
- ES-DE custom collections: one file `custom-<Name>.cfg` per collection, one path per line with the `%ROMPATH%` placeholder; names strip `*",./:;<>\|`; duplicates get « (1)». ES-DE favourites are `<favorite>true</favorite>` in each system's `gamelist.xml`.
- RetroArch playlists (`.lpl`, JSON): `items[]` with `path` (`#inner` for a file inside a zip), `label`, `core_path`/`core_name` (`DETECT`), `crc32` (`XXXXXXXX|crc` or `serial|serial`), `db_name` (`<libretro system name>.lpl`); favourites are `content_favorites.lpl` with the same shape (`docs/02-research/source-capabilities.md` §… l. 368).

## 5. Decisions

Numbered **K1…** (colección) to stay apart from A (D1–D23), A.2 (D24–D58), B (B1–B20).

| # | Decision | Why |
|---|---|---|
| K1 | **Membership is keyed by `games.id`** (D12) and stored in the library DB (schema v3), never in `localStorage`, never by path. The webview receives each entry's game id (`EntryView.game_id`) and first-seen time (`EntryView.added`). An entry with no game row (folder mode, unknown system) has neither and cannot join a collection. | «que una colección no pierda juegos al volver a escanear, mover o cambiar de disco»: B3's fourth match already keeps ids across renames and moves. |
| K2 | **Three kinds**: `manual` (member rows), `smart` (a rule, no member rows), `system` (Favoritos and Ocultos: member rows, fixed `system_key`, cannot be renamed, deleted, converted or given a rule). System collections are created by the migration for every library and by `create_library`. | `TODO` Base items 2–4. |
| K3 | **A smart collection is a saved rule** (`rule_json`, §6.3): one clause per field, AND across clauses, OR among a clause's values, each clause can be «no es». Fields: system, genre, region, language, year, location, players, art, extension, favourite. «Estado del jugador» is reserved (not offered) until it exists. Membership is computed, never stored; counts are computed live. | Decision 2 + research §5.1. |
| K4 | **One rule, two evaluators bound by one fixture.** The webview evaluates rules with the library filter engine (`src/lib/filters.ts` helpers, extended with «no es» and the sheet fields) on the entries it already holds; the CLI evaluates them in Rust (`library::collections::rule`). Both run the same conformance fixture `crates/coverly-core/tests/fixtures/collections/rule-cases.json` (Rust test and Vitest), so they cannot drift. | Task: «evaluated with the existing filter engine»; the CLI must handle smart collections too (Miguel). Art states are known to the webview per entry; the CLI reads them from disk (K5). |
| K5 | **Sheet facts for rules** (genre, year, players, language) come from the resolved sheet (`metadata::resolve`) for every game that has `game_fields` rows, sent once per open by a new `library_game_facts` command and refreshed after sheet edits. A game without the fact **fails a positive clause and passes a «no es» clause**. The rule editor says how many games have a sheet. The CLI evaluates the art clause by reading each online location's art with the library layout (the audit's scan); games of offline locations are «unknown» for art and reported apart, never guessed. | Offline-first (B4): no gathering is triggered by a rule. Q-K1 asks whether a library-wide «Rellenar fichas» should come. |
| K6 | **Hidden** (decision 3): a game in Ocultos is dropped from every view, the search, the sidebar counts, the facets, smart-collection counts, Vitrina shelves and the CLI's `list`/`show` counts, unless «Mostrar ocultos» is on (a session toggle in «Opciones de vista», off at every start; `--include-hidden` in the CLI). Shown hidden games carry an «Oculto» mark and are dimmed. Opening the Ocultos collection itself shows its members (that is the way back). | GOG's rule; never a dead end. |
| K7 | **Revisions**: a collection holds the game row of the entry the user acted on (the representative revision of a folded game). A folded game counts as a member when **any** of its revisions is. | One visible tile per game; no surprise when the default revision changes. |
| K8 | **Offline games** keep their memberships (shown grey). Changing the membership of a game whose location is offline is refused (`location-offline`, «Conecta {volumen} para cambiar sus colecciones»), like the sheet (B17, Q-B5); renaming, reordering, deleting or exporting a collection that holds offline games is allowed (it changes no game). | A.2 read-only rule kept consistent (Q-K2). |
| K9 | **Undo**: every collection change writes the collection's previous state (row + members) to `collection_undo` and returns its id; the toast offers «Deshacer», which restores that state (a create is undone by deleting). The last 50 entries are kept. Deleting a system collection is impossible; emptying it is undoable. | «crear, renombrar y borrar con deshacer»; research §4 «Show undo after deleting». |
| K10 | **Names**: 1–64 characters after trim, no control characters, unique per library ignoring case and Unicode form (`name_norm` = NFC + lowercase); a clash is refused with `collection-exists` (inline error, never an automatic suffix in the app). Imports add « (2)», « (3)»… to a clashing name and say so in the preview. Names are shown as typed, never sliced. | ES-DE suffixes silently; we keep the user in control where they type. |
| K11 | **Order inside a collection**: `name`, `system`, `year`, `added`, or `manual` (manual collections only, decision 2). «Última partida» is listed in the spec for later and not offered (no player state yet). The sort is stored on the collection and used when its scope is open; changing the sort in that scope saves it there. Manual order is `collection_members.position`; dragging a tile in Covers or Details (with sort = manual) or Alt+←/→ (Alt+↑/↓ in Details) moves it. A smart collection's sort menu shows «Manual» disabled with «Convierte la colección en manual para ordenarla a mano». | Decision 2; LaunchBox. |
| K12 | **Group by collection** (`GroupBy = 'collection'`, offered only in library mode with at least one collection): a game appears **under each** collection it is in (manual, smart and Favoritos; never Ocultos), then «Sin colección». Sections are ordered by the sidebar order. Section rows carry the entry once per section; React keys and keyboard navigation use `section:entry`. | Steam and research §5.1 item 5. |
| K13 | **Pinned = in the sidebar and on the Vitrina**: «Fijar» puts the collection in the sidebar's «Fijadas» block (above the tabs, every tab) and adds its shelf to the Vitrina; «Quitar de la Vitrina» on its shelf unpins it (the menu says so). Built-in shelves are not collections and are added or removed on their own. | One concept instead of two flags that drift (Q-K3). |
| K14 | **Vitrina** is `ViewId = 'showcase'`, last in the switcher (⌘7), library mode only (hidden from the switcher and the ⌘7 binding in folder mode). The existing per-library `PrefsFile.last` already restores the last used view (decision 4); nothing defaults to it. It shows: an optional **hero** (the newest-added game of the first shelf that has a background, with its logo, as the panel's `PanelHero`; no hero when none has a background, never a placeholder), then the shelves in their order. Each shelf reuses `ShelvesView`'s row (tile size from the Estantes prefs, `SHELF_LIMIT`, «Ver los N»), sorted by its own sort. | Decision 4–5; reuse. |
| K15 | **Built-in shelves**: `recent` («Añadidos recientemente»: games with `added` in the last 30 days, newest first, then name), `favorites` (the Favoritos collection), `missing-cover` («Sin portada»: `art.cover === 'missing'`, online games only). Defaults: `recent`, `favorites`, `missing-cover`, then one per pinned collection. Empty shelves stay with a one-line hint (they are what the user asked for), except `missing-cover` which hides itself when nothing is missing. «Seguir jugando» is not built (no player state). | Research Q6 default. |
| K16 | **Shelf «Ver los N»** opens Cuadrícula with the shelf's scope: the collection (`{ kind: 'collection', id }`), `{ kind: 'recent' }` (a new scope, sorted by `added` desc), or the art filter `missing-cover` on all games. | Same destination as the existing «Ver los N». |
| K17 | **Multiple selection** is added to Covers, Details, Estantes and Vitrina: ⌘/Ctrl-click toggles, Shift-click extends from the anchor, ⌘/Ctrl-A selects the visible games; `selectedId` stays the anchor (the panel shows it). With two or more selected, a selection bar appears at the bottom of the central area: «{n} seleccionados», «Añadir a colección…», «Favorito», «Ocultar», «Quitar selección». Columns, Galería and Montajes keep single selection. | `TODO`: «desde la selección múltiple». |
| K18 | **Game menu**: a context menu on a game (right click, the ContextMenu key or Shift+F10) in every view: «Añadir a colección…», «Quitar de {colección}» (when the scope is a manual collection), «Añadir a Favoritos» / «Quitar de Favoritos», «Ocultar» / «Mostrar», «Abrir ficha». The star toggle sits on the tile (visible when favourite, on hover and focus otherwise) and in the panel's title row. | `TODO`: «estrella en la portada y en la ficha», «menú contextual». |
| K19 | **Drag to the sidebar**: dragging games (the selection when the dragged tile is in it) onto a manual collection or Favoritos in the sidebar adds them; smart collections and Ocultos refuse the drop (cursor `no-drop`, tooltip). Keyboard path: «Añadir a colección…». | `TODO`: «arrastrando al lateral». |
| K20 | **Export**: Coverly JSON (§8.1: every member by game id, with `content_key`, `crc32`, size, system and path so another machine can match), ES-DE (`custom-<Name>.cfg`, §8.2), RetroArch (`<Name>.lpl`, §8.3). Smart collections export their current members (JSON also carries the rule). Games of offline locations are exported in JSON (by id and hash) but **skipped** in ES-DE/RetroArch (their path is unknown) and counted in the report. Files are written only where the user chose, atomically, never inside a location (`ForbiddenDirs`). | Research §5.1 item 11; block 6 owns full frontend export. |
| K21 | **Import is always a preview, then an explicit apply** (decision of the TODO: «con vista previa y nunca solo»). Formats: Coverly JSON, ES-DE `custom-*.cfg`, RetroArch `.lpl`, plus favourites from RetroArch `content_favorites.lpl` and ES-DE `gamelist.xml`. Each item is matched (§8.4) and shown with how it matched; name-only matches start unticked. Apply creates a manual collection (or adds to Favoritos for favourites, or to an existing manual collection chosen in the preview); it never removes members and never touches files. The preview lives 10 minutes in memory (`import-expired` after). | Never automatic; user sees every guess. |
| K22 | **No new crate, no new npm package.** `serde_json`, `rusqlite`, `uuid`, `unicode-normalization`, `quick-xml` 0.38 (already used by `gamelist.rs`) are dependencies. In-app drag (tiles to the sidebar, manual reorder) uses **pointer events** (`pointerdown`/`pointermove`/`pointerup` with a 6 px threshold and a small floating label), not the HTML5 drag API: the window keeps Tauri's native file drop (`onDragDropEvent` in `tauriBackend.ts`, `dragDropEnabled` on by default), which on Windows swallows HTML5 drag events inside the webview. | Supply chain; works the same on macOS, Windows and Linux. |
| K23 | **Library mode only.** «Abrir carpeta» shows no collections, no Vitrina, no star, no group by collection; the CLI commands need the library (exit 2 `no-library` otherwise). | No game ids outside the library. |

## 6. Data model

### 6.1 Schema v3

```sql
-- v2 → v3, one transaction after the pre-migration backup (D2, D3). Only adds.
CREATE TABLE IF NOT EXISTS collections (
  id             TEXT PRIMARY KEY,                     -- UUID v4
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  kind           TEXT NOT NULL CHECK (kind IN ('manual','smart','system')),
  system_key     TEXT CHECK (system_key IN ('favorites','hidden')),
  name           TEXT NOT NULL,                        -- '' for system ones (localised in the UI)
  name_norm      TEXT NOT NULL,                        -- NFC + lowercase; system: the key
  icon           TEXT,                                 -- one of COLLECTION_ICONS (§6.4) or NULL
  color          TEXT,                                 -- one of COLLECTION_COLORS (§6.4) or NULL
  cover_game_id  TEXT REFERENCES games(id) ON DELETE SET NULL,
  sort_field     TEXT NOT NULL DEFAULT 'name',         -- name | system | year | added | manual
  sort_dir       TEXT NOT NULL DEFAULT 'asc',
  rule_json      TEXT,                                 -- smart only (§6.3)
  pinned         INTEGER NOT NULL DEFAULT 0,
  position       INTEGER NOT NULL,
  created_at     INTEGER NOT NULL,
  updated_at     INTEGER NOT NULL,
  CHECK ((kind = 'system') = (system_key IS NOT NULL)),
  CHECK ((kind = 'smart') = (rule_json IS NOT NULL))
);
CREATE UNIQUE INDEX IF NOT EXISTS collections_name ON collections (library_id, name_norm);
CREATE UNIQUE INDEX IF NOT EXISTS collections_system ON collections (library_id, system_key) WHERE system_key IS NOT NULL;

CREATE TABLE IF NOT EXISTS collection_members (
  collection_id  TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
  game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  position       INTEGER,                              -- manual order; NULL = after the ordered ones, by added_at
  added_at       INTEGER NOT NULL,
  PRIMARY KEY (collection_id, game_id)
);
CREATE INDEX IF NOT EXISTS collection_members_game ON collection_members (game_id);

CREATE TABLE IF NOT EXISTS showcase_shelves (
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  key            TEXT NOT NULL,                        -- 'recent' | 'favorites' | 'missing-cover' | 'c:<collection id>'
  collection_id  TEXT REFERENCES collections(id) ON DELETE CASCADE,
  sort_field     TEXT NOT NULL,
  sort_dir       TEXT NOT NULL,
  position       INTEGER NOT NULL,
  PRIMARY KEY (library_id, key)
);

CREATE TABLE IF NOT EXISTS collection_undo (
  id             INTEGER PRIMARY KEY,
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  at             INTEGER NOT NULL,
  op             TEXT NOT NULL,                        -- create | rename | style | delete | members | order | rule | convert | pin | sort | shelves
  collection_id  TEXT,
  before_json    TEXT                                  -- the collection (row + members) or the shelves before; NULL after a create
);

INSERT OR IGNORE INTO collections (id, library_id, kind, system_key, name, name_norm, position, created_at, updated_at)
  SELECT lower(hex(randomblob(16))), id, 'system', 'favorites', '', char(1) || 'favorites', 0, strftime('%s','now'), strftime('%s','now') FROM libraries;
INSERT OR IGNORE INTO collections (id, library_id, kind, system_key, name, name_norm, position, created_at, updated_at)
  SELECT lower(hex(randomblob(16))), id, 'system', 'hidden', '', char(1) || 'hidden', 1, strftime('%s','now'), strftime('%s','now') FROM libraries;
```

- System rows get a 32-hex id (not a dashed UUID); ids are opaque everywhere, so both shapes are fine. Their `name_norm` is `char(1) || 'favorites'` / `char(1) || 'hidden'` (written so in the SQL above: replace `'favorites'`/`'hidden'` in the `name_norm` column by `char(1) || '…'`): a validated user name never contains a control character, so a collection typed «favorites» never clashes with the system row.
- `showcase_shelves` rows are seeded lazily (`LibraryDb::shelves` inserts the defaults of K15 when the library has none).
- `roots … ON DELETE CASCADE` → games → `collection_members`: removing a location drops its games from every collection. The location-removal dialog gains «Sus juegos saldrán de {n} colecciones» when n > 0 (Q-K4).
- `SCHEMA_VERSION = 3`; `schema::step(2) = Some(SCHEMA_V3)`. A v2 build opening a v3 file refuses it (`Newer`), the pre-migration backup is v2 (CHANGELOG note).

### 6.2 Core types (`crates/coverly-core/src/library/collections/`)

| Item | Role |
|---|---|
| `model.rs` | `CollectionKind { Manual, Smart, System }`, `SystemKey { Favorites, Hidden }`, `SortField { Name, System, Year, Added, Manual }`, `SortDir`, `Collection { id, kind, system_key, name, icon, color, cover_game_id, sort: (SortField, SortDir), rule: Option<Rule>, pinned, position, created_at, updated_at, members: Vec<String> /* game ids in order; empty for smart */ }`, `validate_collection_name(&str) -> Result<String, CollectionError>`, `name_norm(&str) -> String`, `COLLECTION_ICONS`, `COLLECTION_COLORS`. |
| `rule.rs` | `Rule { v: u32, all: Vec<Clause> }`, `Clause { field: RuleField, not: bool, values: ClauseValues }`, `RuleField { System, Genre, Region, Language, Year, Location, Players, Art, Ext, Favorite }`, `ClauseValues::{Ids(Vec<String>), Range { from: Option<i32>, to: Option<i32> }, AtLeast(u8), Flag(bool)}`; `Rule::parse(&str) -> Result<Rule, RuleError>` (bounds §6.3), `Rule::to_json()`; `Subject { system_id, regions, languages, genres, year, location_id, players_max, art: Option<ArtFacts>, ext, favorite }`; `Rule::eval(&Subject) -> Eval { Match, NoMatch, Unknown }` (`Unknown` only when an art clause meets `art: None`). |
| `store.rs` (on `LibraryDb`) | `collections() -> Vec<Collection>` (system first, then `position`); `collection(id)`; `collection_by_name(name)` (accepts `@favorites`, `@hidden`); `create_collection(NewCollection, now) -> (Collection, UndoId)`; `rename_collection`, `style_collection(icon, color, cover)`, `set_rule`, `set_sort`, `set_pinned`, `reorder_collections(&[id])`; `delete_collection(id)`; `add_members(id, &[game_id], now)`, `remove_members(id, &[game_id])`, `order_members(id, &[game_id])`, `convert_to_manual(id, &[game_id])`; `undo_collection(UndoId) -> Collection id`; `shelves() -> Vec<ShelfRow>` (seeds defaults), `set_shelves(&[ShelfRow])`; `system_collection(SystemKey)`; `game_ids_by_path(root_id) -> HashMap<String /* rel */, (String /* id */, i64 /* first_seen_at */)>`. Each write is one transaction, takes `backup_daily` first and records one `collection_undo` row (trimmed to 50). Refusals: `UnknownCollection`, `SystemCollection`, `NotManual`, `Exists`, `BadName`, `BadRule`, `UnknownGame`. |
| `facts.rs` | `GameFacts { genres: Vec<String>, year: Option<i32>, players_max: Option<u8>, languages: Vec<String> }`; `LibraryDb::game_facts(prefs: &ResolvePrefs) -> BTreeMap<String, GameFacts>`: one query over `game_fields` for the four fields, resolved with `metadata::resolve`; `year` = the smallest year among the resolved `release_date` qualifiers. |
| `exchange.rs` | `CollectionsFile` (§8.1) serde; `write_json`, `write_esde(collection, games, opts) -> String`, `write_lpl(...) -> String`; readers `read_json`, `read_esde_cfg`, `read_lpl`, `read_esde_gamelist_favorites`; `match_items(db, items, roots) -> Vec<Matched>` (§8.4); `ImportPreview`, `ImportItem { label, path, method: Option<MatchMethod>, game_id: Option<String>, ticked: bool }`. Every reader is bounded (8 MiB file, 50 000 items, 4 KiB per path) and never follows a path into the filesystem other than to compare it with library locations. |

### 6.3 Rule JSON (version 1)

```json
{ "v": 1,
  "all": [
    { "field": "system",   "in": ["snes", "gba"] },
    { "field": "genre",    "in": ["RPG"], "not": false },
    { "field": "region",   "in": ["japan"], "not": true },
    { "field": "year",     "from": 1990, "to": 1999 },
    { "field": "players",  "atLeast": 2 },
    { "field": "art",      "in": ["missing-cover"] },
    { "field": "favorite", "is": true }
  ] }
```

- Fields and values: `system` (system ids, `SystemDb`), `genre` (free text, compared NFC + case-insensitively, exact), `region` (Coverly `Region` kebab serde names, the same strings as `REGIONS` in `src/ipc/types.ts`: `world`, `usa`, `europe`, `japan`…), `language` (ISO 639-1), `year` (`from`/`to` inclusive, 1970–2100, at least one), `location` (location ids), `players` (`atLeast` 1–64, compared with the resolved max players), `art` (`missing-any`, `missing-cover`, `missing-screenshot`, `missing-title`, `complete` — the `ArtFilter` values except `all`), `ext` (lowercase, no dot), `favorite` (`is`). Each field at most once; at most 12 clauses; at most 64 values per clause; strings ≤ 128 chars; `not` defaults to false and is refused on `favorite` (use `is: false`).
- Unknown `v`, unknown field, wrong value shape → `bad-rule` (on save and on import). A stored rule the build cannot read (a newer Coverly wrote it) is kept untouched, counted as 0, shown with «Regla de una versión más nueva de Coverly» and not editable.
- Semantics: a game matches when every clause matches; a clause matches when the game's value is in the list (any of its values for multi-valued facts: regions, genres, languages), negated by `not`. A missing fact → positive fails, `not` passes (K5). Hidden games never match unless «Mostrar ocultos» (K6).

### 6.4 Icons and colours

`COLLECTION_ICONS` = eight `lucide-react` (1.59, already a dependency) icons: `folder`, `star`, `heart`, `gamepad-2`, `trophy`, `clock`, `bookmark`, `flag`; stored by these kebab names, mapped to components in one table in the webview. `COLLECTION_COLORS` = `chart-1` … `chart-5`, the categorical tokens that already exist in `design/tokens.json` (light and dark); no new tokens. Colour is a small swatch beside the name, never a fill, and never the only cue (the name is always shown).

## 7. Interfaces

### 7.1 App (`src-tauri/src/library/collections.rs`, new; `ipc.rs`; `lib.rs`; `error.rs`; `library_db.rs`)

`EntryView` gains two optional fields (left out when absent, so folder mode and fixtures keep their shape):

```rust
/// The library game behind the entry (D12), library mode only.
#[serde(skip_serializing_if = "Option::is_none")]
pub game_id: Option<String>,
/// When the library first saw the game (`games.first_seen_at`, Unix seconds).
#[serde(skip_serializing_if = "Option::is_none")]
pub added: Option<i64>,
```

Filled in `open_my_library` after each part's sync (live) or load (snapshot) by `LibraryDb::game_ids_by_path(root_id)` (one query per location), and kept by `refresh_entries` / `refresh_location`.

| Command | Arguments | Returns | Errors |
|---|---|---|---|
| `library_collections` | — | `CollectionsView { collections: CollectionView[], shelves: ShelfView[] }` | `no-library` |
| `library_game_facts` | — | `Record<string /* game id */, GameFactsView>` | `no-library` |
| `create_collection` | `name`, `kind: 'manual' \| 'smart'`, `rule?`, `icon?`, `color?`, `games?: string[]` | `CollectionChange { view: CollectionsView, undo: number }` | `bad-collection-name`, `collection-exists`, `bad-rule`, `unknown-game`, `location-offline` |
| `update_collection` | `id`, `patch: { name?, icon?, color?, cover_game_id?, rule?, sort?, pinned? }` | `CollectionChange` | + `system-collection`, `not-smart`, `unknown-collection` |
| `delete_collection` | `id` | `CollectionChange` | `system-collection`, `unknown-collection` |
| `set_collection_members` | `id`, `add: string[]`, `remove: string[]` | `CollectionChange` | `not-manual` (smart), `location-offline`, `unknown-game` |
| `order_collection` | `id`, `games: string[]` (the full new order) | `CollectionChange` | `not-manual` |
| `order_collections` | `ids: string[]` | `CollectionChange` | — |
| `convert_collection` | `id`, `games: string[]` (the members the user sees now) | `CollectionChange` | `not-smart` |
| `set_showcase_shelves` | `shelves: ShelfInput[]` | `CollectionChange` | `bad-shelf` |
| `undo_collection_change` | `undo` | `CollectionsView` | `undo-expired` |
| `export_collections` | `ids`, `format: 'json' \| 'esde' \| 'retroarch'`, `dest` (file for one, folder for several), `options: { rom_path?: string }` | `ExportReportView { files: string[], games: number, skipped_offline: number }` | `forbidden-dir`, `io` |
| `preview_collection_import` | `path`, `format: 'json' \| 'esde' \| 'retroarch' \| 'retroarch-favorites' \| 'esde-favorites'` | `ImportPreviewView { token, collections: { name, final_name, items: ImportItemView[] }[], skipped: number }` | `import-format`, `io` |
| `apply_collection_import` | `token`, `targets: { index, into?: string /* collection id */, exclude: string[] /* game ids */ }[]` | `CollectionChange` | `import-expired`, `location-offline` |

```ts
interface CollectionView {
  id: string; kind: 'manual' | 'smart' | 'system'; system_key?: 'favorites' | 'hidden';
  name: string;                 // '' for system ones
  icon?: string; color?: string; cover_game_id?: string;
  sort: { field: 'name' | 'system' | 'year' | 'added' | 'manual'; dir: 'asc' | 'desc' };
  rule?: CollectionRule;        // smart; absent + rule_unreadable: true for a newer rule
  rule_unreadable?: true;
  pinned: boolean; position: number;
  members?: string[];           // manual and system, in order
}
interface ShelfView { key: string; collection_id?: string; sort: CollectionView['sort']; position: number }
interface GameFactsView { genres?: string[]; year?: number; players?: number; languages?: string[] }
interface ImportItemView { label: string; path?: string; game_id?: string; method?: 'id' | 'hash' | 'path' | 'name'; ticked: boolean; title?: string }
```

Counts are computed in the webview (it holds the entries and their art); `CollectionsView` carries no counts.

### 7.2 Webview

| Item | Role |
|---|---|
| `src/lib/collectionRule.ts` | `CollectionRule` type, `ruleMatches(rule, subject) -> boolean`, `subjectOf(entry, facts, ctx)`; built on exported helpers of `filters.ts` (`matchesArt`, plus new `inList`); `filtersToRule(filters, view) -> { rule, dropped: ('query' \| 'dates' \| 'size' \| 'content')[] }`; `ruleFields()`. |
| `src/lib/filters.ts` | exports the per-field helpers the rule needs; `matches` gains `hidden` exclusion through a `hiddenIds` set argument (K6). |
| `src/stores/collectionsStore.ts` (new) | `collections`, `shelves`, `facts`, `showHidden` (session), derived `membersOf(id, entries)` (manual: set; smart: rule over entries; memoised per entries/facts/collection version), `hiddenIds`, `favoriteIds`; actions wrapping the commands with the undo toast. |
| `src/lib/scope.ts` | `Scope` gains `{ kind: 'collection'; id: string }` and `{ kind: 'recent' }`; `inScope` takes the store's membership function. |
| `src/lib/viewPrefs.ts` | `ViewId` gains `'showcase'` (last; ⌘7); `GroupBy` gains `'collection'`; `sanitisePrefs` accepts both. |
| `src/lib/sort.ts` | `SortKey` gains `'added'`, `'year'` (year from facts; unknown last), `'manual'` (collection order). |
| `src/lib/grouping.ts` | `groupEntries` supports `collection`, placing an entry in several sections (K12). |
| `src/stores/selectionStore.ts` | adds `selected: ReadonlySet<number>`, `toggle(id)`, `extendTo(id, ordered)`, `selectAll(ids)`, `clear()`; `selectedId` stays the anchor. |
| Components | `components/library/collections/{CollectionsTab, PinnedCollections, CollectionsGrid, CollectionTile, CollectionHeader, CollectionDialog (create/rename/style), RuleEditor, AddToCollection (picker), GameMenu, FavoriteStar, SelectionBar, ExportDialog, ImportDialog}.tsx`; `views/ShowcaseView.tsx`, `views/ShowcaseShelf.tsx`; changes in `Sidebar`, `ViewSwitcher`, `ViewOptions` («Mostrar ocultos»), `FilterPanel` («Guardar este filtro como colección»), `CoverTile` (star, selection, drag source), `DetailsView`/`ShelvesView`/`CoversView` (multi-select, menu), `DetailDrawer`/`PanelHero` (star), `RootList` (removal note). |

### 7.3 CLI (`crates/coverly-cli/src/library_collection.rs`, new)

```
coverly library collection list [--json] [--include-hidden]
coverly library collection show COLLECTION [--json] [--include-hidden]
coverly library collection create NAME [--rule JSON | --rule-file FILE] [--icon ICON] [--color COLOR]
coverly library collection add COLLECTION (--game GAME_ID… | --location LOCATION_ID --path REL_PATH…)
coverly library collection remove COLLECTION (same selectors)
coverly library collection rename COLLECTION NEW_NAME
coverly library collection delete COLLECTION [--yes]
coverly library collection undo UNDO_ID
coverly library collection export COLLECTION… --format json|esde|retroarch --out PATH [--rom-path PREFIX] [--force]
coverly library collection import FILE --format json|esde|retroarch|retroarch-favorites|esde-favorites [--into COLLECTION] [--include-name-matches] [--apply]
```

- `COLLECTION` is a name (case-insensitive) or an id; `@favorites` and `@hidden` name the system ones.
- `list` prints name, kind, members (computed; smart via K4/K5 with «art: N unknown» when an art clause met offline games), pinned. `show` prints the members (title, system, location, game id) in the collection's sort. `--json` everywhere it lists.
- `import` without `--apply` prints the preview (matched with method, unmatched) and exits 0 without writing; with `--apply` it writes; name-only matches are applied only with `--include-name-matches` (they start unticked in the app).
- `delete`, `add` and `remove` print the undo id, and `undo UNDO_ID` takes it back (revised after review: the id was otherwise unusable outside the app). `delete` asks on a terminal and needs `--yes` without one.
- `export` never replaces an existing file: it writes `name (n).ext` and says so; `--force` replaces. Exports keep hidden members (hiding is a view filter).
- Exit 2 for user errors (`no-library`, `unknown-collection`, `system-collection`, `bad-rule`, `location-offline`, `collection-exists`), as `library game`. `--library-dir` as every `library` subcommand.

## 8. Exchange formats

### 8.1 Coverly JSON

```json
{ "format": "coverly-collections", "version": 1, "exported_at": 1766102400,
  "library": { "id": "…", "name": "Mi biblioteca" },
  "collections": [
    { "name": "RPG pendientes", "kind": "manual", "icon": "trophy", "color": null,
      "sort": { "field": "manual", "dir": "asc" }, "rule": null,
      "games": [ { "game_id": "…", "system": "snes", "title": "Chrono Trigger (USA)",
                   "path": "SNES/Chrono Trigger (USA).sfc", "content_key": "crc32:2d206bf7:4194304",
                   "crc32": "2d206bf7", "size": 4194304 } ] } ] }
```

System collections export as `"kind": "system", "system_key": "favorites"` and import into the system collection.

### 8.2 ES-DE

`custom-<Name>.cfg`, UTF-8, `\n`, one line per member: `%ROMPATH%/<system folder in the ES-DE layout>/<path inside the system folder>`. The ES-DE folder comes from the built-in `esde` profile (`profiles::naming::system_folder(profile, system, db, &overrides)` → `FolderChoice`; the user's folder overrides from settings apply); a system without a folder choice is skipped and reported. `--rom-path PREFIX` replaces `%ROMPATH%`. The file name strips `*",./:;<>\|` from the name (ES-DE's rule) and refuses an empty result. Import reads the same lines, maps the folder back with `Profile::folder_owner`, and matches by system + path inside the system folder, then by system + file name.

### 8.3 RetroArch

```json
{ "version": "1.5", "default_core_path": "", "default_core_name": "",
  "label_display_mode": 0, "right_thumbnail_mode": 0, "left_thumbnail_mode": 0, "sort_mode": 0,
  "items": [ { "path": "/Volumes/TinyExt/Roms/SNES/Chrono Trigger (USA).sfc", "label": "Chrono Trigger (USA)",
               "core_path": "DETECT", "core_name": "DETECT", "crc32": "2D206BF7|crc",
               "db_name": "Nintendo - Super Nintendo Entertainment System.lpl" } ] }
```

`path` is the file on the location now, or `--rom-path PREFIX` + the path inside the location; `crc32` only when the library knows it (`files.crc32`), else `"DETECT"`; `db_name` = `<System.libretro>.lpl` (the `libretro` field of `systems.toml`, e.g. `Atari - 2600`; the field is left out when the system has none). Import reads `items[].{path,label,crc32,db_name}` (also from `content_favorites.lpl`).

### 8.4 Matching (import)

In order, first hit wins: (1) `game_id` of this library (JSON); (2) `content_key` or `crc32` + size (JSON, `.lpl` `crc32`) against `games.content_key` / `files.crc32`; (3) path: an absolute path under an online location's current path, or a `%ROMPATH%`/system-relative path, to `(root, rel_path)`; (4) name: same system (from `db_name`, ES-DE folder or JSON `system`) and the same file stem, else the same normalised title — marked `name`, unticked by default. Ambiguous name matches (two games) are left unmatched and listed. Unmatched items are listed with their label and path; nothing is created for them.

## 9. UI

### 9.1 Design plan (impeccable Operate mode + frontend-design)

Operate surface inside the incumbent system (`docs/08-brand/brand.md`, `design/tokens.json`); no new tokens; Atkinson Hyperlegible Next for UI, Archivo only for the Vitrina hero title, Mono for counts.

- **Colour**: greyboard surfaces; buckram for primary actions, focus, the selected tiles' ring and the drop target outline; the favourite star is filled with the text colour step (not yellow: colour would read as status); manila only for offline notes. Collection colours are small swatches beside names.
- **The memorable element**: the Vitrina hero — the newest game's background bleeding edge to edge with its logo, then quiet shelves. Everything else reuses existing rows, menus and dialogs.
- **Restraint**: no card grid of stats, no gradient across the page, no eyebrows, no all-caps, no middle-dot strings. The collections grid is tiles of art (mosaic) with a name and a number under each, not cards.
- **Motion**: none on load; existing 150 ms transitions; the hero fades in once loaded unless reduced motion; drag shows a small floating label «{n} juegos» under the pointer (reduced motion: no follow animation).

### 9.2 Sidebar (library mode, 1440 × 900)

```
┌ Sidebar (18rem) ───────────────────────┐
│ Fijadas                                │
│  ★ Favoritos                       42  │
│  ▦ RPG pendientes                  17  │
│  ⚙ Sin portada de SNES (inteligente) 9 │
│ ────────────────────────────────────── │
│ [Carpetas][Sistemas][Fecha][Colecciones][Más ▾] │
│                                        │
│  Colecciones                Ver todas  │
│  ★ Favoritos                       42  │
│  ⦸ Ocultos                          3  │
│  ▦ RPG pendientes          ●       17  │
│  ⚙ Sin portada de SNES              9  │
│  + Nueva colección                     │
│  + Nueva colección inteligente         │
└────────────────────────────────────────┘
```

- The «Colecciones» tab joins `TABS` before «Todo» and folds into «Más» like the others (`fitTabs`).
- Rows are drop targets (K19); a smart or Ocultos row shows `no-drop` while dragging.
- Each row has a «⋯» menu: Renombrar, Icono y color, Fijar / Desfijar, Editar reglas (smart), Convertir en manual (smart), Exportar…, Borrar (with undo). Favoritos: Importar favoritos…, Exportar…. Ocultos: Exportar….
- Counts exclude hidden games unless «Mostrar ocultos» (K6); Ocultos' own count is always shown.
- With no user collection: «Agrupa tus juegos como quieras. Una colección no copia archivos.» + the two «Nueva…» buttons.

### 9.3 Collections grid («Ver todas»)

```
┌──────────────────────────────────────────────────────────────────────┐
│ Colecciones                                   Nueva colección   ⋯    │
│                                                                      │
│ ┌────┬────┐ ┌────┬────┐ ┌─────────┐ ┌────┬────┐                     │
│ │ ▣  │ ▣  │ │ ▣  │ ▣  │ │ chosen  │ │    │    │                     │
│ ├────┼────┤ ├────┼────┤ │  cover  │ │ Arrastra │                    │
│ │ ▣  │ ▣  │ │ ▣  │    │ │         │ │ juegos   │                    │
│ └────┴────┘ └────┴────┘ └─────────┘ └────┴────┘                     │
│ Favoritos    RPG pendientes ⚙ Sin portada…  Para la Anbernic        │
│ 42 juegos    17 juegos        9 juegos      0 juegos                │
└──────────────────────────────────────────────────────────────────────┘
```

- A central-area page (like the full sheet overlay of tanda B) with `region` role and focus on its heading; Escape returns. Tiles: 2 × 2 mosaic of the first four members' covers (by the collection's sort) or the chosen cover (`cover_game_id`); empty manual: dashed hairline and «Arrastra juegos aquí»; smart with 0: «Ningún juego cumple las reglas». Ocultos is not in the grid.
- Click opens the collection scope; the tile has the same «⋯» menu.

### 9.4 A collection open (scope `collection`)

```
┌──────────────────────────────────────────────────────────────────────┐
│ ▦ RPG pendientes   17 juegos        Ordenar: Manual ▾   Exportar  ⋯  │
│ (smart:) Reglas: Sistema es SNES, GBA · Género es RPG   Editar reglas │
│ [tiles … drag to reorder when Manual]                                │
└──────────────────────────────────────────────────────────────────────┘
```

(The middle dot in the rules line above is sketch shorthand; the real UI lists each clause as its own item.)

### 9.5 Rule editor (dialog)

```
┌ Nueva colección inteligente ─────────────────────────────────┐
│ Nombre  [Sin portada de SNES                   ]             │
│                                                              │
│ Los juegos que cumplan todas estas condiciones:              │
│ [Sistema ▾]  [es ▾]      [SNES ×] [GBA ×] [+]          ✕     │
│ [Arte    ▾]  [es ▾]      [Falta la portada ×] [+]      ✕     │
│ [Región  ▾]  [no es ▾]   [Japón ×] [+]                 ✕     │
│ + Añadir condición                                           │
│                                                              │
│ Coinciden 128 juegos                                         │
│ Género, año, jugadores e idioma salen de la ficha:           │
│ 312 de 900 juegos la tienen.                                 │
│                                   [Cancelar] [Guardar]       │
└──────────────────────────────────────────────────────────────┘
```

- Values are chosen from the library's own facets (systems, regions, locations, extensions present; genres and languages present in the facts) with type-ahead; year is two number fields; players one number; favourite a switch. The count updates as you edit (debounced 150 ms) and announces through `aria-live="polite"`.
- «Guardar este filtro como colección» (FilterPanel footer) opens this dialog prefilled from `filtersToRule`; parts the rule cannot hold (search text, dates, size, content chips) are named under the count: «No se guardan: la búsqueda y el tamaño».

### 9.6 Add to collection (picker)

A popover with a search field, the manual collections (ticked when every selected game is in it, mixed state when some are), «Nueva colección…» at the bottom (creates with the typed text and adds). Enter toggles the highlighted row; changes apply at once with an undo toast «Añadidos 3 juegos a RPG pendientes · Deshacer».

### 9.7 Vitrina (1440 × 900)

```
┌ sidebar ┬─────────────────────────────────────────────────────────┬ panel ┐
│         │█████████ background of the newest game, full width █████│       │
│         │███  [LOGO]                                         ██████│       │
│         │███  Metroid Prime        Añadido hace 2 días  Ver ficha ██│       │
│         │ Añadidos recientemente          Ordenar ▾  ⋯   Ver los 34 │       │
│         │ [▣][▣][▣][▣][▣][▣][▣][▣][▣] ›                            │       │
│         │ Favoritos                        Ordenar ▾  ⋯   Ver los 42 │       │
│         │ [▣][▣][▣][▣][▣][▣][▣][▣][▣] ›                            │       │
│         │ Sin portada                      Ordenar ▾  ⋯   Ver los 9  │       │
│         │ [▢][▢][▢] …                                               │       │
│         │ RPG pendientes                   Ordenar ▾  ⋯   Ver los 17 │       │
│         │ …                                                         │       │
│         │ + Añadir estante                                          │       │
└─────────┴─────────────────────────────────────────────────────────┴───────┘
```

- The hero is at most 40 % of the viewport height (as the full sheet); at 900 × 700 it is 30 % and the title row wraps under the logo. «Ver ficha» opens the tanda B full sheet.
- Shelf «⋯»: Subir, Bajar, Quitar estante (for a collection: «Quitar de la Vitrina (deja de estar fijada)»). Keyboard: Alt+↑/↓ on a focused shelf header moves it. «+ Añadir estante» lists the built-in shelves not shown and the unpinned collections.
- Tiles reuse `CoverTile` (art from the Estantes prefs `art`, star, selection, drag); arrow keys move within a shelf, ↑/↓ between shelves (the existing Estantes keyboard model).
- Offline games show grey as everywhere; `missing-cover` counts only online games.

### 9.8 Copy (es / en), new keys

| Key | es | en |
|---|---|---|
| `collections.tab` | Colecciones | Collections |
| `collections.pinned` | Fijadas | Pinned |
| `collections.all` | Ver todas | See all |
| `collections.gridTitle` | Colecciones | Collections |
| `collections.favorites` | Favoritos | Favorites |
| `collections.hidden` | Ocultos | Hidden |
| `collections.new` | Nueva colección | New collection |
| `collections.newSmart` | Nueva colección inteligente | New smart collection |
| `collections.empty` | Agrupa tus juegos como quieras. Una colección no copia archivos. | Group your games any way you like. A collection never copies files. |
| `collections.count` | {count, plural, one {# juego} other {# juegos}} | {count, plural, one {# game} other {# games}} |
| `collections.smart` | Inteligente | Smart |
| `collections.dropHere` | Arrastra juegos aquí | Drag games here |
| `collections.noMatch` | Ningún juego cumple las reglas | No game matches the rules |
| `collections.rename` / `style` / `pin` / `unpin` / `editRules` / `convert` / `export` / `delete` | Renombrar / Icono y color / Fijar / Desfijar / Editar reglas / Convertir en manual / Exportar… / Borrar | Rename / Icon and color / Pin / Unpin / Edit rules / Convert to manual / Export… / Delete |
| `collections.convertNote` | Guarda los {count} juegos de ahora como una colección normal; las reglas se quitan. | Keeps today's {count} games as a regular collection; the rules are removed. |
| `collections.deleted` | Borrada «{name}» | Deleted «{name}» |
| `collections.undo` | Deshacer | Undo |
| `collections.added` | {count, plural, one {Añadido # juego a {name}} other {Añadidos # juegos a {name}}} | {count, plural, one {Added # game to {name}} other {Added # games to {name}}} |
| `collections.removed` | {count, plural, one {Quitado # juego de {name}} other {Quitados # juegos de {name}}} | {count, plural, one {Removed # game from {name}} other {Removed # games from {name}}} |
| `collections.addTo` | Añadir a colección… | Add to collection… |
| `collections.removeFrom` | Quitar de {name} | Remove from {name} |
| `collections.search` | Buscar colección | Search collections |
| `collections.favorite` / `unfavorite` | Añadir a Favoritos / Quitar de Favoritos | Add to Favorites / Remove from Favorites |
| `collections.hide` / `unhide` | Ocultar / Mostrar | Hide / Unhide |
| `collections.hiddenMark` | Oculto | Hidden |
| `collections.showHidden` | Mostrar ocultos | Show hidden |
| `collections.dropRefused` | Las colecciones inteligentes se llenan solas con sus reglas | Smart collections fill themselves from their rules |
| `collections.manualSortOff` | Convierte la colección en manual para ordenarla a mano | Convert the collection to manual to order it by hand |
| `collections.sort.{name,system,year,added,manual}` | Nombre / Sistema / Año / Añadido / Manual | Name / System / Year / Added / Manual |
| `collections.offline` | Conecta {volume} para cambiar sus colecciones | Connect {volume} to change its collections |
| `collections.removeLocation` | {count, plural, one {Sus juegos saldrán de # colección} other {Sus juegos saldrán de # colecciones}} | {count, plural, one {Its games will leave # collection} other {Its games will leave # collections}} |
| `collections.unreadableRule` | Regla de una versión más nueva de Coverly | Rule from a newer version of Coverly |
| `collections.groupNone` | Sin colección | No collection |
| `rules.title` | Los juegos que cumplan todas estas condiciones: | Games that meet all of these conditions: |
| `rules.field.{system,genre,region,language,year,location,players,art,ext,favorite}` | Sistema / Género / Región / Idioma / Año / Ubicación / Jugadores / Arte / Extensión / Favorito | System / Genre / Region / Language / Year / Location / Players / Art / Extension / Favorite |
| `rules.is` / `rules.isNot` | es / no es | is / is not |
| `rules.from` / `rules.to` | Desde / Hasta | From / To |
| `rules.atLeast` | Al menos | At least |
| `rules.add` | Añadir condición | Add condition |
| `rules.matches` | {count, plural, one {Coincide # juego} other {Coinciden # juegos}} | {count, plural, one {# game matches} other {# games match}} |
| `rules.sheetNote` | Género, año, jugadores e idioma salen de la ficha: {with} de {total} juegos la tienen. | Genre, year, players and language come from the game sheet: {with} of {total} games have one. |
| `rules.dropped` | No se guardan: {parts} | Not saved: {parts} |
| `rules.dropped.{query,dates,size,content}` | la búsqueda / las fechas / el tamaño / el contenido | the search / the dates / the size / the content |
| `filters.saveAsCollection` | Guardar este filtro como colección | Save this filter as a collection |
| `selection.count` | {count, plural, one {# seleccionado} other {# seleccionados}} | {count} selected |
| `selection.clear` | Quitar selección | Clear selection |
| `showcase.name` | Vitrina | Showcase |
| `showcase.recent` | Añadidos recientemente | Recently added |
| `showcase.missingCover` | Sin portada | Missing cover |
| `showcase.addedAgo` | Añadido {when} | Added {when} |
| `showcase.openSheet` | Ver ficha | Open sheet |
| `showcase.addShelf` | Añadir estante | Add shelf |
| `showcase.moveUp` / `moveDown` | Subir / Bajar | Move up / Move down |
| `showcase.removeShelf` | Quitar estante | Remove shelf |
| `showcase.removePinned` | Quitar de la Vitrina (deja de estar fijada) | Remove from the Showcase (unpins it) |
| `showcase.emptyRecent` | Los juegos que añadas aparecerán aquí | Games you add will show up here |
| `showcase.emptyFavorites` | Marca un juego con la estrella para verlo aquí | Star a game to see it here |
| `export.title` | Exportar colecciones | Export collections |
| `export.format.{json,esde,retroarch}` | Coverly (JSON) / ES-DE (colección propia) / RetroArch (lista .lpl) | Coverly (JSON) / ES-DE (custom collection) / RetroArch (.lpl playlist) |
| `export.romPath` | Carpeta de ROMs en el dispositivo (opcional) | ROM folder on the device (optional) |
| `export.done` | {count, plural, one {Exportado # juego} other {Exportados # juegos}}; {skipped} sin exportar porque su disco no está conectado | {count, plural, one {Exported # game} other {Exported # games}}; {skipped} left out because their drive is not connected |
| `import.title` | Importar colecciones | Import collections |
| `import.favorites` | Importar favoritos… | Import favorites… |
| `import.format.{json,esde,retroarch,retroarch-favorites,esde-favorites}` | Coverly (JSON) / ES-DE (colección propia) / RetroArch (lista .lpl) / Favoritos de RetroArch / Favoritos de ES-DE (gamelist.xml) | Coverly (JSON) / ES-DE (custom collection) / RetroArch (.lpl playlist) / RetroArch favorites / ES-DE favorites (gamelist.xml) |
| `import.found` / `import.missing` | Encontrados ({count}) / Sin encontrar ({count}) | Found ({count}) / Not found ({count}) |
| `import.method.{id,hash,path,name}` | por id / por contenido / por ruta / por nombre: revísalo | by id / by content / by path / by name: check it |
| `import.renamed` | Se importará como «{name}» porque ya existe una con ese nombre | Will be imported as «{name}» because that name exists |
| `import.into` | Añadir a | Add to |
| `import.apply` | Importar | Import |
| `errors.bad-collection-name` | Ese nombre no vale para una colección | That name does not work for a collection |
| `errors.collection-exists` | Ya hay una colección con ese nombre | A collection with that name already exists |
| `errors.bad-rule` | Esas reglas no son válidas | Those rules are not valid |
| `errors.system-collection` | Favoritos y Ocultos no se pueden cambiar así | Favorites and Hidden cannot be changed that way |
| `errors.not-manual` | Solo las colecciones manuales admiten eso | Only manual collections allow that |
| `errors.not-smart` | Esa colección no tiene reglas | That collection has no rules |
| `errors.unknown-collection` | Esa colección ya no existe | That collection no longer exists |
| `errors.unknown-game` | Ese juego no está en la biblioteca | That game is not in the library |
| `errors.import-format` | Ese archivo no tiene el formato elegido | That file is not in the chosen format |
| `errors.import-expired` | La vista previa caducó: vuelve a abrir el archivo | The preview expired: open the file again |
| `errors.undo-expired` | Ese cambio ya no se puede deshacer | That change can no longer be undone |
| `errors.bad-shelf` | Ese estante no es válido | That shelf is not valid |

Spanish sentence case, no exclamation marks. English uses US spelling («Favorites», «color»): the en locale has no «favourite»/«colour» today and mostly writes «organize».

### 9.9 Visual verification

Chrome DevTools MCP (Playwright fallback) on the mock backend, `pnpm dev --port 1490 --strictPort` (1480–1499 for this track; never 1431), stopped by port. Screenshots under `/private/tmp/claude-501/s/115731894289/scratchpad/library-3-3/`: sidebar with pinned and the tab, collections grid, a manual collection in manual order, the rule editor with a live count, the picker, the selection bar, the Vitrina (with and without hero), export and import previews, a hidden game shown; es and en, light and dark, 1440 × 900 and 900 × 700. The mock gains collections, facts and `?mockCollections=none|some|many`.

## 10. Error handling and edge cases

- **Game rows that go missing** keep their memberships (never deleted, D12) and show grey with the missing mark; a game deleted because its location was removed leaves the collections (cascade, Q-K4).
- **A rule naming a system or location that no longer exists** still parses; the value is shown struck through with «ya no está en la biblioteca»; it matches nothing.
- **Large libraries** (10 000 games, 200 collections): membership of smart collections is memoised per (entries, facts, rule) and computed lazily for the visible sidebar rows and the open scope; group-by-collection precomputes one map game → collections per render. Test with the existing scale fixture (`src-tauri/tests/library_scale.rs` style in Vitest: 10 000 entries, 50 smart rules, under 200 ms).
- **Concurrent CLI and app**: every write is one transaction; the app refreshes `library_collections` on window focus and after its own changes (no watcher).
- **Hostile import files**: bounded reads (§6.2), JSON depth bounded by serde, XML via the existing bounded gamelist reader, paths compared as strings (never opened), labels cleaned with `sources::clean_text`; a `.lpl` with 1 M items is refused (`import-format`).
- **Names**: never sliced at byte offsets; ES-DE file names built with `chars().filter(...)`; length checked in chars.
- **Undo after a rescan**: restoring members whose game row was removed skips them and the toast says how many.

## 11. Safety

- The library DB migrates only after the backup; no v2 row is rewritten.
- No collection action writes inside a location; exports refuse `ForbiddenDirs` (locations, app data) and write atomically (temp + rename) where the user chose.
- Imports never read beyond the chosen file (ES-DE favourites: one `gamelist.xml` the user picks); key and licence files are never opened (refused by name like everywhere else, `is_key_material`).
- No links to ROM, BIOS, key or emulator sites; no frontend download hints in copy.

## 12. Other asks in this tanda

### 12.1 «Motores de juego» / «Game engines» (Miguel, 2026-12-19)

`systems.family.engine` and `onboard.family.engine` become «Motores de juego» / «Game engines» in `locales/{es,en}/ui.json`; the onboarding hint `onboard.familyHint.engine` (l. 2657) keeps its examples (Doom, ScummVM, PICO-8, TIC-80…) so fantasy consoles stay explained. Tests that assert the old label (`OrganizeScreen.test.tsx:228`, `LeftInPlace.test.tsx:92`, any other found by `rg 'consolas de fantasía|fantasy consoles' src`) are updated in the same commit. `docs/02-research/engine-group-names.md` «Decisión» becomes: «**«Motores de juego» / «Game engines»** (Miguel, 2026-12-19): un nombre corto en todas partes; la pista de la guía nombra también las consolas de fantasía.» The research table is kept. CHANGELOG notes the rename.

### 12.2 Fill keeps uploads and URL-less picks (Miguel, 2026-12-19)

Today `mirror_of` leaves out of `art-choices.json` every DB choice fill cannot fetch again (an upload, a title-search pick without URL), so `coverly fill` (and the app's fill) neither pins nor protects them. Change:

- New `library::pins` (core): `LibraryPins::load(library_dir, root: &Path, resolver) -> LibraryPins` opens the library DB read-only when it exists, finds the location whose current path is `root` or contains it (`LibraryDb::roots` + `is_within`), and returns, per ROM absolute path (location path + `games.rel_path`, NFC like `rom_key`), the chosen art rows that have **kept bytes** (`store_sha1`) and that `mirror_of` would not mirror (no URL, or a source outside `KNOWN_SOURCES`).
- `FillSettings` gains `library_dir: Option<PathBuf>` (`#[serde(default)]` where serialised). `FillEnv::plan` applies JSON pins first, then library pins for slots the JSON does not pin, **or** where the DB choice is newer (`chosen_at`) than the JSON pin. A library pin is a `Candidate { source: "library", url: "library:<sha1>.<ext>", origin: Some("pinned"), kind: Canonical, score: 100, .. }` with `PickReason::User`.
- New `sources::library::LibraryArtSource` (`id() == "library"`): `candidates` → empty, `has_name` → false, `fetch` parses `library:<40 hex>.<png|jpg|webp|gif>` (strict, no path separators), reads `art_store::path_of(library_dir, sha1, ext)` bounded by the existing image limits; anything else → `SourceError::NotFound`. `Sources` gains `library: Option<LibraryArtSource>`, listed by `by_id` and `all()` (so `apply_plan` finds it), never by `enabled` (it is never asked for candidates).
- CLI `fill`: sets `library_dir` to `library_dir(None)` (or `--library-dir`) when the DB exists; nothing changes for a folder outside the library. The app's fill does the same.
- Tests (core `fill_library_pins.rs`, CLI `cli_fill.rs`): an upload kept in the DB for a ROM whose cover was deleted → `coverly fill --apply` writes that image (pixel-checked after re-encode) with no network (`PanicHttp`); a JSON pin with a URL older than the DB upload → the upload wins; a newer JSON pin → JSON wins; a ROM outside the library → no library pin; a hostile `library:` URL (`../`, uppercase hex, wrong ext) → `NotFound`, never a read outside `art/`.

### 12.3 TODO follow-up (Miguel, 2026-12-19)

Under `TODO.md` §3 «Seguimiento de A.2», a new open item: «[ ] Organizar y duplicados también se reenganchan a un disco que vuelve en otro punto de montaje, como ya hace el relleno desde PR #74; y deshacer un trabajo terminado después de que el disco se moviera.»

## 13. Block 4 (recorded only, decision 6)

A device will follow a set of collections as the source of what is copied; the device never owns collections; collections stay library-level and device-agnostic. Nothing is built for it in 3.3; the data model (ids, `kind`, rule) is what it will read.

## 14. Testing strategy

- **Core** (`cargo test -p coverly-core --test <file>`): `library_schema_v3.rs` (v2 file with games and sheets migrates, system collections created per library, second open no-op, `user_version` 4 refused); `collections_store.rs` (create/rename/delete/undo, name clash ignoring case and NFC, system refusals, members order, convert, 50-row undo trim, cascade on root removal); `collections_rule.rs` (parse bounds, unknown field, newer `v`, eval incl. missing facts and `not`, plus the shared fixture); `collections_facts.rs` (resolution, earliest year, user edit wins); `collections_exchange.rs` (JSON round trip; ES-DE folder mapping and name sanitising; `.lpl` shape and `#` zip paths; favourites from `content_favorites.lpl` and `gamelist.xml`; matching order and ambiguity; hostile files); `fill_library_pins.rs` (§12.2).
- **Shared fixture** `crates/coverly-core/tests/fixtures/collections/rule-cases.json` read by the Rust test and by `src/lib/collectionRule.test.ts`.
- **App** (`cargo test -p coverly-roms --test collections`): `EntryView.game_id`/`added` in library mode (live and snapshot parts), absent in folder mode; commands; offline refusal; export refuses a location; preview → apply; contract samples in `src/ipc/contract.sample.json` + `contract.requests.json`.
- **CLI** (`cargo test -p coverly-cli --test cli_library_collection`): every subcommand, `@favorites`, dry-run import prints and writes nothing, `--apply`, exit codes; `cli_fill.rs` library pin case.
- **Web** (`pnpm vitest run`): `collectionRule.test.ts`, `collectionsStore.test.ts`, `grouping.test.ts` (entry in several sections), `sort.test.ts` (added, year, manual), `scope.test.ts`, `viewPrefs.test.ts` (showcase, collection), `selectionStore.test.ts`, components (`CollectionsTab`, `RuleEditor` live count, `AddToCollection`, `GameMenu`, `SelectionBar`, `ShowcaseView`, `ImportDialog`, `ExportDialog`, `FavoriteStar`), hidden exclusion in `useVisibleEntries.test.tsx`, copy parity, engines label tests.
- **Real data**: `coverly library create/scan` on a `cp -RXp` copy of a few `/Volumes/TinyExt` systems under `target/`, then `collection create/add/show/export --format esde|retroarch` and import back; `find target/<dir> -name '._*' | wc -l` = 0; originals untouched (listing before/after identical).
- **Gate**: `make check` (full).

## 15. Risks

| # | Risk | Mitigation |
|---|---|---|
| RK1 | TS and Rust rule evaluators drift. | One fixture run by both (K4); the plan adds cases for every field and `not`. |
| RK2 | Smart rules on genre/year find few games because sheets are gathered lazily. | The editor says how many games have a sheet (K5); Q-K1 for a library-wide gather. |
| RK3 | The same entry in several sections breaks keyboard navigation or React keys. | Keys and nav ids `section:entry` (K12); tests on Covers, Details, Estantes with an entry in two sections. |
| RK4 | Multi-selection regresses single-selection behaviour (panel, Quick Look, keyboard). | `selectedId` stays the anchor; existing view tests must pass unchanged; new tests only add. |
| RK5 | Removing a location silently drops memberships. | Dialog note with the count (Q-K4). |
| RK6 | Export paths differ per device. | `--rom-path` / «Carpeta de ROMs en el dispositivo»; block 6 owns full export. |
| RK7 | Library pins in fill read files outside the store. | Strict `library:` URL parser; `path_of` hex-only; tests with hostile URLs. |
| RK8 | Migration bug loses data. | Backup before; only `CREATE`/`INSERT OR IGNORE`; test on a populated v2 file. |
| RK10 | In-app drag fights the native file drop or fails on Windows. | Pointer-event drag (K22), never HTML5 DnD; the OS file drop path (`onDragDropEvent`) is untouched and its tests stay green. |
| RK9 | Another track edits `Sidebar`, `viewPrefs`, `library_db.rs` in parallel. | `git merge origin/main` before the PR; additive changes. |

## 16. Non-goals

Folders of collections (decision 1); nested rules and limits; automatic collections per saga, developer or publisher; player state and «Seguir jugando»; controller mode; device sync (block 4); exporting art or metadata to frontends (block 6); tags (`TODO` §3 «Etiquetas libres», separate); a library-wide sheet gather; CLI undo.

## 17. Questions for Miguel (implemented with the safe default)

| # | Question | Default implemented |
|---|---|---|
| Q-K1 | A library-wide «Rellenar fichas» job so genre/year/players rules see every game? | No; per-game sheets as in B; the editor shows how many games have a sheet. |
| Q-K2 | Allow changing the collections of a game whose drive is disconnected (only the DB changes)? | No, like the sheet (K8). |
| Q-K3 | Pinning and «on the Vitrina» as one switch, or two? | One (K13). |
| Q-K4 | When a location is removed, keep its games' memberships so they come back if it is re-added? | No: they leave (cascade), and the removal dialog says how many collections are affected. |
| Q-K5 | A CLI `collection undo`? | Yes, by undo id (revised in review: the CLI printed an id nothing could use). |
| Q-K6 | «Añadidos recientemente»: last 30 days, or the last N games whatever their date? | Last 30 days, newest first. |
| Q-K7 | Show hidden games in the Ocultos collection only, or also offer «Mostrar ocultos» per view? | Both: Ocultos lists them; «Mostrar ocultos» shows them everywhere for the session. |
| Q-K8 | Group by collection: a game under every collection it is in (duplicates) or only the first? | Under every one (K12). |
| Q-K9 | Exported ES-DE / RetroArch files for games on a disconnected drive: skip or write their last known path? | Skip and count them. |

## 18. Self-review and adversarial pass against the code (2026-12-19)

Every name below was opened at `89b8b52e`:

- **Exists as described:** `library::schema::{SCHEMA_VERSION = 2, SCHEMA_V1, SCHEMA_V2, step}`, `LibraryDb::{prepare, migrate, backup_now, backup_daily, conn, meta, set_meta}`, tables `games` (with `first_seen_at`), `roots … ON DELETE CASCADE`, `art_assets` v2 columns; `metadata::store::{game_by_location_path, game, game_fields}`, `metadata::sheet::sheet_data`, `metadata::{resolve, ResolvePrefs, FieldId}`; `library::art_store::{path_of, keep, KeptArt, LibraryDb::chosen_art}`; `library::choices_sync::{mirror_of (private), reconcile_choices, import_choices_once}`; `library::roots::{validate_name, is_within (pub(crate)), LibraryDb::roots}`; `art::choices::{ArtChoices::read, CHOICES_FILE, ArtChoice}`; `fill::{FillEnv::plan, FillSettings (with overrides_dir), pinned_candidate, Sources::{by_id, enabled}}`; `plan::Plan::apply_pins`; `jobs::apply_plan` and `Ctx::apply_item` (source lookup by id, `ArtStore::get(&c.url)`); `sources::ArtSource`; `profiles::{Profile::folder_owner, naming::system_folder}`; app `library_db.rs::{open_my_library, mark_kept, snapshot_part_view, sync_from_scan}`, `library/view.rs::{EntryView, LibraryView}`, `state.rs` upload `keep_pick(.., Some("upload"))`, `library/sheet.rs` (`"upload"` source); `src/lib/{filters,scope,viewPrefs,sort,grouping,shelves}.ts`, `src/stores/{selectionStore,filterStore,viewStore,useVisibleEntries}.ts`, `src/components/library/{Sidebar,ViewOptions,ViewSwitcher,FilterPanel,DetailDrawer,PanelHero,HeroImage}.tsx`, `views/{ShelvesView,CoversView,CoverTile,DetailsView}.tsx`, `src/hooks/useArtUrl.ts`, `src/components/ui/{dropdown-menu,popover,dialog,toaster}.tsx`, CLI `library.rs::{LibraryCommand, library_dir}`, `library_game.rs::GameSelect`; locales lines for the engines group.
- **Corrections made while checking:** (1) there is **no multi-selection** and **no game context menu** in the app today → K17, K18 add them (the TODO assumed they existed); (2) the last used view is **already remembered** (`PrefsFile.last`) → decision 4 needs no new state; (3) `art_assets` scan rows (`record_scan_art`) are never written by the app → the CLI cannot read art state from the DB and reads it from disk (K5); (4) system and location filters use **session indexes** → rules store stable ids and convert (`filtersToRule`); (5) a user typing «favorites» would clash with the system row's `name_norm` → system rows use a control-character prefix (§6.1); (6) `groupEntries` puts each entry in one section → K12 needs `section:entry` keys; (7) uploads are kept in the DB without URL, so fill cannot see them → §12.2 adds a `library` art source.
- **Checked after the first draft:** `quick-xml` 0.38 is a workspace dependency used by `gamelist.rs` (K22 holds); `lucide-react` 1.59 is a dependency (§6.4); collection colours use the existing `chart-1…5` tokens; the en locale has neither «favourite» nor «colour», so US spelling is used; the onboarding hint key is `onboard.familyHint.engine`; `is_key_material` lives in `consoles` and is re-exported where organise uses it. `Region` (`identify/names.rs`) is `kebab-case` serde, the same strings as `REGIONS` in `src/ipc/types.ts` (§6.3 example fixed to `japan`); Tauri's native file drop is on (`onDragDropEvent`), so in-app drag uses pointer events (K22, RK10).
