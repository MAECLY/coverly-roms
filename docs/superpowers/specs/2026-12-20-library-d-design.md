# Coverly ROMs — RetroAchievements, integrity against the DAT, and library export/import (Design Spec, block 3, tanda D)

- **Date:** 2026-12-20 (written 2026-12-19)
- **Branch:** `feat/library-d` (worktree `../coverly-roms-library-d`), from `origin/main` at `2c060d01` (tanda C merged, PR #79).
- **Scope:** `TODO.md` §3 «RetroAchievements» (all six tasks); §3 «Lo que las fuentes ya ofrecen» «Integridad: estado del volcado frente al DAT» (sets de arcade and GameTDB hashes only if cheap: they are not, §16); §3 «Qué suele tener una biblioteca» «Integridad … archivos que faltan o cambiaron desde el último escaneo»; §3 «Tareas» «Exportar / importar la biblioteca y su base de datos»; §3 «Colecciones inteligentes» «con logros»; §7 credit rows RetroAchievements and rcheevos. **Not** §3.2, not §3.1 tanda 2, not item 10, not «Agrupar versiones y regiones», not sync (block 4: the RA keeper rule is built for duplicates only, §15).
- **Reads:** `2026-12-18-library-a-design.md` (D1 DB location, D2 never rebuild user data, D3 backups, D12 stable ids, D21 WAL), `2026-12-19-library-a2-design.md` (D36 offline writes refused, D37 «Actualizar ruta», locate sample 80 %), `2026-12-19-library-b-design.md` (B4 offline-first sheet, B10 opt-in providers, B13–B15 art store, B17 offline read-only), `2026-12-19-library-3-3-design.md` (K4 shared rule fixture, K21 previews), `2026-12-20-library-c-design.md` (C14 rule fields, C15 facts, §6.5 strict parsing), `docs/09-legal/retroachievements.md` (this tanda's legal check), `docs/02-research/source-capabilities.md`, `docs/02-research/library-locations.md`, `docs/02-research/multi-computer-library.md`.

## 1. Purpose

The library knows each game, its sheet, its art, tags and player state. Three things a library «considered as such» still lacks (TODO §3): **achievements** (does this copy have RetroAchievements, how far am I, is it the version RA supports), **integrity** (is this dump the one the catalogue lists, did a file vanish or change since the scan), and a **portable backup** of the whole library (move it to another computer or keep it safe, without ROMs, keys or passwords). Tanda D adds the three, offline-first and opt-in where a network is involved.

## 2. The owner's asks (verbatim)

From `TODO.md` §3 «RetroAchievements»:

> - [ ] Ajuste «Cuenta de RetroAchievements»: usuario y clave de la API web en el llavero del sistema, como las credenciales de SteamGridDB y ScreenScraper (nunca en el disco ni en los registros). «Probar clave» igual que en Fuentes.
> - [ ] Calcular el hash de RetroAchievements de cada juego al escanear (guardado en la caché, como las claves de contenido) y averiguar su id de juego en RA.
> - [ ] En la ficha de cada juego: si tiene logros, cuántos, cuántos has conseguido (normal y hardcore), puntos y el último desbloqueo, con los iconos de los logros.
> - [ ] En la biblioteca: insignia «tiene logros» / «sin logros» / «versión no compatible» (cuando el hash no coincide con ninguna versión soportada, avisar y proponer la versión buena), filtro por logros y colección inteligente «con logros pendientes».
> - [ ] Al elegir qué copia se conserva en duplicados y al sincronizar (bloque 4), preferir la versión compatible con RetroAchievements como regla opcional.
> - [ ] Respetar los límites de uso de la API: caché local, sin peticiones masivas, y todo opcional y desactivado sin clave.

Plus «Comprobar antes su licencia en el repositorio oficial (creemos que es MIT, no está confirmado)» and «desde 2025 el nombre de usuario puede cambiar; guardar su ULID, no el nombre».

From §3 «Lo que las fuentes ya ofrecen»: «Integridad: estado del volcado frente al DAT; sets de arcade (split, non-merged, miembros); hashes de Wii, Wii U y 3DS desde GameTDB; regiones, idiomas y serial de ScreenScraper para contrastar con lo que se lee del archivo.» From «Qué suele tener una biblioteca»: «Integridad. Verificación contra DAT (bien / mala / desconocida), duplicados (ya existe), huecos de arte (ya existe), archivos que faltan o cambiaron desde el último escaneo.» «Copia de seguridad y exportación. Exportar / importar la base de datos.»

Fixed decisions kept: one library with locations (2026-12-18); offline games read-only (A.2); «Añadidos recientemente» and the Vitrina default unchanged (3.3); IGDB/MobyGames choices (B); no new crate unless unavoidable (C21).

## 3. What the code has today (verified at `2c060d01`)

| Area | Where | Today |
|---|---|---|
| Library DB | `library/schema.rs` `SCHEMA_VERSION = 4`, `step(0..=3)`; `library/mod.rs` `LibraryDb::{open, open_existing, prepare, migrate, backup_now, backup_at, backup_daily, backups, restore, dir, conn}`, `LIBRARY_FILE = "library.sqlite3"`, `BACKUPS_DIR`, `KEEP_BACKUPS = 7`, `LibraryDbError` | Migrates after a `VACUUM INTO` backup; `restore` renames the current file aside (`.replaced-<secs>`), copies a backup in, reopens. |
| Files snapshot | `library/snapshot.rs` `ScannedFile { rel_path, role, size, mtime_ns, crc32, version }`, `sync`, `sync_checked`; table `files (… size, mtime_ns, crc32, last_seen_at, missing_since)` | The scan never hashes (`crc32: None`). The upsert keeps an old `crc32` with `COALESCE` **even when size or mtime changed** (a stale CRC; fixed by T14). No «changed» mark. `missing_since` marks a vanished file. |
| Art store | `library/art_store.rs` `ART_DIR = "art"`, `path_of(library_dir, sha1, ext)` (validates 40-hex + kept ext), `keep`, `MAX_ART_STORE = 2 GiB`; `art_assets.store_sha1` | Content-addressed beside the DB. |
| Locations | `library/roots.rs` `LibraryDb::{roots, resolve_rows, require_online, sample_counts, check_location_path, update_location_path, find_matching_location}`, `LOCATE_SAMPLE = 200`, `LOCATE_PERCENT = 80`; `volumes::{VolumeResolver, OsVolumeResolver, volume_identity, volume_uuid}` | Roots are `(volume_id, volume_weak, rel_path, last_path, volume_label)`. |
| Hashing | `identify/hash.rs` `hash_rom`, `hash_rom_mode`, `HashOutcome {Content(RomHashes{full, headerless, payload_sha1}), ZipEntry, TooLarge, NameOnly}`, `HeaderRule`, `n64_to_z64`, `DEFAULT_HASH_MAX_BYTES = 64 MiB`, `NAME_ONLY_EXTS` (cue, chd, …) | CRC32 + MD5 + SHA1 in one pass; quick mode reads a zip's central directory only. |
| Identification | `identify/mod.rs` `Identifier::identify → Identity { canonical, method: IdMethod {Hash, ArcadeDat, Name, Unknown, Manual}, hash }`; `identify/dat.rs` `DatStore::{ensure, lookup}`, `dat_sources(system)`; `cache` `dat_by_crc`, `dat_by_rom_stem`, `dat_rows_of_game`, `quick_id`/`put_quick_id` | DAT hit = content hash; arcade = short name. |
| Name flags | `identify/names.rs` `parse_tags → NameTags { flags: DumpFlags { verified, bad, overdump, alternate }, … }` | `[b]`, `[o]`, `[!]`, `[a]`. |
| Cache | `cache/mod.rs` `SCHEMA_VERSION = 4`; `content_keys` (volume UUID + path + size + mtime → keys), `kv (ns, key, value, etag, fetched_at)` with `get_json`/`put_json`/`purge_kv` | Disposable (ADR 0009). |
| Discs | `disc::{FileSource, WindowSource, SectorSource, read_pvd, find_root_file, read_extent, parse_sheet, primary_track, iso9660::parse_system_cnf}`, `MAX_ROOT_RECORDS = 64` | Root directory only, bounded. |
| Credentials | `credentials/mod.rs` `CredentialKey { SteamgriddbApiKey, ScreenscraperUser, ScreenscraperPassword, IgdbClientId, IgdbClientSecret }` (`ALL`, `account()` names fixed by test), `store_secret`, `Secret` (redacted `Debug`), `MAX_SECRET_CHARS = 512` | Keychain via `credentials/keychain.rs`. |
| Integrations | `integrations/integrations.json` entry `retroachievements` (`kind: account`, `group: achievements`, `status: planned`, `needs: [user, api-key]`); `integrations.rs` `TestKind {Steamgriddb, Screenscraper, Igdb}`, `Integration::enabled`; app `src-tauri/src/integrations.rs` `test_integration`; CLI `crates/coverly-cli/src/integrations.rs` (`KeyPlan`, `list|test|set|forget`) | Planned card only. |
| Network | `net/mod.rs` `HttpRequest { url, bearer, headers, post, … }`, `NetError::Status { status, url }`, `PoliteHttp`, `Limiter`; `net/hosts.rs` `ENDPOINTS` (prefix, credit, credentials) | Secrets go in headers or POST bodies; **a secret in the URL would leak into `NetError::Status.url`** (ScreenScraper builds them into the URL today; RA must not, T3). |
| Ext ids | `metadata/source.rs` `GameIdKind::Retroachievements`; `metadata/store.rs` `set_user_ext_id`, `ext_ids` | The RA id kind exists (B). |
| Rules/facts | `collections/rule.rs` `RuleField` (15, C), `Subject`, `RULE_VERSION = 1`; `collections/facts.rs` `GameFacts { …, tags, variants, play }`; web `src/ipc/collectionTypes.ts` `RULE_FIELDS`, `src/lib/collectionRule.ts`; fixture `tests/fixtures/collections/rule-cases.json` | Additive fields keep `v: 1` (C14). |
| Filters | `src/lib/filters.ts` `Filters { …, tags, variants, hideVariants, statuses }`; `FilterPanel.tsx` | — |
| Keeper | `dedupe/keeper.rs` `Candidate`, `choose`, `KeepReason`, `DumpQuality`; `settings/model.rs` `KeepRule` (10, `ALL`), `RuleToggle`, `DedupeSettings::normalise` (**appends missing rules `on: true`**) | A new optional rule must be appended **off** (T12). |
| CLI | `crates/coverly-cli/src/library.rs` `LibraryCommand { Create, List, Status, Location, AddRoot, Scan, Import(Box<ImportArgs>), Game, Collection, Tag, Play }` | **`library import` already exists** (games from a folder; positional `source`). |
| App | `src-tauri/src/library_db.rs` (`open_library_db`, `restore_library_backup`, `library_backups`), `library/sheet.rs` (`game_keys`), `library/collections.rs` (`library_game_facts`), `dedupe/mod.rs` (`begin`/`cancel`/`finish` + progress events), `ipc.rs` `save_path` (`blocking_save_file`) | — |
| Web | `components/settings/{IntegrationsSection, IntegrationCard, SecretField, LibrarySection}.tsx`, `components/library/sheet/{GameSheet, SheetSection, ExtIdsBlock}.tsx`, `components/library/{FilterPanel, VariantChips}.tsx`, `views/CoverTile.tsx`, `collections/RuleEditor.tsx`, `start/{LibraryBlock, CreateLibraryForm}.tsx`, `stores/myLibraryStore.ts`, `ipc/backend.ts` (`pickFile`, `pickFolder`) | — |

## 4. External facts (read for this spec)

- **Licences and terms**: `docs/09-legal/retroachievements.md`. rcheevos is **MIT** (commit `5af87f64`); the API is open to each user's own web API key with rate limiting and an explicit ask to cache; the site terms allow reuse of achievement titles, descriptions and metadata, and forbid reusing **trigger logic**. **No blocker.**
- **RA hash** (`rc_hash_generate`, `src/hash/rc_hash.c` `rc_hash_get_algorithm`): MD5, lowercase hex, of at most `MAX_BUFFER_SIZE` = 64 MiB. Per console:
  - full file: GB, GBC, GBA, Master System, Game Gear, SG-1000, Mega Drive, 32X, Neo Geo Pocket (+Color), WonderSwan (+Color), Virtual Boy, Pokémon Mini, Atari 2600/5200/Jaguar, ColecoVision, Intellivision, Vectrex, Odyssey², Channel F, MSX, Supervision, Mega Duck, Arcadia, WASM-4, TIC-80, Uzebox and the rest of `default`;
  - NES / FDS: skip a 16-byte `NES\x1a` or `FDS\x1a` header (when the buffer is longer than 16);
  - SNES: skip 512 bytes when `size − (size / 0x2000) × 0x2000 == 512`;
  - PC Engine / SuperGrafX: skip 512 bytes when `size & 512`;
  - Lynx: skip 64 bytes when it starts with `LYNX\0` (5 bytes compared) and is longer than 64;
  - Atari 7800: skip 128 bytes when bytes 1..10 are `ATARI7800` and it is longer than 128;
  - N64: by the first byte: `0x80` as is, `0x37` swap 16-bit pairs, `0x40` reverse 32-bit words, `0xE8`/`0x22` (64DD) as is, anything else → not an N64 ROM (no hash);
  - NDS / DSi: header 0x160 bytes + ARM9 code + ARM7 code + 0xA00 bytes of icon/title (zero-padded), skipping a 512-byte SuperCard header; refused when ARM9 + ARM7 > 16 MiB;
  - Arcade (MAME, FBNeo, CPS, Neo Geo, Naomi, Atomiswave…): MD5 of the **file name without extension**; when the parent folder is one of the FBNeo subsystem folders (`nes`, `fds`, `sms`, `msx`, `ngp`, `pce`, `chf`, `sgx`, `tg16`, `msx1`, `neocd`, `coleco`, `sg1000`, `genesis`, `gamegear`, `megadriv`, `pcengine`, `channelf`, `spectrum`, `megadrive`, `supergrafx`, `zxspectrum`, `mastersystem`, `colecovision`), MD5 of `<folder lowercased>_<name>`; `.neo` files are content-hashed (not supported in tanda D, «unsupported»);
  - PlayStation: on track 1 (ISO 9660), read `SYSTEM.CNF`, take `BOOT = cdrom:\NAME;1` (prefix and leading `\` stripped, stop at whitespace or `;`), or else `PSX.EXE`; MD5 of the exe name bytes followed by the file's bytes, whose size is the PS-X EXE header's 32-bit LE at offset 28 + 2048 when the file starts with `PS-X EXE`, else the directory record's size; capped at 64 MiB;
  - PlayStation 2: the same with `BOOT2 = cdrom0:\…` (ELF expected; size from the directory record);
  - Sega CD / Saturn: MD5 of the first 512 bytes of sector 0 of track 1.
  - Other disc systems (PCE CD, PC-FX, 3DO, Dreamcast, GameCube, Wii, PSP, Jaguar CD, Neo Geo CD, FM Towns, 3DS, PS3) are **not ported in tanda D** (state «unsupported», §16).
  - A **zip** given to rcheevos as a file hashes the file name (arcade). Emulators such as RetroArch decompress a cartridge zip and hash the **buffer** with the console's algorithm: Coverly does the same for a single-entry zip within 64 MiB (`archive` capped decoders); 7z and multi-entry zips are «unsupported» in tanda D.
- **RA API** (all `GET https://retroachievements.org/API/API_*.php`, key in `y`):
  - `API_GetUserProfile.php?u=<name or ULID>` → `{ User, ULID, … }`;
  - `API_GetGameList.php?i=<console>&h=1` → `[{ ID, Title, ConsoleID, NumAchievements, Points, ImageIcon, Hashes: [md5…] }]` («aggressively cache»);
  - `API_GetGameHashes.php?i=<game>` → `{ Results: [{ MD5, Name, Labels, PatchUrl }] }`;
  - `API_GetUserProgress.php?u=<ULID>&i=<id,id,…>` → `{ "<id>": { NumPossibleAchievements, PossibleScore, NumAchieved, ScoreAchieved, NumAchievedHardcore, ScoreAchievedHardcore } }`;
  - `API_GetGameInfoAndUserProgress.php?u=<ULID>&g=<game>` → game fields + `Achievements: { "<id>": { Title, Description, Points, BadgeName, DisplayOrder, DateEarned?, DateEarnedHardcore?, MemAddr, … } }`, `NumAwardedToUser`, `NumAwardedToUserHardcore`.
  - Badges: `https://media.retroachievements.org/Badge/<BadgeName>.png` (the URL form RetroAchievements' own news repository uses) **[NV: no API page states it; checked against a recorded answer during Task R7]**; game icons: `https://media.retroachievements.org` + `ImageIcon`.
  - Console ids (`include/rc_consoles.h`): Mega Drive 1, N64 2, SNES 3, GB 4, GBA 5, GBC 6, NES 7, PC Engine 8, Sega CD 9, 32X 10, Master System 11, PlayStation 12, Lynx 13, NGP 14, Game Gear 15, Jaguar 17, NDS 18, PS2 21, Odyssey² 23, Pokémon Mini 24, 2600 25, Arcade 27, Virtual Boy 28, MSX 29, SG-1000 33, Saturn 39, ColecoVision 44, Intellivision 45, Vectrex 46, 5200 50, 7800 51, WonderSwan 53, SCV 55, Channel F 57, Supervision 63, TIC-80 65, Mega Duck 69, Arduboy 71, WASM-4 72, Arcadia 73, Uzebox 80, FDS 81 (and the disc ones not ported).

## 5. Decisions

Numbered **T1…** (A used D1–D58, B B1–B20, 3.3 K1–K23, C C1–C22).

### RetroAchievements

| # | Decision | Why |
|---|---|---|
| T1 | **Port the hash to Rust** (`identify/rahash.rs`), no C, no new crate; MIT notice in the module header, `LICENSES/MIT-rcheevos.txt`, `THIRD-PARTY-NOTICES.md`, credits row `rcheevos`. Cartridge systems and arcade first, then PlayStation, PlayStation 2, Sega CD and Saturn. Everything else is `RaHash::Unsupported` (named in the sheet as «Coverly aún no calcula el hash de este sistema»). | Licence checked (§4); TODO «portar a Rust el hash de los sistemas que soportamos». |
| T2 | **When the RA hash is computed**: (a) after a library scan **only when an RA account is saved and «Activar logros» is on** (the TODO's «al escanear»; «todo desactivado sin clave»), as a background low-priority pass over the scanned games whose primary file is ≤ 64 MiB and not a disc sheet, memoised; (b) in «Comprobar la biblioteca» (T13), which reads files anyway, for every game including discs; (c) on «Comprobar logros» in a game's sheet. Memo: cache v5 table `ra_hashes`, keyed like `content_keys` (volume UUID + path + size + mtime) plus `RA_HASH_VERSION`; a changed file is hashed again. Without an account nothing is hashed for RA. | TODO asks «al escanear»; reading every byte of every ROM at every scan costs too much, the memo makes the second scan free. |
| T3 | **Account**: Integraciones card «RetroAchievements» (status `working`): fields «Usuario» and «Clave de la API web» (`SecretField`). «Guardar y probar» calls `API_GetUserProfile` with the typed name and the key; on success it stores **the ULID** (`CredentialKey::RetroachievementsUser`, keychain account `retroachievements-user`) and the key (`RetroachievementsApiKey`, `retroachievements-api-key`) and shows «Conectado como {name}» (the name is shown from that answer and kept in memory only); on failure nothing is stored. The username is never written anywhere. «Probar clave» calls `API_GetUserProfile?u=<ULID>`. «Olvidar credenciales» removes both and clears the stored **progress** (T7) but keeps hashes and game ids (not personal). The key travels in a new `HttpRequest::query_secret("y", Secret)` appended only when sending, so `req.url`, `NetError::Status.url`, `Debug` and logs never contain it (test). | TODO; ULID because names change; leak-proof URLs. |
| T4 | **API use** (`sources/retroachievements.rs`): host prefix `https://retroachievements.org/API/` (credentials) and `https://media.retroachievements.org/` (no credentials) in `net/hosts.rs`; one request at a time, ≥ 1 s apart (`Limiter::new(1, 1 s)`), retries as `PoliteHttp`; a 429 pauses the task with the existing rate-limit pause. Cache (kv namespaces): `ra-gamelist:<console>` 30 days (≤ 32 MiB answer), `ra-hashes:<game>` 30 days, `ra-progress:<ULID>:<ids hash>` 6 hours, `ra-game:<ULID>:<game>` 6 hours, badge images in the art file cache (`Cache::put_art_file`) 30 days. Game lists are asked **only for consoles the library has games in that hashed**; progress in batches of ≤ 100 ids. Nothing runs without an account and «Activar logros» on, and nothing runs on app start. Requests follow an action of the person: «Comprobar logros» / «Actualizar logros», «Comprobar la biblioteca» with «Logros» ticked, opening a sheet whose stored progress is older than 6 hours, or a scan they started (its post-scan pass asks only for console lists not cached yet and progress for newly resolved games). Trigger logic (`MemAddr`) is dropped while parsing and never stored. `PatchUrl` is dropped. | API guidelines (§4, legal T-2/T-3/T-5). |
| T5 | **Resolution**: `RaState` per game: `has-achievements` (hash in a game with `NumAchievements > 0`), `no-achievements` (hash known to RA with 0 achievements, or the console list has no matching title), `unsupported-version` (hash not in RA, but a title with achievements in that console matches the game's title key — `names::compare_key` of the sheet's resolved title vs RA `Title`, unique), `not-hashed` (no account yet, or file not read), `unsupported` (system or format Coverly does not hash), `unknown-system` (the system has no RA console). A person's own RA id (`set_user_ext_id(…, Retroachievements, …)`) wins over the hash: state `has-achievements` with source «puesto por ti». | TODO badge set; user correction wins (B2). |
| T6 | **«Versión no compatible»**: for an `unsupported-version` game, the sheet lists up to five compatible version **names** from `API_GetGameHashes` (`Results[].Name`, labels shown as plain words), with «Coverly no descarga juegos». No link, no `PatchUrl`, no search button. | TODO «proponer la versión buena»; rule: never a download link. |
| T7 | **Stored per game** (library v5 `game_achievements`): state, RA hash, RA game id, RA title, number of achievements, total points, earned softcore/hardcore, points earned softcore/hardcore, last unlock (title, badge name, Unix time), compatible names (JSON), `resolved_at`, `progress_at`. Progress columns are personal: cleared by «Olvidar credenciales», included in an export (they are the person's own data), never sent anywhere else. Dates from RA (`YYYY-MM-DD HH:MM:SS`, UTC per the API) parsed by a strict char-position parser (C §6.5 rule). | Offline badges and filters (B4). |
| T8 | **Sheet block «Logros»** (library mode, after «Jugador»): counts «12 de 40 logros (hardcore 8)», «150 de 400 puntos», last unlock with its badge and relative date, a strip of up to 12 badges (earned in colour, others dimmed by opacity only, never by colour hue), «Ver todos» opens a list (title, description, points, date) loaded from `ra-game`. Without account: one line «Conecta tu cuenta de RetroAchievements para ver tus logros» + «Configurar» (`IntegrationLink`). Offline: last stored values with «sin conexión». | TODO sheet ask. |
| T9 | **Library badge** on `CoverTile` and in Details: a small trophy glyph only for `has-achievements` (outline) and when everything is earned (filled); `unsupported-version` shows a small warning mark; `no-achievements` shows nothing on tiles (a tile is not a status board) but appears in the sheet, the filter and Details («Logros» column). | TODO badge, Tanda C restraint («tiles show only the completed check»). |
| T10 | **Filter** «Logros» facet (library mode): «Tiene logros», «Con logros pendientes» (has achievements and earned < total), «Todos conseguidos», «Sin logros», «Versión no compatible», «Sin comprobar». **Rule field** `achievements` (`in`: `has`, `pending`, `complete`, `none`, `unsupported-version`, `unchecked`), rule JSON stays `v: 1` (C14 rule); `filtersToRule` maps the facet. «con logros» from TODO §3 smart collections = `achievements in [has]`. | TODO «filtro por logros y colección inteligente «con logros pendientes»». |
| T11 | **Facts**: `GameFacts` gains `ra: Option<RaFacts { state, pending: bool, complete: bool }>` and `integrity: Option<IntegrityFacts { status, missing, changed }>`, skipped when absent (RC4 of C). | One map for filters/rules/sort. |
| T12 | **Keeper rule** `KeepRule::RaCompatible` («Preferir la versión compatible con RetroAchievements»), **off by default**, placed after `Verified`; `DedupeSettings::normalise` appends it **off** (the only rule appended off; test). It reads the memoised RA hash (cache `ra_hashes`) and the cached console list (`ra-gamelist`); it never hashes or requests during a duplicates plan (a candidate without a memo is «unknown» and the rule does not decide). `KeepReason::RaCompatible`. Sync (block 4) is not built here. | TODO optional rule; no network in dedupe. |

### Integrity

| # | Decision | Why |
|---|---|---|
| T13 | **«Comprobar la biblioteca»** (button in the library «⋯» menu, per selection «Comprobar integridad», and per game in the sheet) is a read-only background task with progress and cancel, over **online** locations only (offline games are skipped and counted). For each game it reads every file once (cap per file `integrity.max_bytes` = 4 GiB, a constant in tanda D), computing CRC32/MD5/SHA1 (`hash_stream` with the system's `HeaderRule`) and, in the same read for files ≤ 64 MiB, the RA hash (T2). It writes results to `game_integrity`, the CRCs to `files.crc32`, and the hash memo (`quick_ids`). It needs the system's DAT in the cache: it downloads missing DATs **once per system** only when the person allows network in that run («Descargar los catálogos que falten», default on, same `DatStore::ensure`); offline, those systems end as `unknown/no-dat`. | TODO «verificación contra DAT»; hashing is the expensive part, so it is explicit. |
| T14 | **Changed and missing since the last scan**: schema v5 adds `files.changed_at`. `sync` sets it (and **clears the stored `crc32`**, fixing today's stale `COALESCE`) when a file's size or mtime differ from the stored row; it is cleared when a check reads the file again. «Falta»: `files.missing_since` (already set by `sync`). Per game: `missing = count(files missing)`, `changed = count(files with changed_at)`; shown without any check run (they come from the scan). | TODO «archivos que faltan o cambiaron desde el último escaneo». |
| T15 | **Dump status** `good` / `bad` / `unknown` with a reason: `good/dat-match` (every ROM file's content hash — headerless when the rule strips a header — matches the DAT rows of **one** DAT game; disc sheets: every track file matches that game's rows; arcade: not checked), `bad/dat-mismatch` (the file name's stem, or the game's identified DAT name, names a DAT game whose rows do not match the hashes: «No coincide con «{dat game}»»), `bad/name-flag` (`[b]` or `[o]` and no DAT match), `bad/missing-file` (a sheet track or game file is missing), `unknown/dat-partial` (added with real data: every row of the DAT game matches, but the DAT does not list the other files; libretro's PlayStation DAT holds only track 1), `unknown/no-dat` (system has no DAT or it is not cached), `unknown/not-in-dat` (hash and name both unknown to the DAT: homebrew, hacks, translations), `unknown/too-large`, `unknown/name-only` (chd, rvz, cso, wbfs… the `NAME_ONLY_EXTS`), `unknown/arcade` (sets need member verification, later), `unknown/folder` (folder games), `unknown/unreadable`. A hack or translation with a `[T…]`/`(Hack)` tag is never `bad` by name (its stem does not name the retail game). | TODO bien / mala / desconocida; no false «bad» for modified games (C RC6). |
| T16 | A stored result is **stale** when a file's size or mtime differ from the stamp saved with it (`game_integrity.stamp`) or `changed_at` is newer than `checked_at`: shown «Sin comprobar desde el cambio» and filtered as unchecked. | Honest status after changes. |
| T17 | **Filter** «Integridad» facet: «Correcto», «Defectuoso», «Desconocido», «Sin comprobar», «Faltan archivos», «Cambiados». **Rule field** `integrity` (`in`: `good`, `bad`, `unknown`, `unchecked`, `missing`, `changed`). Sheet block «Integridad» (status, reason in words, the DAT and game named, per-file lines for bad/missing, «Comprobado hace 3 días», «Comprobar ahora»). No tile badge (Details column «Integridad» instead). | TODO «en la ficha, un filtro y un campo de regla». |
| T18 | **Not in tanda D**: arcade set verification (split / non-merged / members), GameTDB hashes for Wii / Wii U / 3DS (the formats people keep — rvz, wbfs, wua, cia — are not the DAT's plain images, so a check would need decompressing tens of GB), ScreenScraper region/language/serial contrast. All three stay open in `TODO.md` with the reason. | «only if cheap; otherwise leave for later». |

### Export / import

| # | Decision | Why |
|---|---|---|
| T19 | **Format** `.coverly-library` = a zip (`zip` crate already in the workspace, writer used in tests today) with exactly: `manifest.json`, `library.sqlite3`, and `art/<aa>/<sha1>.<ext>` for every stored image an `art_assets` row references (optional: «Incluir el arte elegido», default on). Manifest: `{ "format": "coverly-library", "version": 1, "created_at", "app_version", "schema": <user_version>, "library": { "id", "name" }, "counts": { games, locations, collections, tags, art }, "db_sha1", "art": [{ "path", "sha1", "bytes" }], "locations": [{ "id", "label", "volume_id", "volume_weak", "last_path", "rel_path", "games" }] }`. | One file, inspectable, no new crate. |
| T20 | **What goes in**: the whole library DB as a `VACUUM INTO` snapshot (games, files snapshot, sheet fields, ext ids, art choices, collections, members, shelves, tags, variants, player state, integrity, achievements, undo logs). **Never**: ROM or any game file content, console keys or licences (the export reads nothing in locations at all), provider credentials (they live only in the keychain; the DB holds none — a test greps the snapshot for every stored secret in a `MemoryStore` and the key-file names), the disposable cache (hash memos, RA answers, IGDB values, badges), settings (they have their own export), backups. Paths of locations stay (needed to re-bind). | TODO «never ROMs, never console keys/licences, never provider credentials». |
| T21 | **Export** writes through a temp file + rename beside the destination (`write_atomic` rules: never inside a location or the app folders, never replaces without asking; CLI `--force`); takes a `backup_daily` first; works offline. Size shown before writing (DB + art). | Collections export rules (3.3). |
| T22 | **Import** only into **a new or empty library** (no library file, or a library with 0 games, 0 collections besides the two system ones, 0 tags): otherwise refused with `library-not-empty` and the advice to export first. Steps: (1) **preview** (`inspect`): open the zip (≤ 2 GiB total, ≤ 200 000 entries, names checked: only the three shapes in T19, art names through `art_store::path_of`, no `..`, no absolute paths, no symlinks), read the manifest (≤ 1 MiB), extract `library.sqlite3` to a temp folder inside the library dir, check `db_sha1`, open it **read-only**: `user_version` ≤ `SCHEMA_VERSION` (newer → `library-newer`), `quick_check = ok`, `foreign_key_check` empty, **only known tables and indexes** (no triggers, no views, nothing unknown → `import-format`), exactly one `libraries` row; then resolve every location against the connected volumes (`roots()` by volume id; when weak or not found, `find_matching_location`-style sample ≥ 80 % on a mounted volume with the same label) → «Conectada», «Encontrada en {path}», «Sin conectar». (2) **apply** with a preview token (10 min, K21): rename the current file aside like `restore` (`.replaced-<secs>`, never deleted), move the checked DB in, open it (migrating after its own backup when older), update the found locations' paths (`update_location_path`), copy art files verifying each SHA-1 (a mismatch skips that image and counts it), delete the temp folder. Not-connected locations stay offline with their games visible in grey; «Actualizar ruta» (A.2) re-binds them later. | TODO «import with preview into a new or empty library, re-binding locations by volume». |
| T23 | **Undo of an import** = the aside file: the success toast offers «Deshacer» for the session (puts the aside file back with the same rename-aside step, so nothing is deleted); the CLI prints the aside path and the docs say how to put it back. No new restore command in tanda D (Q-T5). | Simple, never destructive. |
| T24 | **CLI**: `coverly library export FILE [--no-art] [--force] [--json]`; `coverly library import FILE.coverly-library [--apply] [--json]`. `library import` keeps its current meaning for a **folder or device**; a path that is a **regular file** whose name ends in `.coverly-library` is a library import; with it, `--move`, `--location`, `--duplicates`, `--offline` are usage errors (exit 2). Without `--apply` it prints the preview and writes nothing. | Task asks `coverly library export|import`; the existing subcommand must not change meaning (Q-T4). |
| T25 | **App**: Ajustes → Biblioteca gains «Copia de la biblioteca» with «Exportar biblioteca…» (save dialog, `.coverly-library`) and «Importar biblioteca…» (file picker → preview dialog). The Inicio screen without a library (`LibraryBlock` empty state / onboarding) gains «Importar una biblioteca exportada…». | Discoverable where people look. |

### Cross-cutting

| # | Decision | Why |
|---|---|---|
| T26 | **Schema v5** (library) and **v5** (cache), only additive (§6). A tanda C build refuses a v5 library (`Newer`); the pre-migration backup is v4. | Same discipline as B, 3.3, C. |
| T27 | **Library mode only** for achievements, integrity and export; «Abrir carpeta» shows none of it. | K23. |
| T28 | **No new crate, no new npm package.** MD5 (`md-5`), SHA-1, CRC32, `zip`, `rusqlite`, `serde_json` already. | Supply chain. |
| T29 | **Privacy**: the RA hash, the RA game id and the person's ULID are the only things sent to RetroAchievements, and only with an account. Integrity and export send nothing. The sheet's privacy note on the Integraciones card says so. | Integraciones «nota de privacidad». |

## 6. Data model

### 6.1 Library schema v5

```sql
-- v4 → v5, one transaction after the pre-migration backup. Only adds.
ALTER TABLE files ADD COLUMN changed_at INTEGER;

CREATE TABLE IF NOT EXISTS game_integrity (
  game_id     TEXT PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
  status      TEXT NOT NULL CHECK (status IN ('good','bad','unknown')),
  reason      TEXT NOT NULL,          -- T15 reason key
  dat         TEXT,                   -- DAT file used
  dat_game    TEXT,                   -- the DAT game matched or named
  detail      TEXT,                   -- JSON [{ rel_path, crc32?, size, expected_crc32?, state }] (bad/missing only, ≤ 64 entries)
  stamp       TEXT NOT NULL,          -- JSON [[rel_path, size, mtime_ns]] of the files read
  checked_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS game_achievements (
  game_id          TEXT PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
  state            TEXT NOT NULL CHECK (state IN ('has-achievements','no-achievements','unsupported-version','not-hashed','unsupported','unknown-system')),
  ra_hash          TEXT,
  ra_game_id       INTEGER,
  ra_title         TEXT,
  total            INTEGER,
  points_total     INTEGER,
  earned           INTEGER,
  earned_hardcore  INTEGER,
  points_earned    INTEGER,
  points_earned_hardcore INTEGER,
  last_unlock_title TEXT,
  last_unlock_badge TEXT,
  last_unlock_at   INTEGER,
  compatible       TEXT,              -- JSON array of ≤ 5 version names (unsupported-version only)
  resolved_at      INTEGER NOT NULL,
  progress_at      INTEGER
);
CREATE INDEX IF NOT EXISTS game_achievements_ra ON game_achievements (ra_game_id);
```

- `SCHEMA_VERSION = 5`; `schema::step(4) = Some(SCHEMA_V5)`.
- `sync` (snapshot.rs) upsert becomes: on conflict, when `size` or `mtime_ns` differ, `crc32 = excluded.crc32` and `changed_at = now`; otherwise as today.

### 6.2 Cache schema v5

```sql
CREATE TABLE IF NOT EXISTS ra_hashes (volume_uuid TEXT NOT NULL, path TEXT NOT NULL, size INTEGER NOT NULL,
  mtime_ns INTEGER NOT NULL, console INTEGER NOT NULL, version INTEGER NOT NULL, hash TEXT, outcome TEXT NOT NULL,
  PRIMARY KEY (volume_uuid, path));
CREATE INDEX IF NOT EXISTS ra_hashes_hash ON ra_hashes (hash);
```

`outcome` ∈ `hashed`, `unsupported`, `not-console-rom` (N64 first byte), `unreadable`. A row of another `version` or stamp is a miss.

### 6.3 Core modules

| Item | Role |
|---|---|
| `identify/rahash.rs` (new) | `pub const RA_HASH_VERSION: u32 = 1; pub const RA_MAX_BUFFER: u64 = 64 * 1024 * 1024;` `RaConsole(u16)`; `ra_console(system_id: &str) -> Option<RaConsole>` (table §4); `RaAlgo { Full, Nes, Snes, Pce, Lynx, A7800, N64, Nds, Arcade, Psx, Ps2, SegaCdSaturn }`, `algo_of(console, ext) -> Option<RaAlgo>`; `hash_buffer(algo, name: &str, parent: Option<&str>, bytes: &[u8]) -> Option<String>`; `hash_path(algo, path: &Path) -> Result<RaHash, io::Error>` (`Read + Seek`, reads at most 64 MiB, NDS by offsets, discs through `disc::FileSource` + sheets); `RaHash { Hashed(String), Unsupported, NotConsoleRom }`; `arcade_hash(file_name, parent_folder)`. Never slices `&str` by byte offsets: names are handled through `Path::file_stem` and `char`s. |
| `disc/iso9660.rs` | `find_file(src, pvd, path: &str, cap) -> io::Result<Option<(FileExtent, Vec<u8>)>>`: a bounded walk of `DIR\SUB\NAME` (depth ≤ 8, `MAX_ROOT_RECORDS` per directory, case-insensitive, `;1` ignored). |
| `cache/mod.rs` | `SCHEMA_V5`; `Cache::{ra_hash(volume_uuid, path, size, mtime_ns) -> Option<RaHashRow>, put_ra_hash(&RaHashRow), paths_with_ra_hash(hash) }`; `RaHashRow { volume_uuid, path, size, mtime_ns, console, version, hash, outcome }`. |
| `sources/retroachievements.rs` (new) | `RaAccount { ulid: Secret, key: Secret }`; `RaClient<'a> { http: &dyn Http, cache: &Cache }`; `profile(name_or_ulid) -> Result<RaProfile { user, ulid }, RaError>`; `game_list(console) -> Result<Vec<RaGame { id, title, achievements, points, icon, hashes }>, RaError>` (kv 30 d); `game_hashes(game) -> Result<Vec<RaHashEntry { md5, name, labels }>, RaError>` (kv 30 d, `PatchUrl` dropped); `progress(ids: &[u32]) -> Result<HashMap<u32, RaProgress>, RaError>` (≤ 100 ids per call, kv 6 h); `game_progress(game) -> Result<RaGameDetail { achievements: Vec<RaAchievement { id, title, description, points, badge, order, earned_at, earned_hardcore_at }>, … }, RaError>` (kv 6 h, `MemAddr` never read into a field). `RaError { NoAccount, BadKey, Offline, RateLimited, Format, Net(NetError) }` with `code()`. `parse_*` functions are pure (fixtures). `forget_cached(cache)` purges every `ra-*` namespace. |
| `net/mod.rs` | `HttpRequest::query_secret(self, name: &'static str, value: Secret) -> HttpRequest` (field `query_secrets: Vec<(&'static str, Secret)>`, redacted in `Debug`, appended in `UreqHttp::send` only). |
| `net/hosts.rs` | `RETROACHIEVEMENTS_API = "https://retroachievements.org/API/"` (credit `retroachievements`, credentials true), `RETROACHIEVEMENTS_MEDIA = "https://media.retroachievements.org/"` (credit `retroachievements`). |
| `credentials/mod.rs` | `CredentialKey::{RetroachievementsUser, RetroachievementsApiKey}` (accounts `retroachievements-user`, `retroachievements-api-key`; `ALL` grows to 7; the five existing names unchanged, test). |
| `integrations.rs` + `integrations/integrations.json` | `retroachievements`: `status: working`, `kind: account`, fields `[{ key: "retroachievements-user", input: "user" }, { key: "retroachievements-api-key", input: "secret" }]`, `test: "retroachievements"`, `help_url: "https://retroachievements.org/controlpanel.php"`, `credits: ["retroachievements"]`, `setting: "sources.achievements.retroachievements"`, `powers: ["achievements"]`; `TestKind::Retroachievements`; `Integration::enabled` reads `s.sources.achievements.retroachievements`. |
| `settings/model.rs` | `SourcesSettings.achievements: AchievementsSettings { retroachievements: bool /* default false */, show_badges: bool /* default true */ }` (`#[serde(default)]`); `KeepRule::RaCompatible` appended **off** by `normalise`. |
| `library/achievements.rs` (new) | `RaState` (kebab, §6.1 values), `AchRow` (the table row), `LibraryDb::{achievements(game_id), all_achievements() -> HashMap<String, AchRow>, put_resolution(game_id, &Resolution, now), put_progress(game_id, &RaProgress, now), put_last_unlock(game_id, …), clear_progress()}`; `resolve_game(hash: Option<&RaHash>, console, list: &[RaGame], title_key: &str, user_id: Option<u32>) -> Resolution` (pure, T5). |
| `library/integrity.rs` (new) | `IntegrityStatus {Good, Bad, Unknown}`, `IntegrityReason` (T15 keys), `FileCheck { rel_path, size, crc32, md5, sha1, headerless: Option<Digests>, state }`, `judge(system: &System, game: &GameRow, files: &[FileCheck], dat: DatView) -> Verdict` (pure; `DatView` = closures over `Cache::{dat_by_crc, dat_by_rom_stem, dat_rows_of_game}` per DAT), `check_game(db, cache, root_path, game, opts, cancel) -> Result<CheckOutcome, IntegrityError>` (reads files, writes `files.crc32`, memoises `quick_ids` and `ra_hashes`), `LibraryDb::{integrity(game_id), all_integrity(), put_integrity(…), file_marks() -> HashMap<String, (usize /*missing*/, usize /*changed*/)>}`. |
| `library/check.rs` (new) | The «Comprobar» task: `CheckScope { All, Games(Vec<String>), Location(String) }`, `CheckOptions { integrity: bool, ra: bool, download_dats: bool }`, `run_check(db, cache, dats, resolver, scope, opts, progress: &dyn Fn(CheckProgress), cancel: &AtomicBool) -> Result<CheckSummary, CheckError>`; `CheckSummary { checked, good, bad, unknown, offline_skipped, ra_hashed, cancelled }`. One DB transaction per 200 games. |
| `library/export.rs` (new) | `EXPORT_EXT = "coverly-library"`, `EXPORT_FORMAT = "coverly-library"`, `EXPORT_VERSION = 1`, `MAX_EXPORT_ENTRIES = 200_000`, `MAX_EXPORT_BYTES = 2 GiB + 64 MiB`, `MAX_MANIFEST_BYTES = 1 MiB`; `Manifest` (T19), `LibraryDb::export_to(dest, with_art, forbidden, locations, overwrite) -> Result<ExportReport { path, bytes, art, games }, ExportError>`; `inspect(file, library_dir, resolver) -> Result<ImportPreview { token, manifest, locations: Vec<LocationMatch { id, label, state: Connected | Found { path } | Offline }>, art_ok, art_bad, staged: PathBuf }, ExportError>`; `apply_import(library_dir, &ImportPreview) -> Result<ImportReport { aside: PathBuf, rebound, offline, art_copied, art_skipped }, ExportError>`; `ExportError` codes `library-not-empty`, `library-newer`, `import-format`, `import-expired`, `forbidden-dir`, `io`. `KNOWN_TABLES` (every v1–v5 table and index name) checked against `sqlite_master`. |
| `library/collections/rule.rs` | `RuleField::{Achievements, Integrity}` (`ALL` 17; wire `achievements`, `integrity`); `ACHIEVEMENT_VALUES`, `INTEGRITY_VALUES`; `Subject` + `achievements: Vec<String>`, `integrity: Vec<String>` (`#[serde(default)]`). A game without facts: `achievements` = `[unchecked]`, `integrity` = `[unchecked]` (+ `missing`/`changed` from file marks). |
| `library/collections/facts.rs` | `GameFacts` + `ra: Option<RaFacts>`, `integrity: Option<IntegrityFacts>`. |
| `dedupe/keeper.rs` | `Candidate` + `ra_compatible: Option<bool>`; rule `RaCompatible` compares `Some(true) > Some(false)`, `None` never decides; `KeepReason::RaCompatible`. `dedupe/plan` fills it from `Cache::ra_hash` + cached `ra-gamelist` only. |

## 7. Interfaces

### 7.1 App commands (`src-tauri/src/library/achievements.rs`, `integrity.rs`, `export.rs` new; `ipc.rs`, `lib.rs`, `error.rs`, `integrations.rs`)

| Command | Arguments | Returns | Errors |
|---|---|---|---|
| `ra_connect` | `user`, `key` (both strings, never logged) | `{ name }` (shown, not stored) | `bad-key`, `offline`, `rate-limited`, `keychain-*` |
| `game_achievements` | `game` | `AchievementsView` (§7.2) | `unknown-game` |
| `refresh_achievements` | `game` | `AchievementsView` (asks RA: hash if missing, resolve, progress, detail) | `no-ra-account`, `offline`, `rate-limited`, `location-offline` (hash needs the file) |
| `start_library_check` | `scope: { kind: 'all' } \| { kind: 'games', ids } \| { kind: 'location', id }`, `integrity: bool`, `ra: bool`, `download_dats: bool` | `{ task: number }`; events `library-check-progress { task, done, total, current?, phase }`, `library-check-done { task, summary }` | `busy` |
| `cancel_library_check` | `task` | `null` | — |
| `game_integrity` | `game` | `IntegrityView` | `unknown-game` |
| `export_library` | `with_art: bool` | `{ path, bytes, games, art } \| null` (cancelled dialog) | `forbidden-dir`, `io` |
| `inspect_library_import` | `path` (from `pickFile(['coverly-library'])`) | `ImportPreviewView` | `library-not-empty`, `library-newer`, `import-format`, `io` |
| `apply_library_import` | `token` | `{ rebound, offline, art_copied, art_skipped, aside }` and the app reloads `LibraryHome` | `import-expired`, `library-not-empty` (checked again) |

`library_game_facts` returns the grown `GameFacts` (T11). `test_integration('retroachievements')` uses `API_GetUserProfile?u=<ULID>`.

### 7.2 Webview types (`src/ipc/libraryDTypes.ts` new)

```ts
type RaState = 'has-achievements' | 'no-achievements' | 'unsupported-version' | 'not-hashed' | 'unsupported' | 'unknown-system';
interface RaFactsView { state: RaState; pending?: true; complete?: true }
type IntegrityStatus = 'good' | 'bad' | 'unknown';
interface IntegrityFactsView { status?: IntegrityStatus; stale?: true; missing?: number; changed?: number }
interface AchievementView { id: number; title: string; description: string; points: number; badge_url?: string; earned_at?: number; earned_hardcore_at?: number }
interface AchievementsView { account: boolean; enabled: boolean; state: RaState; ra_game_id?: number; ra_title?: string; source?: 'hash' | 'user';
  total?: number; points_total?: number; earned?: number; earned_hardcore?: number; points_earned?: number; points_earned_hardcore?: number;
  last_unlock?: { title: string; badge_url?: string; at: number }; compatible?: string[]; achievements?: AchievementView[];
  resolved_at?: number; progress_at?: number; offline?: true }
interface IntegrityView { status?: IntegrityStatus; reason?: string; dat?: string; dat_game?: string; checked_at?: number; stale?: true;
  files: { rel_path: string; state: 'ok' | 'mismatch' | 'missing' | 'changed' | 'unknown'; crc32?: string; expected_crc32?: string }[] }
interface ImportPreviewView { token: string; library_name: string; created_at: number; app_version: string;
  counts: { games: number; locations: number; collections: number; tags: number; art: number };
  locations: { id: string; label: string; games: number; state: 'connected' | 'found' | 'offline'; path?: string }[];
  art_bad: number }
```

`GameFactsView` gains `ra?: RaFactsView; integrity?: IntegrityFactsView`. `Filters` gains `achievements: readonly AchFilter[]` and `integrity: readonly IntegrityFilter[]` (values = the rule values). `RULE_FIELDS` + `achievements`, `integrity`.

### 7.3 CLI

```
coverly integrations set retroachievements-user        # reads the username on stdin, needs the key saved first; stores the ULID
coverly integrations test retroachievements
coverly library check [--game ID… | --location ID] [--no-integrity] [--ra] [--offline] [--json]
coverly library game achievements (--game ID | --location ID --path REL) [--refresh] [--json]
coverly library game integrity (--game ID | --location ID --path REL) [--json]
coverly library export FILE [--no-art] [--force] [--json]
coverly library import FILE.coverly-library [--apply] [--json]
```

- `check` is read-only on the locations; prints a summary and, with `--json`, every game's verdict. `--ra` needs an account (`no-ra-account`, exit 2); `--offline` uses cached DATs and RA answers only.
- `game show` prints «Logros» and «Integridad» blocks.
- Exit 2 for user errors (`no-library`, `library-not-empty`, `library-newer`, `import-format`, `no-ra-account`, `location-offline`); `--library-dir` and `--cache-dir` as the other `library` subcommands.

## 8. UI

### 8.1 Design plan (impeccable Operate mode + frontend-design, at implementation)

Operate surface inside the incumbent system (`docs/08-brand/brand.md`, `design/tokens.json`: greyboard, buckram, manila; Atkinson Hyperlegible Next for UI, Mono for counts and hashes, Archivo untouched). No new tokens. Every UI task loads both skills and runs impeccable's context step first.

- **Status words, not colours**: integrity and achievement states are words with a small glyph; colour only as the existing semantic tokens (manila for «needs attention», as offline notes); never green/red pairs.
- **Badges** on tiles: one 12 px glyph at most (trophy outline / filled; warning for unsupported version), bottom-left, never stacked with the completed check (completed wins the slot; the trophy then shows in Details only).
- **Achievement icons** are RA's own images, shown at 32 px in a strip, earned at full opacity, not earned at 40 % opacity and a «Sin conseguir» label for screen readers; no colour filters (grayscale would read as disabled).
- **Restraint**: no dashboard, no progress rings, no confetti. Counts in Mono.
- **Memorable element**: the sheet's «Logros» block reads as two short lines of type plus the badge strip; never a middle-dot meta string such as «12 de 40 · hardcore 8».

### 8.2 Sheet blocks

```
┌ Ficha ─────────────────────────────────────────────────────┐
│ Logros                                    RetroAchievements│
│ 12 de 40 logros conseguidos (8 en hardcore)                │
│ 150 de 400 puntos                                          │
│ Último: [▣] Llave del templo          hace 3 días          │
│ [▣][▣][▣][▣][▢][▢][▢][▢][▢][▢][▢][▢]        Ver los 40     │
│                          Actualizar logros   Comprobado hoy│
│                                                            │
│ Integridad                                                 │
│ Correcto: coincide con el catálogo No-Intro                │
│ «Chrono Trigger (USA)»                Comprobado hace 2 días│
│                                        Comprobar ahora     │
└────────────────────────────────────────────────────────────┘
```

Variants:

```
│ Logros                                                     │
│ Esta versión no es compatible con RetroAchievements.       │
│ Versiones compatibles: Chrono Trigger (USA),               │
│ Chrono Trigger (USA) (Rev 1). Coverly no descarga juegos.  │

│ Logros                                                     │
│ Conecta tu cuenta de RetroAchievements para ver tus logros.│
│                                              Configurar →  │

│ Integridad                                                 │
│ Defectuoso: no coincide con «Super Metroid (Japan, USA)»   │
│   Super Metroid.sfc   CRC 1A2B3C4D, esperado D63ED5F8      │
│ 1 archivo cambió desde el último escaneo.                  │
```

Offline game: values stay, actions disabled with the manila note «Conecta {volumen} para comprobarlo».

### 8.3 Library check dialog and progress

```
┌ Comprobar la biblioteca ─────────────────────────────────┐
│ ☑ Integridad frente a los catálogos (lee cada archivo)   │
│ ☑ Descargar los catálogos que falten                     │
│ ☐ Logros de RetroAchievements      (sin cuenta: Configurar)│
│ 1 214 juegos en 2 ubicaciones conectadas                 │
│ 38 juegos en «TinyExt» sin conectar: se saltan           │
│ Coverly solo lee los archivos; no cambia ninguno.        │
│                           [Cancelar]  [Comprobar]        │
└──────────────────────────────────────────────────────────┘
```

Progress lives in the existing status bar task slot («Comprobando 312 de 1 214», «Cancelar»); the end toast: «Comprobados 1 214: 1 102 correctos, 3 defectuosos, 109 desconocidos» with «Ver defectuosos» (applies the filter).

### 8.4 Filters, rules, Details

- FilterPanel: «Logros» facet (six options, T10) and «Integridad» facet (six options, T17), library mode only, shown when any game has the fact or always for «Sin comprobar».
- RuleEditor: fields «Logros» and «Integridad» with the same option lists.
- Details view: optional columns «Logros» («12/40», «—», «Versión no compatible») and «Integridad».

### 8.5 Integraciones card

```
┌ RetroAchievements                         Conectado ✓ ─────┐
│ Tus logros por juego, con tu propia cuenta.                │
│ Usuario    [miguel_____________]                           │
│ Clave web  [••••••••••••] Mostrar        guardada ✓        │
│ [Guardar y probar]   Probar clave   Olvidar credenciales   │
│ Cómo conseguir la clave: en retroachievements.org,         │
│ Ajustes → Keys, copia la «Web API Key».                    │
│ Se envía: el hash de cada juego y tu id de usuario.        │
│ Nunca: tus archivos, tus etiquetas ni tus notas.           │
│ ☐ Activar logros        ☑ Mostrar los iconos de los logros │
└────────────────────────────────────────────────────────────┘
```

After saving, the username field shows the name from the last test in this session or is empty with «guardado ✓» (the name is not stored).

### 8.6 Export / import

```
Ajustes → Biblioteca
│ Copia de la biblioteca                                     │
│ Un archivo con tu biblioteca: juegos, fichas, arte elegido,│
│ colecciones, etiquetas y estado. Nunca juegos, claves de   │
│ consola ni contraseñas.                                    │
│ ☑ Incluir el arte elegido (312 MB)                         │
│ [Exportar biblioteca…]   [Importar biblioteca…]           │

┌ Importar «Mi biblioteca» ─────────────────────────────────┐
│ Exportada el 18 dic 2026 con Coverly 0.9.0                │
│ Juegos 1 252   Colecciones 14   Etiquetas 31   Arte 2 980 │
│ Ubicaciones                                               │
│  Principal   Conectada  /Users/…/ROMs          1 214      │
│  TinyExt     Sin conectar: la verás en gris     38        │
│ Tu biblioteca actual está vacía: se guarda aparte.        │
│                         [Cancelar]  [Importar]            │
└───────────────────────────────────────────────────────────┘
```

The counts are a four-cell row (label above, Mono number below), never a middle-dot meta string.

### 8.7 Copy (es / en), new keys

| Key | es | en |
|---|---|---|
| `ra.title` | Logros | Achievements |
| `ra.earned` | {earned} de {total} logros conseguidos ({hardcore} en hardcore) | {earned} of {total} achievements earned ({hardcore} in hardcore) |
| `ra.points` | {earned} de {total} puntos | {earned} of {total} points |
| `ra.last` | Último: {title} | Latest: {title} |
| `ra.seeAll` | Ver los {count} | See all {count} |
| `ra.refresh` | Actualizar logros | Refresh achievements |
| `ra.connect` | Conecta tu cuenta de RetroAchievements para ver tus logros. | Connect your RetroAchievements account to see your achievements. |
| `ra.state.{has-achievements,no-achievements,unsupported-version,not-hashed,unsupported,unknown-system}` | Tiene logros / Sin logros / Versión no compatible / Sin comprobar / Coverly aún no calcula el hash de este sistema / RetroAchievements no tiene este sistema | Has achievements / No achievements / Unsupported version / Not checked / Coverly can't hash this system yet / RetroAchievements doesn't cover this system |
| `ra.compatible` | Versiones compatibles: {names}. Coverly no descarga juegos. | Compatible versions: {names}. Coverly doesn't download games. |
| `ra.userId` | Id puesto por ti | Id set by you |
| `ra.notEarned` | Sin conseguir | Not earned |
| `integrity.title` | Integridad | Integrity |
| `integrity.status.{good,bad,unknown}` | Correcto / Defectuoso / Desconocido | Good / Bad / Unknown |
| `integrity.reason.dat-match` | Coincide con el catálogo {dat} | Matches the {dat} catalogue |
| `integrity.reason.dat-mismatch` | No coincide con «{game}» | Doesn't match «{game}» |
| `integrity.reason.name-flag` | El nombre lo marca como volcado defectuoso | The name marks it as a bad dump |
| `integrity.reason.missing-file` | Falta un archivo del juego | A file of the game is missing |
| `integrity.reason.{no-dat,not-in-dat,too-large,name-only,arcade,folder,unreadable}` | No hay catálogo de este sistema / No está en el catálogo / Demasiado grande para comprobarlo / Este formato no se puede comparar con el catálogo / Los sets de arcade se comprobarán más adelante / Las carpetas de juego no se comparan / No se pudo leer | No catalogue for this system / Not in the catalogue / Too large to check / This format can't be compared with the catalogue / Arcade sets will be checked later / Game folders aren't compared / Couldn't be read |
| `integrity.stale` | Sin comprobar desde el cambio | Not checked since it changed |
| `integrity.missing` | {count, plural, one {Falta # archivo} other {Faltan # archivos}} | {count, plural, one {# file missing} other {# files missing}} |
| `integrity.changed` | {count, plural, one {# archivo cambió desde el último escaneo} other {# archivos cambiaron desde el último escaneo}} | {count, plural, one {# file changed since the last scan} other {# files changed since the last scan}} |
| `integrity.checkNow` | Comprobar ahora | Check now |
| `check.title` | Comprobar la biblioteca | Check the library |
| `check.integrity` | Integridad frente a los catálogos (lee cada archivo) | Integrity against the catalogues (reads every file) |
| `check.downloadDats` | Descargar los catálogos que falten | Download missing catalogues |
| `check.ra` | Logros de RetroAchievements | RetroAchievements |
| `check.readOnly` | Coverly solo lee los archivos; no cambia ninguno. | Coverly only reads the files; it changes none. |
| `check.progress` | Comprobando {done} de {total} | Checking {done} of {total} |
| `check.done` | Comprobados {total}: {good} correctos, {bad} defectuosos, {unknown} desconocidos | Checked {total}: {good} good, {bad} bad, {unknown} unknown |
| `check.seeBad` | Ver defectuosos | Show bad ones |
| `filters.achievements` / `filters.integrity` | Logros / Integridad | Achievements / Integrity |
| `filters.ach.{has,pending,complete,none,unsupported-version,unchecked}` | Tiene logros / Con logros pendientes / Todos conseguidos / Sin logros / Versión no compatible / Sin comprobar | Has achievements / With achievements left / All earned / No achievements / Unsupported version / Not checked |
| `filters.int.{good,bad,unknown,unchecked,missing,changed}` | Correcto / Defectuoso / Desconocido / Sin comprobar / Faltan archivos / Cambiados | Good / Bad / Unknown / Not checked / Missing files / Changed |
| `rules.field.{achievements,integrity}` | Logros / Integridad | Achievements / Integrity |
| `dedupe.rule.ra-compatible` | Preferir la versión compatible con RetroAchievements | Prefer the RetroAchievements-compatible version |
| `backup.title` | Copia de la biblioteca | Library copy |
| `backup.body` | Un archivo con tu biblioteca: juegos, fichas, arte elegido, colecciones, etiquetas y estado. Nunca juegos, claves de consola ni contraseñas. | One file with your library: games, sheets, chosen art, collections, tags and status. Never games, console keys or passwords. |
| `backup.withArt` | Incluir el arte elegido ({size}) | Include the chosen art ({size}) |
| `backup.export` / `backup.import` | Exportar biblioteca… / Importar biblioteca… | Export library… / Import library… |
| `backup.importStart` | Importar una biblioteca exportada… | Import an exported library… |
| `backup.preview` | Importar «{name}» | Import «{name}» |
| `backup.exportedOn` | Exportada el {date} con Coverly {version} | Exported on {date} with Coverly {version} |
| `backup.loc.{connected,found,offline}` | Conectada / Encontrada en {path} / Sin conectar: la verás en gris | Connected / Found at {path} / Not connected: shown in grey |
| `backup.aside` | Tu biblioteca actual está vacía: se guarda aparte. | Your current library is empty: it's kept aside. |
| `backup.done` | {count, plural, one {Importado # juego} other {Importados # juegos}} | {count, plural, one {Imported # game} other {Imported # games}} |
| `errors.library-not-empty` | Tu biblioteca ya tiene juegos. Exporta una copia antes; solo se importa en una biblioteca nueva o vacía. | Your library already has games. Export a copy first; import only goes into a new or empty library. |
| `errors.library-newer` | Esta copia es de una versión más nueva de Coverly. | This copy is from a newer Coverly. |
| `errors.no-ra-account` | Falta la cuenta de RetroAchievements | The RetroAchievements account is missing |
| `integrations.ra.how` | En retroachievements.org, Ajustes → Keys, copia la «Web API Key». | On retroachievements.org, Settings → Keys, copy the «Web API Key». |
| `integrations.ra.privacy` | Se envía: el hash de cada juego y tu id de usuario. Nunca: tus archivos, tus etiquetas ni tus notas. | Sent: each game's hash and your user id. Never: your files, tags or notes. |
| `integrations.ra.connectedAs` | Conectado como {name} | Connected as {name} |
| `integrations.ra.showBadges` | Mostrar los iconos de los logros | Show achievement icons |

Spanish sentence case, no exclamation marks; English US spelling. `import-format`, `import-expired`, `location-offline`, `unknown-game`, `offline`, `rate-limited` already exist.

### 8.8 Visual verification

Chrome DevTools MCP (Playwright fallback) on the mock backend, `pnpm dev --port 1492 --strictPort` (1480–1499, never 1431), stopped by port. Screenshots under `/private/tmp/claude-501/s/115731894289/scratchpad/library-d/`: Integraciones card (empty, connected, error), sheet «Logros» (has, pending, complete, unsupported version, no account, offline), sheet «Integridad» (good, bad with files, stale, unknown), tiles with badges, FilterPanel facets, RuleEditor fields, check dialog and progress, export block, import preview (connected/found/offline locations), `library-not-empty` error; es and en, light and dark, 1440 × 900 and 900 × 700. The mock gains `?mockRa=none|some|all` and `?mockIntegrity=none|some`.

## 9. Error handling and edge cases

- **Hostile ROM files** for the RA hash: N64 with an unknown first byte → `NotConsoleRom`; NDS with ARM sizes > 16 MiB or offsets beyond the file → `Unsupported` (no panic, reads bounded); a file of 0 bytes → MD5 of empty input as rcheevos (`d41d8cd98f00b204e9800998ecf8427e`) only for full-file consoles; files > 64 MiB → first 64 MiB as rcheevos.
- **Hostile discs**: `SYSTEM.CNF` > 2 048 bytes read only to 2 047 (as rcheevos), a `BOOT` path with `..` or > 64 chars truncated as rcheevos (63), directory loops bounded by depth 8 and `MAX_ROOT_RECORDS`; extents beyond the image → `Unsupported`.
- **Hostile RA answers**: non-JSON, 200 with `{"error":…}`, `Hashes` not hex, 40 MB answer (cap 32 MiB → `Format`), titles with control characters (cleaned with `sources::clean_text`), negative or huge counts (clamped, earned ≤ total).
- **Key in URLs**: a failing request's `NetError::Status.url` never contains `y=`: test with a 500 answer.
- **Two games with the same RA hash** (copies on two locations): both resolve to the same RA game; the duplicates finder already groups them.
- **Changed file during a check**: size/mtime read before and after; a difference → `unknown/unreadable` «cambió mientras se leía», nothing memoised.
- **A disc set with a missing track**: `bad/missing-file` naming the track; the CUE itself missing → the game is already `missing` from the scan.
- **Check cancelled**: results of finished games are kept; the summary says «cancelada».
- **Export**: destination inside a location or app folder → `forbidden-dir`; disk full → temp removed, nothing half-written; a library with offline locations exports fine (nothing is read from them).
- **Import**: zip bomb (declared vs actual sizes, ratio > 100, total > cap) → `import-format`; an entry named `../x`, `/etc/x`, `art/zz/notsha.png`, a symlink entry → `import-format`; a DB with a trigger or a view or an unknown table → `import-format`; `user_version` 6 → `library-newer`; `db_sha1` mismatch → `import-format`; manifest `format` other → `import-format`; the current library gained a game between preview and apply → `library-not-empty`; preview token older than 10 min → `import-expired`; a crash between rename-aside and move-in leaves the aside file, and the next start finds no library and the Inicio screen offers import again (the aside file is named in the docs).
- **Concurrent app and CLI**: export uses `VACUUM INTO` (consistent snapshot under WAL); import refuses when another process holds the DB (`Busy`).

## 10. Safety

- Locations are **never written** by any part of tanda D: the check and the RA hash open files read-only; export reads only the library dir; import writes only inside the library dir (temp folder, DB, art store). No `._` files: nothing is written on external volumes at all.
- Console keys and licence files (`consoles::is_key_material`) are never opened by the check: they are skipped by name and not counted (they are not game files, and a `licence`-role row is never read). They are never exported: no file content is exported at all.
- Credentials only in the keychain; the RA key only in `query_secrets`; the username never stored.
- No links to ROM, emulator, BIOS or key sites; the «versión no compatible» copy names versions only.
- The library DB migrates only after its backup; the import keeps the replaced file aside.

## 11. Testing strategy

- **Core** (`cargo test -p coverly-core --test <file>`):
  - `rahash.rs`: vectors ported from rcheevos `test_rc_hash_rom.c` with the `hash_data.c` generator (`fill_image` port): NES 32 KiB `6a2305a2b6675a97ff792709be1ca857` with and without the 16-byte header, NES 256 KiB `545d527301b8ae148153988d6c4fcb84`, FDS two sides, SNES with and without the 512-byte header, N64 z64/v64/n64 give the same hash, NDS `56b30c276cba4affa886bd38e8e34d7e` (plain and SuperCard), 7800 with header, Lynx with header, PCE with header, arcade names (`/roms/1942.zip` → MD5 of `1942`; `/roms/nes/smb.zip` → MD5 of `nes_smb`), PSX and PS2 from the ported `generate_psx_bin`/`generate_ps2_bin` images (expected values copied from `test_rc_hash_disc.c`), Sega CD/Saturn first 512 bytes; zip single entry equals the raw file; console map test (every Coverly system id either maps or is documented unsupported).
  - `ra_client.rs`: parsers over recorded fixtures in `tests/fixtures/retroachievements/` (profile, game list with hashes, game hashes with `PatchUrl`, user progress, game info with `MemAddr`), `MemAddr` and `PatchUrl` absent from every parsed struct and from the cached JSON, `query_secret` never in `url`/`Debug`/`NetError`, cache TTLs, batch of 250 ids → 3 calls, `NoAccount` makes no request (`net::testing` recorder), 429 → `RateLimited`.
  - `library_schema_v5.rs` (populated v4 migrates; second open no-op; v6 refused), `library_snapshot.rs` additions (changed file sets `changed_at` and clears `crc32`; unchanged keeps both), `integrity.rs` (every T15 reason from cached DAT rows in `Cache::in_memory`, headered SNES matches headerless DAT, cue/bin all tracks, hack not bad, stale stamp), `library_check.rs` (offline skipped, cancel, memo hits on second run, no writes in the location: listing and mtimes identical), `achievements_store.rs` (resolution T5 cases, user id wins, clear progress), `collections_rule.rs` + `rule-cases.json` (two new fields, missing facts, `not`), `collections_facts.rs`, `dedupe` keeper tests (new rule off by default, normalise appends off, decides only with memo), `library_export.rs` (round trip: export → import into empty dir → same rows in every table, art files equal; secrets from a `MemoryStore` absent from the zip bytes; non-empty refused; newer refused; traversal names, trigger, view, unknown table, bad sha1, zip bomb → `import-format`; locations re-bound with `volumes::testing` resolver: connected, found by label + sample, offline).
- **App** (`cargo test -p coverly-roms --test library_d`): commands, events, contract samples in `src/ipc/contract.sample.json` + `contract.requests.json`.
- **CLI** (`cargo test -p coverly-cli --test cli_library_check`, `cli_library_export`, `cli_integrations` additions): every subcommand, dry-run writes nothing (DB bytes unchanged), exit codes, `library import <folder>` unchanged.
- **Web** (`pnpm vitest run`): `collectionRule.test.ts` (fixture), `filters.test.ts`, components (`AchievementsBlock`, `IntegrityBlock`, `CheckDialog`, `LibraryBackupGroup`, `ImportLibraryDialog`, `IntegrationCard` RA variant), copy parity.
- **Real data** (read-only): `coverly library create/scan` on `cp -RXp` copies under `target/tanda-d-real/` of a few cartridge systems from `/Volumes/TinyExt` (and one disc game if present); `coverly library check` there (with cached/downloaded DATs) and on a library whose location is the real volume **read-only** (`check` never writes there; listing and mtimes compared before/after); `export`/`import` round trip into a temp library dir; `find target/tanda-d-real -name '._*' | wc -l` = 0. RA: no key exists → only fixtures; the RA hash of the copied files is computed and printed (no request).
- **Gate**: `make check` (full).

## 12. Risks

| # | Risk | Mitigation |
|---|---|---|
| RD1 | The Rust port drifts from rcheevos on an edge (SNES header rule differs from Coverly's `HeaderRule::SnesCopier`). | Separate `rahash` rules, never `HeaderRule`; vectors from rcheevos' own tests; `RA_HASH_VERSION` bump re-hashes. |
| RD2 | API key leaks through a URL in an error or log. | `query_secret` appended only at send; test on `NetError`, `Debug`, logs. |
| RD3 | Mass requests: a 10 000-game library asks too much. | Per-console lists (≤ ~40 calls a month), progress batched by 100, 1 req/s, nothing automatic without a click. |
| RD4 | Integrity check is slow on USB drives (reads every byte). | Explicit, cancellable, per-selection; memo by stamp; RA hash in the same read. |
| RD5 | False «bad» on legitimately modified games. | `bad` only by exact DAT name or `[b]`/`[o]`; hacks/translations stay `unknown/not-in-dat`. |
| RD6 | A crafted `.coverly-library` attacks the importer (traversal, triggers, bombs). | §9 checks; read-only open; known-table whitelist; temp folder; tests. |
| RD7 | Import on another computer: weak volume ids never match. | Label + 80 % sample, else offline with «Actualizar ruta». |
| RD8 | Schema v5 refused by a C build after a downgrade. | Backup before migration; CHANGELOG note. |
| RD9 | `sync` CRC fix changes behaviour other features rely on (`files.crc32`). | Grep shows no reader besides tanda D; the old value was wrong after a change anyway; test. |
| RD10 | Another track edits `schema.rs`, `filters.ts`, `rule.rs`. | `git merge origin/main` before the PR; additive changes. |

## 13. Non-goals

Arcade set verification, GameTDB Wii/Wii U/3DS hashes, ScreenScraper contrast (T18); RA hashes for PCE CD, PC-FX, 3DO, Dreamcast, GameCube, Wii, PSP, Jaguar CD, Neo Geo CD, FM Towns, 3DS, PS3, `.neo`, 7z and multi-entry zips; RA leaderboards, rich presence, unlocking or any write to RA; syncing (block 4); exporting settings or the cache; merging an import into a non-empty library; scheduled checks; §3.2, §3.1 tanda 2, item 10.

## 14. Questions for Miguel (implemented with the safe default)

| # | Question | Default implemented |
|---|---|---|
| Q-T1 | RA hash «al escanear» reads whole ROMs: always, or only with an account? | Only with an account saved and «Activar logros» on, cartridges ≤ 64 MiB, memoised; discs only in «Comprobar». |
| Q-T2 | Show RA's achievement icons (remote images, cached)? | Yes, with a switch «Mostrar los iconos de los logros» (on) in the card; off shows counts only. |
| Q-T3 | Keep the person's RA progress in the library export? | Yes (it is their own data); credentials never. |
| Q-T4 | `coverly library import` already imports games from a folder: reuse it for `.coverly-library` files, or a new name? | Reuse, dispatched by a regular file ending in `.coverly-library`; folders unchanged. |
| Q-T5 | Undo an import: toast + aside file only, or a «Restaurar biblioteca anterior» button? | Toast «Deshacer» (puts the aside file back) during the session, the aside file kept and documented. |
| Q-T6 | Integrity checks download missing DATs? | Yes, once per system, with the switch on by default in the dialog; `--offline` in the CLI. |
| Q-T7 | Per-file cap for the integrity read? | 4 GiB; bigger files are `unknown/too-large`. |
| Q-T8 | Tile badge for «sin logros»? | No; only «tiene logros», «todos conseguidos» and «versión no compatible». |
| Q-T9 | Import into a non-empty library by merging? | Refused; export first, import into new or empty. |
| Q-T10 | The keeper rule «prefer RA-compatible»: on by default? | Off (the TODO says optional). |
| Q-T11 | A disc whose DAT lists only its first track, and it matches: good or unknown? | Unknown, saying why: the other tracks are not proved. |

No question touches licences, keys or terms without a safe default: rcheevos is MIT, the API is used with each person's own key as its docs describe, and trigger logic is never stored. Tanda D has **no blocker**.

## 15. Self-review and adversarial pass against the code (2026-12-19)

Every name below was opened at `2c060d01`:

- **Exists as described:** `library::schema::{SCHEMA_VERSION = 4, step}`; `LibraryDb::{open, open_existing, backup_now, backup_daily, backups, restore, dir, conn}`, `LIBRARY_FILE`, `BACKUPS_DIR`, `LibraryDbError::{Newer, Busy, LocationOffline, NotFound}`; `library::snapshot::{ScannedFile, sync, sync_checked}` and the `files` upsert with `crc32 = COALESCE(excluded.crc32, crc32)` (l. 626–631); `library::art_store::{ART_DIR, path_of, keep, MAX_ART_STORE}`; `library::roots` `LibraryDb::{roots, require_online, sample_counts, check_location_path, update_location_path, find_matching_location}`, `LOCATE_PERCENT = 80`; `volumes::{VolumeResolver, OsVolumeResolver, volume_uuid, volume_identity}`; `identify::hash::{hash_rom, hash_rom_mode, hash_stream, HashOutcome, RomHashes, Digests, HeaderRule, n64_to_z64, DEFAULT_HASH_MAX_BYTES}`; `identify::{Identifier, Identity, IdMethod}`; `identify::dat::{DatStore, dat_sources}`; `identify::names::{parse_tags, DumpFlags, compare_key}`; `cache::{Cache, SCHEMA_VERSION = 4, quick_id, put_quick_id, dat_by_crc, dat_by_rom_stem, dat_rows_of_game, get_json, put_json, purge_kv, put_art_file, art_file, content_row}`; `disc::{FileSource, SectorSource, read_pvd, find_root_file, read_extent, parse_sheet, primary_track, MAX_ROOT_RECORDS = 64}`; `credentials::{CredentialKey (5, ALL, account), store_secret, Secret, MemoryStore}`; `integrations::{Integration::enabled, TestKind (3)}` and `integrations/integrations.json` entry `retroachievements` (planned); `net::{HttpRequest, NetError::Status { url }, PoliteHttp, Limiter}`, `net::hosts::ENDPOINTS`; `metadata::source::GameIdKind::Retroachievements`; `metadata::store::set_user_ext_id`; `collections::{rule::{RuleField (15), Subject}, facts::GameFacts, evaluate::subject_of, store::check_games_online, exchange::{write_atomic, match_items}}`; `dedupe::keeper::{Candidate, choose, KeepReason, DumpQuality}`; `settings::{KeepRule (10, ALL), RuleToggle, DedupeSettings::normalise}`; CLI `library.rs::{LibraryCommand, ImportArgs { source, … }}`, `library_game.rs::{GameCommand, GameSelect}`, `integrations.rs` (`KeyPlan`); app `library_db.rs::{open_library_db, restore_library_backup}`, `library/sheet.rs::game_keys`, `library/collections.rs` (`library_game_facts`), `dedupe/mod.rs::{begin, cancel, finish}`, `integrations.rs::test_integration`, `ipc.rs::save_path`; web `components/settings/{IntegrationsSection, IntegrationCard, SecretField, LibrarySection, IntegrationLink}.tsx`, `components/library/{FilterPanel, VariantChips}.tsx`, `components/library/sheet/{GameSheet, SheetSection, ExtIdsBlock}.tsx`, `components/library/views/CoverTile.tsx`, `components/library/collections/RuleEditor.tsx`, `components/start/LibraryBlock.tsx`, `stores/myLibraryStore.ts`, `ipc/backend.ts::{pickFile, pickFolder}`, `ipc/collectionTypes.ts::RULE_FIELDS`, `lib/{filters, collectionRule}.ts`; fixture `tests/fixtures/collections/rule-cases.json`.
- **Corrections made while checking:** (1) the library scan **never hashes** files (`crc32: None` from `game_of`) → integrity needs its own read (T13) and the RA «al escanear» pass is a separate memoised pass (T2); (2) the `files` upsert keeps a stale CRC after a change → T14 fixes it and records `changed_at`; (3) `library import` already exists with a positional folder → T24 dispatches by file type instead of renaming the existing command; (4) `DedupeSettings::normalise` appends missing keeper rules **on** → T12 makes the new rule append off; (5) Coverly's `HeaderRule::SnesCopier` (`len % 1024 == 512`) differs from rcheevos (`len % 8192 == 512`) and its PCE has no header rule → the RA hash has its own rules (RD1); (6) secrets travel in headers or bodies except ScreenScraper's URL credentials, and `NetError::Status` carries the URL → T3/§6.3 `query_secret`; (7) `find_root_file` reads the root directory only, while PSX boot files may sit in a folder → `iso9660::find_file` (bounded walk); (8) rcheevos hashes a **zip path** as an arcade name, while RetroArch hashes the decompressed buffer → Coverly follows the emulator for single-entry zips (§4); (9) the RA site terms page answers 403 to automated clients → read from the official RAWeb source, recorded in `docs/09-legal/retroachievements.md`; (10) `credits/credits.json` has no `retroachievements`/`rcheevos` rows yet and `net::hosts` has no RA endpoints → added with the first network task (credits test requires both).
- **Not verified externally [NV]:** the badge URL form (§4; confirmed against a recorded answer in Task R7, else the sheet shows counts without icons); whether RA accepts the ULID in `u` for `API_GetUserProgress` exactly as for the profile endpoint (the docs say «username or ULID» for each user endpoint).

## Amendments after the final review (2026-12-22)

- **T4, progress for the whole library.** After «Comprobar la biblioteca» with «Logros», and after the pass that follows a scan, Coverly asks for the lists of the consoles with hashed games not cached yet and for the progress in batches of 100 ids. A scan asks only for games without progress; a check also for progress older than six hours. A failure keeps what was hashed and is said at the end (`check_done.ra_error`).
- **T4, badges.** The webview never loads a remote image (the CSP stays closed): `achievement_badge` takes only an exact badge URL, with an account and badges on, and answers bytes from the art cache or from RetroAchievements.
- **T7, another account.** Connecting a different ULID clears the stored progress, as «Olvidar credenciales» does; the CLI does both too.
- **T7, unreadable file.** A file that cannot be read now keeps its stored hash, state and progress. A game with a stored hash refreshes without its drive.
- **Integrity of `.m3u` games.** Judged disc by disc: good when every disc is, bad when one is, with that disc's file named. An N64 image in another byte order is compared by the SHA-1 of its big-endian bytes.
- **T19–T22, export limits.** An export that an import would refuse is not written (`export-too-large`). An import checks that every path of the database stays inside its location and that every image is one. Each piece of a path is checked as it is joined: one plain name, and on Windows without `\` or `:`, which would name a drive or a root there. A copy made on macOS or Linux may have them in a legal name: Windows refuses it before anything is put in place (`import-format`), and the message names the path; an image that cannot be copied is counted, never an error after the library is in place.
