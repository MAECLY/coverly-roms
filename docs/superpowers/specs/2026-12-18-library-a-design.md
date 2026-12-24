# Coverly ROMs — The library itself: identity, roots, import and Inicio (Design Spec, block 3, tanda A)

> Status: **Design spec, not implemented** · Date: 2026-12-18 · Owner: Miguel Angel Esparza Calero (MAECLY)
> Roadmap item: `TODO.md` §3 «Biblioteca», **tanda A only** (of four planned: **A** library, import and Inicio; **B** editable metadata card; **C** collections, tags and player state; **D** RetroAchievements, integrity and export). §3.1 (sources of names and art by title ID) is a separate track and is only referenced here.
> Branch: `feat/library-a` (worktree `../coverly-roms-library-a`), from `main` at `5fe10387` (after v0.5.2).
> Builds on: game folders ([`2026-10-26-game-folders.md`](2026-10-26-game-folders.md): the `coverly-library` master layout, fixed folders, `TitleKind`), organise ([`2026-10-17-organize-loose-roms-design.md`](2026-10-17-organize-loose-roms-design.md), [`2026-10-26-organize-ui.md`](2026-10-26-organize-ui.md)), duplicates ([`2026-10-18-duplicates-design.md`](2026-10-18-duplicates-design.md)), the journal and undo ([ADR 0010](../../adr/0010-safe-writes-backups-and-journal.md)), the cache ([ADR 0009](../../adr/0009-two-phase-fill-with-sqlite-cache.md)), research [`source-capabilities.md`](../../02-research/source-capabilities.md) §4.2 (metadata model, used by tanda B).
> Parallel work not to collide with: `feat/art-slots-sgdb` is changing the `Media` enum and the art slots. This spec never names a `Media` variant; art is modelled with an opaque slot string (§5.6).

## 1. Purpose

Today Coverly opens folders. Inicio lists «Unidades conectadas» and «Bibliotecas recientes», but both are only paths: the «library» is whatever that path holds at that moment, and nothing is known about it once the drive is gone. `TODO.md` §3 asks for **one library of its own, the definitive one, that lives on the computer** with identity and functions of its own, and turns the devices (the Anbernic SD, the Ayaneo…) into destinations that are compared and synced with it later (block 4).

Tanda A delivers the foundation everything else in blocks 3, 4 and 5 stands on:

1. A **library database** that persists between sessions, with the data model library → roots → games → files (art and saves modelled, not filled).
2. **Creating a library**: name, one or more root folders, its internal master layout (the «estructura maestra» of §2.1).
3. **Roots across volumes** recognised by volume UUID when the mount point or drive letter changes, and the library's contents still **visible when a volume is disconnected**.
4. **Importing** into the library from a folder or a device: **copy by default** (the source is left intact), **move as an explicit option**, both undoable, built on Organizar, Duplicados and the existing journal.
5. **Inicio redesigned**: «Mi biblioteca» at the centre, «Dispositivos» below it (placeholder for block 4) instead of loose paths, and «Abrir carpeta» kept.
6. **CLI parity**: `coverly library create | list | status | add-root | scan | import`.

Three rules carry over unchanged: **keys and licences are untouchable** (recognised by file name only), **nothing is overwritten**, and **every change is undoable**.

## 2. The owner's asks (verbatim from `TODO.md` §3)

> Hoy la app abre carpetas: en Inicio aparecen como «Unidades conectadas» y «Bibliotecas recientes», pero solo son rutas, y la «biblioteca» es lo que haya en esa ruta en ese momento. La idea es que exista **una biblioteca propia, la definitiva**, que vive en el ordenador y tiene identidad y funciones propias. Los dispositivos (la SD de la Anbernic, la Ayaneo…) pasan a ser destinos que se comparan y sincronizan con ella (bloque 4).
>
> - **Identidad propia.** Un nombre, una ubicación fija (una o varias carpetas raíz) y una base de datos que persiste entre sesiones. No depende de que la unidad esté conectada para ver qué hay.
> - **El juego como entidad, no el archivo.** […]
> - **Historial y deshacer.** Registro de cada cambio que hace la app, como los trabajos actuales.
> - **Varias raíces y volúmenes.** Una biblioteca puede repartirse entre discos (p. ej. arcade en un externo); se reconocen por UUID de volumen aunque cambie la letra o el punto de montaje.
>
> - [ ] Investigar a fondo y escribir la spec: modelo de datos (biblioteca → juegos → archivos → arte / partidas), dónde vive la base de datos (la caché SQLite actual u otra), migración desde «bibliotecas recientes».
> - [ ] Crear biblioteca: nombre, carpetas raíz, perfil de organización interno (el formato «maestro» de la biblioteca, independiente del de cada dispositivo).
> - [ ] Importar a la biblioteca desde una carpeta o un dispositivo (copiar o mover, con deshacer), reutilizando Organizar y duplicados.
> - [ ] Rediseñar Inicio: «Mi biblioteca» como centro, y debajo «Dispositivos» (bloque 4) en lugar de rutas sueltas.

Workflow brief for this run (2026-12-18): copy is the **default** import mode and never deletes the source; move is explicit; both undoable; CLI parity where the existing CLI covers equivalent features; do not touch the art `Media` enum or art slots; tick only what is delivered.

## 3. Research

### 3.1 How other library managers do it

| Tool | Where the library lives | Identity of files | Import | Lesson for Coverly |
|---|---|---|---|---|
| **Playnite** (desktop, Windows) | Its own database in the app's data folder, separate from the games; emulated games come from «emulated folder» scanners that run on library update ([adding emulated games](https://api.playnite.link/docs/manual/features/emulationSupport/addingEmulatedGames.html), [emulation overview](https://api.playnite.link/docs/manual/features/emulationSupport/emulationSupportOverview.html)) | Paths, optionally **relative** to a base folder so a moved drive keeps working; exclusions relative to the scan folder | Scans in place; never copies | The database is separate from the files; relative paths per root are what survive a drive moving. |
| **LaunchBox** (desktop, Windows) | XML data files in its own folder | Paths per game; platform «game folder» as destination | ROM import wizard offers **use files in their current location / copy / move**; copy is described as the safer way to try a new layout, move warns that other tools may still expect the old path ([managing files and paths](https://feedback.launchbox-app.com/help/articles/3760208-managing-game-files-folders-and-paths), [choosing how to import](https://feedback.launchbox-app.com/help/articles/7016587-choosing-the-right-way-to-import-your-games), [single platform imports](https://feedback.launchbox-app.com/help/articles/9487759-single-platform-imports)); users report the prompt sometimes silently defaulting ([forum](https://forums.launchbox-app.com/topic/82106-would-you-like-to-move-or-copy-the-files-not-showing-anymore)) | Same three choices; the mode must always be shown and never default silently to move. |
| **RomM** (self-hosted server) | A server database (MariaDB/Postgres) beside a mounted library folder; fixed layouts «Structure A» `roms/{platform}/` and fallback «Structure B» `{platform}/roms/` ([folder structure](https://docs.romm.app/4.9.2/getting-started/folder-structure/), [repo](https://github.com/rommapp/romm/)) | Platform folder + file; quick and full scans | Files are placed by the user; RomM scans | One fixed master layout, recognised by folder names, is what keeps scans cheap and predictable. |
| **ES-DE** | `gamelist.xml` per system in its own folder; the ROM directory is one configurable path ([user guide](https://gitlab.com/es-de/emulationstation-de/-/blob/master/USERGUIDE.md)) | Path relative to the system folder (`./game.zip`) | None; the user copies files | Per-system relative paths; no identity beyond the path. |
| **Batocera** | `/userdata/roms/<system>/` with `gamelist.xml` per system ([adding games](https://wiki.batocera.org/add_games_bios)) | Path relative to the system folder | Network share or USB copy, done by the user | A device format, not a library: exactly what block 4 will translate the library into. |

Conclusions that shape the decisions (§4):

- Every desktop manager keeps **its database apart from the game files**, in the app's own data folder. None writes a database into the ROM folders.
- **Paths are stored relative to a root**, and the root is what moves. Nobody in the list identifies roots by volume UUID; that is Coverly's addition, needed because SD cards and external disks change mount point (`/Volumes/TinyExt 1`) and drive letter.
- The import that people trust offers **copy, move or leave**, shows the choice every time, and copy is the safe one.
- No tool reviewed compares a library with devices game by game (already noted in `TODO.md` §4); the library's identity and relative paths are the precondition for that.

### 3.2 Platform APIs for volume identity

- **macOS**: `getattrlist` with `ATTR_VOL_UUID` (already used by `coverly_core::volumes::volume_uuid`).
- **Linux**: `/dev/disk/by-uuid` matched by device number (already used).
- **Windows**: today `os_volume_uuid` returns `None`, so the identity falls back to `path:D:\` and **breaks when the drive letter changes**. Tanda A adds `GetVolumeNameForVolumeMountPointW`, which returns the volume GUID path `\\?\Volume{GUID}\` for a mount point ([docs](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumenameforvolumemountpointw)); the drive root comes from `GetVolumePathNameW` ([docs](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumepathnamew)). Both are in `Win32_Storage_FileSystem`, a feature `coverly-core` already enables. The GUID is stable for a volume on one machine, which is the scope of a local library.
- **SQLite**: `PRAGMA user_version` for the schema version (the cache's pattern), WAL journal mode so the CLI can read while the app writes ([WAL](https://www.sqlite.org/wal.html)), `VACUUM INTO` for consistent backup copies of a live database ([VACUUM INTO](https://www.sqlite.org/lang_vacuum.html#vacuuminto)); the bundled SQLite in `rusqlite 0.40` supports both.

## 4. Decisions

| # | Decision | Why |
|---|---|---|
| D1 | **A new library database**, `<app data dir>/library/library.sqlite3`, separate from the cache (`<cache dir>/coverly.sqlite3`). `<app data dir>` is the **platform** data dir (`AppDirs::resolve(None, None).data`, the app's `AppState.base.data_dir`), the same place as `identity-overrides.json`; it **never follows `safety.backup_dir`** (the «job data folder» where journals and backups go, which the user can move to another disk). | The cache is disposable by design: `Cache::open` sets aside a corrupt or newer file and rebuilds silently, and «Vaciar caché» (`clear_cache`) deletes it. The library is the user's own data: losing it silently is never acceptable. Tying it to `safety.backup_dir` would make the library «disappear» when the user moves backups or unplugs the backup disk; manual identities (and the art track's `art-choices.json`, its D18) already live in the platform data dir for the same reason. |
| D2 | **Schema versioned with `PRAGMA user_version`**, starting at 1, migrated forward in one `BEGIN IMMEDIATE` transaction (the cache's pattern). Before any migration a backup copy is made with `VACUUM INTO`. A **newer** schema is refused (never set aside); a **corrupt** file is never moved or rebuilt automatically: the app reports `library-corrupt` and offers the newest backup. | User data: refuse loudly, keep everything, let the user decide. |
| D3 | Rolling backups: `VACUUM INTO library/backups/library-<YYYYMMDD-HHMMSS>.sqlite3` before every migration and at most once a day on first write, **keeping the newest 7**. | Cheap (the expected database is a few MB for ~10 000 games), and it makes D2's «restore» real. |
| D4 | The model supports several libraries (`libraries` table), but **tanda A's UI and CLI create exactly one**: «Mi biblioteca». A second create is refused with `library-exists`. | `TODO.md` speaks of «una biblioteca propia, la definitiva». The table costs nothing and avoids a migration if Miguel ever wants two. |
| D5 | **A root is identified by (volume identity, path relative to the volume's mount point)**, plus the last absolute path seen. Resolution order: (1) the last absolute path, if it exists and its volume identity matches; (2) every mounted volume whose identity matches, joined with the relative path; (3) otherwise the root is **offline**. Two mounted volumes with the same identity (a cloned SD card) make the root **ambiguous**: nothing is guessed, the user picks. | Survives a new mount point (`/Volumes/TinyExt 1`), a new drive letter and a renamed volume. The last-path shortcut avoids enumerating firmlinked APFS volumes for roots on the boot disk. |
| D6 | **Weak identities** (`path:<mount>` when the OS gives no UUID, e.g. some network shares) are stored as weak. When a weak root's path is gone, the root shows «No encontrada» with **«Localizar…»**: the user picks the folder and Coverly accepts it only if at least 80 % of a sample of up to 200 snapshot files (by relative path and size) are there. | Never re-point a root silently at a folder that merely has the same name. |
| D7 | **No marker file is written into roots** in tanda A. | Identity comes from the volume and the relative path; writing into the user's ROM folders just to create a library is a write they did not ask for. Recorded as Q1 for Miguel. |
| D8 | **Root = the folder that holds the system folders** (`~/Documents/ROMS` itself, with `PS4/`, `SFC/`… directly inside), i.e. the library layout is always used «flat» (the existing `flat` option of Organizar). | Matches Miguel's real library and the `coverly-library` profile, whose ROMs folder is `ROMS`: choosing `~/Documents/ROMS` must not create `~/Documents/ROMS/ROMS`. **0.6.0:** when the chosen folder has no system folder with files and its `ROMS/` has system folders (what Organizar leaves), the location is that `ROMS/` (`profiles::games_folder`), in the first run, when creating the library and when adding a location. |
| D9 | **The master layout is a profile id**, default `coverly-library` (the game-folders spec's master layout). The picker offers `coverly-library` and the user's **custom** profiles that have `game_folders` on; built-in device profiles are not offered. Changing it later is out of tanda A (it would mean re-organising the whole library). | «Perfil de organización interno, independiente del de cada dispositivo». Device layouts are destinations (block 4), not the library's own format. |
| D10 | Roots must not nest, must not be a volume root of the boot disk or the user's home itself, must be writable for import (a read-only root is allowed but import into it is disabled with the reason), and must neither be inside nor contain the app's cache dir, the app data dir or the job data folder (`safety.backup_dir` when set). | Avoid scanning a whole disk twice and mixing app data with games (the existing `check_organize_data_dir` refuses an organise whose journals would land in the tree it writes; this catches it at create time). |
| D11 | **A snapshot of every root lives in the database**: games and files with their relative paths, sizes, mtimes and what the core scan (`scan::LibraryScan`) already knows (system, role, title stem, demo, version group, revision, children). Region, version, title ID and the `crc32:size` content key are optional enrichments the caller adds when it already has them (the app from its open session and the cache; the CLI leaves them empty). It is written after each successful scan of that root, inside one transaction. Nothing extra is read or hashed for it. | «No depende de que la unidad esté conectada para ver qué hay», without slowing the scan (7 473 entries scan in ~176 ms cold today; the snapshot write is one transaction). |
| D12 | **Stable game ids**: a game gets a random UUID v4 the first time it is seen. On a later scan a row is matched by (root, relative path of its primary file); failing that by content key (`crc32:size`, or title ID + kind for consoles), so a renamed or moved game keeps its id. Unmatched rows are **marked missing** (`missing_since`), never deleted in tanda A. | Tanda B (metadata), C (collections, player state) and block 5 (saves) attach to the game id; a rescan must not orphan them. |
| D13 | **Import is Organizar with a library preset**: source = the picked folder or device; target = a root of the library (the main root by default); layout = the library's layout, flat, **locked**; mode = **Copy by default**, Move only when the user picks it. | Reuses the planner, the duplicates step, the large-transfer and free-space checks, the journal, pause/resume and undo, exactly as `TODO.md` asks. |
| D14 | In **copy** mode the duplicates step is forced to **Report** (games already in the library are listed as «Ya en la biblioteca» and not copied), whatever `dedupe.organize_step` says. In **move** mode the user's setting applies. | `SetAside` moves pile copies into `<source>/_Duplicados`, which is a write to the source; copy must leave the source byte-for-byte intact. |
| D15 | Import from a **device** (a folder that is already sorted by system, e.g. an Anbernic SD) needs the walk to **descend into sorted system folders** and treat their files as candidates with the folder's system as evidence. Added as `OrganizeOptions.descend_sorted` (passed on to `WalkOptions.descend_sorted`), set only by the import preset; plain Organizar keeps leaving sorted folders alone. While descending, `WalkOptions.art_dirs` is the **union of every built-in profile's `art_dir_names`** plus the target's, so a card's `Imgs/`, `media/`, `images/`… are skipped whatever layout the card uses. | Today `walk` records sorted folders and never descends, so an SD card would import nothing (`PlanWarning::SortedOnly`). The target layout alone does not know the card's art folder names. |
| D16 | Import brings **games and their fixed folders' content** (updates, DLC, mods, cheats) and the companions Organizar already moves with a ROM (`organize.companion_exts`: `.sav`, `.srm`, `state*`, `.cht`, patches…). It does **not** import device art folders (`Imgs/`, `media/`…), frontend save or state folders (`saves/`, `states/`), BIOS folders or emulator data in tanda A. **Licences follow the existing rule** (game folders spec D17): they go with their game only by one exclusive rename on the same volume in **move** mode; in **copy** mode, and in a move across volumes, they **stay in the source** and the item's outcome says so. Never copied, never opened. | Art waits for the library art store (tanda B and the `feat/art-slots-sgdb` track); save folders are block 5. Companions are what Organizar does today; changing that is out of scope. Copying licence files is a decision for Miguel (Q6); the existing code never copies them. Recorded as Q3 and Q6. |
| D17 | **Undo of an import is the undo of its organise job** (copies removed when unchanged; moves put back), followed by a rescan of the affected systems and a snapshot sync. The `imports` table links the import to its job id. | One history and one undo for every change, as today. |
| D18 | «Bibliotecas recientes» is **kept, renamed «Carpetas recientes»** and moved under «Abrir carpeta». Nothing is converted automatically. When there is no library yet, the create form **suggests** recent folders as the first root (pre-filled with the most recent one that uses `coverly-library`, else none). `settings.library.recent` is unchanged; `settings.json` needs no migration. | A recent SD card is a future device, not a root; creating a library is an explicit act. |
| D19 | Tanda A browses **one root at a time** in the library screen, with a root switcher when there are several. Inicio shows totals across all roots from the database. A merged «all roots» view is out of scope (§6). | The open `Session` and every job (fill, organise, dedupe, extras) are single-root by contract (`root_canon` checks, journal `root`). Merging them is a refactor of its own. Recorded as Q2. |
| D20 | An **offline root** opens **read-only from its snapshot**: the same `LibraryView` with an optional `offline: { volume, read_at }` field, no open `Session` (so any file call answers `no-library`), and every action that needs files (fill, organise, duplicates, art, reveal, identify, extras) disabled in the UI with «Conecta {volumen} para hacerlo». **`ArtMark` and `ArtMarks` are not changed** (the art track adds a `kept` mark there): offline entries carry `unsupported` marks and the webview hides art badges and art filters while `offline` is set. | «Shows contents when a volume is disconnected» without pretending files are there, and without touching the art track's wire types. |
| D21 | The library database is opened by both the app and the CLI; WAL mode and a 5 s busy timeout (the cache's) handle concurrent use. A write that still finds the database locked fails with `library-busy`; reads never block on it for more than the timeout. | Same model as the cache, which already shares one file between the app and the CLI. |
| D22 | Ids are UUID v4 from the **`uuid` crate** (`features = ["v4"]`), added to the workspace and `coverly-core`. It is already in `Cargo.lock` (1.28, through Tauri), MIT/Apache-2.0; `pnpm notices` regenerates the third-party notices. No new npm package. | Random ids that never collide across the app and the CLI; `new_job_id` (time + pid + counter) is meant for journals, not for rows that live forever. |
| D23 | **Import is not a new command**: `OrganizeRequest` gains `import: Option<{ root_id }>`. When it is set, Rust **ignores** the webview's `layout`, `target`, `flat`, `game_folders` and `duplicates` and derives them from the library (D13, D14); `mode` is only `copy` or `move` (never `None`, which would mean «move on the same volume»). The plan carries `import: Option<ImportTag { library_id, import_id }>`, saved with the job's plan, so apply writes it into the journal header (`JobMeta.import`) and a resume keeps it. | One planner, one review screen, one apply and one undo; the webview cannot widen an import into an organise of the library itself. |

## 5. Data model

### 5.1 Entities

```
library 1 ─── n root 1 ─── n game 1 ─── n file
                              │
                              ├── n art_asset    (modelled, not filled in tanda A)
                              └── n save_file    (modelled, not filled in tanda A)
library 1 ─── n import ─── 1 organise job (journal in the job data folder)
```

- **library**: identity (id, name), the master layout, creation time.
- **root**: one folder of the library on one volume. Has a position (the first is the **main** root, the default import target), a volume identity (strong or weak), the path relative to the volume's mount point, the last absolute path and volume label seen, and its last scan figures.
- **game**: the game as an entity (2.1): a base, a demo, a folder game or a retro game with its revisions grouped, as the scan already builds it (`EntryView` + `GameContent`). Belongs to one root and one system.
- **file**: every file the game owns on disk with its role (`rom`, `disc-member`, `update`, `dlc`, `mod`, `cheat`, `extra`, `licence`), relative to its root. Licences are listed by name and size only; their content is never read.
- **art_asset** and **save_file**: placeholders for tanda B and block 5, with an opaque `slot` text (never a `Media` variant) and a `file_id` or external reference.
- **import**: one import run: source, mode, target root, the organise job id, counts, status and when it was undone.

### 5.2 Schema v1

```sql
PRAGMA journal_mode = WAL;            -- set on open, not stored by user_version
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
-- rows: 'created_by' (app version), 'created_at' (unix secs)

CREATE TABLE libraries (
  id          TEXT PRIMARY KEY,        -- UUID v4
  name        TEXT NOT NULL,           -- 1–80 chars, trimmed, no control chars
  layout      TEXT NOT NULL,           -- profile id (D9), default 'coverly-library'
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);

CREATE TABLE roots (
  id             TEXT PRIMARY KEY,     -- UUID v4
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  position       INTEGER NOT NULL,     -- 0 = main root (import default)
  volume_id      TEXT NOT NULL,        -- 'uuid:<UUID>' | 'guid:<\\?\Volume{…}\>' | 'path:<mount>'
  volume_weak    INTEGER NOT NULL,     -- 1 for 'path:' identities (D6)
  rel_path       TEXT NOT NULL,        -- '/'-separated, relative to the mount point ('' = the volume root)
  last_path      TEXT NOT NULL,        -- absolute path last resolved
  volume_label   TEXT,                 -- for display only ('TinyExt')
  added_at       INTEGER NOT NULL,
  last_seen_at   INTEGER,              -- last time it resolved online
  last_scan_at   INTEGER,
  games          INTEGER NOT NULL DEFAULT 0,
  bytes          INTEGER NOT NULL DEFAULT 0,
  UNIQUE (library_id, position),
  UNIQUE (volume_id, rel_path)
);

CREATE TABLE games (
  id             TEXT PRIMARY KEY,     -- UUID v4, stable (D12)
  root_id        TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
  system_id      TEXT NOT NULL,        -- SystemDb id ('ps4', 'snes')
  title          TEXT NOT NULL,        -- display title as scanned
  rel_path       TEXT NOT NULL,        -- primary file, or the game folder for folder games
  kind           TEXT NOT NULL,        -- 'base' | 'demo' | 'folder' | 'unknown'
  region         TEXT,                 -- as scanned ('USA', 'Europe')
  version        TEXT,                 -- installed version when known
  title_id       TEXT,                 -- console title ID or serial, when read in clear
  content_key    TEXT,                 -- 'crc32:size' when the cache knows it
  version_group  TEXT,                 -- retro revisions grouped (2.1)
  first_seen_at  INTEGER NOT NULL,
  last_seen_at   INTEGER NOT NULL,
  missing_since  INTEGER,              -- set when a scan no longer finds it (D12)
  UNIQUE (root_id, rel_path)
);
CREATE INDEX games_system ON games (root_id, system_id);
CREATE INDEX games_content ON games (content_key);
CREATE INDEX games_title_id ON games (title_id);

CREATE TABLE files (
  id             INTEGER PRIMARY KEY,
  game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  root_id        TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
  rel_path       TEXT NOT NULL,
  role           TEXT NOT NULL,        -- 'rom' | 'disc-member' | 'update' | 'dlc' | 'mod' | 'cheat' | 'extra' | 'licence'
  size           INTEGER NOT NULL,
  mtime_ns       INTEGER NOT NULL,
  crc32          TEXT,                 -- only when already known (cache); never computed for the snapshot
  version        TEXT,                 -- updates and DLC
  last_seen_at   INTEGER NOT NULL,
  missing_since  INTEGER,
  UNIQUE (root_id, rel_path)
);
CREATE INDEX files_game ON files (game_id);

-- Modelled, not filled in tanda A.
CREATE TABLE art_assets (
  id          INTEGER PRIMARY KEY,
  game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  slot        TEXT NOT NULL,           -- opaque slot name owned by the art track
  file_id     INTEGER REFERENCES files(id) ON DELETE SET NULL,
  store_sha1  TEXT,                    -- content-addressed copy, when the art store exists
  source      TEXT,                    -- 'scan' | 'user' | a source id
  chosen      INTEGER NOT NULL DEFAULT 0,
  added_at    INTEGER NOT NULL
);
CREATE TABLE save_files (
  id          INTEGER PRIMARY KEY,
  game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  file_id     INTEGER REFERENCES files(id) ON DELETE SET NULL,
  emulator    TEXT,
  added_at    INTEGER NOT NULL
);

CREATE TABLE imports (
  id             TEXT PRIMARY KEY,     -- UUID v4
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  root_id        TEXT REFERENCES roots(id) ON DELETE SET NULL,  -- a removed (empty) root keeps its import history
  job_id         TEXT,                 -- organise journal id, once applied
  source_path    TEXT NOT NULL,
  source_volume  TEXT,                 -- volume_id of the source
  mode           TEXT NOT NULL,        -- 'copy' | 'move'
  status         TEXT NOT NULL,        -- 'planned' | 'applying' | 'paused' | 'done' | 'failed' | 'undone'
  counts_json    TEXT,                 -- copied, moved, in_library, skipped, failed
  started_at     INTEGER NOT NULL,
  finished_at    INTEGER,
  undone_at      INTEGER
);
PRAGMA user_version = 1;
```

`PRAGMA foreign_keys = ON` is set on every connection. All paths are stored with `/` separators and joined with the platform's separator when resolved; on Windows the comparison of relative paths is case-insensitive (the scan already normalises this for its own keys).

### 5.3 Volume identity (`coverly_core::volumes`)

- New `pub fn volume_identity(path) -> Option<VolumeIdentity>` returning `{ id: String, weak: bool, mount: PathBuf, label: Option<String> }`. `volume_uuid` stays as is for the cache (its strings are cache keys and must not change); `volume_identity` builds `uuid:<…>` from the same OS call on macOS/Linux, `guid:<…>` on Windows (§3.2), and `path:<mount>` with `weak: true` otherwise.
- New `trait VolumeResolver { fn mounted(&self) -> Vec<MountedVolume>; fn identity(&self, path: &Path) -> Option<VolumeIdentity>; }` with the OS implementation and a fake for tests, so root resolution (D5, D6) is tested without real disks.
- `mounted()` = `mounted_volumes()` plus, on macOS, the data volume holding the home folder, and on Windows every drive (including the system drive, which `mounted_volumes` hides from Inicio but a root may live on).

### 5.4 Root states

| State | Meaning | Inicio | Library screen |
|---|---|---|---|
| `online` | resolved (D5) | path shown, counts from the last scan | opens with a fresh scan |
| `offline` | volume not mounted | «No conectada» with the volume label | opens the snapshot read-only (D20) |
| `missing` | volume present, folder gone, or weak path gone | «No encontrada» + «Localizar…» | not openable until located |
| `ambiguous` | two mounted volumes match | «Elige cuál» + both paths | not openable until picked |

### 5.5 Snapshot sync (`coverly_core::library::snapshot`)

Input: a root id and a `ScannedRoot`, a plain struct built by `ScannedRoot::from_scan(&LibraryScan, root)` from the core scan (`scan::scan_library` with the library's layout profile passed through `profiles::fit::fit_to_root`, so a flat root holding the system folders scans as it opens today). The app then fills the optional fields (region, version, title ID, content key) from its open session's entries and the cache; the CLI leaves them empty. Core never depends on the app's view types. In one transaction:

1. Mark the start time `t`.
2. For each scanned game: find its row by `(root_id, rel_path)`, else by `content_key`, else by `(system_id, title_id, kind)` among this root's rows that are missing or not yet seen in this sync; update it (clear `missing_since`, set `last_seen_at = t`) or insert a new UUID.
3. Upsert every file of the game by `(root_id, rel_path)`, re-pointing it to the game.
4. Rows of this root not seen at `t`: set `missing_since = t` if null.
5. Update the root's `games`, `bytes`, `last_scan_at`, `last_seen_at`, `last_path`, `volume_label`.

A sync never touches other roots. It is **skipped** (with a log line, `SyncOutcome::Skipped`) when the root is not a readable folder at sync time or the scan's warnings name the ROMs folder itself (`ROMs folder … not found`, or an I/O error on it: `scan_library` then returns no systems): a scan that could not read the root must not mark the whole library missing. Unreadable sub-folders only produce warnings about themselves; their games are marked missing like any other vanished game, never deleted.

### 5.6 What tanda A does not fill

`art_assets`, `save_files`, metadata fields of §4.2 of `source-capabilities.md`, collections, tags and player state. They arrive in later tandas with their own migrations (`user_version` 2+). The `slot` column is free text so the art track can name slots without a schema change here.

## 6. Non-goals (tanda A)

- Editable metadata card, new metadata sources (tanda B); collections, tags, player state (tanda C); RetroAchievements, integrity against DAT, export/import of the database (tanda D).
- A merged view of every root at once (D19, Q2).
- Devices as entities with alias, icon, profile and sync (block 4): «Dispositivos» in Inicio lists connected drives with «Importar» and «Abrir» only.
- Art import from devices, saves, BIOS (D16).
- Changing the library's layout after creation; deleting files from the library; removing a root that has games (allowed only when the root has zero games; otherwise «Quitar de la biblioteca» is deferred).
- Any change to the `Media` enum, art slots or `.media/` art paths.

## 7. Interfaces

### 7.1 Core (`crates/coverly-core/src/library/`)

| Item | Role |
|---|---|
| `LibraryDb::open(path) -> Result<LibraryDb, LibraryDbError>` | Opens or creates, WAL, foreign keys, busy timeout; migrates with a backup first (D2, D3); refuses newer and corrupt files. |
| `LibraryDb::create_library(name, layout, roots: &[PathBuf], resolver) -> Library` | Validates D4, D9, D10; resolves each root's identity; one transaction. |
| `LibraryDb::library() -> Option<Library>` / `roots(resolver) -> Vec<RootStatus>` | Reads, with each root's state (§5.4). |
| `LibraryDb::add_root(path, resolver)` / `remove_root(id)` (only when it has no games) / `locate_root(id, path, resolver)` (D6) / `pick_ambiguous(id, path)` | Root maintenance. |
| `snapshot::ScannedRoot::from_scan(&LibraryScan, root) -> ScannedRoot` / `snapshot::sync(db, root_id, &ScannedRoot) -> SyncOutcome` | §5.5. |
| `snapshot::load(db, root_id) -> ScannedRoot` | The offline view (D20). |
| `import::preset(base: OrganizeOptions, library, root_path, mode) -> OrganizeOptions` | The preset of D13–D16 over the options the caller built from the user's settings: `layout` = the library's, `target` = the root, `flat = true`, `mode = Some(mode)`, `duplicates` = `Report` in copy mode, `descend_sorted = true`, `game_folders = None` (the layout's own value). |
| `import::check_source(source, roots) -> Result<(), ImportRefusal>` | `source-inside-library` / `library-inside-source`, compared on canonical paths. |
| `LibraryDb::record_import(…)`, `finish_import(…)`, `mark_undone(job_id)` | The `imports` table (D17). |
| `LibraryDb::backup_now()` / `backups()` / `restore(backup)` | D3; restore copies the backup over the database only after the current file is itself set aside as `library.sqlite3.replaced-<unix secs>`. |

Organise changes (small and isolated): `OrganizeOptions.descend_sorted: bool` and `WalkOptions.descend_sorted: bool` (D15, default `false`); `OrganizePlan.import: Option<ImportTag { library_id, import_id }>` (serde default, skipped when `None`, so saved plans of older jobs load unchanged), copied by `apply_organize` into `JobMeta.import` and written in the journal header as an optional field (`#[serde(default, skip_serializing_if = "Option::is_none")]`; older builds ignore it, older journals parse unchanged). `write::job_import(data_dir, job) -> Option<ImportTag>` reads it back for undo hooks.

### 7.2 IPC (Tauri commands, `src-tauri/src/library_db.rs` + `ipc.rs`)

Folder paths come from the webview's native picker (`backend.pickFolder()`, the dialog plugin «Abrir carpeta» already uses) or from a row of `mounted_volumes`, exactly as `open_library(path)` receives them today; Rust validates every one (D10) and never trusts the webview's idea of what a path is.

| Command | Arguments | Returns | Errors |
|---|---|---|---|
| `library_home` | — | `LibraryHomeView`: `library` or null (`id`, `name`, `layout`); `roots[]` (`id`, `label`, `path`, `state`, `main`, `games`, `bytes`, `last_scan_at`, `candidates` when ambiguous); `systems[]` (`id`, `games`, across roots, largest first) for the shelf; `recent_imports[]` (`id`, `mode`, `status`, `job`, `counts`, `started_at`); `suggestion` (a recent folder path, D18, only when there is no library); `backups[]` only when the database could not be opened | `library-corrupt` (detail: newest backup name and date), `library-newer`, `library-busy`, `io` |
| `create_library` | `name`, `layout`, `roots: string[]` | `LibraryHomeView` | `library-exists`, `bad-request` (name), `root-invalid` (`{ why }`: `nested`, `system-root`, `home`, `app-dir`, `not-a-folder`), `unknown-profile`, `library-busy` |
| `add_library_root` (`path`) / `remove_library_root` (`rootId`) / `locate_library_root` (`rootId`, `path`) / `pick_library_root` (`rootId`, `path`: one of `candidates`) | as listed | `LibraryHomeView` | as above + `root-has-games`, `root-mismatch` (D6 sample below 80 %) |
| `open_library_root` | `rootId` | `LibraryView` (with `library_root: { id, name }` and, offline, `offline: { volume, read_at }`); an online root is opened with `AppState::open(path, Some(layout))`, then its snapshot is synced; an offline root opens its snapshot (D20) and is never an error | the `open_library` errors, `root-missing`, `root-ambiguous` |
| `organize_plan` (existing) | `request.import: { rootId }` (D23) | `OrganizePlanView` | existing errors + `source-inside-library`, `library-inside-source`, `root-read-only`, `root-missing`, `import-running` |
| `organize_apply` / `organize_resume` / `organize_undo` / `undo_last_job` (existing) | unchanged | unchanged | `import-running` on apply. Hooks: an apply of an import plan claims and records the import row (D21, §9); when it ends, and after the undo of a job whose header carries `import`, the app rescans the target root and syncs its snapshot, and the row becomes `done`/`paused`/`failed`/`undone`. |
| `library_backups` / `restore_library_backup` | — / backup name | list / `LibraryHomeView` | `io`, `bad-request` (unknown name) |

Existing commands keep working: `open_library(path)` is «Abrir carpeta»; `recent_libraries` and `forget_recent_library` back «Carpetas recientes». The shapes are pinned in `src/ipc/contract.sample.json` like every other command, and the mock backend gains a library with two roots (one offline), selectable with `?mockLibrary=none|two-roots|corrupt` (default `two-roots`).

### 7.3 CLI (`crates/coverly-cli/src/library.rs`)

```
coverly library create --name NAME --root DIR [--root DIR…] [--layout PROFILE_ID]
coverly library list                    # roots with their state (§5.4)
coverly library status [--json]         # library, roots, games and bytes per root, last imports
coverly library add-root DIR
coverly library scan [--root ROOT_ID]   # scan online roots and sync the snapshot (read-only on disk)
coverly library import SOURCE [--root ROOT_ID] [--move] [--apply] [--duplicates report|set-aside|off]
coverly undo --job JOB_ID               # existing; an import's job id is printed by import and status
```

`import` is a dry run unless `--apply` (like `organize`), prints the same plan summary as `organize`, and copies unless `--move`. `--duplicates set-aside` is refused without `--move` (D14). Every `library` subcommand takes `--library-dir DIR` (default `<platform data dir>/library`, the app's path, D1), so the app and the CLI see the same library and tests use a temp dir. `import --apply` also takes the existing `--data-dir` and `--cache-dir`, which keep their meaning (job journals: `--data-dir`, else `safety.backup_dir`, else the platform data dir). `coverly undo` marks the import row `undone` when the undone journal's header carries `import` and the library database is reachable (best effort: the next scan resyncs the snapshot either way).

## 8. UI

The UI will be built following the skills **impeccable** (Operate mode: precision and restraint) and **frontend-design**, with the app's brand guide [`docs/08-brand/brand.md`](../../08-brand/brand.md) and tokens (`design/tokens.json`: greyboard neutrals, buckram teal for actions and selection, manila for warnings; Archivo for display, Atkinson Hyperlegible Next for everything else, Atkinson Hyperlegible Mono for paths and counts; the `text-ui`, `text-dense`, `text-caption` scale) and the `src/components/ui` primitives. No `PRODUCT.md` or `DESIGN.md` exists; `brand.md` plays that role and the incumbent system is preserved and extended, not replaced. No new tokens (`pnpm tokens:check`).

### 8.1 Design plan

- **What changes in kind.** Inicio stops being a launcher (centred wordmark, tagline, big «Abrir carpeta», two lists of paths) and becomes the **home of a library**. The wordmark moves to the header at its small size; the library takes the place of the hero.
- **Colour.** Restrained: neutral surfaces; buckram only on the primary action, focus rings and the selected root; manila only for «No conectada / No encontrada» states. No gradients, no decorative tints.
- **Type.** The library's name is the one display moment: Archivo semibold at the `title` step. Everything else is body type; counts use tabular figures. No all-caps labels, no eyebrows above headings, no middle-dot meta strings: figures are separate labelled items.
- **The one memorable element: the shelf.** Under the library's name, a single-row bar of the library's systems as spines, each spine's width proportional to its game count, with the system's silhouette icon (the `SystemIcon` pack) where the spine is wide enough. It is real data, not decoration: hover or focus shows «PS4: 212 juegos» (`start.library.spine`), click opens the library on that system. Spines use greyboard steps 4–7 alternating, so the bar reads as a shelf of bound volumes (the token names already come from bookbinding: buckram, manila, greyboard). Systems beyond the 24 largest fold into one «+N sistemas» spine. Keyboard: the shelf is a list of buttons; arrow keys move between spines.
- **Alignment.** Everything left-aligned in one column, max width 880 px, 32 px gutters; sections separated by spacing and a section heading, not by stacked cards. Only the library block sits on a raised surface (`bg-cr-surface`, one border, `radius.lg`); devices and folders are plain lists.
- **Motion.** None on load. The shelf's spines and the root status update without animation; button and row states use the existing 150 ms transitions.

### 8.2 Sketch (1440 × 900, library exists)

```
┌──────────────────────────────────────────────────────────────────────────────────────────┐
│ Coverly ROMs                                              [⚙ Configuración]  [ES | EN]   │
├──────────────────────────────────────────────────────────────────────────────────────────┤
│        Mi biblioteca                                                                      │
│        ┌──────────────────────────────────────────────────────────────────────────────┐  │
│        │ ROMs de Miguel                                                                │  │
│        │ 4 812 juegos    61 sistemas    1,9 TB    Leída hace 2 h                       │  │
│        │ ▕PS4      ▕SFC     ▕GBA   ▕3DS  ▕MD ▕PS▕N64▕…▕+37▕                             │  │
│        │                                                                              │  │
│        │ Carpetas                                                                     │  │
│        │  ● Macintosh HD   ~/Documents/ROMS                  4 120 juegos  Principal   │  │
│        │  ○ TinyExt        Arcade                  No conectada  692 juegos            │  │
│        │                                                                              │  │
│        │ [Abrir biblioteca]   [Importar…]                        [Añadir carpeta…]     │  │
│        └──────────────────────────────────────────────────────────────────────────────┘  │
│                                                                                          │
│        Dispositivos                                                                      │
│         ▭ ANBERNIC   /Volumes/ANBERNIC                [Importar a la biblioteca] [Abrir] │
│         ▭ TinyExt    /Volumes/TinyExt     Tiene carpetas de tu biblioteca         [Abrir] │
│         Pronto podrás comparar y sincronizar cada dispositivo con tu biblioteca.         │
│                                                                                          │
│        Otras carpetas                                                                    │
│         [Abrir carpeta…]   O suelta aquí una carpeta o tarjeta SD.                       │
│         Carpetas recientes                                                               │
│          ▢ Descargas   ~/Downloads                                    16 ROMs      ✕     │
├──────────────────────────────────────────────────────────────────────────────────────────┤
│ footer (unchanged)                                                                       │
└──────────────────────────────────────────────────────────────────────────────────────────┘
```

At **900 × 700** (the minimum window): the column fills the width minus 24 px gutters; the stat items wrap to two lines; the shelf keeps one row and folds earlier (12 spines); root rows put the state badge under the path; device rows put their two buttons under the name. Nothing scrolls horizontally.

«Dispositivos» lists `mounted_volumes()`. A volume that holds a root of the library (by volume identity) stays listed, with «Tiene carpetas de tu biblioteca» instead of «Importar a la biblioteca» (importing it would be `library-inside-source`). Ambiguous and missing roots are fixed from their row in «Carpetas» (pick one of the two paths; «Localizar…» opens the picker).

### 8.3 No library yet (first run, and after updating from 0.5.x)

The library block becomes the invitation, in the same place and size:

```
│ Mi biblioteca                                                                             │
│ ┌──────────────────────────────────────────────────────────────────────────────────────┐ │
│ │ Crea tu biblioteca                                                                   │ │
│ │ Una sola biblioteca en este ordenador, con sus carpetas aunque cambien de disco.      │ │
│ │ Tus tarjetas y consolas serán destinos que podrás comparar con ella.                  │ │
│ │ [Crear biblioteca…]        Sugerencia: ~/Documents/ROMS  [Usar esta carpeta]          │ │
│ └──────────────────────────────────────────────────────────────────────────────────────┘ │
```

«Crear biblioteca…» expands the block in place into the form (no modal): **Nombre** (default «Mi biblioteca»), **Carpetas** (list; «Añadir carpeta…» opens the native picker; each row shows the volume label and path, and removes with ✕; the first one is marked «Principal»), **Estructura** (select: «Estructura maestra de Coverly» by default, plus custom profiles with game folders; under it a three-line preview `PS4/Juego/Juego.pkg`, `PS4/Juego/Updates/…`, `PS4/Juego/DLC/…`), and [Crear biblioteca] / [Cancelar]. If a picked folder looks like a device layout (`detect` finds Anbernic, Batocera…), an inline note says: «Esta carpeta sigue el formato de {perfil}. La biblioteca la leerá con su estructura maestra; para reordenarla, usa Organizar.» Nothing is moved by creating a library.

### 8.4 Import flow

«Importar…» (library block) asks for a folder with the native picker; «Importar a la biblioteca» (device row) uses that device. Both open the existing **Organizar** screen with a new launch preset `import: { rootId }`: the target root and the layout are locked and shown in the header as the title «Importar a Mi biblioteca» with the root's path under it; when the library has several online roots, the root is a select. The options bar gains a two-choice segmented control in front of the others:

```
 Cómo importar   (●) Copiar: el origen no se toca      ( ) Mover: los archivos salen del origen
```

Picking **Mover** shows one inline line under it (manila): «Los archivos se moverán desde {origen}. Podrás deshacerlo desde el historial.» The duplicates control shows «Ya en la biblioteca: no se copian» and is locked while Copiar is selected (D14). When the plan has licence companions and the mode is Copiar, the existing per-item note («se queda en el origen») applies; no new copy is needed. The rest is the existing proposal → review → apply → result. The result screen's primary action becomes «Abrir biblioteca», and «Deshacer importación» uses the existing undo with its confirmation.

### 8.5 Library screen touches

- Header: the library name instead of the folder name; a root switcher (select) when there are several roots, each option with its state.
- Offline root: a manila banner «{volumen} no está conectado. Ves lo que había en la última lectura ({fecha}).»; actions that need files are disabled with that reason in their tooltip (D20); covers show the existing missing-art placeholder.
- «Importar…» in the library's actions menu, same flow as §8.4.

### 8.6 Copy (es / en)

Keys follow `locales/{es,en}/ui.json`, a nested catalogue: a key is either a string or an object, never both, so new groups (`start.library`, `start.create`, `start.devices`, `start.other`, `organize.import`, `library.offline…`) are new objects and the reasons of `root-invalid` live under `start.create.rootInvalid` (the error itself, like `extras-refused`, carries `{ why }` and has one generic string). Every new error code is added to `ERROR_CODES` in `src/ipc/errors.ts`. `start.volumes` and `start.noVolumes` are replaced by `start.devices.heading` and `start.devices.none` (removed only after `git grep` shows no other user).

| Key | es | en |
|---|---|---|
| `start.library.heading` | Mi biblioteca | My library |
| `start.library.games` | {n} juegos | {n} games |
| `start.library.systems` | {n} sistemas | {n} systems |
| `start.library.scanned` | Leída {when} | Read {when} |
| `start.library.open` | Abrir biblioteca | Open library |
| `start.library.import` | Importar… | Import… |
| `start.library.addRoot` | Añadir carpeta… | Add folder… |
| `start.library.roots` | Carpetas | Folders |
| `start.library.main` | Principal | Main |
| `start.library.offline` | No conectada | Not connected |
| `start.library.missing` | No encontrada | Not found |
| `start.library.locate` | Localizar… | Locate… |
| `start.library.ambiguous` | Hay dos discos iguales: elige cuál | Two identical drives: pick one |
| `start.library.shelfMore` | +{n} sistemas | +{n} systems |
| `start.library.spine` | {system}: {n} juegos | {system}: {n} games |
| `start.create.title` | Crea tu biblioteca | Create your library |
| `start.create.body` | Una sola biblioteca en este ordenador, con sus carpetas aunque cambien de disco. Tus tarjetas y consolas serán destinos que podrás comparar con ella. | One library on this computer, that keeps track of its folders even when drives change. Your cards and handhelds become destinations you can compare with it. |
| `start.create.action` | Crear biblioteca… | Create library… |
| `start.create.suggest` | Sugerencia: {path} | Suggestion: {path} |
| `start.create.useSuggested` | Usar esta carpeta | Use this folder |
| `start.create.name` | Nombre | Name |
| `start.create.defaultName` | Mi biblioteca | My library |
| `start.create.layout` | Estructura | Structure |
| `start.create.layoutMaster` | Estructura maestra de Coverly | Coverly master structure |
| `start.create.deviceLayout` | Esta carpeta sigue el formato de {profile}. La biblioteca la leerá con su estructura maestra; para reordenarla, usa Organizar. | This folder follows the {profile} layout. The library reads it with its master structure; to reorder it, use Organise. |
| `start.create.submit` | Crear biblioteca | Create library |
| `start.devices.heading` | Dispositivos | Devices |
| `start.devices.import` | Importar a la biblioteca | Import to library |
| `start.devices.open` | Abrir | Open |
| `start.devices.soon` | Pronto podrás comparar y sincronizar cada dispositivo con tu biblioteca. | Soon you'll be able to compare and sync each device with your library. |
| `start.devices.none` | No hay ninguna tarjeta ni disco conectado. | No card or drive is connected. |
| `start.other.heading` | Otras carpetas | Other folders |
| `start.recent` (renamed) | Carpetas recientes | Recent folders |
| `organize.import.title` | Importar a {library} | Import to {library} |
| `organize.import.how` | Cómo importar | How to import |
| `organize.import.copy` | Copiar: el origen no se toca | Copy: the source stays as it is |
| `organize.import.move` | Mover: los archivos salen del origen | Move: files leave the source |
| `organize.import.moveNote` | Los archivos se moverán desde {source}. Podrás deshacerlo desde el historial. | Files will be moved from {source}. You can undo it from the history. |
| `organize.import.inLibrary` | Ya en la biblioteca: no se copian | Already in the library: not copied |
| `organize.import.undo` | Deshacer importación | Undo import |
| `library.offlineBanner` | {volume} no está conectado. Ves lo que había en la última lectura ({date}). | {volume} isn't connected. You're seeing what was there at the last read ({date}). |
| `library.needsVolume` | Conecta {volume} para hacerlo. | Connect {volume} to do this. |
| `errors.library-corrupt` | No se puede leer la base de datos de la biblioteca. No se ha borrado nada; puedes restaurar la copia del {date}. | The library database can't be read. Nothing was deleted; you can restore the copy from {date}. |
| `errors.library-newer` | La biblioteca se creó con una versión más nueva de Coverly. Actualiza la app para abrirla. | This library was made by a newer Coverly. Update the app to open it. |
| `errors.library-busy` | La biblioteca está ocupada por otro proceso de Coverly. Inténtalo en unos segundos. | Another Coverly process is using the library. Try again in a few seconds. |
| `errors.library-exists` | Ya tienes una biblioteca. | You already have a library. |
| `errors.root-invalid` | Esa carpeta no puede ser parte de la biblioteca. | That folder can't be part of the library. |
| `start.create.rootInvalid.nested` | Esa carpeta está dentro de otra carpeta de la biblioteca (o la contiene). | That folder is inside another library folder (or contains one). |
| `start.create.rootInvalid.system-root` | Elige una carpeta, no el disco de arranque entero. | Pick a folder, not the whole startup disk. |
| `start.create.rootInvalid.home` | Elige una carpeta dentro de tu carpeta personal, no la carpeta personal entera. | Pick a folder inside your home folder, not the whole home folder. |
| `start.create.rootInvalid.app-dir` | Esa carpeta es de Coverly (caché, datos o copias de seguridad) o las contiene. | That folder holds Coverly's own data (cache, data or backups), or is inside it. |
| `start.create.rootInvalid.not-a-folder` | Eso no es una carpeta. | That isn't a folder. |
| `start.create.cancel` | Cancelar | Cancel |
| `start.create.remove` | Quitar {name} | Remove {name} |
| `start.library.pick` | Usar esta | Use this one |
| `start.library.remove` | Quitar de la biblioteca | Remove from library |
| `start.library.restore` | Restaurar copia | Restore copy |
| `start.library.resume` | Continuar importación | Continue import |
| `start.devices.holdsLibrary` | Tiene carpetas de tu biblioteca | Holds folders of your library |
| `start.noRecent` (renamed) | Todavía no hay carpetas recientes. | No recent folders yet. |
| `errors.root-missing` | No se encuentra esa carpeta de la biblioteca. Usa «Localizar…». | That library folder can't be found. Use “Locate…”. |
| `errors.root-ambiguous` | Hay dos discos iguales conectados. Elige cuál usar en Inicio. | Two identical drives are connected. Pick which one in Home. |
| `errors.root-mismatch` | Esa carpeta no parece la de antes: faltan la mayoría de sus juegos. | That folder doesn't look like the one before: most of its games are missing. |
| `errors.root-has-games` | Solo se puede quitar una carpeta sin juegos. | Only a folder with no games can be removed. |
| `errors.source-inside-library` | Eso ya es parte de la biblioteca. | That's already part of the library. |
| `errors.library-inside-source` | La biblioteca está dentro de esa carpeta; elige una carpeta que no la contenga. | The library is inside that folder; pick a folder that doesn't contain it. |
| `errors.import-running` | Ya hay una importación en curso en esta biblioteca. | An import into this library is already running. |
| `errors.root-read-only` | No se puede escribir en esa carpeta de la biblioteca. | That library folder can't be written to. |

### 8.7 Visual verification

Checked in the browser with the mock backend (`pnpm dev --port 1487 --strictPort`; never `make web`, whose fixed port 1431 belongs to another project on this machine), in es and en, light and dark, at 1440 × 900 and 900 × 700, for: no library, the create form, a library with two roots (one offline), the import options bar in copy and in move, and the offline library banner. Screenshots go to `/private/tmp/claude-501/s/115731894289/scratchpad/library-a/`.

## 9. Error handling and edge cases

| Case | Behaviour |
|---|---|
| Database file corrupt | `library-corrupt`; the file is left as is; Inicio shows the error with «Restaurar copia» (newest backup) and «Abrir carpeta» still works. |
| Database from a newer app | `library-newer`; nothing written; «Abrir carpeta» still works. |
| Database locked beyond 5 s | `library-busy`; the action can be retried; reads show the last loaded view. |
| No data dir (no home) | Library features hidden; Inicio behaves as today. |
| Root volume unplugged during a scan | The scan's stop is reported as today; no snapshot sync (§5.5). |
| Root unplugged during an import | Organise pauses with `volume-gone` as today; the import row is `paused`; resuming continues the same journal. |
| Two volumes with the same UUID | Root `ambiguous`; the user picks; the choice updates `last_path` only. |
| Drive letter or mount point changed | Resolved by D5 step 2; `last_path` updated silently. |
| Weak identity moved | `missing` + «Localizar…» (D6). |
| Root folder renamed on the same volume | `missing` (relative path no longer exists) + «Localizar…»; accepted by the D6 sample test, which then updates `rel_path`. |
| Source inside a root / a root inside the source | Refused before planning (`source-inside-library`, `library-inside-source`). |
| Import source is a read-only card | Copy works; Move is disabled with the existing `MoveUnavailable` reason. |
| Not enough space in the root | The existing `NoSpace` warning blocks apply. |
| A game already in the library | Reported «Ya en la biblioteca», not copied (D14). |
| Name collision in the target | Existing no-clobber rules (` (2)` never for set members; never overwrite). |
| Licences in the source | Recognised by name only, never opened. Move mode on one volume: one exclusive rename next to their game. Copy mode, or a move across volumes: they stay in the source and the item's outcome says so (existing game folders D17; Q6). |
| Undo after files were changed in the library | Existing undo rules: changed files are kept and reported as `kept`. |
| Import journal pruned by history depth | Import journals follow `keep_organize_journals_days` (90 days) like every organise job; after that the import row stays but «Deshacer» is unavailable. |
| App and CLI import at the same time | Inside the app, `JobManager` already allows one job. Across processes, the app's `organize_apply` of an import plan and `coverly library import --apply` claim the import in one `BEGIN IMMEDIATE` transaction: if another import of the same library is `applying`, the second is refused with `import-running` (a row left `applying` by a crash is shown as `paused` once its journal says so, and can be resumed or undone). The process applying an import holds an OS file lock, its lease, on `<library>/imports/<id>.lock` from before the row is written until the row records the end; the OS frees it when the process dies. The app (on Inicio, before a claim or a resume) and the CLI (before a claim) settle only `applying` rows whose lease nobody holds: `paused` with its job when the job (from the row, else the journal header carrying the import) can still be resumed, else `failed`. A resume takes the row back to `applying` under a new lease, refused with `import-running` while another import applies. |

## 10. Safety

- **Copy never writes to the source** (D14): no quarantine, no AppleDouble cleanup in the source, no `.m3u` written next to source files, no extraction leftovers. A test asserts the source tree is byte-identical (paths, sizes, mtimes and a hash of every file) after a copy import, and that no `._*` file appeared.
- **Move is explicit and undoable**: shown with its own warning line, journaled, and undone with the existing undo.
- **Nothing is overwritten**: the existing no-clobber writer is the only writer.
- **The library database is never deleted or rebuilt automatically** (D2) and is backed up (D3).
- **Creating a library writes nothing to disk** outside the app's data dir (D7).
- **Keys and licences** are recognised by file name only and never read, included, downloaded or decrypted; an import never copies one (D16). A test runs a copy import with a licence beside a game under `consoles::start_open_log()` and asserts the licence path is never in `take_open_log()` and is not in the library afterwards.
- **Real data is read-only during development**: tests use synthetic fixtures in temporary folders; any check against a real library uses a `cp -RXp` copy under `target/`, and no `._` files are left.

## 11. Migration

- **Settings**: none. `settings.library.recent` keeps its shape and becomes «Carpetas recientes» in the UI (D18).
- **First run after updating**: no database exists → Inicio shows «Crea tu biblioteca» with the suggestion of D18. The database file is created only when the user creates the library (no empty file on first launch).
- **Schema**: v1 here. Every later tanda adds `SCHEMA_Vn` steps applied in order inside one transaction after a `VACUUM INTO` backup (D2, D3). Downgrading the app with a newer database: refused (`library-newer`), «Abrir carpeta» keeps working.
- **Journals**: the optional `import` field in the journal header is ignored by older builds and absent in older journals.
- **ADR**: a new ADR 0012 «Library database apart from the cache» records D1–D3.

## 12. Testing strategy

### 12.1 Rust (`cargo test --workspace --no-fail-fast`)

- `library::db`: create from nothing; open v1; v0 → v1 migration takes a backup first; newer `user_version` refused without moving the file; garbage file reported `corrupt` and left in place; restore sets the current file aside; backup rotation keeps 7; two connections (app + CLI) with WAL: a reader is not blocked by a writer; a second writer waits up to the busy timeout.
- `volumes`: `volume_identity` on the test machine returns a strong id for the temp dir's volume on macOS and Linux; the Windows GUID path is formatted as `guid:\\?\Volume{…}\` (unit test of the pure formatter). GitHub Actions is unavailable for this repo, so the Windows code is compile-checked with `scripts/dev/clippy-windows.sh` and its runtime is listed in the PR as untested on Windows.
- Root resolution with the fake `VolumeResolver`: last path valid; mount point changed (`/Volumes/Card` → `/Volumes/Card 1`); drive letter changed (`E:` → `F:`); volume absent → offline; two volumes with one UUID → ambiguous; weak id gone → missing; `locate` accepted at ≥ 80 % and refused below.
- Root validation: nested both ways, boot volume root, home, app dirs, not a folder.
- `snapshot::sync`: first sync inserts; second sync with no change is a no-op on ids; a renamed file keeps its game id (content key); a moved console game keeps its id (title ID); a vanished game gets `missing_since` and comes back clearing it; a stopped scan does not sync; other roots untouched.
- Import: copy from a synthetic pile into a synthetic library root → files copied into the master layout, games already in the library reported and not copied, **source tree byte-identical and no `._*` files**; copy with `SetAside` in the settings still only reports; move → source emptied of imported files, undo restores them; undo of a copy import removes the copies and leaves the source as it was; import from a synthetic Anbernic-shaped card (sorted system folders) imports its games (D15) while plain Organizar on the same card still reports `SortedOnly`; the card's `Imgs/` and `saves/` folders are left (D16) while a `.sav` companion beside its ROM is copied; a licence beside a game stays in the source in copy mode, moves by rename in a same-volume move, and is never opened (open log); the plan's `import` tag reaches the journal header and survives a resume; the webview's `layout`/`target`/`duplicates` are ignored when `import` is set (D23).
- CLI: `library create/list/status/add-root/scan/import` against temp dirs with `--data-dir`; `import` dry run writes nothing; `--duplicates set-aside` without `--move` refused; `status --json` shape pinned.
- Tauri `AppState` tests: `library_home` with no database, after create, with an offline root (snapshot view, `offline: true`), import apply then undo updates the snapshot; contract sample updated and checked by `src-tauri/tests/contract.rs`.

### 12.2 Vitest (`pnpm check-all`)

StartScreen: no library (invitation and suggestion), create form validation and submit, library with roots in every state, the shelf (proportions, folding, keyboard), devices list, recent folders; Organizar with the import preset (copy default, move note, locked duplicates, locked target and layout); library screen offline banner and disabled actions; i18n parity for every new key; mock backend covers the new commands.

### 12.3 E2E (Chrome DevTools MCP or Playwright, mock backend, port in 1480–1499)

Create a library → see it in Inicio → import from a mock device in copy mode → result → open library → switch to the offline root → see the banner; repeat the screenshot matrix of §8.7.

### 12.4 Gates

`make check` (tokens, lint, types, format, Vitest, rustfmt, clippy with warnings denied, cargo tests), plus what it does not cover: `pnpm check-all` (adds the notices and credits checks the new `uuid` dependency touches), `scripts/dev/clippy-windows.sh` and `pnpm build`. No test is weakened to pass.

## 13. Risks

| Risk | Mitigation |
|---|---|
| Windows volume GUIDs differ per machine | The library is local to one computer by design; a library moved to another machine re-resolves roots by `last_path` and, failing that, «Localizar…». |
| macOS FAT/exFAT cards report no UUID on some systems | Falls back to a weak id; «Localizar…» covers it. Checked on Miguel's real card in his manual test (read-only). |
| Snapshot diverges from disk when files change outside Coverly | Every open of an online root rescans and syncs; offline views say when they were read. |
| Descending sorted folders (D15) changes organise behaviour | Behind an option used only by import; plain Organizar tests stay as they are. |
| Copy imports of large libraries take hours | Existing large-transfer confirmation, pause/resume and progress; the import row records `paused` so Inicio can offer «Continuar importación». |
| Single-root browsing feels limiting with two roots | Root switcher in the header; totals across roots in Inicio; merged view tracked as Q2. |
| Concurrent change by the art-slots track | No `Media` variant named anywhere; `art_assets.slot` is free text; `ArtMark`/`ArtMarks` untouched (D20). Both tracks edit `locales/*/ui.json`, `src/ipc/types.ts`, `src/ipc/contract.sample.json` and the mock backend: new keys go in new objects, and merges of `origin/main` resolve those files key by key, never by taking one side. |
| Offline LibraryView without a session | Every file command already fails with `no-library` when no session is open; the UI disables them first, so the error is a backstop, not a path. |

## 14. Owner questions (implemented with the safe default, listed in the PR)

- **Q1.** Write a small marker file (`.coverly-library.json` with the library and root ids) into each root to recognise it on volumes without a UUID? Default: **no marker** (D7).
- **Q2.** Should the library screen show every root merged into one view (needs the single-root session and jobs refactored), or is one root at a time with a switcher enough? Default: **one root at a time** (D19).
  - **Resolved (Miguel, 2026-12-18): merged view.** One library whose folders are locations, shown together with a filter and a group-by «Ubicación», and no root switcher. D19 is superseded by tanda A.2: [`2026-12-19-library-a2-design.md`](2026-12-19-library-a2-design.md) (D27–D34).
- **Q3.** When importing from a device, bring its art (`Imgs/`, `media/`) and saves too? Default: **games only** in tanda A (D16); art with the library art store, saves with block 5.
- **Q4.** One library only, or allow several (e.g. «Retro» and «Moderno»)? Default: **one** (D4); the database already allows more.
- **Q5.** In copy mode, games already in the library are only reported. Should a «better copy» from the source (e.g. a verified dump replacing a bad one) be offered as a replacement? Default: **only reported** (D14); replacement belongs with integrity (tanda D).
- **Q6.** Copy imports leave licence files (`.rap`, `.rif`, `.tik`, `work.bin`…) in the source, because Organizar never copies a licence (game folders D17). Should an import copy them beside their game? Default: **no**, they stay in the source and the result says so.

## 15. Tasks (granular conventional commits, `git push` after each)

The implementation plan ([`../plans/2026-12-18-library-a.md`](../plans/2026-12-18-library-a.md)) splits these into TDD tasks.

1. `build(core): add the uuid crate for library ids`
2. `feat(core): add volume identity with Windows volume GUIDs and a resolver trait`
3. `feat(core): add the library database with schema v1, backups and restore`
4. `feat(core): create a library with validated roots and resolve root states`
5. `feat(core): sync and load root snapshots with stable game ids`
6. `feat(organize): descend sorted system folders for imports`
7. `feat(organize): carry an import tag from the plan into the journal`
8. `feat(core): import preset over organise with copy by default`
9. `feat(cli): add library create, list, status, add-root, scan and import`
10. `feat(app): library commands, offline snapshot views and import hooks`
11. `feat(ui): library types, backend and mock`
12. `feat(ui): redesign Inicio around the library with devices and other folders`
13. `feat(ui): create library form and root states`
14. `feat(ui): import preset in Organizar and offline banner in the library`
15. `docs: ADR 0012, desktop-app and organize docs, TODO and tracker`

## 16. Sources

- Playnite: [adding emulated games](https://api.playnite.link/docs/manual/features/emulationSupport/addingEmulatedGames.html), [emulation overview](https://api.playnite.link/docs/manual/features/emulationSupport/emulationSupportOverview.html), [comparison with other software](https://api.playnite.link/docs/manual/gettingStarted/comparisonWithOtherSoftware.html).
- LaunchBox: [managing game files, folders and paths](https://feedback.launchbox-app.com/help/articles/3760208-managing-game-files-folders-and-paths), [choosing the right way to import](https://feedback.launchbox-app.com/help/articles/7016587-choosing-the-right-way-to-import-your-games), [single platform imports](https://feedback.launchbox-app.com/help/articles/9487759-single-platform-imports), [forum: move or copy prompt missing](https://forums.launchbox-app.com/topic/82106-would-you-like-to-move-or-copy-the-files-not-showing-anymore).
- RomM: [folder structure 4.9.2](https://docs.romm.app/4.9.2/getting-started/folder-structure/), [repository](https://github.com/rommapp/romm/).
- ES-DE: [user guide](https://gitlab.com/es-de/emulationstation-de/-/blob/master/USERGUIDE.md).
- Batocera: [adding games and BIOS](https://wiki.batocera.org/add_games_bios).
- Windows: [`GetVolumeNameForVolumeMountPointW`](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumenameforvolumemountpointw), [`GetVolumePathNameW`](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumepathnamew).
- SQLite: [WAL](https://www.sqlite.org/wal.html), [`VACUUM INTO`](https://www.sqlite.org/lang_vacuum.html#vacuuminto).
- Code read for this spec: `crates/coverly-core/src/volumes.rs`, `paths.rs` (`AppDirs`), `cache/mod.rs`, `scan/mod.rs` (`LibraryScan`, `RomEntry`), `profiles/fit.rs` (`fit_to_root`), `organize/{plan,apply,walk,target,extract}.rs` (`OrganizeOptions`, `WalkOptions`, `TransferMode`, `PlanWarning`, `move_licence`, `DEFAULT_COMPANION_EXTS`), `write/mod.rs` (`JobKind`, `JobMeta`, `Line::Header`, `new_job_id`), `settings/{model,apply}.rs` (`RecentLibrary`, `OrganizeDedupeMode`, `Settings::data_dir`), `profiles/builtin.rs` (`LIBRARY_PROFILE_ID`); `crates/coverly-cli/src/{main,settings,undo,organize}.rs`; `src-tauri/src/{state,ipc,error}.rs`, `library/{mod,view}.rs` (`open_session`, `LibraryView`, `ArtMarks`), `organize/view.rs` (`OrganizeRequest`); `src/screens/StartScreen.tsx`, `src/stores/navStore.ts` (`OrganizeLaunch`), `src/ipc/{backend,errors,tauriBackend}.ts`, `src/i18n/core.ts`; `docs/04-architecture/desktop-app.md`; the art track's spec on `origin/feat/art-slots-sgdb` (`2026-12-18-art-slots-design.md`, D18, D20).

## 17. Self-review

- **Placeholders**: none; every command, table, key and test named above is concrete. Copy for every new string is in §8.6.
- **Contradictions checked**: copy default (D13) vs the user's duplicates setting (D14 overrides only in copy mode); «roots across volumes» (D5) vs single-root browsing (D19: the model and Inicio cover every root, browsing is per root); «no writes when creating» (D7) vs backups (written only in the app's data dir); offline view (D20) vs «actions need files» (disabled with a reason, never attempted).
- **Ambiguities resolved**: root = folder holding system folders (D8); what «device» means in tanda A (a connected volume, D15/§6); what is imported (D16); what happens to recents (D18); how the second library is refused (D4).
- **Scope**: nothing from tandas B–D or block 4 is promised; the art track's enum is untouched.
- **Adversarial review (2026-12-18, before the plan).** Checked every named file, function and type against `main` at `5fe10387` and fixed: the database location (the platform data dir, not `safety.backup_dir`, D1); folder picking (the webview's picker, there is no Rust `pick_folder`, §7.2); licences in copy mode (never copied, D16, Q6); companions and save folders (D16); the import tag's path (plan → `JobMeta`, D23); `descend_sorted` needing an `OrganizeOptions` field and the card's art folders (D15); the snapshot input (core `LibraryScan` + `fit_to_root`, not the app's view types, §5.5) and a concrete skip rule; the offline view not touching `ArtMark` (the art track changes it, D20); the missing id generator (`uuid`, D22); `start_import` folded into `organize_plan` (D23); nested i18n keys and missing copy (§8.6); the dev port (1431 belongs to another project); the gates (`make check` lacks the notices check); `imports.root_id` blocking root removal (now `ON DELETE SET NULL`).
