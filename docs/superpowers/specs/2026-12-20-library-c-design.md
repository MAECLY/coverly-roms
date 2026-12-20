# Coverly ROMs — Free tags, variant labels and player state (Design Spec, block 3, tanda C)

- **Date:** 2026-12-20
- **Branch:** `feat/library-c` (worktree `../coverly-roms-library-c`), from `origin/main` at `8067d901` (tanda 3.3 merged, PR #76).
- **Scope:** `TODO.md` §3 «Tareas» items «Etiquetas libres por juego» and «Estado del jugador y lectura de tiempo de juego donde exista»; from §3 «Lo que las fuentes ya ofrecen»: «Etiquetar variantes (beta, demo, traducción, hack, sin licencia, «no es un juego»)» and «Estado del jugador: importar el tiempo jugado y la última partida (`.lrtl`, `content_history.lpl`)»; and the parts of §3.3 that wait for player state: «Seguir jugando», sort by last played, the player-state rule field. **Not** tanda D (RetroAchievements, integrity, library export/import), not §3.2, not §3.1 tanda 2, not «Agrupar versiones y regiones», not RetroArch `content_favorites.lpl` (already imported to Favoritos by 3.3).
- **Reads:** `docs/superpowers/specs/2026-12-18-library-a-design.md` (D12 stable ids), `2026-12-19-library-a2-design.md` (§7 offline rules), `2026-12-19-library-b-design.md` (B1/B2 provenance, B4 offline-first, B17 offline read-only, §7.5 CLI style), `2026-12-19-library-3-3-design.md` (K1–K23, rule JSON §6.3, matching §8.4), `docs/02-research/source-capabilities.md` (§4.2 `variant_flags`, `play_state`), `docs/02-research/collections-and-overview.md` (Q6).

## 1. Purpose

The library knows what each game is (tanda B) and how the person groups it (3.3). It still cannot hold the person's own words about a game («para jugar con Ana», «difícil», «terminado en 2019»), cannot tell a beta or a hack from the retail game without reading the file name, and knows nothing about playing: whether a game was played, finished, liked, for how long and when. Tanda C adds **free tags**, **variant labels** and **player state**, wires them into the filters, smart collections and the Vitrina («Seguir jugando»), and lets the person bring play time and last played from RetroArch and ES-DE, read-only, with a preview.

## 2. The owner's asks (verbatim)

From `TODO.md` §3:

> - [ ] Etiquetas libres por juego. Las colecciones manuales, inteligentes y los favoritos pasan a §3.3 (Miguel, 2026-12-19).
> - [ ] Estado del jugador y lectura de tiempo de juego donde exista.
> - [ ] Etiquetar variantes (beta, demo, traducción, hack, sin licencia, «no es un juego») a partir de las marcas de ScreenScraper, los DAT y `IsDemo`.
> - [ ] Estado del jugador: importar el tiempo jugado y la última partida (`.lrtl`, `content_history.lpl`) y los favoritos (`content_favorites.lpl`) de RetroArch.

From §3 «Qué suele tener una biblioteca»: «**Estado del jugador.** Jugado / sin jugar, completado, valoración propia, notas, tiempo de juego y última partida cuando se puedan leer (`gamelist.xml`, historial de RetroArch, Playnite).»

From §3.3 (waiting for this tanda): smart rules on «estado del jugador (cuando exista)»; collection order «última partida»; Vitrina «Seguir jugando cuando haya estado del jugador».

Fixed decisions of Miguel that this tanda keeps: 3.3 decisions 1–6, especially **«Añadidos recientemente» unchanged** (last 30 days, Q-K6) and **the Vitrina is not the default view** (decision 4). `content_favorites.lpl` is already handled by 3.3's «Importar favoritos» (K21) and is not rebuilt here.

## 3. What the code has today (verified at `8067d901`)

| Area | Where | What it does now |
|---|---|---|
| Library DB | `crates/coverly-core/src/library/schema.rs` | `SCHEMA_VERSION = 3`; `step(0..=2)` → `SCHEMA_V1..V3`; v3 = collections, members, `showcase_shelves`, `collection_undo`. Migration after a backup in one transaction (`LibraryDb::prepare`/`migrate`). |
| Sheet provenance | `metadata::{FieldId (13 fields, FieldId::ALL), SourceId (8: gametdb, libretro, nointro, titledb, screenscraper, igdb, scan, user), FieldRow, resolve, validate}`; `metadata/store.rs` `LibraryDb::{game_fields, replace_source_fields, set_user_field, revert_user_field, game_by_location_path, game}` | One row per (game, field, qualifier, source); `user` wins; revert = delete the user row. No undo (revert instead). |
| Gather | `metadata/gather.rs` `GameKeys { system_id, canonical, crc32, size, hash, file_name, serials, title_id, … }`, `gather_offline`, `local_rows` (nointro title from `canonical`, scan title/regions), `store_gathered` | Offline on sheet open (B4). |
| ScreenScraper sheet | `sources/screenscraper.rs` `SsSheet` (`NS_SHEET = "ss-sheet"`), `parse_sheet`, `SsSheet::rows` | Keeps names, synopsis, publisher, developer, players, note, dates, genres, series, classifications, ROM regions and languages. **Does not keep** the ROM flags (`beta`, `demo`, `proto`, `trad`, `hack`, `unl`) nor `notgame` (the task's «ScreenScraper flags already stored» is not true: corrected in §15). |
| Name tags | `identify/names.rs` `parse_tags(name) -> NameTags { class: ReleaseClass {Retail, Beta, Proto, Demo, Sample}, modification: ModClass {Original, Hack, Trainer, Translation, Fixed, Pirate, Unlicensed}, unknown_groups, … }`, `has_modification_tag` | Used by duplicates (keeper rules). |
| DAT BIOS | `identify/dat.rs` `isbios` parsed (l. 284); cache column `dat_roms.isbios` (cache v-migration l. 75), written by `Cache::replace_dat_games` | **No reader** of the column; `dedupe/source.rs` `hit()` uses `[BIOS]` in the name. |
| Game kind | `library/snapshot.rs` `game_of` → `GameKind::Demo` when `RomEntry.is_demo` (`scan/links.rs` `has_demo_tag`) | Stored in `games.kind`. |
| Play evidence | `dedupe/keeper.rs` `Played { playcount, lastplayed: Option<String>, favorite }`, `played_from_gamelist(system_dir, rel)` via `gamelist::game_fields` | One ROM at a time, for the keeper rule. |
| Gamelist reader | `library/collections/exchange.rs` `read_gamelist_favorites(text, folder, systems, esde)` (quick-xml, DOCTYPE refused, depth 16, `MAX_IMPORT_ITEMS`, `push_text` for `path`/`name`/`favorite`) | Favourites only. |
| `.lpl` reader | `exchange.rs` `read_lpl(text, systems) -> ImportedList` | `path` (outer of `#`), `label`, `crc32`, `db_name` → system. |
| Matching | `LibraryDb::match_items(items, roots, systems) -> Vec<MatchedItem { item, game_id, method: MatchMethod {Id, Hash, Path, Name}, ticked, title }>` | 3.3 §8.4; name matches unticked. |
| Bounded reads | `exchange.rs` `read_bounded(path)` (`is_key_material` by name, `MAX_IMPORT_BYTES`, UTF-8, BOM) | Private. |
| Rules | `library/collections/rule.rs` `RULE_VERSION = 1`, `RuleField` (10), `ClauseValues {Ids, Range, AtLeast, Flag}`, `Subject`, `Rule::{parse, eval, uses_art, uses_facts}`; webview `src/lib/collectionRule.ts` (`ruleProblem`, `RULE_FIELDS` in `src/ipc/collectionTypes.ts`); shared fixture `crates/coverly-core/tests/fixtures/collections/rule-cases.json` | An unknown field → `bad-rule`; a stored rule that does not parse is kept and shown «Regla de una versión más nueva de Coverly». |
| Facts to the webview | `collections/facts.rs` `GameFacts { genres, year, players_max, languages }`, `LibraryDb::game_facts`; app `library_game_facts` → `GameFactsView = BTreeMap<String, GameFacts>` | Only games with sheet rows. |
| Sorting | core `collections::model::SortField {Name, System, Year, Added, Manual}`; web `src/lib/sort.ts` `SortKey` (…, `added`, `year`, `manual`), `sortEntries` | No last played. |
| Grouping | `src/lib/viewPrefs.ts` `GroupBy` (none, system, folder, region, art, letter, location, collection); `src/lib/grouping.ts` `groupEntries` | No player state. |
| Filters | `src/lib/filters.ts` `Filters { query, art, systems, exts, regions, modifiedFrom/To, sizeMin/Max, content, locations }`, `matches`, `applyFilters`; `src/stores/filterStore.ts`; `FilterPanel.tsx` | No tags, variants, status. |
| Vitrina | `collections/store.rs` `BUILTIN_SHELVES = ["recent","favorites","missing-cover"]`, `shelves()` seeds defaults, `set_shelves` refuses other keys (`BadShelf`); web `src/lib/showcase.ts` `BUILTIN`, `buildShelves`; `views/ShowcaseView.tsx` | No «Seguir jugando». |
| Selection | `SelectionBar.tsx` (`onFavorite`, `onHide`, «Añadir a colección…»), `GameMenu.tsx` | 3.3 K17/K18. |
| Tag chips | `src/components/library/game/ExtraTagsPopover.tsx` (chips with remove, Enter adds, Backspace removes last, suggestions), `src/lib/extras.ts` `MAX_TAGS = 32`, `nameKey`, `normalizeTags` | Per extra file, not per game. |
| Sheet UI | `src/components/library/sheet/{GameSheet, SheetSection, SheetField, FieldEditor, OriginBadge, SheetNotes, ExtIdsBlock}.tsx`, `useGameSheet.ts` | B16 panel section and full sheet. |
| CLI | `crates/coverly-cli/src/library_game.rs` `GameCommand {Show, Edit, Ids, Refresh}`, `GameSelect {--game \| --location --path}`; `library_collection.rs` | Exit 2 for user errors. |
| Pickers | `src/ipc/backend.ts` `pickFolder()`, `pickFile(extensions)` (dialogs opened from Rust, D23) | — |

## 4. External formats (read for this spec)

- **RetroArch runtime logs** (`runtime_file.c`, master, read 2026-12-20): JSON object, every value a string: `"version": "1.0"`, `"runtime": "H:MM:SS"` (hours unpadded), `"last_played": "YYYY-MM-DD HH:MM:SS"` (local time, no zone), `"play_count": "N"` (newer builds), `"state_slot"`. Unknown keys ignored. Folder: `<playlist dir>/logs/` (or the user's `runtime_log_directory`); per-core logging adds a subfolder named by the core's `core_name`; aggregate logging writes into `logs/` directly. File name: the content's base name with the extension replaced by `.lrtl` **[NV: `fill_pathname` replaces the extension; for `zip#inner` paths the base name may be the inner file]**. RetroArch rejects partial data when `runtime` or `last_played` is malformed; Coverly does the same per file.
- **RetroArch history** (`content_history.lpl`): the playlist JSON 3.3 already reads (`items[].path|label|crc32|db_name`), most recent first; **no timestamps**. It proves «played» and gives a recency order, nothing more.
- **ES-DE / EmulationStation `gamelist.xml`**: `<game><path>./x.zip</path><playcount>3</playcount><lastplayed>20260102T101010</lastplayed>…`; `lastplayed` is local time `YYYYMMDDTHHMMSS`. Batocera's `<gametime>` (seconds) **[NV]** is read when present and valid, never required.
- **Playnite** is named in the TODO; it keeps its library in its own database format and is not read in tanda C (§16).

## 5. Decisions

Numbered **C1…** to stay apart from A (D1–D23), A.2 (D24–D58), B (B1–B20) and 3.3 (K1–K23).

| # | Decision | Why |
|---|---|---|
| C1 | **Tags are library objects keyed by stable game id** (D12): a `tags` table (name, normalised name) and `game_tags` membership, in the library DB (schema v4). A tag is a word the person types; it never copies or moves files; it survives rescans, renames and moves (B3 fourth match) and leaves only when its game row is deleted (location removed, cascade, like K-Q4). | TODO «Etiquetas libres por juego»; collections already prove the model. |
| C2 | **Tag names**: 1–40 characters after trim, no control characters, unique per library ignoring case and Unicode form (`name_norm` = NFC + lowercase, the 3.3 `name_norm`). Adding a tag by a name that exists reuses it (case and accents of the existing one are kept); renaming to a name that exists is refused (`tag-exists`) — never a silent merge (Q-C1). At most 32 tags per game (the extras `MAX_TAGS`), 2 000 per library. | Same rules as collection names (K10); chips stay readable. |
| C3 | **Tags vs collections**: tags are **descriptive** (many per game, free text, no order, no icon, no Vitrina shelf); collections stay the **curated lists** (order, icon, shelf, export). A tag can be used in a smart collection rule (`tag` field), which is how a «shelf of a tag» is made. No «convert tag to collection» in tanda C (Q-C2). | Avoid two overlapping features; the rule bridges them. |
| C4 | **Tag undo**: every tag change (create, rename, delete, add/remove on games) writes its previous state to `tag_undo` and returns an undo id; the toast offers «Deshacer»; the last 50 are kept (K9's shape). Deleting a tag removes it from every game and is undoable (the members are restored when their game rows still exist). | «con deshacer». |
| C5 | **Variant labels** are a fixed set: `beta`, `demo`, `prototype`, `translation`, `hack`, `unlicensed`, `not-game`. They are **derived**, never typed in free text, from: (a) `scan`: `parse_tags` on the primary file's stem (`ReleaseClass::Beta` → beta, `Proto` → prototype, `Demo`/`Sample` → demo; `ModClass::Hack`/`Trainer` → hack, `Translation` → translation, `Unlicensed`/`Pirate` → unlicensed), plus `games.kind = 'demo'` → demo, plus the not-game marks below; (b) `nointro`: the same on the identification DAT's canonical name, plus the DAT's `isbios` (new `Cache::dat_game_is_bios`); (c) `screenscraper`: the ROM flags `beta`, `demo`, `proto`, `trad`, `hack`, `unl` = `"1"` and `jeu.notgame = "true"` (newly kept in `SsSheet`, `#[serde(default)]`, so older cached answers read as «no flags»). Not-game marks in a name: `[BIOS]`, and the groups `(Program)`, `(Test Program)`, `(Application)`, `(Enhancement Chip)`. `Fixed` (`[f]`) is not a variant (it is a dump fix). `alt`/`best` are dump quality, not variants. | `source-capabilities.md` §4.2 `variant_flags`; task list. |
| C6 | **Resolution of variants** (B1/B2 style): `user` wins whole (a user row is the full list, possibly empty = «none by choice»); otherwise the first source that has a row in the order `nointro` › `screenscraper` › `scan`. Stored rows: `user`, `nointro` and `screenscraper` in `game_variants` (written when the sheet gathers, B4); `scan` is computed on read from the file name and the game kind (no row, never stale). «Volver a {fuente}» deletes the user row. A refresh never touches the user row. | «never overrides a user edit». DAT first: it names the exact dump; SS flags are per matched ROM. |
| C7 | **Player state fields** (per game, schema v4 `game_play`): `status` (`not-played` \| `played` \| `completed`), `rating` (own, integer 1–5; separate from the sheet's critics `rating` 0–100), `notes` (≤ 4 000 chars, plain text), `play_time` (seconds, 0–100 000 h), `last_played` (Unix seconds, 1970–2100), `play_count` (0–1 000 000). Each value is a row (game, field, source, value JSON, updated_at) with sources `user`, `retroarch`, `retroarch-history`, `esde`. | TODO «Jugado / sin jugar, completado, valoración propia, notas, tiempo de juego y última partida». |
| C8 | **Resolution of player state**: `user` wins per field («Editado por ti», B2), a `user` row with `null` = «empty by choice». Otherwise: `last_played` = the **latest** among sources; `play_time` = the **largest** among sources; `play_count` = the **largest**; `status` = `played` when any source shows play evidence (count > 0, time > 0, a last played, or a history entry), else `not-played`; `rating` and `notes` have no imported source. Sources are **never summed** (ES-DE launching RetroArch counts the same session twice) (Q-C3). The sheet shows which source each value comes from and lists the others. | Provenance like tanda B, no double counting. |
| C9 | **Imports are read-only, on demand, from what the person picks**, always previewed, applied only by an explicit action: «Importar tiempo de juego…» with three kinds — RetroArch runtime logs (a folder: the `logs` folder or one core subfolder; `.lrtl` files found at most two levels deep, at most 20 000 files, each ≤ 64 KiB), RetroArch history (one `content_history.lpl`, the 3.3 `read_lpl` bounds), ES-DE/EmulationStation (one `gamelist.xml` or a folder whose system subfolders hold `gamelist.xml`, at most 300 files, each ≤ `MAX_GAMELIST_BYTES`). Nothing is ever written to those files or folders; key and licence files are refused by name (`is_key_material`); symlinks are not followed out of the chosen folder. | Task: «only from folders the user picks; never write to those files». |
| C10 | **Matching** reuses 3.3 `match_items` (id, hash, path, name). `.lrtl` items carry the content stem and, for per-core folders, the core name; they match by **name** (same stem, unique) and are therefore **unticked** by default, like every name match; `.lpl` and gamelist items match by path/hash as in 3.3. Ambiguous names stay unmatched and listed. | «Matching by path/content key like the collection importer.» |
| C11 | **Applying an import** replaces only that source's rows for the matched games (`retroarch`, `retroarch-history` or `esde`) in one transaction, after `backup_daily`, records one `play_import_undo` row with the previous rows of that source for those games, and returns an undo id. A later import of the same source replaces again (it is a mirror of the file, not a log). User rows are never touched. Timestamps: RetroArch and ES-DE local times are converted with the computer's current time zone at import (Q-C4). Preview tokens live 10 minutes (`import-expired`, 3.3 K21). | Mirror semantics are idempotent; undo like collections. |
| C12 | **Edits from the sheet**: status (three-way segmented control), rating (five stars, clearable), notes (multi-line, saved on blur or ⌘↩), play time (h:mm), last played (date). Each edit writes a `user` row; «Volver a {fuente}» reverts; marking «Completado» never changes play time. Clearing a user value hides imported values only when the person picks «Vaciar» (null row), as B. | Same model as the sheet (B2). |
| C13 | **Offline games are read-only** for tags, player state and variant edits (`location-offline`, «Conecta {volumen} para cambiar…»), like K8/B17; their values stay visible. Import apply skips games of offline locations and counts them. | A.2 rule consistent everywhere (Q-K2 kept). |
| C14 | **Smart rules gain five fields** (rule JSON stays `v: 1`, additive): `tag` (`in`: tag ids, stable across renames), `variant` (`in`: the C5 keys), `status` (`in`: the C7 statuses), `rating` (`atLeast` 1–5), `played` (`withinDays` 1–3650: last played in the last N days; `not` = not within or never). A game without the fact fails a positive clause and passes a `not` clause (K5). An older build reads a rule using them as «Regla de una versión más nueva de Coverly» (it fails to parse, kept untouched); rules without them stay readable by 3.3 builds. Max clauses stays 12. | 3.3 «estado del jugador (cuando exista)»; tags and variants as rule fields (task 4). |
| C15 | **Facts to the webview**: `library_game_facts` keeps its name and grows: each game's `GameFacts` gains `tags` (tag ids), `variants` (resolved keys) and `play` (`{ status, rating?, last_played?, play_time?, play_count? }` resolved) — for every library game that has any of them (variants from scan included). A new `library_tags` command returns the tag list. Both refresh after every tag, variant, play or sheet change. | One map the filters, rules, sort and grouping already read. |
| C16 | **Filters**: the filter panel gains «Etiquetas», «Variante» and «Estado» facets (OR within, AND across, like the others), present only in library mode and only with values present. «Variante» offers «Ocultar variantes» as a one-click preset (excludes every variant; off by default) (Q-C5). «Guardar este filtro como colección» maps them to the C14 fields (`filtersToRule`). | Task 1–3 «filterable». |
| C17 | **Sort and group**: `SortKey` gains `lastPlayed` (newest first; never played last both ways), `rating` (highest first; unrated last) and `status`; `GroupBy` gains `status` («Sin jugar», «Jugado», «Completado») and `tag` (a game under each of its tags, then «Sin etiqueta», K12 rules for keys and navigation). Collections and shelves gain `SortField::LastPlayed` (`last-played`). | Task 4. |
| C18 | **Vitrina «Seguir jugando»**: built-in shelf key `continue`: games with a resolved `last_played`, newest first, hidden games excluded, **completed games excluded** (Q-C6), at most `SHELF_LIMIT`; the shelf hides itself when empty (like `missing-cover`). New libraries' defaults become `continue`, `recent`, `favorites`, `missing-cover`. Existing libraries get `continue` inserted **first, once** (meta `continue_shelf_added_at`); removing it is remembered as for any shelf. «Ver los N» opens a new scope `{ kind: 'continue' }` sorted by last played. «Añadidos recientemente» is unchanged (Miguel). The hero rule (K14) is unchanged. | 3.3 «Seguir jugando cuando haya estado del jugador». |
| C19 | **Bulk tags** from the selection bar and the game menu: «Etiquetar…» opens one popover (the extras tag editor, adapted) showing the union of the selection's tags with a mixed state, add/remove applies to every selected game in one undoable change. | Task 1 «from the selection bar (bulk)». |
| C20 | **Library mode only** for tags, player state, imports and the new rule fields; «Abrir carpeta» shows variant chips derived from the file name (scan) read-only, nothing else. | No game ids outside the library (K23). |
| C21 | **No new crate, no new npm package.** `serde_json`, `rusqlite`, `quick-xml` 0.38, `unicode-normalization`, `uuid`, `libc` already. Local times are converted with an explicit offset (§6.5); no time zone crate. | Supply chain (K22). |
| C22 | **Privacy**: player state, notes and tags never leave the machine (no source receives them; no telemetry); they go into the library DB and its backups only. | Personal data. |

## 6. Data model

### 6.1 Schema v4

```sql
-- v3 → v4, one transaction after the pre-migration backup. Only adds.
CREATE TABLE IF NOT EXISTS tags (
  id          TEXT PRIMARY KEY,                       -- UUID v4
  library_id  TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  name        TEXT NOT NULL,
  name_norm   TEXT NOT NULL,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS tags_name ON tags (library_id, name_norm);

CREATE TABLE IF NOT EXISTS game_tags (
  game_id   TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  tag_id    TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  added_at  INTEGER NOT NULL,
  PRIMARY KEY (game_id, tag_id)
);
CREATE INDEX IF NOT EXISTS game_tags_tag ON game_tags (tag_id);

CREATE TABLE IF NOT EXISTS tag_undo (
  id          INTEGER PRIMARY KEY,
  library_id  TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  at          INTEGER NOT NULL,
  op          TEXT NOT NULL,                          -- create | rename | delete | members
  before_json TEXT                                    -- tag row + its game ids, or the members changed; NULL after a create
);

CREATE TABLE IF NOT EXISTS game_variants (
  game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  source      TEXT NOT NULL CHECK (source IN ('user','nointro','screenscraper')),
  value       TEXT NOT NULL,                          -- JSON array of variant keys (C5), may be []
  updated_at  INTEGER NOT NULL,
  PRIMARY KEY (game_id, source)
);

CREATE TABLE IF NOT EXISTS game_play (
  game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  field       TEXT NOT NULL CHECK (field IN ('status','rating','notes','play_time','last_played','play_count')),
  source      TEXT NOT NULL CHECK (source IN ('user','retroarch','retroarch-history','esde')),
  value       TEXT,                                   -- JSON; NULL only for 'user' = «empty by choice»
  updated_at  INTEGER NOT NULL,
  PRIMARY KEY (game_id, field, source)
);
CREATE INDEX IF NOT EXISTS game_play_game ON game_play (game_id);

CREATE TABLE IF NOT EXISTS play_import_undo (
  id          INTEGER PRIMARY KEY,
  library_id  TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  at          INTEGER NOT NULL,
  source      TEXT NOT NULL,
  before_json TEXT NOT NULL                           -- the previous rows of that source for the games touched
);
```

- `SCHEMA_VERSION = 4`; `schema::step(3) = Some(SCHEMA_V4)`. A 3.3 build refuses a v4 file (`LibraryDbError::Newer`); the pre-migration backup is v3 (CHANGELOG note).
- `games … ON DELETE CASCADE` takes tags, variants and play rows with the game (only when a location is removed; rows are never deleted by a rescan, D12).
- The `continue` shelf is not inserted by SQL: `LibraryDb::shelves` (seeding) and a one-time step keyed by meta `continue_shelf_added_at` (C18).

### 6.2 Core modules

| Item | Role |
|---|---|
| `library/tags.rs` (new) | `Tag { id, name, created_at, updated_at }`; `MAX_TAG_CHARS = 40`, `MAX_TAGS_PER_GAME = 32`, `MAX_TAGS = 2000`; `validate_tag_name(&str) -> Result<String, TagError>` (uses `collections::model::name_norm`); `TagError { BadName, Exists, Unknown, TooMany, UnknownGame, LocationOffline(String), UndoExpired, Db }` with `code()` (`bad-tag-name`, `tag-exists`, `unknown-tag`, `too-many-tags`, `unknown-game`, `location-offline`, `undo-expired`); on `LibraryDb`: `tags() -> Vec<Tag>`, `game_tags() -> HashMap<String, Vec<String>>` (game id → tag ids), `tags_of(game_id) -> Vec<Tag>`, `tag_by_name(&str) -> Option<Tag>`, `create_tag(name, now) -> (Tag, i64)`, `rename_tag(id, name, now) -> i64`, `delete_tag(id, now) -> i64`, `tag_games(add: &[String] /* names */, remove: &[String] /* tag ids */, games: &[String], now) -> (Vec<Tag>, i64)` (creates missing names), `undo_tag(undo) -> ()`. Each write: `backup_daily`, one transaction, one `tag_undo` row (trimmed to 50), membership changes checked with `check_games_online`. |
| `library/variants.rs` (new) | `Variant { Beta, Demo, Prototype, Translation, Hack, Unlicensed, NotGame }` (kebab serde: `beta`, `demo`, `prototype`, `translation`, `hack`, `unlicensed`, `not-game`), `Variant::ALL`; `variants_of_name(name: &str) -> BTreeSet<Variant>` (C5 rules on `parse_tags` + not-game marks); `VariantSource { User, Nointro, Screenscraper, Scan }`; `resolve_variants(rows: &[(VariantSource, Vec<Variant>)], scan: &BTreeSet<Variant>) -> (Vec<Variant>, VariantSource)`; on `LibraryDb`: `variant_rows(game_id)`, `all_variant_rows() -> HashMap<String, Vec<(VariantSource, Vec<Variant>)>>`, `replace_source_variants(game_id, source, &[Variant], now)`, `set_user_variants(game_id, &[Variant], now)`, `revert_user_variants(game_id)`. |
| `library/play/mod.rs` (new) | `PlayField { Status, Rating, Notes, PlayTime, LastPlayed, PlayCount }` (snake wire names as in the SQL CHECK), `PlaySource { User, Retroarch, RetroarchHistory, Esde }`, `PlayStatus { NotPlayed, Played, Completed }` (kebab), `PlayValue` (JSON: status string, integer, or text), `validate_play(field, value) -> Result<PlayValue, PlayError>` (bounds C7); `PlayRow { field, source, value: Option<PlayValue>, updated_at }`; `ResolvedPlay { status: (PlayStatus, PlaySource?), rating, notes, play_time, last_played, play_count: Option<(value, PlaySource)> }`, `resolve_play(rows) -> ResolvedPlay` (C8); on `LibraryDb`: `play_rows(game_id)`, `all_play() -> HashMap<String, ResolvedPlay>`, `set_user_play(game_id, field, Option<PlayValue>, now)`, `revert_user_play(game_id, field)`. `PlayError` codes: `bad-play-value`, `unknown-game`, `location-offline`, `import-format`, `import-expired`, `undo-expired`. |
| `library/play/import.rs` (new) | `PlayImportKind { RetroarchLogs, RetroarchHistory, Esde }`; `PlayRecord { label, path: Option<String>, rel_in_system: Option<String>, crc32: Option<String>, system_id: Option<String>, core: Option<String>, play_time: Option<u64>, last_played: Option<i64>, play_count: Option<u32>, history_rank: Option<u32> }`; `read_lrtl(text, now_tz) -> Option<…>`, `scan_lrtl_folder(dir) -> Result<(Vec<PlayRecord>, skipped), PlayError>`, `read_history(text, systems)` (on `exchange::read_lpl`), `read_gamelist_play(text, folder, systems, esde)` (on the shared gamelist walker, §6.4), `scan_esde(path, systems, esde)`; `PlayPreview { token, kind, items: Vec<PlayPreviewItem { record, game_id, method, ticked, title, offline }>, skipped }`; `LibraryDb::apply_play_import(kind, &[(game_id, PlayRecord)], now) -> Result<(usize /* applied */, usize /* offline skipped */, i64 /* undo */), PlayError>`; `LibraryDb::undo_play_import(undo)`. |
| `library/collections/rule.rs` | `RuleField` + `Tag`, `Variant`, `Status`, `Rating`, `Played` (`ALL` grows to 15; wire names `tag`, `variant`, `status`, `rating`, `played`); `ClauseValues::WithinDays(u16)`; `rating` uses `AtLeast` bounded 1–5; `Subject` + `tags: Vec<String>`, `variants: Vec<String>`, `status: Option<String>`, `rating: Option<u8>`, `last_played: Option<i64>`, `now: i64` (all `#[serde(default)]`); `uses_facts()` true for the new fields. |
| `library/collections/facts.rs` | `GameFacts` + `tags: Vec<String>`, `variants: Vec<String>`, `play: Option<PlayFacts { status, rating, last_played, play_time, play_count }>` (skipped when empty); `game_facts` merges `game_tags()`, `all_variant_rows()` (+ scan for every game) and `all_play()`. |
| `library/collections/model.rs` | `SortField::LastPlayed` (`last-played`). |
| `library/collections/store.rs` | `BUILTIN_SHELVES` + `continue`; `shelves()` seeds `continue` first; `ensure_continue_shelf(now)` (one time, meta key). |
| `library/collections/evaluate.rs` | `subject_of` fills the new fields; `members_of` sorts `LastPlayed` (never played last). |
| `sources/screenscraper.rs` | `SsSheet` + `#[serde(default)] variants: Vec<String>` from `rom.{beta,demo,proto,trad,hack,unl}` and `notgame`; `parse_sheet` reads them leniently (`"1"`/`1`/`"true"`). |
| `cache/mod.rs` | `Cache::dat_game_is_bios(dat, game) -> Result<bool, CacheError>` (`SELECT MAX(isbios) FROM dat_roms WHERE dat = ?1 AND game = ?2`). |
| `metadata/gather.rs` | `Gathered` carries `variants: Vec<(VariantSource, Vec<Variant>)>` (nointro from `canonical` + `dat_game_is_bios`; screenscraper from `SsSheet.variants`); `store_gathered` writes them with `replace_source_variants`. |

### 6.3 Rule JSON additions (still `v: 1`)

```json
{ "v": 1, "all": [
  { "field": "tag",     "in": ["<tag id>", "<tag id>"] },
  { "field": "variant", "in": ["hack", "translation"], "not": true },
  { "field": "status",  "in": ["played"] },
  { "field": "rating",  "atLeast": 4 },
  { "field": "played",  "withinDays": 30 }
] }
```

- `tag` values: tag ids (≤ 128 chars, the 3.3 string bounds); a deleted tag's id matches nothing and is shown struck through («ya no existe»), like a removed location (3.3 §10).
- `variant` values ∈ C5 keys; `status` values ∈ `not-played`, `played`, `completed`; unknown values → `bad-rule`.
- `status` of a game with no rows = `not-played` (so `status in [not-played]` matches untouched games: the resolved status always exists).
- `played.withinDays` 1–3650: matches when `last_played ≥ now − N × 86 400`; no last played → positive fails, `not` passes.
- The shared fixture `rule-cases.json` gains cases for each new field, `not`, missing facts and a deleted tag; both evaluators run it (K4).

### 6.4 Shared gamelist walker

`exchange.rs` `read_gamelist_favorites` is refactored onto `fn walk_gamelist(text, fields: &[&str], on_game: impl FnMut(&HashMap<&str, String>)) -> Result<usize, CollectionError>` (same checks: DOCTYPE refused, root `gameList`, depth 16, `MAX_IMPORT_ITEMS`, entities, CDATA, per-field length cap). Favourites read `path`, `name`, `favorite`; play reads `path`, `name`, `playcount`, `lastplayed`, `gametime`. The conversion to play facts reuses `dedupe::keeper::Played` through a new `Played::from_fields(get: impl Fn(&str) -> Option<&str>) -> Played` that `played_from_gamelist` also uses (one parser of `playcount`/`lastplayed`/`favorite`). 3.3's favourites tests stay unchanged and green.

### 6.5 Times

`lastplayed` (`YYYYMMDDTHHMMSS`) and `last_played` (`YYYY-MM-DD HH:MM:SS`) are parsed by a strict parser (`play::time::parse_local`: ASCII check first, then digits at fixed **char** positions through `chars()`, never byte slicing of untrusted text) into a civil date-time, then converted to Unix seconds with an explicit UTC offset `offset_secs: i32` passed by the caller (no time zone crate: the workspace has none, C21):

- **App**: the webview sends `utc_offset_minutes = -new Date().getTimezoneOffset()` with `preview_play_import` (works on every OS, deterministic in tests).
- **CLI**: `--utc-offset ±HH:MM`; default from `play::time::local_offset_secs()` (Unix: `libc::localtime_r` `tm_gmtoff`, the call `write/trash.rs` already makes; elsewhere `None`) and, when unknown, UTC with the note «Hora local tomada como UTC» in the preview.

`runtime` `H:MM:SS` → seconds (hours ≤ 100 000; minutes and seconds < 60). A value outside its bounds drops that field, never the record.

## 7. Interfaces

### 7.1 App (`src-tauri/src/library/player.rs`, `library/tags.rs` new; `collections.rs`, `ipc.rs`, `lib.rs`, `error.rs`)

| Command | Arguments | Returns | Errors |
|---|---|---|---|
| `library_tags` | — | `TagView[]` (`{ id, name }`, by name) | `no-library` |
| `create_tag` | `name` | `TagChange { tags: TagView[], undo: number }` | `bad-tag-name`, `tag-exists`, `too-many-tags` |
| `rename_tag` | `id`, `name` | `TagChange` | `bad-tag-name`, `tag-exists`, `unknown-tag` |
| `delete_tag` | `id` | `TagChange` | `unknown-tag` |
| `tag_games` | `games: string[]`, `add: string[]` (names), `remove: string[]` (ids) | `TagChange` | `bad-tag-name`, `too-many-tags`, `unknown-game`, `location-offline` |
| `undo_tag_change` | `undo` | `TagView[]` | `undo-expired` |
| `game_player` | `game` | `PlayerView` (§7.2) | `unknown-game` |
| `set_player_field` | `game`, `field`, `value: json \| null`, `mode: 'set' \| 'clear' \| 'revert'` | `PlayerView` | `bad-play-value`, `location-offline`, `unknown-game` |
| `set_game_variants` | `game`, `variants: string[] \| null` (`null` = revert) | `VariantsView` | `bad-variant`, `location-offline` |
| `preview_play_import` | `kind: 'retroarch-logs' \| 'retroarch-history' \| 'esde'`, `path` (from `pickFolder`/`pickFile`), `utc_offset_minutes` (−840…840) | `PlayPreviewView { token, items: PlayItemView[], skipped, offline, local_time_note?: true }` | `import-format`, `io` |
| `apply_play_import` | `token`, `exclude: string[]`, `include: string[]` (name matches ticked by hand) | `{ applied, offline_skipped, undo }` | `import-expired` |
| `undo_play_import` | `undo` | `null` | `undo-expired` |

`library_game_facts` (existing) returns the grown `GameFacts` (C15).

### 7.2 Webview types

```ts
interface TagView { id: string; name: string }
type VariantKey = 'beta' | 'demo' | 'prototype' | 'translation' | 'hack' | 'unlicensed' | 'not-game';
type PlayStatus = 'not-played' | 'played' | 'completed';
type PlaySource = 'user' | 'retroarch' | 'retroarch-history' | 'esde';
interface PlayFactsView { status: PlayStatus; rating?: number; last_played?: number; play_time?: number; play_count?: number }
interface GameFactsView { genres?: string[]; year?: number; players?: number; languages?: string[];
                          tags?: string[]; variants?: VariantKey[]; play?: PlayFactsView }
interface PlayerFieldView { field: 'status'|'rating'|'notes'|'play_time'|'last_played'|'play_count';
                            value: unknown | null; source?: PlaySource; others: { source: PlaySource; value: unknown }[] }
interface PlayerView { fields: PlayerFieldView[]; editable: boolean; offline_volume?: string }
interface VariantsView { variants: VariantKey[]; source: 'user'|'nointro'|'screenscraper'|'scan'; others: { source: string; variants: VariantKey[] }[] }
interface PlayItemView { label: string; path?: string; game_id?: string; title?: string;
                         method?: 'id'|'hash'|'path'|'name'; ticked: boolean; offline?: true;
                         play_time?: number; last_played?: number; play_count?: number; history_rank?: number }
```

| Item | Role |
|---|---|
| `src/ipc/collectionTypes.ts` | `RULE_FIELDS` + `tag`, `variant`, `status`, `rating`, `played`; `RuleClause` gains `{ field: 'played'; withinDays: number; not?: boolean }`; `CollectionSortField` + `'last-played'`; `RuleSubject` + new fields. |
| `src/ipc/playerTypes.ts` (new) | The types above; `VARIANTS`, `PLAY_STATUSES`. |
| `src/lib/collectionRule.ts` | `ruleProblem`/`ruleMatches`/`subjectOf`/`filtersToRule` for the new fields (fixture-bound). |
| `src/lib/filters.ts` | `Filters` + `tags: readonly string[]` (ids), `variants: readonly VariantKey[]`, `statuses: readonly PlayStatus[]`; `matches` reads them from a `facts` argument (absent in folder mode = no filtering on them). |
| `src/lib/sort.ts` | `SortKey` + `lastPlayed`, `rating`, `status`. |
| `src/lib/viewPrefs.ts`, `src/lib/grouping.ts` | `GroupBy` + `status`, `tag`; `sanitisePrefs` accepts them; `groupEntries` places a game under each tag. |
| `src/lib/scope.ts` | `Scope` + `{ kind: 'continue' }`. |
| `src/lib/showcase.ts` | `BUILTIN` + `continue`; `buildShelves` picks by `play.last_played`, excludes `completed`, hides empty. |
| `src/stores/tagsStore.ts` (new) | `tags`, `byId`, actions with the undo toast; refreshes facts. |
| Components | `components/library/tags/{TagChips, TagEditor (from ExtraTagsPopover's TagsEditor, shared), TagsPopover (bulk, mixed state), TagManager (rename/delete list)}.tsx`; `components/library/player/{PlayerSection, StatusControl, RatingStars, PlayTimeField, PlayImportDialog}.tsx`; `components/library/VariantChips.tsx`; changes in `SheetSection`/`GameSheet` (Etiquetas, Variantes, Jugador blocks), `SelectionBar` («Etiquetar…»), `GameMenu` («Etiquetar…», «Marcar como jugado/completado»), `FilterPanel` (three facets), `RuleEditor` (five fields), `ViewOptions` (group/sort entries), `ShowcaseView` (via `showcase.ts`), `CoverTile` (a small «Completado» check mark only when completed; nothing else on tiles). |

### 7.3 CLI (`crates/coverly-cli/src/library_game.rs`, `library_tag.rs` new, `library_play.rs` new)

```
coverly library game tag (--game ID | --location ID --path REL) [--add NAME…] [--remove NAME…] [--json]
coverly library game state (--game ID | --location ID --path REL) [--status not-played|played|completed]
        [--rating 1-5] [--notes TEXT] [--play-time H:MM] [--last-played YYYY-MM-DD]
        [--clear FIELD…] [--revert FIELD…] [--json]
coverly library game variants (--game ID | --location ID --path REL) [--set KEY,… | --none | --revert]
coverly library tag list [--json]
coverly library tag rename NAME NEW_NAME
coverly library tag delete NAME [--yes]
coverly library tag undo UNDO_ID
coverly library play import PATH --from retroarch-logs|retroarch-history|esde [--utc-offset ±HH:MM] [--include-name-matches] [--apply] [--json]
coverly library play undo UNDO_ID
```

- `game show` prints the new blocks (tags, variants with source, player state with source).
- `play import` without `--apply` prints the preview (matched with method, unmatched, offline) and writes nothing; `--apply` writes and prints the undo id. Name matches are applied only with `--include-name-matches`.
- Exit 2 for user errors (`no-library`, `unknown-tag`, `tag-exists`, `bad-tag-name`, `bad-play-value`, `bad-variant`, `location-offline`, `import-format`); `--library-dir` as every `library` subcommand. `tag delete` asks on a terminal, needs `--yes` without one; prints the undo id.

## 8. UI

### 8.1 Design plan (impeccable Operate mode + frontend-design)

Operate surface inside the incumbent system (`docs/08-brand/brand.md`, `design/tokens.json`); no new tokens. Atkinson Hyperlegible Next for UI, Mono for times and counts, Archivo untouched (Vitrina hero only).

- **Chips**: tags use the extras chip (hairline border, text colour, remove ×); variants use a quieter chip (no border, muted text, small caps forbidden: sentence case «Hack», «Traducción»); never coloured by kind (colour would read as status).
- **Status** is a three-option segmented control, buckram only on the selected option's focus ring, not as a fill; «Completado» shows a check icon next to the word.
- **Rating** is five outline stars filled with the text colour step (the 3.3 favourite star rule: not yellow); keyboard ←/→ and 1–5; 0/Delete clears.
- **Restraint**: player state lives in the sheet; tiles show only the completed check; no stats dashboard, no gradients, no eyebrows, no all-caps, no middle-dot meta strings.
- **Memorable element**: «Seguir jugando» on the Vitrina, using the existing wide art and shelf row; the time since last played under each tile in Mono («hace 3 días»).

### 8.2 Sheet blocks (panel and full sheet)

```
┌ Ficha ─────────────────────────────────────────────────────┐
│ Etiquetas                                                  │
│ [difícil ×] [con Ana ×] [+ Añadir etiqueta]                │
│                                                            │
│ Variantes                                Desde el DAT  ⋯   │
│ [Traducción] [Hack]                                        │
│                                                            │
│ Jugador                                                    │
│ Estado      ( Sin jugar | Jugado | ✓ Completado )          │
│ Valoración  ★★★★☆                        Editado por ti    │
│ Tiempo      12:40 h                      De RetroArch  ⋯   │
│ Última vez  2 dic 2026 (hace 17 días)    De ES-DE      ⋯   │
│ Partidas    9                            De ES-DE          │
│ Notas       [Me quedé en el jefe del agua…             ]   │
│                                       Importar tiempo…     │
└────────────────────────────────────────────────────────────┘
```

- «⋯» per row: «Editar», «Vaciar», «Volver a {fuente}» (when a user value exists), and «Otros valores» listing each source's value.
- Variants «⋯»: «Corregir variantes…» (checkbox list of the seven) and «Volver a {fuente}».
- Offline game: every control disabled with the manila note «Conecta {volumen} para cambiar…».

### 8.3 Selection bar and game menu

```
┌──────────────────────────────────────────────────────────────────────────┐
│ 12 seleccionados  Añadir a colección…  Etiquetar…  Favorito  Ocultar  ✕  │
└──────────────────────────────────────────────────────────────────────────┘
┌ Etiquetar 12 juegos ─────────────────┐
│ [buscar o crear etiqueta…        ]   │
│ ☑ difícil            12              │
│ ▣ con Ana             5  (mixed)     │
│ ☐ multijugador                       │
│ + Crear «retro»                      │
└──────────────────────────────────────┘
```

Changes apply at once with an undo toast «Etiquetados 12 juegos con «difícil» · Deshacer» (the toast's middle dot is the existing toast layout, not a meta string).

### 8.4 Filters, rules, view options

- FilterPanel gains three facets below «Ubicación»: «Etiquetas» (searchable list with counts), «Variante» (seven checkboxes + «Ocultar variantes»), «Estado» (three checkboxes).
- RuleEditor offers the five fields; `played` shows «En los últimos [30] días»; `rating` «Al menos [4] estrellas».
- ViewOptions: Ordenar adds «Última partida», «Valoración», «Estado»; Agrupar adds «Estado», «Etiqueta».
- Sidebar: no new tab; «Gestionar etiquetas…» in the FilterPanel's Etiquetas facet opens `TagManager` (rename inline, delete with undo, count per tag).

### 8.5 Import dialog

```
┌ Importar tiempo de juego ────────────────────────────────────┐
│ De dónde   (• RetroArch: registros de tiempo                 │
│             ○ RetroArch: historial                           │
│             ○ ES-DE o EmulationStation (gamelist.xml))       │
│ [Elegir carpeta…]   /…/RetroArch/playlists/logs              │
│                                                              │
│ Encontrados (214)                                            │
│ ☑ Chrono Trigger (USA)   12:40 h   2 dic 2026   por ruta     │
│ ☐ Tetris                  0:20 h   1 dic 2026   por nombre: revísalo │
│ Sin encontrar (9) ▸   En discos sin conectar (3) ▸           │
│                                                              │
│ Coverly solo lee estos archivos; nunca los cambia.           │
│                              [Cancelar]  [Importar 213]      │
└──────────────────────────────────────────────────────────────┘
```

Opened from the sheet («Importar tiempo…») and from the library «⋯» menu next to «Importar favoritos…». At 900 × 700 the list scrolls inside the dialog; columns collapse to title + one line of facts.

### 8.6 Vitrina

```
│ Seguir jugando                         Ordenar ▾  ⋯   Ver los 8 │
│ [▣ hace 2 días][▣ hace 3 días][▣ hace 1 semana] …               │
│ Añadidos recientemente                 Ordenar ▾  ⋯   Ver los 34│
```

### 8.7 Copy (es / en), new keys

| Key | es | en |
|---|---|---|
| `tags.title` | Etiquetas | Tags |
| `tags.add` | Añadir etiqueta | Add tag |
| `tags.placeholder` | Buscar o crear etiqueta | Find or create a tag |
| `tags.create` | Crear «{name}» | Create «{name}» |
| `tags.bulkTitle` | {count, plural, one {Etiquetar # juego} other {Etiquetar # juegos}} | {count, plural, one {Tag # game} other {Tag # games}} |
| `tags.menu` | Etiquetar… | Tag… |
| `tags.manage` | Gestionar etiquetas… | Manage tags… |
| `tags.added` | {count, plural, one {Etiquetado # juego con «{name}»} other {Etiquetados # juegos con «{name}»}} | {count, plural, one {Tagged # game with «{name}»} other {Tagged # games with «{name}»}} |
| `tags.removed` | {count, plural, one {Quitada «{name}» de # juego} other {Quitada «{name}» de # juegos}} | {count, plural, one {Removed «{name}» from # game} other {Removed «{name}» from # games}} |
| `tags.renamed` / `tags.deleted` | Renombrada a «{name}» / Borrada «{name}» | Renamed to «{name}» / Deleted «{name}» |
| `tags.none` | Sin etiqueta | No tag |
| `tags.gone` | ya no existe | no longer exists |
| `variants.title` | Variantes | Variants |
| `variants.{beta,demo,prototype,translation,hack,unlicensed,not-game}` | Beta / Demo / Prototipo / Traducción / Hack / Sin licencia / No es un juego | Beta / Demo / Prototype / Translation / Hack / Unlicensed / Not a game |
| `variants.fix` | Corregir variantes… | Correct variants… |
| `variants.hideAll` | Ocultar variantes | Hide variants |
| `variants.source.{user,nointro,screenscraper,scan}` | Editado por ti / Desde el DAT / Desde ScreenScraper / Por el nombre del archivo | Edited by you / From the DAT / From ScreenScraper / From the file name |
| `player.title` | Jugador | Player |
| `player.status` | Estado | Status |
| `player.status.{not-played,played,completed}` | Sin jugar / Jugado / Completado | Not played / Played / Completed |
| `player.rating` | Valoración | Rating |
| `player.ratingValue` | {count, plural, one {# estrella} other {# estrellas}} | {count, plural, one {# star} other {# stars}} |
| `player.playTime` | Tiempo | Play time |
| `player.lastPlayed` | Última vez | Last played |
| `player.playCount` | Partidas | Times played |
| `player.notes` | Notas | Notes |
| `player.source.{user,retroarch,retroarch-history,esde}` | Editado por ti / De RetroArch / Del historial de RetroArch / De ES-DE | Edited by you / From RetroArch / From RetroArch history / From ES-DE |
| `player.revertTo` | Volver a {source} | Back to {source} |
| `player.clear` / `player.edit` / `player.others` | Vaciar / Editar / Otros valores | Clear / Edit / Other values |
| `player.offline` | Conecta {volume} para cambiar sus etiquetas y su estado | Connect {volume} to change its tags and status |
| `player.markPlayed` / `player.markCompleted` | Marcar como jugado / Marcar como completado | Mark as played / Mark as completed |
| `playImport.title` | Importar tiempo de juego | Import play time |
| `playImport.open` | Importar tiempo… | Import play time… |
| `playImport.kind.{retroarch-logs,retroarch-history,esde}` | RetroArch: registros de tiempo / RetroArch: historial / ES-DE o EmulationStation (gamelist.xml) | RetroArch: runtime logs / RetroArch: history / ES-DE or EmulationStation (gamelist.xml) |
| `playImport.pickFolder` / `playImport.pickFile` | Elegir carpeta… / Elegir archivo… | Choose folder… / Choose file… |
| `playImport.readOnly` | Coverly solo lee estos archivos; nunca los cambia. | Coverly only reads these files; it never changes them. |
| `playImport.offline` | En discos sin conectar ({count}) | On drives not connected ({count}) |
| `playImport.localTime` | Hora local tomada como UTC | Local time read as UTC |
| `playImport.apply` | {count, plural, one {Importar #} other {Importar #}} | {count, plural, one {Import #} other {Import #}} |
| `playImport.done` | {count, plural, one {Importado el tiempo de # juego} other {Importado el tiempo de # juegos}} | {count, plural, one {Imported play time for # game} other {Imported play time for # games}} |
| `showcase.continue` | Seguir jugando | Continue playing |
| `showcase.playedAgo` | {when} | {when} |
| `sort.lastPlayed` / `sort.rating` / `sort.status` | Última partida / Valoración / Estado | Last played / Rating / Status |
| `group.status` / `group.tag` | Estado / Etiqueta | Status / Tag |
| `collections.sort.last-played` | Última partida | Last played |
| `rules.field.{tag,variant,status,rating,played}` | Etiqueta / Variante / Estado / Valoración / Jugado | Tag / Variant / Status / Rating / Played |
| `rules.withinDays` | En los últimos {days} días | In the last {days} days |
| `rules.atLeastStars` | Al menos {count} estrellas | At least {count} stars |
| `filters.tags` / `filters.variants` / `filters.status` | Etiquetas / Variante / Estado | Tags / Variant / Status |
| `errors.bad-tag-name` | Ese nombre no vale para una etiqueta | That name does not work for a tag |
| `errors.tag-exists` | Ya hay una etiqueta con ese nombre | A tag with that name already exists |
| `errors.unknown-tag` | Esa etiqueta ya no existe | That tag no longer exists |
| `errors.too-many-tags` | Demasiadas etiquetas | Too many tags |
| `errors.bad-play-value` | Ese valor no es válido | That value is not valid |
| `errors.bad-variant` | Esa variante no existe | That variant does not exist |

Spanish sentence case, no exclamation marks; English US spelling. `import-format`, `import-expired`, `undo-expired`, `unknown-game`, `location-offline` already exist (3.3, B).

### 8.8 Visual verification

Chrome DevTools MCP (Playwright fallback) on the mock backend, `pnpm dev --port 1491 --strictPort` (1480–1499; never 1431), stopped by port. Screenshots under `/private/tmp/claude-501/s/115731894289/scratchpad/library-c/`: sheet with tags, variants and player blocks (edited and imported values), the bulk tag popover with a mixed state, FilterPanel facets, RuleEditor with the new fields, the import dialog preview, the Vitrina with «Seguir jugando», group by status and by tag, an offline game's disabled controls; es and en, light and dark, 1440 × 900 and 900 × 700. The mock gains tags, variants, play facts and `?mockPlay=none|some`.

## 9. Error handling and edge cases

- **A tag on a game that disappears from disk** stays (missing mark, D12); removing the location cascades it out.
- **A smart rule naming a deleted tag** matches nothing; the editor shows it struck through.
- **Rename collisions** (`Difícil` vs `difícil`, NFD vs NFC) → `tag-exists`; renaming to the same name with another case is allowed (it is the same tag).
- **Hostile import files**: oversize, wrong JSON, DOCTYPE, 1 M items, deep nesting, `../` paths (never opened, compared as text), a `.lrtl` with `runtime` `"99999999:00:00"` (field dropped), a `last_played` `"2026-13-40 25:61:61"` (field dropped), a symlink to outside the chosen folder (not followed), a folder with 50 000 files (stops at 20 000 and says so). Key files refused by name.
- **Clock skew**: a `last_played` later than now + 1 day is dropped (a wrong clock must not pin a game to the top of «Seguir jugando»).
- **Duplicates** in one import (two `.lrtl` for the same game, per-core and aggregate): the largest play time and latest last played win inside the import, same rules as C8.
- **Concurrent CLI and app**: one transaction per write; the app refreshes facts on window focus (3.3 behaviour).
- **Hidden games** stay out of «Seguir jugando», tag counts and facets unless «Mostrar ocultos» (K6).
- **Undo after a rescan** skips game rows that no longer exist and says how many.

## 10. Safety

- The library DB migrates only after the backup; only `CREATE … IF NOT EXISTS`; no v3 row rewritten.
- Imports never write: the readers open files read-only, bounded, and never follow a path from inside a file; nothing is written next to the chosen files; no `._` files (nothing is written at all).
- No action writes inside a location. Tags, notes and play data never leave the machine (C22).
- No links to emulator, ROM, BIOS or key sites; copy names RetroArch and ES-DE only as the files' formats.

## 11. Testing strategy

- **Core** (`cargo test -p coverly-core --test <file>`): `library_schema_v4.rs` (populated v3 migrates; second open no-op; v5 refused); `tags_store.rs` (create/rename/delete/undo, clashes ignoring case and NFC, 32 per game, bulk add creates missing names, offline refusal, cascade on location removal, survives rename + rescan); `variants.rs` (name rules incl. `[BIOS]`, `(Program)`, `[f]` not a variant, Pirate → unlicensed; resolution order; user wins and revert; SS flags parse from a recorded `jeuInfos` fixture; old cached `SsSheet` JSON without `variants` reads); `play_resolve.rs` (C8 rules, user null hides, never summed); `play_import.rs` (`.lrtl` per-core and aggregate fixtures, malformed fields, history order, gamelist play incl. `gametime`, hostile files, apply/undo, user rows untouched, offline skipped); `collections_rule.rs` + fixture (new fields); `collections_facts.rs` (tags, variants, play merged); `collections_store.rs` (`continue` shelf seeding once, `BadShelf` rules); `collections_exchange.rs` (favourites unchanged after the walker refactor); `dedupe` keeper tests unchanged.
- **App** (`cargo test -p coverly-roms --test player`): commands, offline refusal, facts shape, preview → apply → undo; contract samples in `src/ipc/contract.sample.json` + `contract.requests.json`.
- **CLI** (`cargo test -p coverly-cli --test cli_library_play`, `cli_library_tag`, `cli_library_game` additions): every subcommand, dry-run prints and writes nothing (DB bytes unchanged), `--apply`, exit codes.
- **Web** (`pnpm vitest run`): `collectionRule.test.ts` (fixture), `filters.test.ts`, `sort.test.ts`, `grouping.test.ts` (tag groups), `showcase.test.ts` (continue), `tagsStore.test.ts`, components (`TagChips`, `TagsPopover` mixed state, `TagManager`, `PlayerSection`, `RatingStars` keyboard, `PlayImportDialog`, `VariantChips`), copy parity.
- **Real data**: `coverly library create/scan` on a `cp -RXp` copy of a few `/Volumes/TinyExt` systems under `target/`; tag, state and variants via the CLI; a synthetic `logs/` folder and `gamelist.xml` (written under `target/`, never on the real drives) imported with and without `--apply`; `find target/<dir> -name '._*' | wc -l` = 0; listings of the originals identical before and after. If a real `gamelist.xml` exists on `/Volumes/TinyExt` or `/Volumes/System`, it is **read** in dry-run only (`play import --from esde` without `--apply` against a library on a copy).
- **Gate**: `make check` (full).

## 12. Risks

| # | Risk | Mitigation |
|---|---|---|
| RC1 | TS and Rust rule evaluators drift on the new fields. | Shared fixture with a case per field, `not`, missing facts (K4). |
| RC2 | `.lrtl` names do not match library files (renamed content, `zip#inner`). | Name matches are unticked and visible; the preview lists unmatched ones; documented [NV] in §4. |
| RC3 | Local-time conversion wrong across DST. | Current offset applied; tests pin UTC; Q-C4 records it; the preview shows the dates before applying. |
| RC4 | Facts payload grows (10 000 games × variants from scan). | Only non-empty facts sent; measured in the scale test (< 50 ms build, < 2 MB). |
| RC5 | Refactoring the gamelist walker breaks 3.3 favourites import. | 3.3 tests unchanged and green before the new reader lands. |
| RC6 | Variant labels mislabel (a game titled «… Hack» that is retail). | `parse_tags` rules already used by duplicates; user correction wins; no automatic hiding (Q-C5). |
| RC7 | Another track edits `Sidebar`, `filters.ts`, `schema.rs`. | `git merge origin/main` before the PR; additive changes. |
| RC8 | Schema v4 refused by a 3.3 build after an update and downgrade. | Backup before migration; CHANGELOG note. |

## 13. Non-goals

RetroAchievements, integrity, library export/import (tanda D); §3.2 storage; §3.1 tanda 2; grouping versions and regions; Playnite import; writing play data back to frontends (block 6); session-by-session history; time tracking by launching games (Coverly does not launch games); tag colours or icons; nested tags; converting tags to collections; «Jugando ahora»/«Abandonado» statuses (Q-C7).

## 14. Questions for Miguel (implemented with the safe default)

| # | Question | Default implemented |
|---|---|---|
| Q-C1 | Renaming a tag to an existing name: merge the two, or refuse? | Refuse (`tag-exists`); no silent merge. |
| Q-C2 | Offer «Convertir etiqueta en colección»? | No; a smart rule `tag is X` does it. |
| Q-C3 | Play time from several sources (RetroArch + ES-DE): largest, or sum? | Largest (never summed; ES-DE launching RetroArch would count twice). |
| Q-C4 | Frontends write local time without a zone: convert with today's offset? | Yes, the computer's current offset; the preview shows the dates. |
| Q-C5 | Hide variants (betas, hacks…) from views by default? | No; «Ocultar variantes» is a one-click filter, off by default. |
| Q-C6 | «Seguir jugando» includes completed games? | No, completed games leave the shelf. |
| Q-C7 | More statuses («Jugando», «Abandonado», «Pendiente»)? | Only the three the TODO names. |
| Q-C8 | Own rating scale: 5 stars, 10 points or 100? | 5 stars, whole numbers. |
| Q-C9 | Should a play import also bring ES-DE `<favorite>` into Favoritos? | No; that is 3.3's «Importar favoritos» (separate, previewed). |
| Q-C10 | «Seguir jugando» first on existing libraries' Vitrina? | Yes, inserted first once; removable, never re-added. |

No question touches licences, keys or provider terms: nothing here needs a key or calls a provider. Tanda C has **no blocker**.

## 15. Self-review and adversarial pass against the code (2026-12-20)

Every name below was opened at `8067d901`:

- **Exists as described:** `library::schema::{SCHEMA_VERSION = 3, SCHEMA_V3, step}`; `collections::{model::{name_norm, SortField, MAX_NAME_CHARS}, rule::{RULE_VERSION = 1, RuleField (10, ALL), ClauseValues, Subject, ArtFacts, Rule::{parse, from_value, eval, uses_facts}}, facts::{GameFacts, LibraryDb::game_facts}, evaluate::{subject_of, members_of, GameListing}, store::{BUILTIN_SHELVES, KEEP_UNDO = 50, shelves, set_shelves, check_games_online, game_ids_by_path}, exchange::{read_import, read_lpl (private), read_gamelist_favorites (private), push_text, read_bounded (private), ImportedItem, MatchMethod, MatchedItem, LibraryDb::match_items, MAX_IMPORT_ITEMS}}`; `metadata::{FieldId (13), SourceId (8), FieldRow, resolve, validate, gather::{GameKeys, gather_offline, local_rows, store_gathered}, store::{set_user_field, revert_user_field}}`; `sources::screenscraper::{SsSheet, parse_sheet, NS_SHEET}`; `identify::names::{parse_tags, NameTags, ReleaseClass, ModClass}`; `identify::dat` `isbios`; `cache` column `dat_roms.isbios`; `dedupe::keeper::{Played, played_from_gamelist}` (`pub mod keeper`); `gamelist::{game_fields, MAX_GAMELIST_BYTES}`; `consoles::is_key_material`; `library::snapshot::game_of` → `GameKind::Demo`; CLI `library_game.rs::{GameCommand {Show, Edit, Ids, Refresh}, GameSelect}`, `library.rs::LibraryCommand`; app `library_game_facts`, `GameFactsView`; web `src/lib/{filters (Filters, matches, applyFilters, matchesArt), sort (SortKey, sortEntries), grouping (groupEntries), viewPrefs (GroupBy), scope (RECENT_DAYS = 30), showcase (BUILTIN, buildShelves), shelves (SHELF_LIMIT = 60), collectionRule, extras (MAX_TAGS = 32, nameKey, normalizeTags)}.ts`, `src/ipc/{backend (pickFolder, pickFile), collectionTypes (RULE_FIELDS, CollectionSortField)}.ts`, `components/library/{game/ExtraTagsPopover, sheet/{GameSheet, SheetSection, OriginBadge, SheetNotes}, collections/{SelectionBar, GameMenu, RuleEditor}, views/ShowcaseView, FilterPanel, ViewOptions}.tsx`; fixture `crates/coverly-core/tests/fixtures/collections/rule-cases.json`.
- **Corrections made while checking:** (1) ScreenScraper flags are **not** stored today (`SsSheet` has no flags) → C5/§6.2 add them with `serde(default)` so older cache entries still read; (2) the DAT `isbios` column is written but **never read** → `Cache::dat_game_is_bios` is new; (3) `read_gamelist_favorites` handles only three fields → §6.4 shares one walker, and `Played` gains `from_fields` so keeper and import parse play the same way; (4) `set_shelves` refuses unknown built-in keys → `BUILTIN_SHELVES` must gain `continue` before the webview sends it; (5) the sheet has **no undo** (revert only) → player state follows revert (C12), while tags get real undo (C4) as the TODO asks; (6) `src/stores/playerStore.ts` already exists (extras audio player) → the new store is `tagsStore.ts` and player state lives in the sheet hook, never named `playerStore`; (7) the workspace has no time crate (`chrono`/`time`/`jiff` absent; only `write/trash.rs` calls `libc::localtime_r`) → §6.5 takes an explicit UTC offset from the webview or the CLI; (8) rule version stays 1: an unknown field already makes older builds keep the rule untouched as unreadable (3.3 §6.3), so bumping `v` would only break rules that do not use the new fields.
- **Not verified externally [NV]:** the `.lrtl` file-name rule for archives (§4); Batocera `<gametime>`.
