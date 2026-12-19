# Coverly ROMs — The game sheet: editable metadata with provenance, sources, external ids and per-game art (Design Spec, block 3, tanda B)

- **Date:** 2026-12-19
- **Branch:** `feat/library-b` (worktree `../coverly-roms-library-b`), from `origin/main` at `686763e5` (tanda A.2 complete, PR #72).
- **Scope:** `TODO.md` §3 «Tareas» items «Ficha de juego con metadatos editables…» and «Arte por juego en la biblioteca…», and from §3 «Lo que las fuentes ya ofrecen»: the metadata model (§4.2), GameTDB DAT metadata, ScreenScraper sheet, libretro `metadat/`, titledb and GameTDB sheets, external ids, and the gallery with authors.
- **Reads:** `docs/02-research/source-capabilities.md` (§2, §4.2), `docs/superpowers/specs/2026-12-18-library-a-design.md` (D1–D23, §5), `2026-12-18-art-slots-design.md` (§6.4, §6.5), `2026-12-19-library-a2-design.md` (§7 offline rules, D27–D58).

## 1. Purpose

Tanda A gave the library an identity and stable game ids; A.2 made it one library across locations. Tanda B gives each game a **sheet**: its facts (title, description, developer, publisher, dates, genres, players, ratings, series, regions, languages), **where each fact comes from**, the ability to **correct any of them by hand** so the correction wins and survives every rescan, the game's **external ids**, and its **art kept by the library** (every slot, chosen from a gallery, kept across rescans), shown full-bleed with the logo on top.

It does it offline-first: most of the facts are already on the user's disk in the DATs Coverly downloaded for identification, and are thrown away today.

## 2. The owner's asks (verbatim from `TODO.md` §3)

> - [ ] Ficha de juego con metadatos editables y fuentes nuevas (IGDB, MobyGames) además de las de arte.
> - [ ] Arte por juego en la biblioteca: guardar todos los tipos disponibles (huecos nuevos de 3.1). Elegir cuál usar en cada uno desde una galería, como el plugin de SteamGridDB en Decky, y que la elección no se pierda al volver a escanear. En la ficha, fondo a pantalla completa con el logo encima, como en el dashboard de PS5 o Xbox.
> - [ ] Modelo de metadatos por juego (§4.2), con el origen de cada campo y la edición manual con prioridad.
> - [ ] Leer los metadatos de los DAT de GameTDB **que ya se descargan**: desarrolladora, editora, fecha, jugadores y ESRB. Hoy se descartan en `identify/dat.rs`.
> - [ ] Ficha desde ScreenScraper: sinopsis por idioma, editora, desarrolladora, fechas por región, jugadores, nota y clasificaciones.
> - [ ] Ficha desde `metadat/` de libretro, bajo demanda y por CRC o serial: género, desarrolladora, editora, franquicia, año, jugadores y clasificaciones.
> - [ ] Ficha de Switch desde titledb y de Wii, Wii U, 3DS y DS desde el XML de GameTDB.
> - [ ] Guardar los ids externos de cada juego: gameid de ScreenScraper, SteamGridDB, IGDB, Wikidata, Steam, StoreId y RetroAchievements. Que se puedan corregir a mano.
> - [ ] Galería en la ficha con miniaturas y autor de cada imagen. El logo va sobre el fondo.

Miguel (2026-12-19, this run): «sigue con B»; for decisions that are his, the safest option is implemented and listed in §16.

## 3. What the code has today (read for this spec, verified at `686763e5`)

| Area | Where | What it does now |
|---|---|---|
| Library DB | `crates/coverly-core/src/library/{mod,schema}.rs` | `SCHEMA_VERSION = 1`; `LibraryDb::prepare` backs up (`backup_now`) before migrating when tables exist; `migrate()` matches `0 => SCHEMA_V1`, refuses newer. Tables `games` (stable UUID, D12), `files`, `art_assets` (modelled, never filled: `slot`, `file_id`, `store_sha1`, `source`, `chosen`, `added_at`), `save_files`, `imports`. |
| Snapshot | `library/snapshot.rs` | `sync()` matches a scanned game by `(root_id, rel_path)`, then `content_key`, then `(system_id, kind, title_id)`; the app's `sync_from_scan` and `rescan_root` (`src-tauri/src/library_db.rs`) **never fill** `content_key` or `title_id`, so today a renamed or moved file gets a **new** game id. Games without a `system_id` are not in the snapshot. Rows are never deleted (`missing_since`). |
| DAT parsing | `identify/dat.rs` `parse_game` (l. 214) | Keeps `name`, `cloneof`, `region`, `serial`, `isbios`; everything else hits `_ => {}` (l. 238). |
| DAT store | `identify/dat.rs` `DatStore::{ensure,refresh,download}`, `DatMeta { found }` (ns `dat-meta`), `Cache::replace_dat_games` | 30-day TTL, conditional GET with the stored ETag, 404 remembered. Rows in cache table `dat_roms` (cache `SCHEMA_VERSION = 3`). |
| GameTDB DATs already downloaded | `systems.toml`: `gamecube`, `wii`, `wiiu`, `ps3` list `dat/Nintendo - GameCube.dat`, `dat/Nintendo - Wii.dat`, `dat/Nintendo - Wii U.dat`, `dat/Sony - PlayStation 3.dat` | Verified 2026-12-19 on `libretro-database` master: these files come from `RobLoach/libretro-database-gametdb` and carry per game `developer`, `publisher`, `releaseyear/month/day`, `users`, `esrb_rating`, `pegi_rating`, `cero_rating`, `region`, `language`, `genre`, `description` (English), `controls`, `analog`. The same repo publishes `dat/Nintendo - Nintendo 3DS.dat`, `dat/Nintendo - Nintendo DS.dat` and `dat/Nintendo - Nintendo Switch.dat` with the same fields, matched by serial (`BP4J`, `AYKXA`). |
| libretro `metadat/` | not used | 30 folders; per-field files `metadat/<field>/<libretro name>.dat` with `game ( comment "<name>" <field> "<value>" rom ( crc <CRC> ) )` (or `serial`). Verified for `genre`, `developer`; folders `publisher`, `franchise`, `releaseyear`, `releasemonth`, `maxusers`, `esrb`, `bbfc`, `elspa`, `origin` exist. |
| ScreenScraper | `sources/screenscraper.rs` | `SsGame { id, names, medias, system, rom_crcs }` cached in ns `NS_GAME`; `game_by_hash` (`jeuInfos.php`), `game` (`jeuRecherche.php`), `lookup` caches answers. No text kept. Usable only with the build's developer credentials plus the user's account (`DevCredentials::from_build`, `CredentialKey::Screenscraper{User,Password}`). |
| Switch titledb | `catalog/{mod,titledb}.rs` | `SwitchCatalog` (`catalog.sqlite`) keeps per title `name`, `publisher`, `release` (ISO), `region`; `TitleNames::title(tid) -> Option<CatalogTitle>`. Description, developer, players and rating are skipped at reduce time. |
| Identify | `identify/mod.rs` `Identity { canonical, method, confidence, parsed, hash }`; app `library/identify.rs` `identify_entry` | The DAT game name and the ROM's hashes for one entry, offline-safe. |
| Game details | `src-tauri/src/library/details.rs` `game_details` → `GameDetailsView { title_id, product_code, region, latest, … }` | Header facts read lazily when the panel opens. |
| Art choices | `art/choices.rs` `ArtChoices` in `art-choices.json`, keyed by the ROM's NFC absolute path; `GameChoices { sgdb_game: Option<SgdbGameRef>, slots: BTreeMap<Media, ArtChoice> }`; kept bytes in `art-choices/<sha1>.<ext>` (1 GB cap); `rekey`, `pin`, `unpin`, `set_sgdb_game`; Organizar journals `Op::ChoiceMoved` | Art-slots spec §6.5 says block 3 imports it by game id and keeps the file as a read-only backup. |
| Art slots | `profiles::Media` = `Cover`, `Screenshot`, `Title`, `CoverWide`, `CoverSquare`, `Background`, `Logo`, `Icon` (kebab serde names are a contract) | `ArtMarks::set_kept` marks a slot the layout lacks but Coverly keeps. |
| Panel | `src/components/library/DetailDrawer.tsx` (`PanelHero`, `RegionLine`, `ArtWorkspace`, `ReadOnlyWhen away`), `usePanelSection`, `viewStore.PanelSection = 'version' \| 'extras' \| 'art' \| child-N` | Hero band with logo (honours `art.backgrounds`: `BackgroundFit::Contain` or 16:9 crop), gallery per slot with SteamGridDB authors, identity block, file facts. |
| Sources settings | `settings/model.rs` `KNOWN_SOURCES = ["libretro","steamgriddb","screenscraper","embedded"]`, `SourcesSettings { order, steamgriddb }`; `SourcesSection.tsx` | Art sources only; SteamGridDB off by default with the user's key. |
| Credentials | `credentials/mod.rs` `CredentialKey::{SteamgriddbApiKey, ScreenscraperUser, ScreenscraperPassword}`, OS keychain | Never on disk, never in logs. |
| CLI | `crates/coverly-cli/src/library.rs` `enum LibraryCommand { Create, List, Status, Location(..), AddRoot, Scan, Import }` | `--library-dir`, `--json` on status. |

## 4. External research

### 4.1 How other ROM libraries treat metadata (Miguel asked to check, 2026-12-19)

| Program | Model | Manual edits | Provenance |
|---|---|---|---|
| **LaunchBox** | One record per game, filled by «Download metadata» from LaunchBox Games DB / EmuMovies; fields editable in «Edit Metadata». | Edits overwrite the field; a later scrape asks «replace existing data?» per field group. | Not shown per field. |
| **Playnite** | Fields per game; metadata plugins (IGDB, Steam, PCGamingWiki…) chosen **per field** in «Download metadata» with «only missing / overwrite». | Edit dialog; «Download metadata» with «skip fields that are set» protects edits. | Per-field source chosen at download time, not stored. |
| **RomM** | Game rows keyed by `igdb_id`, `moby_id`, `ss_id`, `ra_id`…; «Match» to a provider; manual edit of name, summary, cover. | Edits stored on the row; a rescan with «Update metadata» overwrites unless the game is excluded. | Each external id visible and correctable («Match ROM»). |
| **ES-DE / Batocera** | `gamelist.xml` per system; the scraper writes `desc`, `developer`, `publisher`, `genre`, `players`, `releasedate`, `rating`. | Metadata editor per game; scraping again overwrites unless «Overwrite metadata» is off. | None. |
| **Skraper / Skyscraper** | Skyscraper keeps a **resource cache** per source and assembles each field by a configurable source priority («localdb» first if the user edited it). | Edits go to the user's «import» resources, which win. | Per source in the cache, not shown in the UI. |

Coverly takes the strongest parts: **Skyscraper's per-field source priority with every source's value kept**, **RomM's visible and correctable external ids**, and a guarantee none of them gives in the UI: **a manual edit always wins, is never overwritten by a refresh, and can be reverted to any source's value.** The origin is shown, which none of them does.

### 4.2 Provider terms (read 2026-12-19)

- **IGDB** (api-docs.igdb.com): needs a Twitch account with 2FA and an app registered as «Confidential» to get a Client ID and Client Secret; OAuth2 `client_credentials` token with `expires_in`; 4 requests per second, 8 open at once; requests from browsers are not allowed. «The IGDB.com API is free for non-commercial usage under the terms of the Twitch Developer Service Agreement»; commercial use needs a partnership. Coverly ROMs is free and open source: non-commercial. The Twitch Developer Services Agreement page renders only with JavaScript; community reports quote it as «Do not store copies of Twitch Content or Program Materials» with an exception for caching for 24 hours **[NV]**. → **IGDB is integrated as an opt-in source with the user's own Client ID and Secret (keychain), off by default; IGDB values are never stored in the library: they are shown live and cached for at most 24 h in the disposable cache; only the IGDB game id is stored** (an identifier, not content). Recorded in `docs/09-legal/igdb-mobygames.md`.
- **MobyGames**: the API page answers 403 to automated clients (not bypassed). Search results and MobyGames' own MobyPro page say a free key exists only for **not-for-profit use** from the user's profile, commercial use by e-mail, and an hourly rate limit whose figure is not published there **[NV]**. `TODO.md` §3.1 already lists MobyGames as **discarded** («por ser de pago»). The terms could not be read, so they cannot be checked against Coverly's use (caching, desktop distribution, attribution). → **MobyGames is not integrated in tanda B** (listed in `not_delivered`), documented in `docs/09-legal/igdb-mobygames.md` with what would have to be confirmed first.
- **ScreenScraper**: data CC BY-NC-SA 4.0, API only for free distributed apps (source-capabilities §2). Texts are shown in the sheet with the «ScreenScraper» origin and the credit; **tanda B exports nothing**, so the SA clause is not triggered yet (block 6 owns export).
- **GameTDB** (through libretro-database, CC BY-SA 4.0): link to gametdb.com required wherever its data is shown. The origin badge «GameTDB» links to the credits entry, which links to gametdb.com. GameTDB's own `robots.txt` forbids crawlers on `*tdb.zip`: Coverly uses the libretro-hosted DATs, never GameTDB's XML or zips.

## 5. Decisions

Numbered B1… to stay apart from tanda A (D1–D23), A.2 (D24–D58) and art slots (D1–D26 of its own spec).

| # | Decision | Why |
|---|---|---|
| B1 | **Every source's value is kept**, one row per (game, field, qualifier, source), with `fetched_at`. The displayed value is **resolved on read** by a fixed per-field priority (§6.3). A manual edit is a row with source `user`; it always wins. | Skyscraper's model: changing a priority or reverting needs no refetch, and «Volver a GameTDB» is a delete. |
| B2 | **Manual edits are attached to the stable game id** (D12) and stored in the library DB, never in the cache; a refresh only replaces rows of the source it refreshed and **never touches `user` rows**. A user row with an empty value means «empty by choice» and hides every source. | «La edición manual siempre por encima», and «que no se pierda al volver a escanear». |
| B3 | **Game ids survive renames and moves inside a location**: snapshot sync gains a fourth match, a missing or unseen row of the same root and system whose primary file has the **same size and mtime_ns**, unique on both sides (§6.6). The app also fills `content_key` (`crc32:size`) from the cache's `content_keys` when it already knows it (never hashes for it). | Today every rename orphans the sheet (§3). Organizar and Finder keep size and mtime on a rename or same-volume move. |
| B4 | **Offline sources run by themselves; network sources only on request.** Opening a sheet that has no rows gathers from cached DATs, cached `metadat/` files and the Switch catalogue (no network). «Actualizar desde las fuentes» also downloads missing DAT/`metadat/` files and asks ScreenScraper and IGDB when they are on. | Opening a panel must not send requests; offline-first (`TODO.md` §3.1 rules). |
| B5 | **GameTDB metadata comes from the libretro-hosted GameTDB DATs**, parsed by the same tokenizer. The four DATs systems already list are reused; for `3ds`, `nds` and `switch` the GameTDB DAT is downloaded **for sheets only** (a `SHEET_DATS` table in `metadata/gametdb.rs`), never added to `systems.toml` `dats`, so identification, Organizar and Duplicados do not change. Matched by DAT game name (the identity's `canonical`) or by serial (`serial_keys`). | The task's «Wii/Wii U/3DS/DS from GameTDB XML» is served with the same data without touching GameTDB's servers (robots, §4.2). |
| B6 | **DATs cached by an older build are re-downloaded once** without `If-None-Match`: `DatMeta` gains `parser: u32` (`#[serde(default)]` = 0); `refresh` treats `parser < DAT_PARSER_VERSION` (= 2) as stale and sends no ETag. | A 304 on the old ETag would keep rows without metadata forever. |
| B7 | **libretro `metadat/` is fetched per (field, system) on demand**, cached like DATs (30 days, 404 remembered, one try per process) in a new cache table, looked up by CRC32 and by serial. Fields: `genre`, `developer`, `publisher`, `franchise`, `releaseyear`, `releasemonth`, `maxusers`, `esrb`. | «bajo demanda y por CRC o serial». Eight small files per system at most; never more than the systems the user opens sheets in. |
| B8 | **Switch uses what the catalogue already keeps** (`name`, `publisher`, `release`, `region`) plus the GameTDB Switch DAT (developer, players, ratings, genre, description). The titledb reducer is **not** widened in tanda B. | Widening it rebuilds `catalog.sqlite` and grows it by the descriptions of 60 000 titles; the GameTDB DAT gives the same fields. |
| B9 | **ScreenScraper sheet** is a separate call and cache namespace (`ss-sheet`), reusing the client's credentials, limiter, quota and hash parameters: `jeuInfos.php` by hash, or by `gameid` once known. Its parser is **lenient**: unknown shapes are skipped, never fatal; texts go through `clean_text`. Off unless ScreenScraper is enabled with the user's account. | Existing client, opt-in, no new credentials. Answers cached before B have no text, so a new namespace avoids a cache migration. |
| B10 | **IGDB** is a new opt-in source (Ajustes › Fuentes, off by default) with the user's Twitch Client ID and Secret in the keychain (`CredentialKey::{IgdbClientId, IgdbClientSecret}`); the access token lives **in memory only**. Values are live and cached ≤ 24 h in the disposable cache (`ns igdb`, TTL 86 400 s); only `igdb` ext ids are persisted (B1 rows with source `igdb` are **never written**). Requests are limited to 4/s and 4 open. Tested with recorded fixtures only. | §4.2 terms; no IGDB credentials exist here. |
| B11 | **MobyGames is not integrated** (§4.2). | Terms unreadable; `TODO.md` already discards it. |
| B12 | **External ids** are rows (game, kind, source, value); kinds `screenscraper`, `steamgriddb`, `igdb`, `wikidata`, `steam`, `retroachievements`, `store` (Microsoft StoreId, already read from consoles). The user may set or correct any of them (source `user`, wins) and revert. Values validated per kind (§6.4). Serial and title ID are shown read-only from the game row and the headers. Setting the SteamGridDB id also sets `GameChoices.sgdb_game` (art) and the reverse: `set_sgdb_game` writes the ext id when the entry has a game id. | RomM's «Match»; one truth for the SteamGridDB game. |
| B13 | **Library art store**: the chosen image of every slot (the eight `Media`) is kept per game in the library DB (`art_assets`, extended) with its bytes content-addressed in `<library dir>/art/<first two hex>/<sha1>.<ext>` (cap 2 GiB; a new image past it is refused with `art-store-full`, nothing evicted). Images already present in a location's layout are **recorded** (source `scan`, no copy). | «Guardar todos los tipos disponibles» without doubling the user's disk; the chosen ones survive anything. |
| B14 | **Choices follow the game, not the path.** In library mode the DB is authoritative for pins and the SteamGridDB game; `art-choices.json` stays as the path-keyed mirror that fill, Organizar and the CLI already read. After every snapshot sync, `reconcile_choices` (§7.4) rewrites the mirror for the synced location from the DB (moving entries whose game's path changed) and imports pins found only in the mirror. On the first open after updating, every mirror entry whose path resolves to a library game is imported once (meta key `choices_imported_at`); the JSON is never deleted. «Abrir carpeta» keeps today's JSON-only behaviour. | Art-slots §6.5, without breaking fill or the CLI, which only know paths. |
| B15 | **The gallery is the existing one** (`ArtWorkspace`/`ArtGallery`: SteamGridDB thumbnails with author, style, size; other sources' candidates); tanda B adds the «Elegida» mark from the DB, «Guardada en la biblioteca» for kept slots, and keeps the choice by game id. Candidates are fetched live and cached by the HTTP/art cache, never stored in the DB. | Not downloading 50 full images per slot per game. |
| B16 | **The full sheet** («Ver ficha completa», block 9 layout F) is an overlay over the central area: full-bleed background with the logo bottom-left (PS5 dashboard style), honouring `art.backgrounds` (`Contain` letterboxes, `Crop16x9` crops the centre), cover, the fields in two columns, external ids and the gallery. Escape and «Cerrar» return with the selection intact. The right panel gets a compact «Ficha» section with the same rows. | Both asked: panel and full sheet; one field component serves both. |
| B17 | **Offline-location games are read-only** (A.2 §7): the sheet shows stored values and kept art; edit, revert, refresh and art buttons are disabled with «Conecta {volumen} para editar la ficha»; the backend refuses with `location-offline`. | A.2 rule, even though the write would only touch the DB (Q-B5). |
| B18 | **Not in a library** («Abrir carpeta», or a game whose system is unknown and so has no snapshot row): the sheet shows the offline-gathered values read-only with «Añade esta carpeta a la biblioteca para editar la ficha» / «Sistema sin identificar». | No game id, nothing to attach edits to. |
| B19 | **New art types stay off by default for device writes** (Miguel's earlier answer, art slots §17): keeping an image in the library store never writes it to a location's layout unless the layout has the slot, exactly as today. | Unchanged contract. |
| B20 | **No new crate, no new npm package.** `serde_json`, `rusqlite`, `sha1`, `uuid`, `unicode-normalization` are already dependencies. | Supply chain. |

## 6. Data model

### 6.1 Fields

| Field id | Qualifier | Value (JSON in `value`) | Bounds |
|---|---|---|---|
| `title` | `''` | string | 1–256 chars |
| `sort_title` | `''` | string (user only; resolved default = `title`) | 1–256 |
| `description` | language `en`, `es`, `fr`, `de`, `it`, `pt`, `ja`… (ISO 639-1) | string | ≤ 8 000 chars |
| `developer` | `''` | array of strings | ≤ 8 items × 128 |
| `publisher` | `''` | array of strings | ≤ 8 × 128 |
| `release_date` | region `wor`, `us`, `eu`, `jp`, `fr`, `de`, `es`, `au`, `kr`… (ScreenScraper region codes, `''` = unknown) | `"YYYY"`, `"YYYY-MM"` or `"YYYY-MM-DD"` | valid date |
| `genres` | `''` | array of strings in the source's language | ≤ 12 × 64 |
| `players` | `''` | `{ "min": u8, "max": u8 }` | 1 ≤ min ≤ max ≤ 64 |
| `rating` | `''` | integer 0–100 (ScreenScraper `note` × 5; IGDB `total_rating` rounded) | |
| `age_rating` | organisation `esrb`, `pegi`, `cero`, `usk`, `acb`, `grac`, `classind`, `bbfc`, `elspa` | string as the organisation writes it (`E10+`, `16`, `B`) | ≤ 16 |
| `series` | `''` | `{ "name": string, "number": string \| null }` | ≤ 128 |
| `region` | `''` | array of Coverly `Region` names | ≤ 16 |
| `language` | `''` | array of ISO 639-1 codes | ≤ 32 |

Values from sources go through `sources::clean_text` (control characters stripped, trimmed, length-bounded by chars, never by bytes). A user value is validated the same way and refused with `bad-field` when it does not fit; the UI validates first.

### 6.2 Sources and their ids

`gametdb` (GameTDB DATs via libretro), `libretro` (`metadat/`), `nointro` (title from the identification DAT's canonical name), `titledb` (Switch catalogue), `screenscraper`, `igdb` (live only, B10), `scan` (title and regions parsed from the file name), `user`.

### 6.3 Resolution (displayed value of one field + qualifier)

`user` first, always. Then, per field (from source-capabilities §4.2, reduced to tanda B's sources):

| Field | Order after `user` |
|---|---|
| `title` | `nointro` › `screenscraper` (name in the user's region order) › `titledb` › `gametdb` › `scan` |
| `sort_title` | none (defaults to the resolved `title`) |
| `description[lang]` | `screenscraper` › `gametdb` › `igdb`; language: the UI language, then `en`, then any (the row shows which) |
| `developer`, `publisher` | `gametdb` › `libretro` › `screenscraper` › `titledb` (publisher) › `igdb` |
| `release_date[region]` | `screenscraper` › `titledb` › `gametdb` › `igdb` › `libretro` (year/month, marked approximate) |
| `genres` | `screenscraper` › `libretro` › `gametdb` › `igdb` |
| `players` | `screenscraper` › `libretro` (`maxusers`) › `gametdb` (`users`) › `igdb` |
| `rating` | `screenscraper` › `igdb` |
| `age_rating[org]` | `gametdb` › `screenscraper` › `igdb` › `libretro` (`esrb`) |
| `series` | `screenscraper` › `libretro` (`franchise`) › `igdb` |
| `region` | `screenscraper` › `gametdb` › `scan` |
| `language` | `screenscraper` › `gametdb` |

The sheet shows one release date: the user's region order (`settings` region preference, else `wor`, `us`, `eu`, `jp`) picks the qualifier, with «Otras fechas» listing the rest. One description: as above. Every other qualifier list (age ratings) is shown whole.

The order is code (`metadata::resolve::PRIORITY`), not a setting, in tanda B (Q-B6).

### 6.4 External id kinds

| Kind | Valid value | Filled by |
|---|---|---|
| `screenscraper` | 1–12 ASCII digits | ScreenScraper sheet (`jeu.id`) |
| `steamgriddb` | 1–12 digits | SteamGridDB search the gallery already runs (`SgdbGameRef.id`), the user's pick |
| `igdb` | 1–12 digits | IGDB search |
| `wikidata` | `Q` + 1–12 digits | user only in tanda B (the Wikidata bridge is 3.1) |
| `steam` | 1–12 digits | IGDB `external_games` (Steam), user |
| `retroachievements` | 1–12 digits | user only (RA is tanda D) |
| `store` | 12 ASCII alphanumerics | consoles' StoreId when read (`consoles/mod.rs`), user |

Each id shows a link to the provider's public page **only** for `screenscraper`, `steamgriddb`, `igdb`, `wikidata`, `steam`, `retroachievements` (game pages, never downloads), opened with the existing `open_link`-style allow-list (new `LinkId::ExtId { kind, value }` validated again in Rust).

### 6.5 Schema v2 (library DB)

```sql
-- v1 → v2, one transaction after the pre-migration backup (D2, D3).
CREATE TABLE game_fields (
  game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  field       TEXT NOT NULL,            -- §6.1 field id
  qualifier   TEXT NOT NULL DEFAULT '', -- language, region or organisation
  source      TEXT NOT NULL,            -- §6.2 (never 'igdb', B10)
  value       TEXT,                     -- JSON (§6.1); NULL only for source 'user' = «empty by choice»
  fetched_at  INTEGER NOT NULL,         -- unix secs (edit time for 'user')
  PRIMARY KEY (game_id, field, qualifier, source)
);
CREATE TABLE game_ext_ids (
  game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  kind        TEXT NOT NULL,            -- §6.4
  source      TEXT NOT NULL,            -- 'user' | a source id
  value       TEXT,                     -- NULL only for 'user' = «no id, do not guess»
  updated_at  INTEGER NOT NULL,
  PRIMARY KEY (game_id, kind, source)
);
CREATE TABLE game_sheet_state (
  game_id       TEXT PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
  gathered_at   INTEGER,                -- last offline gather
  refreshed_at  INTEGER,                -- last «Actualizar desde las fuentes»
  refresh_note  TEXT                    -- JSON: per source 'ok' | 'not-found' | 'off' | 'offline' | 'error'
);
ALTER TABLE art_assets ADD COLUMN ext        TEXT;     -- of the kept bytes
ALTER TABLE art_assets ADD COLUMN url        TEXT;     -- the source's image URL, never a key
ALTER TABLE art_assets ADD COLUMN asset_id   INTEGER;  -- SteamGridDB asset id
ALTER TABLE art_assets ADD COLUMN author     TEXT;     -- display name only
ALTER TABLE art_assets ADD COLUMN style      TEXT;
ALTER TABLE art_assets ADD COLUMN width      INTEGER;
ALTER TABLE art_assets ADD COLUMN height     INTEGER;
ALTER TABLE art_assets ADD COLUMN animated   INTEGER NOT NULL DEFAULT 0;
ALTER TABLE art_assets ADD COLUMN chosen_at  INTEGER;
CREATE UNIQUE INDEX IF NOT EXISTS art_assets_one_chosen ON art_assets (game_id, slot) WHERE chosen = 1;
CREATE INDEX IF NOT EXISTS art_assets_game ON art_assets (game_id);
CREATE INDEX IF NOT EXISTS game_fields_game ON game_fields (game_id);
PRAGMA user_version = 2;
```

`migrate()` becomes a loop of steps: `0 → V1`, `1 → V2`, each in the same `BEGIN IMMEDIATE` transaction, `user_version` set to `SCHEMA_VERSION` (2) at the end. An existing v1 file is backed up by `prepare` before (already the case: `version > 0`). A v1 build opening a v2 file refuses it with `library-newer` (existing behaviour); the pre-migration backup is v1, so a downgrade can restore it (noted in CHANGELOG).

`art_assets` rows: one per (game, slot, image). `chosen = 1` on at most one per slot (partial unique index). `source = 'scan'` rows have no `store_sha1` and describe an image present in the layout; they are rewritten by the art sync on each open (cheap: art states are already resolved per entry).

### 6.6 Snapshot sync, fourth match (B3)

In `snapshot::sync`, after the three existing matches and before inserting a new id: among rows of the same `root_id` and `system_id` that are missing or not yet seen in this sync, whose **primary file** (`files` row with `rel_path = games.rel_path`, or the game folder's largest file for folder games) has the same `size` and `mtime_ns` as the scanned game's primary file; matched only when exactly one row qualifies **and** that row is not also the unique candidate of another scanned game. The matched row's `rel_path` is updated (the `UNIQUE (root_id, rel_path)` constraint holds because the old path is gone). `SyncOutcome::Synced` gains `moved: Vec<(String /* game id */, String /* old rel */, String /* new rel */)>`, used by `reconcile_choices` (§7.4).

## 7. Interfaces

### 7.1 Core — new module `crates/coverly-core/src/metadata/`

| Item | Role |
|---|---|
| `metadata::fields` | `FieldId` (enum, kebab serde: `title`, `sort-title`, `description`, `developer`, `publisher`, `release-date`, `genres`, `players`, `rating`, `age-rating`, `series`, `region`, `language`), `FieldValue` (`Text(String)`, `List(Vec<String>)`, `Date(PartialDate)`, `Players { min, max }`, `Score(u8)`, `Series { name, number }`), `PartialDate { year, month: Option<u8>, day: Option<u8> }` with `parse(&str)` and `Display`; `validate(field, qualifier, &FieldValue) -> Result<FieldValue, FieldError>`. |
| `metadata::source` | `SourceId` (enum: `Gametdb`, `Libretro`, `Nointro`, `Titledb`, `Screenscraper`, `Igdb`, `Scan`, `User`), `FieldRow { field, qualifier, source, value: Option<FieldValue>, fetched_at }`, `GameIdKind` (a new enum, distinct from the art query's `sources::ExtIdKind`: `Screenscraper`, `Steamgriddb`, `Igdb`, `Wikidata`, `Steam`, `Retroachievements`, `Store`) with `validate(&str) -> Option<String>`. |
| `metadata::resolve` | `PRIORITY: fn(FieldId) -> &'static [SourceId]`; `resolve(rows: &[FieldRow], prefs: &ResolvePrefs) -> Vec<ResolvedField>` where `ResolvedField { field, qualifier, value: Option<FieldValue>, origin: Option<SourceId>, edited: bool, alternatives: Vec<(SourceId, FieldValue)> }`; `ResolvePrefs { ui_lang: String, regions: Vec<String> }`. |
| `metadata::store` (on `LibraryDb`) | `game_fields(game_id) -> Vec<FieldRow>`; `replace_source_fields(game_id, source, rows: &[FieldRow], now)` (deletes that source's rows for the game, inserts the new ones; refuses `SourceId::User` and `SourceId::Igdb`); `set_user_field(game_id, field, qualifier, Option<FieldValue>, now)`; `revert_user_field(game_id, field, qualifier) -> bool`; `ext_ids(game_id) -> Vec<ExtIdRow>`; `replace_source_ext_ids(game_id, source, &[(GameIdKind, String)], now)`; `set_user_ext_id(game_id, kind, Option<String>, now)`; `revert_user_ext_id(game_id, kind) -> bool`; `sheet_state` / `set_sheet_state`; `game_by_location_path(root_id, rel_path) -> Option<GameRow>`. All writes take the daily backup first (`backup_daily`). |
| `metadata::gametdb` | `SHEET_DATS: &[(&str /* system id */, &str /* dat path */)]` = `gamecube`, `wii`, `wiiu`, `ps3`, `3ds`, `nds`, `switch`; `rows_from_dat_meta(&DatGameMeta, now) -> Vec<FieldRow>`. |
| `identify::dat` | `DatGame` gains `meta: DatGameMeta { developer, publisher, release: Option<PartialDate>, users: Option<u8>, ratings: Vec<(String, String)>, genre, language, region, description }` (all optional, bounded by `clean_text`); `parse_game` fills it from the keys of §3 instead of `_ => {}`. `DAT_PARSER_VERSION: u32 = 2`; `DatMeta { found, #[serde(default)] parser }`. |
| `cache` | `SCHEMA_VERSION = 4`: `CREATE TABLE dat_game_meta (dat TEXT NOT NULL, game TEXT NOT NULL, meta TEXT NOT NULL, PRIMARY KEY (dat, game))` written by `replace_dat_games` in the same transaction; `CREATE TABLE metadat_rows (dat TEXT NOT NULL, crc32 TEXT, serial TEXT, value TEXT NOT NULL)` with indexes `(dat, crc32)` and `(dat, serial)`. `Cache::dat_game_meta(dat, game) -> Option<DatGameMeta>`; `Cache::replace_metadat(dat, &[MetadatRow])`; `Cache::metadat_by_crc(dat, crc) / metadat_by_serial(dat, serial) -> Vec<String>`. The cache stays disposable: a v3 cache is migrated forward (new tables), a broken one rebuilt as today. |
| `metadata::libretro_meta` | `METADAT_FIELDS: [&str; 8]`; `parse_metadat(text) -> Result<Vec<MetadatRow>, DatError>` (`comment` + the field key + `rom ( crc | serial )`); `MetadatStore::new(http, cache, base)` with `ensure(path)` and `lookup(system, crc32: Option<&str>, serials: &[String]) -> Vec<FieldRow>` — same TTL, 404 memory and per-process failure memo as `DatStore` (B7). |
| `metadata::titledb` | `rows_from_catalog(&CatalogTitle, now) -> Vec<FieldRow>` (title, publisher, release date with qualifier from `region`). |
| `sources::screenscraper` | `SsSheet { game_id: String, names: Vec<(String,String)>, synopsis: Vec<(String /* langue */, String)>, publisher, developer, players: Option<(u8,u8)>, note: Option<u8>, dates: Vec<(String /* region */, String)>, genres: Vec<(String /* langue */, String)>, series: Option<(String, Option<String>)>, classifications: Vec<(String, String)>, regions: Vec<String>, languages: Vec<String> }`; `ScreenScraperSource::sheet(&self, sid, file_name, hash: Option<&HashOutcome>, gameid: Option<&str>) -> Result<Option<SsSheet>, SourceError>` (cache ns `ss-sheet`, TTL = the games' TTL); `parse_sheet(&Value) -> Option<SsSheet>` lenient; `SsSheet::rows(&self, now) -> (Vec<FieldRow>, Vec<(GameIdKind, String)>)`. |
| `metadata::igdb` | `IgdbConfig { base, token_url }`, `IgdbSource::new(http, cache, client_id: Secret, client_secret: Secret)`; `token()` (in-memory, refreshed 60 s before `expires_in`); `find(system: &System, title: &str, ext: &[(GameIdKind,String)]) -> Result<Option<IgdbGame>, SourceError>` (by known `igdb` id, else by Steam id through `external_games`, else `search "<title>"` filtered to the system's IGDB platform ids from `IGDB_PLATFORMS: &[(&str, &[u32])]`, exact normalised title only); `IgdbGame::rows(now)` (values for display, never stored) and `ext_ids()`. 4/s limiter, 4 in flight, 24 h cache (B10). |
| `metadata::gather` | `GameKeys { system_id, canonical: Option<String>, crc32: Option<String>, size: u64, serials: Vec<String>, title_id: Option<String>, file_title: String, regions: Vec<Region> }`; `gather_offline(keys, cache, catalog: Option<&dyn TitleNames>) -> Gathered` (no network: only cached DAT rows and cached `metadat/`); `gather_online(keys, env: &GatherEnv) -> Gathered` (also `DatStore::ensure` of `SHEET_DATS`, `MetadatStore::ensure`, ScreenScraper, IGDB). `Gathered { by_source: Vec<(SourceId, Vec<FieldRow>)>, ext_ids: Vec<(SourceId, Vec<(GameIdKind, String)>)>, live: Vec<FieldRow> /* igdb */, notes: BTreeMap<SourceId, SourceNote> }`. |
| `library::art_store` | `ART_DIR = "art"`, `MAX_ART_STORE: u64 = 2 * 1024^3`; `keep(library_dir, bytes, ext) -> Result<String /* sha1 */, ArtStoreError>` (verifies the image with the existing `image` pipeline limits, writes `art/<aa>/<sha1>.<ext>` atomically, refuses past the cap); `path_of(library_dir, sha1, ext) -> Option<PathBuf>` (hex-only names); `LibraryDb::{choose_art, unchoose_art, chosen_art(game_id), art_rows(game_id), record_scan_art(game_id, &[(Media, bool)])}`. |
| `library::choices_sync` | `reconcile_choices(db, choices: &mut ArtChoices, root: &RootStatus, moved: &[(String,String,String)]) -> ReconcileReport` and `import_choices_once(db, choices, roots) -> usize` (B14). |
| `library::snapshot` | fourth match (§6.6); `SyncOutcome::Synced { …, moved }`. |

### 7.2 App (`src-tauri/src/library/sheet.rs`, new; `ipc.rs`; `library_db.rs`)

The app builds `GameKeys` from the session entry (system, file title and regions), the identity it can compute offline (`Identifier` with the cached DATs and the hash memo; no network unless refreshing), the cache's content key, and the header product code / title id that `game_details` already reads. The game id comes from `LibraryDb::game_by_location_path(location id, entry.rel_path)`.

| Command | Arguments | Returns | Errors |
|---|---|---|---|
| `game_sheet` | `generation`, `id`, `request` | `GameSheetView` (below); runs `gather_offline` first when `game_sheet_state.gathered_at` is null or older than the cached DATs it used | `unknown-entry`, `library-busy` |
| `refresh_game_sheet` | `generation`, `id`, `request` | `GameSheetView` after `gather_online` (network; honours the offline setting and the sources' on/off) | `location-offline`, `offline`, source errors folded into `notes` (never fatal) |
| `set_game_field` | `generation`, `id`, `field`, `qualifier`, `value` (JSON or null) | `GameSheetView` | `bad-field`, `location-offline`, `no-game-id` |
| `revert_game_field` | `generation`, `id`, `field`, `qualifier` | `GameSheetView` | `location-offline`, `no-game-id` |
| `set_game_ext_id` / `revert_game_ext_id` | `generation`, `id`, `kind`, `value` (string or null) | `GameSheetView` | `bad-ext-id`, `location-offline`, `no-game-id` |
| `open_ext_id` | `kind`, `value` | — | `bad-ext-id` |
| `read_kept_art` | `generation`, `id`, `media` | bytes (`tauri::ipc::Response`) of the library-kept image | `unknown-entry`, `not-found` |
| existing `set_entry_art`, `set_entry_art_from_file`, `set_entry_art_from_search`, `remove_entry_art`, `clear_entry_choice`, `set_sgdb_game` | unchanged arguments | unchanged | + `art-store-full`; side effect: library rows (B13, B14) when the entry has a game id |

```ts
interface GameSheetView {
  request: number;
  game_id: string | null;
  editable: boolean;
  readonly_reason?: 'offline' | 'not-in-library' | 'unknown-system';
  fields: SheetFieldView[];          // every field of §6.1, resolved; absent values have value: null
  ext_ids: ExtIdView[];              // every kind of §6.4
  serial?: string; title_id?: string;
  gathered_at?: number; refreshed_at?: number;
  notes: Partial<Record<SheetSource, SourceNote>>;  // 'ok' | 'not-found' | 'off' | 'offline' | 'error'
  kept_art: KeptArtView[];           // slot, source, author, size, chosen_at
}
interface SheetFieldView {
  field: FieldId; qualifier: string;
  value: FieldValueView | null;      // tagged: {kind:'text',text} | {kind:'list',items} | {kind:'date',date,approx?} | {kind:'players',min,max} | {kind:'score',score} | {kind:'series',name,number?}
  origin: SheetSource | null;        // 'gametdb' | 'libretro' | 'nointro' | 'titledb' | 'screenscraper' | 'igdb' | 'scan' | 'user'
  edited: boolean;
  alternatives: { source: SheetSource; value: FieldValueView }[];
  live?: true;                       // IGDB value, not stored
}
interface ExtIdView { kind: GameIdKind; value: string | null; origin: SheetSource | null; edited: boolean; link: boolean }
```

`LibraryView` entries are unchanged. For snapshot (offline) parts, `snapshot_part_view` marks a slot `kept` when the DB has a chosen kept image for the game, so offline games show their kept art (B17).

### 7.3 Settings and credentials

- `KNOWN_SOURCES` is **not** changed (it is the art-source order). New `SourcesSettings.metadata: MetadataSourcesSettings { igdb: bool /* false */, screenscraper_text: bool /* true: follows ScreenScraper's own switch */ }`, `#[serde(default)]`, so old `settings.json` files load unchanged; `SETTINGS_VERSION` stays 3.
- `CredentialKey` gains `IgdbClientId` (`igdb-client-id`) and `IgdbClientSecret` (`igdb-client-secret`); `ALL` becomes 5; `SourceKeys` gains `igdb: Option<(Secret, Secret)>`; env for tests `COVERLY_IGDB_CLIENT_ID`, `COVERLY_IGDB_CLIENT_SECRET` (never set in CI or here). «Probar clave» for IGDB requests a token only (no game query).

### 7.4 Choices reconcile (B14)

After each successful snapshot sync of root R (both `sync_from_scan` and `rescan_root`):

1. For each `(game, old, new)` in `moved`: `ArtChoices::rekey(R/old, R/new)` and the identity overrides' rekey (`Overrides` keeps the same path key), saved atomically once.
2. For each game of R with DB-chosen rows whose mirror entry is missing or differs: `pin` the DB choice under `R/<rel_path>` (the mirror follows the DB).
3. For each mirror entry under R whose path is a game of R with no DB choice for that slot: insert it in the DB (`source` from the choice, `store_sha1` from its kept bytes copied into the library store when present).
4. Nothing is deleted from the mirror for games that are missing (their pins stay until the game comes back or the user clears them).

`import_choices_once` runs 3 for every online root the first time the library opens with schema 2 (meta `choices_imported_at`).

### 7.5 CLI (`crates/coverly-cli/src/library.rs`)

```
coverly library game show (--game GAME_ID | --location LOCATION_ID --path REL_PATH) [--json]
coverly library game edit (… same selector …) --field FIELD [--qualifier Q] (--value TEXT | --json-value JSON | --clear | --revert)
coverly library game ids  (… same selector …) [--set KIND=VALUE]… [--revert KIND]…
coverly library game refresh (… same selector …) [--offline]
```

`show` prints the resolved fields with their origin (`developer: Nintendo EAD  [GameTDB]`), the ext ids and the kept art slots; `refresh` runs `gather_online` with the libretro sources (and ScreenScraper when the user's account and the build credentials are present; IGDB with its env/keychain keys), `--offline` runs `gather_offline` only. Edits on an offline location are refused (exit 2, `location-offline`). `--library-dir` as every `library` subcommand.

## 8. UI

### 8.1 Design plan (impeccable Operate mode + frontend-design)

Operate surface inside the incumbent system (`docs/08-brand/brand.md`, `design/tokens.json`); no new tokens.

- **Colour**: greyboard for surfaces; buckram only for primary actions, focus and the chosen image's ring; manila only for the offline note. The origin badge is **text in the muted step on a hairline outline**, never a coloured pill per source (colour would mean status). «Editado por ti» uses the default text step and a small pencil icon, so the person's own values read as theirs.
- **Type**: Atkinson Hyperlegible Next everywhere; Archivo only for the full sheet's game title over the hero; Atkinson Hyperlegible Mono for ids, dates and figures (tabular). No all-caps, no eyebrows, no middle-dot strings: each fact is a labelled row in a `dl`.
- **The memorable element**: the full sheet's hero, the background bleeding to the edges with the logo sitting on it, and nothing else on the image but the logo. Everything else is quiet rows.
- **Editing**: inline per row (no modal): a pencil button reveals the input in place; Enter or «Guardar» saves, Escape or «Cancelar» restores. Lists edit as comma-separated text with chips shown after saving. The revert action names its target: «Volver a GameTDB».
- **Motion**: none on load; the existing 150 ms transitions for row state; the hero image fades in once loaded unless reduced motion.
- Reviewed against generic defaults: no card grid of facts, no stat tiles, no gradient over the whole hero (only the existing scrim behind the logo), no tabs inside the panel section (tabs are block 9).

### 8.2 Panel section «Ficha» (right panel, 380 px)

```
┌───────────────────────────────────────────┐
│ [hero band + logo]  (PanelHero, unchanged) │
│ Metroid Prime                          ⌂ ✕ │
│ Nintendo GameCube · Región …   (RegionLine)│
│                                            │
│ Ficha                         Ver completa │
│ Desarrolladora  Retro Studios      GameTDB ✎│
│ Editora         Nintendo           GameTDB ✎│
│ Lanzamiento     17 nov 2002 (EE. UU.)  GameTDB ✎│
│ Géneros         Acción, Aventura   libretro ✎│
│ Jugadores       1                  GameTDB ✎│
│ Clasificación   ESRB T · PEGI 12   GameTDB  │   (each org its own row in the full sheet)
│ Serie           Metroid       Editado por ti ✎ ↺│
│ Descripción     Samus Aran lands on …       │
│                 (inglés)  Mostrar más       │
│                                            │
│ Actualizar desde las fuentes   hace 3 días  │
│ GameTDB ✓  libretro ✓  ScreenScraper apagado│
└───────────────────────────────────────────┘
```

(The middle dot between ratings above is the sketch's shorthand: the real UI lists each organisation as its own `dd` item.)

- Rows without a value are hidden in the panel (shown in the full sheet as «—» with «Añadir»).
- `✎` = «Editar {campo}», `↺` = «Volver a {fuente}» (only on edited rows; when no source has a value: «Quitar tu valor»).
- The origin badge has a tooltip: «De GameTDB, leído el 12 dic 2026» / «Editado por ti el …» / «De IGDB, en vivo: no se guarda».
- Offline game: every button disabled inside the existing `ReadOnlyWhen away` fieldset, note «Conecta {volumen} para editar la ficha».

### 8.3 Full sheet (overlay over the central area, 1440 × 900)

```
┌ sidebar ┬──────────────────────────────────────────────────────────────┬ panel ┐
│         │█████████████ background, full width, Contain or 16:9 ████████│       │
│         │█████████████                                       ✕ Cerrar ██│       │
│         │███  [LOGO]                                                 ███│       │
│         │████████████████████████████████████████████████████████████████│       │
│         │ ┌──────┐  Metroid Prime                  (Archivo, 32 px)     │       │
│         │ │cover │  Nintendo GameCube   GM8E01                          │       │
│         │ └──────┘  Actualizar desde las fuentes   Editar arte          │       │
│         │                                                               │       │
│         │ Descripción (inglés)                 │ Datos                  │       │
│         │ Samus Aran lands on Tallon IV …      │ Desarrolladora …  ✎    │       │
│         │                                       │ Editora …        ✎    │       │
│         │                                       │ Lanzamiento …    ✎    │       │
│         │                                       │ Otras fechas  ▸        │       │
│         │                                       │ Géneros …        ✎    │       │
│         │                                       │ Clasificaciones       │       │
│         │                                       │   ESRB  T   GameTDB   │       │
│         │                                       │   PEGI  12  GameTDB   │       │
│         │ Ids externos                          │                        │       │
│         │ ScreenScraper  1234  ↗ ✎   IGDB —  Añadir                     │       │
│         │ Arte                                                            │       │
│         │ Portada ✓  Ancha ✓  Cuadrada —  Fondo ✓  Logo ✓  Icono —  → galería │   │
└─────────┴──────────────────────────────────────────────────────────────┴───────┘
```

- At 900 × 700 the two columns stack; the hero keeps at most 40 % of the viewport height.
- No background: the hero band is not drawn; the title block moves up (no placeholder art).
- Focus moves to the sheet's heading on open; Escape and «Cerrar» close and return focus to the entry; the background is `aria-hidden`; the overlay is a `region` with `aria-labelledby` (not a modal dialog: the sidebar and panel stay usable).
- «Editar arte» opens the existing gallery (`ArtWorkspace`) on the slot.

### 8.4 Gallery additions

- The chosen tile of each slot carries «Elegida» (text + ring in buckram); a slot kept only in the library shows «Guardada en la biblioteca».
- Author line stays («por {autor}»); thumbnails stay from `thumb` URLs; no new network on open.

### 8.5 Ajustes › Fuentes

A new group «Fichas de juego» under the art sources:

- «GameTDB y libretro» — always on, offline, with the credit link (no switch: local data).
- «ScreenScraper» — follows its switch above; text: «Sinopsis, fechas y clasificaciones con tu cuenta».
- «IGDB» — switch off by default; «Client ID» and «Client Secret» fields (keychain, masked), «Probar clave», a line «Gratis para uso no comercial con tu cuenta de Twitch. Los datos de IGDB se muestran pero no se guardan.» and the credit link.

### 8.6 Copy (es / en), new keys

| Key | es | en |
|---|---|---|
| `sheet.title` | Ficha | Game sheet |
| `sheet.openFull` | Ver ficha completa | Open full sheet |
| `sheet.close` | Cerrar | Close |
| `sheet.field.title` | Título | Title |
| `sheet.field.sort-title` | Título para ordenar | Sort title |
| `sheet.field.description` | Descripción | Description |
| `sheet.field.developer` | Desarrolladora | Developer |
| `sheet.field.publisher` | Editora | Publisher |
| `sheet.field.release-date` | Lanzamiento | Release date |
| `sheet.field.genres` | Géneros | Genres |
| `sheet.field.players` | Jugadores | Players |
| `sheet.field.rating` | Nota | Score |
| `sheet.field.age-rating` | Clasificación por edad | Age rating |
| `sheet.field.series` | Serie | Series |
| `sheet.field.region` | Región | Region |
| `sheet.field.language` | Idiomas | Languages |
| `sheet.otherDates` | Otras fechas | Other dates |
| `sheet.descriptionLang` | ({lang}) | ({lang}) |
| `sheet.showMore` / `sheet.showLess` | Mostrar más / Mostrar menos | Show more / Show less |
| `sheet.edit` | Editar {field} | Edit {field} |
| `sheet.save` / `sheet.cancel` | Guardar / Cancelar | Save / Cancel |
| `sheet.add` | Añadir | Add |
| `sheet.revertTo` | Volver a {source} | Revert to {source} |
| `sheet.removeMine` | Quitar tu valor | Remove your value |
| `sheet.clearValue` | Dejar vacío | Leave empty |
| `sheet.origin.user` | Editado por ti | Edited by you |
| `sheet.origin.tip` | De {source}, leído el {date} | From {source}, read on {date} |
| `sheet.origin.userTip` | Editado por ti el {date} | Edited by you on {date} |
| `sheet.origin.liveTip` | De IGDB, en vivo: no se guarda | From IGDB, live: not saved |
| `sheet.approxDate` | aprox. | approx. |
| `sheet.refresh` | Actualizar desde las fuentes | Refresh from sources |
| `sheet.refreshing` | Actualizando la ficha… | Refreshing the sheet… |
| `sheet.refreshedAgo` | Actualizada {when} | Refreshed {when} |
| `sheet.neverRefreshed` | Solo datos locales | Local data only |
| `sheet.note.ok` / `not-found` / `off` / `offline` / `error` | {source}: listo / sin datos / apagado / sin conexión / falló | {source}: done / no data / off / offline / failed |
| `sheet.readonly.offline` | Conecta {volume} para editar la ficha | Connect {volume} to edit the sheet |
| `sheet.readonly.not-in-library` | Añade esta carpeta a la biblioteca para editar la ficha | Add this folder to the library to edit the sheet |
| `sheet.readonly.unknown-system` | Sistema sin identificar: la ficha no se puede guardar | Unknown system: the sheet cannot be saved |
| `sheet.extIds` | Ids externos | External ids |
| `sheet.extId.{kind}` | ScreenScraper / SteamGridDB / IGDB / Wikidata / Steam / RetroAchievements / Microsoft Store | same |
| `sheet.extId.open` | Abrir en {site} | Open on {site} |
| `sheet.extId.invalid` | Ese id no tiene el formato de {site} | That id is not in {site}'s format |
| `sheet.serial` / `sheet.titleId` | Serial / Title ID | Serial / Title ID |
| `sheet.art` | Arte | Art |
| `sheet.editArt` | Editar arte | Edit art |
| `gallery.chosen` | Elegida | Chosen |
| `gallery.keptInLibrary` | Guardada en la biblioteca | Kept in the library |
| `settings.sheetSources.title` | Fichas de juego | Game sheets |
| `settings.sheetSources.local` | GameTDB y libretro: datos que Coverly ya tiene en tu equipo | GameTDB and libretro: data Coverly already has on your computer |
| `settings.sheetSources.screenscraper` | Sinopsis, fechas y clasificaciones con tu cuenta | Synopses, dates and ratings with your account |
| `settings.sheetSources.igdb` | IGDB | IGDB |
| `settings.sheetSources.igdbNote` | Gratis para uso no comercial con tu cuenta de Twitch. Los datos de IGDB se muestran pero no se guardan. | Free for non-commercial use with your Twitch account. IGDB data is shown but not saved. |
| `settings.sheetSources.clientId` / `clientSecret` | Client ID / Client Secret | Client ID / Client Secret |
| `errors.bad-field` | Ese valor no vale para {field} | That value does not fit {field} |
| `errors.bad-ext-id` | Ese id no tiene un formato válido | That id is not in a valid format |
| `errors.no-game-id` | Este juego no está en la biblioteca | This game is not in the library |
| `errors.art-store-full` | El arte guardado en la biblioteca pasaría de 2 GB | The art kept in the library would pass 2 GB |

Field labels in errors use the field's own label key. Spanish sentence case; no exclamation marks.

### 8.7 Visual verification

Chrome DevTools MCP (Playwright fallback) on the mock backend, `pnpm dev --port 1488 --strictPort` (1488–1499, never 1431), stopped by port. Screenshots under `/private/tmp/claude-501/s/115731894289/scratchpad/library-b/`: panel section and full sheet, es and en, light and dark, 1440 × 900 and 900 × 700; plus the edit state, an edited row, an offline game and a game with no background. The mock gains `?mockSheet=full|empty|offline|igdb` and sheets for its sample games.

## 9. Error handling and edge cases

- **Unreadable or hostile DAT/`metadat/` text**: parse errors keep older rows (DatStore rules); values pass `clean_text`; a `releaseyear` outside 1970–2100 is dropped; `users` 0 or > 64 dropped.
- **Two DAT games share a serial** (revisions): the one whose name equals `canonical` wins; else the first by name, and the row notes nothing more (the sheet shows the value; the user can edit).
- **A ScreenScraper answer for another system or another CRC** is refused exactly like `identify_by_hash` (system and `rom_crcs` checks).
- **IGDB 401** drops the token and retries once; **429** pauses the refresh with `offline`-like note `error` and a retry later; never loops.
- **Concurrent writes** (app and CLI): every write is one transaction; `library-busy` after the 5 s timeout is shown as today.
- **A game that goes missing**: its rows stay (never deleted, D12); if it comes back with the same id (B3), the sheet is intact; if not, the old sheet stays attached to the missing row (Q-B7).
- **Games of an unknown system** are not in the snapshot: read-only sheet (B18).
- **The same game in two locations** is two games (two ids) in tanda B; linking them is §3.2/C (Q-B8).
- **Art store full**: the gallery pick fails with `art-store-full`; nothing else changes.
- **Sort title**: never derived automatically in tanda B (no article stripping): equals the title unless edited (Q-B9).
- **Strings**: never sliced at byte offsets; `get`/`strip_prefix`/`char_indices` only; dates parsed with `split('-')`.

## 10. Safety

- The library DB migrates only after the backup; no row of v1 is rewritten by the migration.
- No file of a location is written by any sheet action. Art writes to a layout keep the existing paths (fill, `set_entry_art`), unchanged.
- No key, token, Client Secret, password or ROM bytes are stored outside the keychain; IGDB's token is memory-only; logs never print URLs with credentials (`scrub` already does it for ScreenScraper; IGDB sends the token in a header, never in the URL).
- Key and licence files are never opened (sheet keys come from `game_details`, which already checks `is_key_material`).
- No links to ROM, BIOS, key or emulator sites; ext-id links go only to the six providers' game pages.

## 11. Migration

- Library DB v1 → v2 (§6.5) with the automatic backup. Tests: a v1 file with games migrates, keeps every row, and a second open is a no-op; a v2 file opened by a build that only knows v1 is refused (simulated with `SCHEMA_VERSION` check on a file whose `user_version` is 3).
- Cache v3 → v4 (new tables); cached DATs re-fetched once (B6).
- `art-choices.json` imported once (B14), kept.
- `settings.json` unchanged on disk until saved (serde defaults).

## 12. Testing strategy

- **Core** (`cargo test -p coverly-core --test <file>`): `library_schema_v2.rs` (migration), `metadata_resolve.rs` (priority, user wins, empty-by-choice, revert, language and region choice), `metadata_store.rs` (replace keeps user rows; IGDB never stored), `dat.rs` (+ `parse_game` meta from `tests/fixtures/dat/gametdb-wiiu-meta.dat`, a trimmed copy of the real file's first games; parser version refresh without ETag), `metadata_libretro.rs` (fixtures `tests/fixtures/metadat/genre-snes.dat`, `developer-snes.dat`, trimmed from the real files; 404 memory), `screenscraper_sheet.rs` (fixture `tests/fixtures/screenscraper/jeu_infos_sheet.json`, **synthetic**, shaped after the API docs' field list and ES-DE's reader: `synopsis[{langue,text}]`, `editeur{text}`, `developpeur{text}`, `joueurs{text}`, `note{text}`, `dates[{region,text}]`, `genres[{noms[{langue,text}]}]`, `familles[…]`, `classifications[{type,text}]`; plus hostile variants), `metadata_igdb.rs` (fixtures `tests/fixtures/igdb/*.json`, synthetic per the API reference; token refresh, 401 once, 429), `library_snapshot.rs` (+ fourth match, ambiguity refuses), `library_art_store.rs`, `library_choices_sync.rs`, `metadata_gather.rs` (offline gather makes no request: `PanicHttp`).
- **App** (`cargo test -p coverly-roms --test game_sheet`): `game_sheet` on a library game, edit survives `refresh_location`, rename keeps the sheet, offline refusal, folder mode read-only; contract samples pinned in `src/ipc/contract.sample.json`.
- **Web** (`pnpm vitest run`): `SheetSection.test.tsx`, `SheetField.test.tsx` (edit, Escape restores, revert names source, list editing), `GameSheet.test.tsx` (focus, Escape, hero absent), `SourcesSection.test.tsx` (IGDB off by default, secret masked), copy parity.
- **Live** (optional, never in CI): SteamGridDB with the `.env` key loaded as `COVERLY_SGDB_KEY` for the gallery's author/«Elegida» flow (`#[ignore]` test reused from art slots). No live ScreenScraper, IGDB or MobyGames tests: no credentials exist.
- **Real data**: `coverly library game show/refresh --offline` on a `cp -RXp` copy of a few `/Volumes/TinyExt` GameCube/Wii folders under `target/`, read-only on the original; `find target/<dir> -name '._*' | wc -l` = 0.
- **Gate**: `make check` (full), plus `pnpm check-all && pnpm build`.

## 13. Risks

| # | Risk | Mitigation |
|---|---|---|
| RB1 | The fourth match glues two different games with the same size and mtime (copied sets). | Unique on both sides or no match; same system and root; test with two identical-size games. |
| RB2 | ScreenScraper JSON shape differs from the synthetic fixture. | Lenient parser, every field optional, live check listed for Miguel (Q-B3); nothing fatal. |
| RB3 | IGDB terms forbid storing beyond 24 h. | Nothing from IGDB except ids is stored (B10). |
| RB4 | Dual truth DB/JSON for choices drifts. | DB authoritative; reconcile after every sync; tests for each direction. |
| RB5 | Re-downloading GameTDB DATs (B6) costs ~1–3 MB per system once. | Once per DAT, only when the system's sheets or identification ask. |
| RB6 | The panel grows long. | Empty rows hidden in the panel; description folded; full sheet for the rest; block 9 later. |
| RB7 | Migration bug loses user data. | Backup before; v1 rows untouched; migration test on a populated v1 file. |
| RB8 | Another track changes `library/` or `DetailDrawer` in parallel. | Merge `origin/main` before shipping (rule); keep changes additive. |

## 14. Non-goals (tanda B)

Collections, tags, favourites, player state (C); RetroAchievements data, integrity, export/import of the DB (D); storage screen (3.2); 3.1 tanda 2 (new slots, new art providers, Wikidata bridge); exporting metadata to frontends (6); variants/clone grouping; widening the titledb reducer (B8); MobyGames (B11); a library-wide «rellenar fichas» job (Q-B2); block 9 layouts other than F's sheet.

## 15. Tasks (granular conventional commits, push after each)

See the plan: [`docs/superpowers/plans/2026-12-19-library-b.md`](../plans/2026-12-19-library-b.md).

## 16. Questions for Miguel (implemented with the safe default)

| # | Question | Default implemented |
|---|---|---|
| Q-B1 | Copy every image already in a location's layout into the library store so offline games show all their art? | No: only chosen images are kept (B13); disk use stays flat. |
| Q-B2 | A library-wide «Rellenar fichas» job (all games, all sources)? | Not in B: per game, offline by itself, online on request (B4). |
| Q-B3 | Check the ScreenScraper sheet against a live answer with your account (no credentials here). | Lenient parser on a synthetic fixture. |
| Q-B4 | MobyGames: get a free non-profit key and confirm its terms (caching, desktop distribution)? | Not integrated (B11), documented in `docs/09-legal/igdb-mobygames.md`. |
| Q-B5 | Allow editing the sheet of a game whose drive is disconnected (it only writes the DB)? | No: A.2 read-only rule (B17). |
| Q-B6 | Make the per-field source order a setting? | Fixed order in code (§6.3). |
| Q-B7 | When a game comes back with a new id, offer «Recuperar la ficha de …» from the missing row? | Not in B; the old sheet stays on the missing row. |
| Q-B8 | Same game in two locations: one sheet or two? | Two (two ids) until §3.2/C link them. |
| Q-B9 | Derive the sort title (move «The», «El», «La»… to the end)? | No: sort title = title unless edited. |
| Q-B10 | IGDB: values live-only (24 h cache) because the Twitch agreement limits storage; ask IGDB whether storing is allowed for a desktop library? | Live-only. |

## 17. Self-review and adversarial pass against the code (2026-12-19)

Every name below was opened at `686763e5`:

- **Exists and is used as described:** `LibraryDb::{open, open_existing, prepare, migrate, backup_now, backup_daily, conn}`, `schema::SCHEMA_V1`, `SCHEMA_VERSION = 1`, tables `games`, `files`, `art_assets (slot, file_id, store_sha1, source, chosen, added_at)`; `snapshot::{sync, sync_checked, scan_root, roms_dir, ScannedRoot::from_scan, ScannedGame, SyncOutcome}`; app `library_db.rs::{rescan_root, sync_from_scan, snapshot_part_view}`; `identify::dat::{parse_game (l. 214, `_ => {}` l. 238), DatGame, DatStore::{ensure, refresh, download}, DatMeta, serial_keys, normalise_serial, encode_path}`; `Cache::{replace_dat_games, dat_by_serial, content_row}`, cache `SCHEMA_VERSION = 3`; `sources::{clean_text, Candidate, ExtId, ExtIdKind}`; `ScreenScraperSource::{game_by_hash, lookup, identify_by_hash}`, `SsGame`; `catalog::{TitleNames::title, CatalogTitle}`; `identify::{Identity { canonical, hash, … }, Identifier}`; app `library/{identify.rs::identify_entry, details.rs::game_details, open.rs::{OpenLibrary, Part, Slot, LocationRef}, view.rs::{EntryView, ArtMarks::set_kept}}`; `art::choices::{ArtChoices::{rekey, pin, unpin, set_sgdb_game}, SgdbGameRef, ArtChoice, keep_bytes_capped}`; `profiles::Media` (8 variants); `settings::model::{KNOWN_SOURCES, SourcesSettings, SgdbSettings, BackgroundFit}`; `credentials::{CredentialKey, SourceKeys}`; CLI `LibraryCommand`; web `DetailDrawer`, `PanelHero`, `ArtWorkspace`, `ArtGallery`, `SgdbGamePicker`, `usePanelSection`, `useArtUrl`, `viewStore.PanelSection`, `SourcesSection`, `src/ipc/errors.ts ERROR_CODES`, `locales/{en,es}/ui.json`.
- **Corrections made while checking:** (1) the snapshot's `content_key`/`title_id` are never filled by the app, so a rename does change the id today → B3 added; (2) the GameTDB DATs carry far more than the audit listed (genre, description, PEGI/CERO, language) → §6.3 uses them; (3) DATs cached with an ETag would answer 304 and keep rows without metadata → B6; (4) `metadat/` files use `comment`, not `name`, so `parse_clrmamepro` would yield nameless games → separate `parse_metadat`; (5) `KNOWN_SOURCES` is the art order and is validated by settings rules, so IGDB goes in a separate `metadata` settings group rather than into it; (6) the existing ScreenScraper fixture `jeu_infos_golden_sun.json` has no text fields → a new synthetic fixture is needed and flagged (RB2).
- **New names this spec introduces** (and the plan defines): `metadata::{fields, source, resolve, store, gametdb, libretro_meta, titledb, gather, igdb}`, `GameIdKind`, `FieldRow`, `ResolvedField`, `GameKeys`, `Gathered`, `DatGameMeta`, `DAT_PARSER_VERSION`, `MetadatStore`, `SsSheet`, `IgdbSource`, `library::{art_store, choices_sync}`, schema `SCHEMA_V2`, commands of §7.2, `GameSheetView`.
- **Open checks during implementation:** the exact JSON of ScreenScraper texts (RB2); IGDB's 2025 age-rating fields (`organization`, `rating_category`) parsed leniently; `SyncOutcome` is `Copy` today — adding `moved: Vec<…>` drops `Copy`; callers that copy it must be adjusted (checked by the compiler).
