# Devices: compare the library with a handheld and sync it

- **Date:** 2026-12-22. Revised the same day with Miguel's answers (§20)
- **Branch:** `feat/devices` (documents only; no code yet)
- **Scope:** all of block 4 of [TODO.md](../../../TODO.md) («Sincronizar con dispositivos»), plus the RetroAchievements rule that [TRACKER.md](../../TRACKER.md) leaves for this block. Saves are block 5: this spec keeps their place and designs nothing else about them.
- **Reads:** [what exists in the code](../../02-research/devices-code-map.md), [how other programs do it](../../02-research/devices-sync-ux.md), [what each frontend expects](../../02-research/devices-storage-layouts.md), [his three consoles](../../02-research/devices-consoles.md), [the file on the card](../../02-research/devices-card-index.md), [the cable with ADB](../../02-research/devices-adb.md), [the cable with MTP](../../02-research/devices-android-access.md), and the [storage spec](2026-12-22-storage-design.md) (S1–S31), whose safety rules apply here. Its rule for telling disks apart is made stricter (§4).
- **Plan of the first tanda:** [2026-12-22-devices-1.md](../plans/2026-12-22-devices-1.md)
- **Written against:** `main` at `0e09bd79`, with PR #83 and PR #84 merged. Names marked **new** do not exist; the types and functions of §2 and of the plan were looked up there on 2026-12-22, and they exist. Checked again on 2026-12-24 at `3e5e643e`, with PRs #83 to #88 merged: the storage fixes brought `Disks`, `is_whole` and `VolumeResolver::serial`, and the schema is still 7.
- **Not tested on hardware.** Nothing here has been tried on a console, a card or a phone. The external facts live in the research documents with their URL and reading date; the few repeated here link to them.

## 1. What the user gets

Miguel has a library and three handhelds. He connects one, by its card or with a cable, and Coverly says, game by game, what is on both sides, what is only on one, and what is a different version. He chooses once what each console carries, sees whether it fits, and presses one button to copy. He can choose one game at a time or hundreds at once. Nothing on the card is deleted or replaced without its own confirmation, and what Coverly did can be undone. What Coverly is not sure about, it says or asks.

Words used in the app: **dispositivo** (a console or card the user added), **qué se lleva** (the choice), **comparar** (read only), **copiar** (add files), **quitar** (remove from the device), **ficha** (the small file Coverly keeps on the card). «Sincronizar» names the area, never a button, because it does not say what will happen.

### Tandas

Each one can be merged alone and is useful alone. They are listed in the order of work. Nothing removes or replaces a file of the user's on a device until C2. In this document «A», «C1» and «D» without a number after them mean their two halves together; «from C1» means from C1a.

| Tanda | What it adds | Writes on the device? | Useful alone because |
|---|---|---|---|
| **0. Trials** | Two scripts for Miguel, outside the app: one analyses his cards, one tries the cable (§16.2) | The first, nothing. The second, one test folder | They answer what no document can |
| **A1. Devices and comparison** | Add a card or folder, nickname, icon, profile, recognition, comparison and its view, CLI, with what the database remembers | **No, nothing at all** | Answers «what do I have there?» |
| **A2. The card's own file** | `.coverly`: write, read, update, delete; its clues for the identity | **Only Coverly's own file** (V10), and nothing if the user says no | A second computer knows the card and does not read it whole |
| **B1. Correct frontends** | ROM and art folder tables, formats, Knulli and Android Anbernics apart, playlists, move misplaced covers | No (only today's fills change) | Today's fills go to the right folder |
| **B2. Choose** | Which games go, followed collections; updates, DLC and cover for all or game by game; space | No | Answers «does it fit?» |
| **C1a. Copy games** | Add games; undo, pause, continue at the same place, eject | Yes, only adds | The main use |
| **C1b. Copy the rest** | Covers and list entries, archives with a licence inside, continue at another path | Yes, only adds | The games look right on the console |
| **E. Android by cable, reading** | Connect in debug mode, recognise, compare | Only Coverly's own file | No need to take the card out; reaches the internal memory |
| **F. Android by cable, copying** | What C1 does, with its own record of steps | Yes, only adds | Games and ES-DE's covers in one go |
| **B3. Choose, in detail** | System level, single mods and extras, templates | No | Fine control |
| **C2. Change and remove** | Another version, remove, RetroAchievements rule; by card and by cable | Yes | Making room, updating |
| **D1. Bring back, both ways** | Import, conflicts, both directions in one preview | Yes | A game of one console reaches the library |
| **D2. Several devices and cards** | Second card, joining two devices, overview, library filter, devices in the library export | No, beyond what D1 does | Two consoles, one library |
| **G. Android by cable without debug mode** | MTP: reading first, then copying | Yes, at the end | For whoever does not want debug mode |

**Where the cable goes, and why there.** It was in the last two tandas. It moves up, right after C1, because, as sold, two of Miguel's three consoles run Android ([consoles](../../02-research/devices-consoles.md) §2; to be confirmed with his cards) and because he asked for it. It does not go earlier for two reasons. Copying by cable is C1's plan with another way of writing, so building it first would mean building it twice. And the order he approved starts with the cards. What does start now is the **trial** of the cable, before or beside tanda A, so that a console that refuses is known while it is still cheap. E needs only A1, so if the trial goes well and Miguel wants to look at a console by cable sooner, E can go before B1 without changing anything else.

Everything after F works on both routes from the start.

E does not start until the cable trial has passed on at least one Android console, and starts with that one. If both fail, §16.2 says what comes next, and the card reader still carries the **games**. It does not always carry the art: ES-DE and RetroArch on Android keep it in internal memory by default (V18).

**Why A, C1 and D are split.** Each was too much to review as one. A1 is what Miguel can use first and writes nothing on a card. C1a is the first copy, and does not wait for covers or for a card that changes its path.

Until D2, each card is one device. A console with two, as the RG SP can be, is added as two devices, and the window says so and proposes «Mi Anbernic, tarjeta 1» and «tarjeta 2» (11.2). Until they are joined in D2, a game that is on the other one is marked «Está en Mi Anbernic, tarjeta 2», so it is not copied twice without noticing. An Android console by cable is the exception: from E it brings its internal memory and its card together.

### Every open task of block 4, and where it goes

| Task in TODO.md | Tanda | Section |
|---|---|---|
| Add a device: path | A1 | §3, §11.2 |
| Add a device: Android over USB-C | E (debug mode), G (without) | §12 |
| Nickname, only in Coverly | A | V3 |
| Icon | A | V4 |
| Recognise it again (volume, own file, USB id) | A1 (volume, content), A2 (own file), E | §4; V38 |
| Profile per device, detected and corrected by hand | A | V5 |
| Where it keeps saves | A stores the folder, block 5 uses it | V6 |
| Android over MTP, permissions per system | G; permissions from E | §12, V39, V50 |
| Alternatives: SMB, WebDAV, ADB | Decided: ADB is the main cable route (E, F); a shared folder already mounted works in A; no SMB or WebDAV client | V37, V41 |
| Three inherited levels, matrix, back to inherited | B2 (device, game), B3 (system, full matrix) | §6, §11.5 |
| Single items (this DLC, that update), alone or in bulk | B2 (updates, DLC), B3 (mods, extras) | V23, V48 |
| Space per choice, warning | B2 | V25 |
| Respect what the emulator can use | B2 | V24 |
| Choice kept by identity | A, B2 | §3 |
| Templates | B3 | V26 |
| Compare by content | A | §5 |
| Differences view | A | §11.3 |
| Choose by collection, system or game | B2, B3 | V21 |
| Copy in the device's format, art, game lists, conversion | C1; F by cable | §7 |
| Bring back device-only games | D | §9.1 |
| Direction, conflicts, no deletion without confirmation, undo, history | C1, C2, D | §8, §9 |
| Several devices at a glance | D | §9.3 |
| RetroAchievements rule | C2 | V31 |
| Art of updates and DLC on the device (left by 2.1, `Profile.child_art`) | Decided: only the game's own art is copied. No built-in profile shows the other. It is copied when a profile has `child_art` on | V28 |

## 2. What the code has today

Verified in the merged tree. Paths are under `crates/coverly-core/src/` unless they start otherwise.

| Piece | Where | Use here |
|---|---|---|
| Volume identity | `volumes/mod.rs`: `VolumeIdentity`, `VolumeResolver`, `OsVolumeResolver`, `mounted_volumes`; `volumes/watch.rs`: `MountWatcher` | As is |
| Telling two disks without an identity apart | `library/job_disks.rs`: `same_time`, `is_there`, the 80 % rule (private) | The time rule and the figures; **not** its verdict (below) |
| Reading a folder of games | `scan/mod.rs`: `scan_library`; `library/snapshot.rs`: `ScannedRoot::from_scan` | With a listing of our own beside it (V11) |
| Same game, other version, other format | `dedupe/keys.rs`: `ExactKey`, `VersionKey`, `FormatKey` | Types and rules; not `level_one` (below) |
| Copying with a journal | `organize/plan.rs`: `OrganizePlan`; `organize/apply.rs`: `apply_organize`, `resume_organize`, `gate`; `write/mod.rs`: `Writer`, `undo_group_with` | The engine, with a new plan builder and stricter rules (V34) |
| Building a plan from database rows | `library/moves.rs`: `plan_leg` (private), `check_place` | The model to follow |
| Where each file goes for an emulator | `translate/mod.rs`: `translate`, `TranslateScope::Full` | As is |
| Frontends | `profiles/`: `Profile`, `detect`, `system_folder`, `render` | Tables completed in B1 |
| Art and game lists | `library/art_store.rs`: `chosen_art`; `image/mod.rs`: `process_image`; `gamelist.rs`: `merge`, `remove_games` | As is |
| Sizes by part | `library/sizes.rs`: `Part`, `game_parts` table | As is |
| Import | `library/import.rs`: `preset`, `check_source`; `OrganizeOptions::only` | With an option to leave saves (V36) |
| Licences | `consoles/mod.rs`: `is_key_material` | Behind a stricter rule (V35) |

What is missing or does not serve:

1. **`level_one` cannot compare a card.** It groups files by size and then hashes them whole. Between a library and its copy on a card nearly every file has a twin, so it would read both sides from end to end.
2. **`games.title_id` and `games.content_key` are always empty after a scan** (`snapshot.rs` stores `None`). This block does not fill them: `sync` uses `content_key` to follow a moved game, and evidence that only covers the start of a file must not feed that.
3. **`translate` needs a `MasterGame`,** and today it is only built from a survey of folders. Building it from library rows is new.
4. **The folder tables are incomplete.** `SYSTEM_FOLDERS` in `profiles/builtin.rs` has no row for the systems older than the batches (`a2600`, `gw`, `neocd`, `lynx`, `wonderswan`…), so `system_folder` falls back to Coverly's id. ES-DE, Batocera and Knulli do not know those folders. ES-DE and muOS art slots also render Coverly's id.
5. **`transfer::copy_dir` copies everything in a folder,** licences and saves included. It is never used here.
6. **A paused organise job cannot continue if the disk returns at another path** (V34). `rebase_journal` also refuses a journal whose root is not the card, which is every removal.
7. **There is no code for any cable,** ADB or MTP, and `Writer`, `OrganizePlan` and the undo work only on paths.
8. **The scan hides read errors inside a folder game.** `files_below` returns silently when a folder cannot be listed, and `meta_size_mtime` gives size 0 and date 0.
9. **Undo trusts size and date.** `matches_fp` in `write/undo_organize.rs` compares the checksum only when the date changed.
10. **`check_job_disks` accepts a look-alike.** A strong id is accepted without looking at any file, an empty card is accepted when the journal's sample was empty, and two cards with the same games both pass.
11. **`prune_jobs_at` decides a whole group by its newest journal,** and a fill is kept only while it is among the newest 10.
12. **`is_key_material` misses copies.** `prod.keys.txt`, `prod.keys.bak` and `prod (1).keys` are not recognised, and `organize/extract.rs` does not look for licences inside an archive.
13. **The import carries saves.** `is_companion` in `organize/walk.rs` counts them as part of their game.
14. **A `.cue` or `.m3u` can name any path.** `scan/multifile.rs` follows absolute paths and `..` without a limit.
15. **Every scan opens the same files again:** each sheet (`read_text` in `scan/multifile.rs`) and the small files that tell a folder game (`identify_dir_on_disk`). It keeps no memory of the last time.
16. **Nothing ejects a disk.** The app never asks the system to do it.

## 3. Data

**V1. Devices have their own tables; a device is never a row of `roots`.** A root is part of the library: its games count in totals, duplicates and collections. A device's copy is not one more game.

**V2. A device has one or more storages** (`device_storages`), each with its own read, its own «missing» and its own completeness. Nothing is «of the device» that is really of one card. The interface offers one storage until tanda D2 (V42), except by cable, where a console shows its internal memory and its card from E.

**V3. The nickname lives only in Coverly.** The volume, folder and console are never renamed. The volume label is proposed as the first name.

**V4. The icon is any id `SystemIcon` accepts, or `handheld`** (**new** asset of the same pack style). When the profile names no console, `handheld` is the default.

**V5. The profile is detected and can always be corrected.** Detection is `detect` plus a table of **markers**: files or folders that only one firmware has, with their sources in the [layouts dossier](../../02-research/devices-storage-layouts.md) (§10). It includes the ES-DE marks that live in the ROM folder (`systems.txt`, `<system>/systeminfo.txt`), because its `ES-DE` folder is often in internal memory. `detect_with_fallback` is **not** used: with system folders and no marker it answers Anbernic stock, which would be a guess. An `Android` folder at the root says only that the card was used in an Android console: it is shown as a reason to choose ES-DE, RetroArch or «Anbernic con Android», and never as Anbernic stock. No marker means «No sabemos qué usa». Two markers that disagree mean «No estamos seguros». In both cases the user chooses. The user can also correct, per system, whether it is accepted, its folder and its emulator (`device_systems`).

**«Anbernic» is not one profile.** The RG SP runs Linux and the RG Rotate runs Android 12, as sold ([maker, RG SP](https://win.anbernic.com/product/749.html), [maker, RG Rotate](https://win.anbernic.com/product/699.html), read 2026-12-22). `anbernic-stock` is shown as «Anbernic (Linux, de fábrica)» and describes only the first kind. The second gets its own profile, `anbernic-android`, **from A1 and for reading only** (V19), so that the RG Rotate can be added from the first day.

A console card can show several disks. A partition with boot marks (label `BATOCERA`, `boot/knulli.board`, `knulli-boot.conf`, or a small one with `bootlogo.bmp` and no system folder) is listed without a button: «Es la partición de arranque. Los juegos están en otra».

**V6. The saves folder is shown and stored, nothing more.** `device_places` has the roles `saves` and `states`. Until block 5 no code opens, copies or lists files there, and the interface says so.

### Schema v8

PR #83 leaves the schema at 6 and PR #84 at 7; this is the next one. It holds only what tanda A1 uses. Each later tanda adds its tables in its own version, so that nothing is fixed before it is tried. All tables are new and no existing data changes.

```sql
-- A device of the user: a console or a card, by the name they give it.
CREATE TABLE IF NOT EXISTS devices (
  id             TEXT PRIMARY KEY,
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  position       INTEGER NOT NULL,
  nickname       TEXT NOT NULL,
  icon           TEXT NOT NULL,             -- a SystemIcon id or 'handheld'
  profile_id     TEXT NOT NULL,
  added_at       INTEGER NOT NULL
);

-- Each card or folder of it. The path is never the identity (V7).
CREATE TABLE IF NOT EXISTS device_storages (
  id             TEXT PRIMARY KEY,
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  position       INTEGER NOT NULL,
  kind           TEXT NOT NULL CHECK (kind IN ('path','adb','mtp')),
  volume_id      TEXT NOT NULL,
  volume_weak    INTEGER NOT NULL,
  volume_shared  INTEGER NOT NULL DEFAULT 0, -- a clone was seen: always ask
  volume_serial  INTEGER,                   -- the volume's own number, when the system gives one (V7)
  volume_label   TEXT,                      -- these, disk_total and fat32: as the computer sees it (V7)
  rel_path       TEXT NOT NULL,             -- from the volume's root
  last_path      TEXT NOT NULL,             -- shown, never trusted
  sample_json    TEXT NOT NULL DEFAULT '[]', -- up to 64 game files (V7)
  before_json    TEXT,                      -- the last sure read (V7)
  apart_ok       INTEGER NOT NULL DEFAULT 0, -- looks like the library, is not (V9)
  disk_total     INTEGER,
  disk_free      INTEGER,
  fat32          INTEGER,
  last_seen_at   INTEGER,
  last_read_at   INTEGER,                   -- last COMPLETE read
  links_json     TEXT NOT NULL DEFAULT '[]', -- links it went past (V11)
  paired_from    INTEGER,                   -- what its games were compared from (V13)
  said_json      TEXT,                      -- pairs made by hand since an answer (V7)
  UNIQUE (device_id, position)
);

-- The folders it uses. 'saves' and 'states' are stored for block 5 and
-- nothing reads or writes inside them before it.
CREATE TABLE IF NOT EXISTS device_places (
  storage_id     TEXT NOT NULL REFERENCES device_storages(id) ON DELETE CASCADE,
  role           TEXT NOT NULL CHECK (role IN
                   ('roms','art','gamelists','emulator-data','saves','states')),
  emulator       TEXT NOT NULL DEFAULT '',
  rel_path       TEXT NOT NULL,
  by_user        INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (storage_id, role, emulator)
);

-- What the user corrected per system. No row: what the profile says.
CREATE TABLE IF NOT EXISTS device_systems (
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  system_id      TEXT NOT NULL,
  accepted       INTEGER,
  emulator       TEXT,
  folder         TEXT,
  PRIMARY KEY (device_id, system_id)
);

-- What was on it at the last complete read.
CREATE TABLE IF NOT EXISTS device_games (
  id             TEXT PRIMARY KEY,
  storage_id     TEXT NOT NULL REFERENCES device_storages(id) ON DELETE CASCADE,
  system_id      TEXT NOT NULL,
  title          TEXT NOT NULL,
  rel_path       TEXT NOT NULL,
  kind           TEXT NOT NULL,
  odd_sheet      INTEGER NOT NULL DEFAULT 0, -- a sheet names files it should not (V11)
  game_id        TEXT REFERENCES games(id) ON DELETE SET NULL,
  relation       TEXT CHECK (relation IN
                   ('same','other-version','other-format','unsure')),
  proof          TEXT CHECK (proof IN ('full','prefix','declared','title')),
  whole          TEXT CHECK (whole IN       -- V51. NULL: unknown
                   ('yes','no-library','no-device','no-both')),
  by_user        INTEGER NOT NULL DEFAULT 0, -- the user paired or split it
  facts          INTEGER,                   -- what relation, proof and whole were said of (V13)
  first_seen_at  INTEGER NOT NULL,
  missing_since  INTEGER,
  UNIQUE (storage_id, rel_path)
);
CREATE INDEX IF NOT EXISTS device_games_game ON device_games (game_id);

-- A disc shared by two playlists has a row for each game.
CREATE TABLE IF NOT EXISTS device_files (
  id             INTEGER PRIMARY KEY,
  device_game_id TEXT NOT NULL REFERENCES device_games(id) ON DELETE CASCADE,
  rel_path       TEXT NOT NULL,             -- from the storage
  role           TEXT NOT NULL,             -- the roles of files.role
  size           INTEGER NOT NULL,
  mtime_ns       INTEGER NOT NULL,
  evidence_json  TEXT,                      -- V12, valid for size + mtime
  UNIQUE (device_game_id, rel_path)
);

-- The same evidence for the library's own files.
CREATE TABLE IF NOT EXISTS file_evidence (
  root_id        TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
  rel_path       TEXT NOT NULL,
  size           INTEGER NOT NULL,
  mtime_ns       INTEGER NOT NULL,
  evidence_json  TEXT NOT NULL,
  PRIMARY KEY (root_id, rel_path)
);
```

### Tables of later tandas

Drafts; each one is settled in its tanda.

```sql
-- A2, schema v9: a library opened with a build of main already has v8.
-- The card's own file (V10). 'ask': added before A2, still to be asked.
ALTER TABLE device_storages ADD COLUMN card_file TEXT NOT NULL DEFAULT 'ask'
  CHECK (card_file IN ('ask','on','off'));
ALTER TABLE device_storages ADD COLUMN card_id TEXT;           -- the id in its card.coverly
ALTER TABLE device_storages ADD COLUMN card_shared INTEGER NOT NULL DEFAULT 0; -- that id was seen in two cards
ALTER TABLE device_storages ADD COLUMN card_index TEXT;        -- last index this computer wrote or used:
                                                               -- number, SHA-1 and ancestors, as JSON
ALTER TABLE device_files ADD COLUMN evidence_from TEXT NOT NULL DEFAULT 'read'
  CHECK (evidence_from IN ('read','card'));                    -- V47
-- E. A storage can be reached by more than one route (V9).
CREATE TABLE IF NOT EXISTS device_routes (
  storage_id     TEXT NOT NULL REFERENCES device_storages(id) ON DELETE CASCADE,
  kind           TEXT NOT NULL CHECK (kind IN ('adb','mtp')),
  console_hash   TEXT NOT NULL,             -- salted hash of the serial number
  volume         TEXT NOT NULL,             -- 'internal' or the card's id as Android shows it
  disk_total     INTEGER,                   -- as this route shows them, never against the reader's
  fat32          INTEGER,
  rel_path       TEXT NOT NULL,
  PRIMARY KEY (storage_id, kind)
);
-- B2. Does this game go? Apart from the exceptions on parts (V21).
CREATE TABLE IF NOT EXISTS device_picks (
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  take           INTEGER NOT NULL CHECK (take IN (0, 1)),
  as_is          INTEGER NOT NULL DEFAULT 0, -- was already there: do not complete it unasked
  PRIMARY KEY (device_id, game_id)
);
-- B2 for the device and the game, B3 for the system. No row: inherited.
CREATE TABLE IF NOT EXISTS device_rules (
  id             INTEGER PRIMARY KEY,
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  system_id      TEXT,
  game_id        TEXT REFERENCES games(id) ON DELETE CASCADE,
  part           TEXT NOT NULL,             -- V22
  take           INTEGER NOT NULL CHECK (take IN (0, 1)),
  CHECK (system_id IS NULL OR game_id IS NULL)
);
CREATE UNIQUE INDEX IF NOT EXISTS device_rules_scope ON device_rules
  (device_id, COALESCE(system_id, ''), COALESCE(game_id, ''), part);
CREATE TABLE IF NOT EXISTS device_collections (
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  collection_id  TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
  PRIMARY KEY (device_id, collection_id)
);
-- C1. What Coverly left there, and what is not copied again unasked (V29).
CREATE TABLE IF NOT EXISTS device_left (
  storage_id     TEXT NOT NULL REFERENCES device_storages(id) ON DELETE CASCADE,
  rel_path       TEXT NOT NULL,
  game_id        TEXT REFERENCES games(id) ON DELETE SET NULL,
  part           TEXT NOT NULL,             -- 'art' included
  size           INTEGER NOT NULL,
  mtime_ns       INTEGER NOT NULL,
  crc32          TEXT NOT NULL,
  sha1           TEXT NOT NULL,             -- both worked out in the same pass, by any route (V40)
  verified       INTEGER NOT NULL,          -- 0: only its size was checked (MTP, V50), or not read back yet
  job            TEXT NOT NULL,             -- to read some of them again later (V32)
  PRIMARY KEY (storage_id, rel_path)
);
CREATE TABLE IF NOT EXISTS device_held (
  storage_id     TEXT NOT NULL REFERENCES device_storages(id) ON DELETE CASCADE,
  game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  since          INTEGER NOT NULL,
  PRIMARY KEY (storage_id, game_id)
);
-- B2 for updates and DLC, B3 for mods and extras. By its path inside the game.
CREATE TABLE IF NOT EXISTS device_item_rules (
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  item           TEXT NOT NULL,
  take           INTEGER NOT NULL CHECK (take IN (0, 1)),
  PRIMARY KEY (device_id, game_id, item)
);
CREATE TABLE IF NOT EXISTS device_templates (
  id             TEXT PRIMARY KEY,
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  name           TEXT NOT NULL,
  rules_json     TEXT NOT NULL
);
-- C2. V31, off by default.
ALTER TABLE devices ADD COLUMN prefer_ra INTEGER NOT NULL DEFAULT 0;
-- D2. Folders that no system claims, at the last read. NULL: a read from before.
ALTER TABLE device_storages ADD COLUMN folders_json TEXT;
```

Rules around them:

- Every table and index name joins `KNOWN_TABLES` in `library/export.rs`, or importing a library would refuse the file.
- All rows of one read are written in one transaction, in batches.
- `evidence_json` holds a list of `Evidence` (**new**, §5) and is ignored when size or date differ from the row's.
- `evidence_from = 'card'` (A2) means that Coverly took it from the card's own file and did not read it here. It becomes `read` when this computer reads the file.
- **Which sum each route compares:** by reader, `crc32` with the size, as the rest of Coverly; by cable, `sha256`, which the console works out itself. A game copied by one route can then be undone or removed by the other. With neither sum available, the file stays.
- An unknown kind of evidence in `evidence_json` is skipped, not an error, so that a later tanda can add one.
- An older Coverly cannot open a v8 library; that is how `SCHEMA_VERSION` works today.
- Every path read from these tables passes `stays_inside` each time a path is built from it, not only when it is stored.

**V43. Devices do not travel in the library export.** The file may be shared, and these tables hold a nickname, a volume id, a card id and paths with the user's name. The exported copy leaves out every device row and `file_evidence`, and is compacted so that the deleted rows are not left inside. An imported file that brings device rows loses them before it is used. The import screen says «Tus dispositivos no viajan en este archivo. Añádelos otra vez». Tanda D adds a tick, off by default, that includes them without `last_path`, volume id or console hash. The card id does travel then: it is random, and it lets the other computer recognise the card. A device imported that way is «sin confirmar»: it can be read, but nothing is written to it until the user points to its card on this computer. Its paths are all checked with `stays_inside`, and `device_left` is not imported.

**V44. Forgetting a device** deletes its rows and, by default, touches no file: «Se olvida el dispositivo. No se borra ningún juego». When it is connected and has Coverly's file, a tick, off at the start, offers «Borrar también la ficha de la tarjeta». It deletes only the names of V45. When it is not connected, the text says the file stays there and that it can be deleted by hand. By cable, forgetting also deletes the key of that console (V49). The question adds: «Si vas a dar o vender la tarjeta, borra también la ficha: guarda la lista de sus juegos». It is refused while it has a paused job, with «Continuar» and «Deshacer» first. If `devices-kept` holds files of it, the text says how many; they and their manifest stay reachable from Settings under the old nickname.

**Forgetting does not take the undo away.** Each journal carries what is needed to recognise its card (`JournalTag.device`: volume id, card id, size, file system, the sample of V8 and the nickname), and `resolve_storage` accepts that instead of a row. It lasts as long as the group is kept (V28). The history shows those jobs as «de un dispositivo olvidado».

## 4. Identity

**V7. No single clue says which card it is. One function weighs them against every stored storage.** `resolve_storage` (**new**, `devices/identity.rs`) is the only way to go from a stored storage to a path. Reading, planning, each journal, continuing and undoing all call it. The card id and everything about Coverly's own file arrive with tanda A2; without them the other clues decide, with the same table.

Clues:

- The volume id, when the volume has its own. It is one clue, not a verdict: a card copied sector by sector has the same one.
- The volume's own number (`VolumeResolver::serial`), when the system gives one. On Windows the id of a removable drive may be that of the reader's slot, the same for every card put in it. So when both numbers are known, they decide whether the id is the same: different numbers are different ids.
- The **sample**: up to 64 game files with path, size and date, stored at the last sure read. Dates use the tolerance of `same_time` in `job_disks.rs`. At least 3 files must be found, and at least 80 % of the sample.
- The size of the volume and whether it is FAT32. A different total size rules a storage out, when both were read by the same route.
- The **card id**, the random number in Coverly's own file (V10), when it is there. It is stronger than the volume id between computers and between routes, because every one of them reads the same number. It is still one clue: a file can be copied. The disk's own partition id is not used at all, because it comes with the firmware's image and different consoles share it ([consoles](../../02-research/devices-consoles.md) §2.2).

**An id contradicts** when it is known on both sides, was read by the same route, and is different. An id that one side lacks contradicts nothing.

**The volume's own id, its size and its file system are compared only within one route.** The same FAT card gives `uuid:B4ED46A1-…` on macOS, `6C2A-1618` through Android, and another size or file system may come through Android's storage layer ([ADB dossier](../../02-research/devices-adb.md) §10, the last part not confirmed). So a storage keeps one set of these per route: the reader's in `device_storages`, the cable's in `device_routes`. When a storage is seen for the first time by another route, only the card id and the sample decide, and the only question is the one of V9.

The connected place is scored against **all** stored storages, connected or not.

| What is found | What Coverly does |
|---|---|
| One storage reaches 80 %, no other comes within 20 points, and no id contradicts it. When its volume id is the card's and no other mounted volume has it, a storage whose own id contradicts the card's is no rival | Recognised, no question |
| A storage reaches 80 %, but its volume id and the card's are both known and different, and no card id says it is the same | Ask: «Tiene los juegos de Mi Anbernic, pero es otra tarjeta, o la misma formateada» [Es otra] [Es la de Mi Anbernic]. Two cards filled with the same games end here. «Es otra» lasts while it is connected; adding it as a device ends the question for good |
| The storage had a card id; this card has no file and its volume has no id; the content agrees | Recognised for reading. It asks before the first write |
| The card id **and** the volume's own id both say the same storage, and it reaches 80 %, or both its sample and the card are empty | Recognised, even if another storage holds the same games |
| The card id says one storage, and the volume's own id is known and is another | Ask: «¿Es una copia de la tarjeta de Mi Anbernic?» [Es la misma] [Es una copia]. A file copied to a second card ends here |
| The card id says one storage, but the size or the file system noted in its file, by this same route, are not those of this card | Ask the same |
| Both copies of the index are good, and the newest is older than the one this computer remembers, or has the same number and other content | Ask: «Parece una copia antigua de Mi Anbernic» |
| The index is newer, but the one this computer remembers is not among its ancestors (V45) | Ask: «Parece una copia de Mi Anbernic usada en otro ordenador». A clone that moved ahead ends here |
| A storage had a card id and the card now has another | Ask, whatever the content says |
| Two storages reach 80 %, or the second is within 20 points, and the two ids do not settle it | Ask: «¿Es Mi Anbernic o Mi Ayaneo?» No answer is preselected |
| The volume id or the card id is known, but under 80 % of its sample is there | Ask: «Esta tarjeta ha cambiado mucho» (§8.3). Nothing is taken as deleted |
| The volume id says one storage and the content another | Ask |
| The volume id is marked `volume_shared`, and the card ids do not tell its storages apart | Ask every time, even with one card connected |
| The card has no games, or the stored sample is empty, and the two ids do not settle it | Ask, with its name and size shown: «Esta tarjeta está vacía. ¿Es la de Mi Anbernic?» |
| Nothing known | A disk that can be added |

- When a row that asks and one that recognises both apply, Coverly asks.
- **A card id alone never settles anything.** If the volume has no id of its own, the content must agree too, and a second storage with the same games still makes Coverly ask.
- **No file on the card is a normal case,** not a sign of a new, empty or different card. The other clues decide.
- `volume_shared` is set on every storage with that volume id or card id when two mounted volumes have it at once (macOS gives the second one an id made up on the spot, which Coverly takes as no identity: there the content asks instead), or when a card is added whose id belongs to another device. Adding it asks «¿Es una copia de esa tarjeta?». After «Es una copia», the new card gets a file and a card id of its own at the next allowed write, over the copied one. From then on the card ids differ, and Coverly stops asking.
- **An answer lasts while that card stays mounted.** The app forgets it when the volume disappears from the mounted list, and the command line asks for it in each command. Before each use the content is compared with what it was when the user answered.
- **An answer that is not confirmed only allows reading.** The preview of the first write (11.4, 11.6) asks once more, with the name, the size and three games that are on the card: «Vas a escribir en esta tarjeta. ¿Es Mi Anbernic?» [Sí, es esta] [No]. Accepting it confirms the answer. «No era esta tarjeta» exists only until then, so it never leaves a job under the wrong storage.
- **What the sample holds.** Only files that belong to a recognised game, inside the system folders. Licences, saves and anything unrecognised never enter it, so a card that also has photos or documents leaves no trace of them. Files that no other stored storage has are taken first, because they are the ones that tell two cards apart.
- **When it is replaced.** After a complete read of a card recognised without a question. After a read that followed an answer, the previous sample and rows are kept in `before_json` and nothing is marked as missing or held. «No era esta tarjeta» puts them back. So does the next recognition without a question: the sample is still the one of before the answer, so the card that matches it by itself is the right one, whatever was answered. They are restored when it is recognised, before it is read, so that the table never has the games of another card, and what is missing is counted against them. The answer may have been right, so a pair the user made by hand since then stays when its files are on this card too, and wins over an older one of the same file or of the same game of the library (`said_json` keeps them until that read ends). They are dropped only when the user confirms «Sí, es esta». «No era esta tarjeta» denies a card only if it was taken for this one by an answer, never one that is recognised by itself.
- On Windows the volume id is assigned by that computer, so on another PC the card id and the content answer.

A twin that Coverly has never seen, such as a full copy of a card kept in a drawer, cannot be told apart until one of the two is used: then its index is older than the remembered one, or comes from another branch, and Coverly asks. §17 lists what limits the damage.

**V8. Identity is checked again before each write:** when the plan is made, before each journal, on continuing and on undoing. `check_job_disks` is not enough (§2), so device journals carry the device and storage ids and go through `resolve_storage`. A plan belongs to one mount: if the volume left since the preview, identity is resolved again and the plan is shown again. A mount path, a drive letter or a folder number never identify a device, because FAT gives the same numbers on every card.

**And inside a journal, at every file.** A mount folder can stay after the card leaves, and is then a folder of the system disk; another card can take its place in seconds. So when a journal opens, `StorageWatch` (**new**, in the core, so the command line has it too) keeps the volume's number and its identity. It compares both:

- before each file is created, renamed or deleted;
- after that file's last sync, and before it is noted as done.

If the volume has no identity of its own, the last file this job left there must also still be there with its size. Any difference pauses the job, and that file is **not** recorded. `Disks::still_there` in `write/disks.rs` is already the first half: it compares the volume's number; two cards can get the same number, so the identity is added.

This covers every write on the card: games, art, lists, moving misplaced covers (B1), temporaries and their cleaning, the card's own file at the end of a job, and «Borrar la ficha».

**Before continuing or undoing, the card must look as the job left it.** The files it copied must be there, and those it removed must be missing. If under 80 % are so, nothing is touched: «Este trabajo no se hizo en esta tarjeta, o ha cambiado mucho desde entonces» [Ver los archivos]. This is what stops an undo on a clone Coverly has never seen: the sample below cannot, because it is made of files the job did not touch.

- From the list the user can still ask for «Deshacer solo lo que coincide». It never touches a file that differs.
- **An item that needed no work does not make the job undone.** It stays pending and listed. The job is closed when every item was done, or when the user presses «Darlo por terminado».

For a job, the sample is made of files the job will **not** touch, and is stored in the journal. If they are fewer than 3, `resolve_storage` asks. After a removal the stored sample is made again, without what left. Otherwise, removing 60 of 120 games would make the right card fail its own undo.

**V9. The same place reached by two routes is one storage.** A folder cannot be added when:

- it is, holds, or is inside a library location (`check_source`);
- it is, or holds, the user's home folder or the root of the system volume;
- it is, holds, or is inside Coverly's data folder.

A folder inside the home folder is allowed.

Paths do not catch a network folder mounted twice. So the new place is also compared with each library location by content, **in both directions**: Coverly asks when 80 % of the location's sample is there, or when 80 % of the device's files, or of the files of any one of its system folders, are in the location. Files are matched by name, size and date, because a mount of `roms/SNES` alone has other paths. The question is «Esto parece tu biblioteca vista por otro camino. ¿Es otra carpeta?». Until the user says it is another one (`apart_ok`), it can be read but never written to.

It is not asked when both are **proven apart**: two volumes of this computer, neither on the network, each with its own known identity, and different. Without this, every card filled by copying from the library would get the question.

`apart_ok` is only an answer, and it can be wrong. It allows writing; it never allows deleting without a copy (V33). Before each removal, the card's file and the library's file are also checked not to be the same file, by device and file number and by link count, as the storage spec does (S30). If they may be, nothing is removed.

**A card reader and a cable to the same console are two routes to one storage.** If the card id or the sample matches, Coverly asks once «¿Es la misma tarjeta que Mi Ayaneo?» and keeps the route (`device_routes`) with what the volume shows there. A reader and a cable never write to it at the same time: one job per storage.

**V10. One small folder of Coverly's own, and nothing else** (from A2; A1 writes nothing at all). Miguel decided it on 2026-12-22: an identification file, «o lo que no pese mucho y que sirva para manejar todo lo que necesitamos y se actualice», because reading many games many times is very heavy. The folder is `.coverly`, at the root of the storage, never inside a system folder. In the interface it is «la ficha».

- It is created only when the user adds the device, with a tick that is on and can be turned off: «Guardar una ficha en la tarjeta». With it off, Coverly writes nothing of its own, and everything still works from its database. A device added with A1 is asked once, in one line of its screen: «Guardar una ficha para no leer todos los juegos cada vez» [Guardarla] [No].
- It can be deleted at any time, from Coverly or by hand. No game, choice or undo depends on it, and the console never needs it.
- Apart from it, only games, art and game list entries are written. While a file is being copied it has a temporary name, `.coverly-<job>-<n>.tmp`, and is renamed when it is complete. There is no trash or settings folder on the card.
- If a cut leaves a temporary behind, the next sure read lists it and offers to delete it, but only when its job id is one of this installation. Any other is left alone.
- **The promise is about Coverly, not about the computer.** macOS writes its own hidden files on a card a few seconds after mounting it, before Coverly knows it is there ([consoles](../../02-research/devices-consoles.md) §3, tried on disk images). No text says that the card «queda intacta».

### 4.1 The card's own file

Facts, sources and measurements: [devices-card-index](../../02-research/devices-card-index.md).

**V45. What it holds.**

```
<root of the storage>/.coverly/
  card.coverly      who the card is; written once, about 300 bytes
  index-a.coverly   what was on it, one copy
  index-b.coverly   the other copy
```

- **`card.coverly`** is readable text: format version, a random card id, the total size and file system when it was written and by which operating system (they are compared only with the same one, since each counts in its own way), and one sentence: «Hecho por Coverly para reconocer esta tarjeta y leerla más rápido. Puedes borrarlo; no se pierde ningún juego», also in English.
- **Each index** has one header line and a compressed body of JSON lines, one per file of a recognised game: path from the root, size, date, system, the folder of a folder game, evidence (V12) and the **day** it was read, without the time. The header has the format, the card id, a number that grows with each write, the sizes of the body and a SHA-1 of the header and the body, which finds damage and proves nothing about who wrote it. A file with a doubtful date (V15) is left out: it is read again anyway.
- **It carries its ancestors:** the numbers and SHA-1 of the last 64 indexes it comes from, about 3 KB. The computer keeps them too, so that a file made again after being deleted goes on from them. A computer accepts a newer index only when the one it remembers is in that list. Otherwise, or beyond those 64, it asks (V7).
- **Never in it:** the nickname, the name of the computer or the user, paths of the library, collections, the choice of what goes, saves, licences, BIOS files, anything not recognised, or serial numbers. A licence is not even listed by name.
- **It does hold the list of the games on the card,** and the screen says so. A game removed on the console stays in the list until the next «Comparar ahora» or job.
- **It is small.** With invented names: 52 KB for 1,000 files, 0.61 MB for 12,000 and 1.9 MB for 39,440, for each of the two copies: under 4 MB in all for the largest case this design is measured against. A copy that would pass 1.99 MB leaves out entries until it fits, and those files are read again elsewhere. The libraries it needs (`serde_json`, `flate2`, `sha1`) are already in the repo.
- If the card already has a `card.coverly` of another Coverly, such as Miguel's other computer, its id is kept and used. Two computers share one file.
- The ending `.coverly` is no game extension, and the folder is at the root because ES-DE shows hidden files by default. On Windows the folder gets the hidden attribute. The `._` twins macOS adds to these three files are cleaned.
- On an Android console the internal memory and the card are two storages, with one folder each.

**V46. When it is read and when it is written.** Reading is part of every connection. Writing needs something the user started.

| Moment | What is written |
|---|---|
| A card is connected and read by itself | **Nothing**, even if the read found changes |
| The device is added, with the tick on | The identity and the first index, when the first read ends |
| «Comparar ahora», when it ends whole and something changed | One index |
| Before a job that will write over or beside known paths | **Both** copies **without** those paths, and only if they had any |
| The end of a copy or an undo of one | One index, after the games are safely written and before «Ya puedes expulsar» |
| The end of a removal or a change of version | **Both** copies, so that no list names what left |
| Nothing changed | Nothing |

- What a read by itself learns is kept in the database, and goes to the card at the next allowed moment.
- **Never written** when the identity needed an answer that is still to be confirmed («Sí, es esta»), when the read was incomplete, while the question of the many missing games is open, on a place that looks like the library (V9), or on a boot partition. Each write goes through V8.
- **Never once per game.** One write of the index took 19 to 27 disk writes in the tests, so the wear is negligible.
- **How it is written.** The older of the two copies is written over, whole, with the next number; the system is asked to save it; then it is read back and its SHA-1 checked. The good copy is never touched, so a cut leaves one valid. When both must change, the second is written only after the first was read back.
- **Two computers are never merged by their clocks.** Before writing, both headers are read again. The valid copy with the highest number is the base, whoever wrote it. An older copy, or this computer's memory of another day, never brings back a path the base does not have. This is settled when reading: an index that is not the one this computer last wrote or used is taken into its database first, and there a file that the index does not have, or tells differently, becomes unknown and is read again. What is written is then what the database knows, and only if the base is still the one that was taken. An entry whose day is after tomorrow is ignored.
- **After a job that did not finish,** every path of its journal counts as unread, whatever the index or the database says.
- Failing to write it never makes a copy fail. The next connection reads more, and the device's menu says «La ficha no se pudo actualizar».

**V47. What it may decide, and what it never does.** It is a note, not a proof.

It may decide alone: that a file whose path, size and date match need not be opened **now** (V12), what to read first, and to add one clue about which card this is.

It never decides alone, and each of these needs the whole read of step 5 in this connection or the user's answer: deleting or replacing a file, on either side; that a copy is good, or «comprobado»; that the library already has a game, or that a copy is not the only one; that the user deleted a game; which card this is; undoing a job.

What comes from another computer's index says so: «Según la ficha de la tarjeta». The row passes to its normal text when this computer reads the file.

| Case | What Coverly does. In all of them, at worst, it reads more |
|---|---|
| It is missing | Uses the database and the content. It does not write it again by itself: «La ficha ya no está en la tarjeta» [Crearla otra vez] [No usar ficha] |
| One copy damaged | Uses the other, and asks nothing |
| Both damaged | Ignores them and reads what it needs. A new one is written at the next allowed moment |
| It is of another card (V7) | Ignores the index until the question is answered |
| Its format is newer | Does not use it nor write over it: «Esta tarjeta la preparó una versión más nueva de Coverly» |
| It does not match what is there | Of the files it would let wait, 32 at random are read each time (step 4). If one is different, nothing in the index or in the stored evidence of that card counts, and the card is read as if it were new |
| It is made to do harm | Limits: 8 MB compressed, 64 MB expanded, 200,000 entries, 4 KB per line. Its paths are only looked up in the listing: they never open, create or delete anything. `..`, absolute and repeated paths, and links in place of its files, make it invalid. None of its text is shown |
| The card is full or read-only | The index is not updated, and no game is touched to make room |

In the device's menu, «Ficha de la tarjeta» says when it was last updated and has «Actualizar», «Borrar la ficha» and «No usar ficha en esta tarjeta».

## 5. Comparison

**V11. Reading a device never changes its files, and a read that is not complete changes nothing in the database.** The scan alone cannot say whether it is complete (§2), so `read_storage` does this:

1. It resolves the identity (V7), with Coverly's own file as one of the clues.
2. It lists **the places of the device, not the whole storage** (`devices/listing.rs`, **new**): the `roms` folder, and from C1b `art` and `gamelists`. Of the root it reads only one level, for the markers of V5. It notes **every** error of listing or of reading a size inside those places. A file whose size is unknown is unknown, never 0.
3. It scans for games with the same profile, and checks the result against the listing. Each file of a game must be in the listing with the same size, and a folder game must have exactly the files the listing has below it.
4. It resolves the identity again. If the volume left, or is another one, the read is thrown away.

The scan walks the folders a second time. That second walk is kept because the two check each other, and it is cheap: the system still remembers the first (0.05 to 0.11 s for 12,000 files in the measurements of the [index dossier](../../02-research/devices-card-index.md) §3, on images, not on a card).

**A read opens only what is new, changed or doubtful, and the 32 of V47.** The scan opens sheets and the small files that tell a folder game each time (§2), so it is given a memory of what they said (`ScanMemory`, **new**, from the database and the card's index), valid while their size and date are the same. For a folder, the whole list of its files must be the same.

Any error or difference **inside the places** makes the read incomplete, and so does a storage that had games and now lists none. The last complete read then stays and the screen says why. «No se pudo leer» and «está vacío» are different states. A closed folder anywhere else, such as `Android/data`, never makes a read incomplete.

**What is outside is not Coverly's business.** A card used in a phone or an Android console also holds photos, downloads, chats and documents.

- Names outside the places are never stored, logged, put in an error or returned by `--json`. At most, a count.
- On a storage with an `Android` folder, and on any internal memory, the root is not even listed: Coverly asks for each name of a fixed list (`ROMs`, `Roms`, `roms`, `ES-DE`, `RetroArch`…). If none is there, the first level is shown only after the user presses [Elegir carpeta].
- When the games folder **is** the root of the storage, only the folders of known systems, or those the user pointed at, are entered.

**Sheets from a card are not trusted.** A name inside a `.cue`, `.m3u` or `.gdi` counts only if it leads, without links, to a file inside the same system folder (`ScanOptions.confine_references`, **new**). A sheet that names anything else, or a file that is not there, marks its game with `odd_sheet`: «Su lista de discos nombra archivos que no están en su carpeta». It is compared, and never copied, removed or imported. Nothing outside the storage is opened. The readers that run on card data have limits of size, number of entries and depth.

**V12. Evidence, from cheap to expensive.** For each file on either side Coverly keeps what it knows (`Evidence`, **new**) and compares the strongest kind both sides have. If the strongest kind says they differ, a weaker one cannot say they are the same.

| Step | Evidence | Reads from the card | What it proves |
|---|---|---|---|
| 1 | Same path, size and date as the last read | The listing | Only that reading can wait. Never that the bytes are the same |
| 2 | Size and date as Coverly left them (`device_left`, from C1) | The listing | The same as step 1 |
| 3 | What the container says of its content: checksums listed by zip and 7z, the SHA-1 in a CHD header, title id with version | A few KB per file | The same **declared** content, not the bytes |
| 4 | Same system, same size and same first 128 KiB (`PREFIX`) | 128 KiB | Very likely the same |
| 5 | The whole file, in this connection | All of it | The same bytes |

Rules:

- **Only step 5 gives «comprobado»,** and only while the card stays connected. Later it reads «comprobado el 14 de diciembre».
- **Steps 1 to 4 never authorise** a replacement, a deletion, «ya está en la biblioteca», or leaving out the only-copy warning.
- **A card that comes back is not read again.** What was learned of a file, by this computer or in the card's own file, holds while its path, size and date are the same and its date is not doubtful (V15). Steps 3 and 4 run only on the new, the changed, the doubtful and the 32 at random. The row says «Igual que en la última lectura», with its date.
- **A change that keeps size and date cannot be seen this way.** The 32 at random may find it, and only step 5 is sure to. That is why steps 1 to 4 authorise nothing. «Leer todo otra vez», in the device's menu, ignores everything stored and reads as the first time.
- **CHD.** The header survives a cut copy. Its SHA-1 counts only when the file also reaches the end of the map and the metadata the header points to ([MAME `chd.h`](https://github.com/mamedev/mame/blob/master/src/lib/util/chd.h), read 2026-12-22). Otherwise the file goes to step 4.
- **Title id and version** also cover a repack or a modified build. They give their own proof, «mismo juego y versión». A title id without a version, or a disc serial, gives at most «Otra versión», «Mismo juego, otro formato» or «Puede ser el mismo», never «Al día». Revisions often share a serial. The disc reader gives no serial for a CHD today, so a CHD and a CUE of the same disc show «Puede ser el mismo» until the user pairs them.
- **Folder games** are compared by the names and sizes of all their files and the first 128 KiB of the 8 largest. That is the proof of step 4, never more.
- **Other version** needs a catalogue name on both sides (from a checksum that is already known) or a title id. With neither, two regions of one cartridge game show «Puede ser el mismo», until «Comprobar del todo» gives their checksums.
- When only one side needs a full read, such as a zip on the card and the loose ROM in the library, the library side is read and never the card.

Step 5 runs when the user asks («Comprobar del todo»), and always on the files about to be replaced or removed, and on the ones an undo would delete.

**V51. Being equal is not being whole.** A file cut at a third keeps its name, its title id and its version, and two copies cut in the same place are equal byte by byte. So each side also has an answer to another question, **is it whole?**: yes, no, or unknown.

| Content | How it is known |
|---|---|
| NSP, NSZ, XCI, XCZ, CIA, 3DS, WUA | Every part its own table names ends inside the file, and the last bytes are not all zero (`consoles/whole.rs`) |
| CHD | The file reaches the end of its map and of its metadata |
| zip, 7z | The directory at the end can be read, and no entry goes past it |
| ISO and data tracks | The size the volume declares against the real one, with 300 sectors of tolerance (a proposal to check in A1: some good dumps are a little short) |
| `.cue`, `.gdi`, `.m3u` | Every track and disc they name is there (`odd_sheet` says no) |
| A checksum that is in the catalogue | Yes |
| Anything else: loose cartridge ROMs, folder games, RVZ… | Unknown, and it is not said to be whole |

- **«No» on either side takes the game out of «Al día»** and gives it its own state, «Parece incompleto en la biblioteca» or «en {dispositivo}», whatever the proof says.
- **An incomplete game is never chosen by itself:** not for a copy (C1), a change of version (C2) or an import (D). The preview lists it apart with [Copiarlo de todas formas]. It never replaces one that is whole or unknown, and it never counts as the library's copy that allows removing without keeping one (V33).
- **Two files with the same title and version and different sizes** are «al día» only if both are whole. Otherwise, «Puede ser el mismo».
- **«Comprobado» is said only of a whole one.** When the bytes are the same and nobody knows if the original is whole, the text is «Al día, copia igual».
- It reads a few KB per file, in the same pass as step 3, and is stored with the evidence.

**V13. What each pair is.** The first rule that applies wins.

| State | Rule | Text |
|---|---|---|
| Seems incomplete | V51 says no on either side | «Parece incompleto en {dónde}» with how much is missing, if known |
| Same, checked | Step 5 agrees and it is whole | «Al día, comprobado» |
| Same, equal | Step 5 agrees and whether it is whole is unknown | «Al día, copia igual» |
| Same, declared | Step 3 agrees with a checksum or a complete CHD | «Al día, según el propio archivo» |
| Same, by title | Title id and version agree, and the sizes too or both are whole | «Mismo juego y versión, sin comprobar» |
| Same, by its start | Only step 4 agrees | «Al día, sin comprobar del todo» |
| Other format | Same disc or same content in another container (`FormatKey`, or the listed checksum of a zip against the loose ROM) | «Mismo juego, otro formato» with both |
| Other version | Same game by catalogue or title id, other region, revision or number (`VersionKey`) | «Otra versión» with both |
| Changed there (from C1) | Coverly left it and its bytes are now different | «Cambió en {dispositivo}» |
| Unsure | Same system and same clean name, and nothing above settles it | «Puede ser el mismo» |
| Only in the library, only on the device | No candidate, and no unread file of that system on the other side that could be it | «Solo en la biblioteca», «Solo en {dispositivo}» |

The five «same» states share one filter, «Al día», and each row says how it is known. From C1, a game whose copy was left halfway is «Falta terminar» before any of these (V28). A name alone never makes two games the same: it only suggests a candidate. The user can pair or split two rows by hand (`device_games.by_user`), and later reads respect it. A pair made by hand proves nothing about the bytes.

**A stored verdict holds only for the facts it was made from.** Each row keeps a number made from both games as they were compared (names, files, sizes, dates and evidence), and each storage one made from all of them. A row whose number is not the one of now says nothing but «Sin comprobar», and when the one of the storage differs, because the library or the card changed since, the games are paired again before the table is shown. Whatever copies or deletes by this table goes by the same rule.

**«Sin comprobar» is a file of which nothing was learned yet,** by whatever kind of evidence V12 gives it: a zip that lists its checksum was read, although nobody took its first 128 KiB. `.DS_Store`, `Thumbs.db`, `desktop.ini` and `._*` are no part of a game.

**«Solo en…» waits for what may be it.** A game without a pair is «Sin comprobar» while a file of the other side that was not read may be that game, and the row says which file. What may be it is decided without opening anything (`doubt.rs`): two files that are not packed have to have the same size, an archive cannot be much bigger than what it holds, and nothing is known of what a CHD holds. A game with the id of its title, or of its disc, may have another version there of any size, so there an unread game of one file, or an unread track, is enough. What the user paired or split by hand does not wait.

**A loose ROM and an archive are compared by reading the loose one whole.** The archive lists the checksum and the size of the file in it, and of the loose one only the start was read. So after the pairs are made, the loose files without a pair that have the size of what an archive without one holds on the other side are read whole (`read_twins`), the smallest first, until each archive has its own. Until then both rows are «Sin comprobar». Two games with the same name are a pair already, «Puede ser el mismo», and «Comprobar del todo» reads them.

**V14. A game is compared by parts.** The base can match while the device lacks an update. From B2 the row says «Faltan una actualización y 2 DLC», counting only the parts the user wants there and the device can hold (§6). A part that stays in the library because the emulator installs it (V24) is never missing. **Art** is present when the slot has any image: `process_image` rewrites it, so its bytes are not compared with the library's. Art alone never makes a game «Por actualizar».

**V15. Dates never decide by themselves.** They only allow a read to wait, and they are only equal or not equal: a console with no clock can write any date, so «newer» means nothing.

- FAT keeps local time in steps of two seconds, so 2 s of difference are accepted.
- **One shift for the whole card.** After a trip or a change of season all the dates of a FAT card move together. Coverly looks for the shift, in quarters of an hour, that at least 80 % of the files with the same path and size share, and accepts that one and one hour more or less. A file with any other shift is read again. With no such shift, only equal dates count. `same_time`, which accepts any shift for each file, stays for the sample of V7, where it proves nothing.
- **Doubtful dates.** A file whose date is less than 4 s before it was read, or later, could have changed again without showing it: on FAT32, 29 of 30 files rewritten at once kept their date in the tests. It is read again the next time. The figures of 32 files and 4 s are proposals to check in tanda A.
- A different date with the same size means running steps 3 and 4 again, not «changed».

**V16. The first read has a ceiling.** For 12,000 games with one main file each, step 4 reads about 1.5 GB in the worst case, and step 3 avoids it for zip, 7z and CHD. It runs in the background after the listing. The table can be used at once, with «Sin comprobar» on what is pending, and can be stopped and continued. The loose files that an archive may hold are read whole after it (V13) and are not counted here: none when both sides keep their games in the same way. A file that cannot be read is tried once in each read: the read goes on past it and names it at the end.

**V17. Only in the library is an answer, not a pending task.** «Solo en la biblioteca» is a normal filter with its count: it is the question this block was born from. «Por copiar» exists from B2 and counts only chosen games. Tanda A has no choice yet, so it shows no pending count.

### Interfaces (new module `devices/`)

```rust
// crates/coverly-core/src/devices/mod.rs  (new)
pub struct Device { pub id: String, pub nickname: String, pub icon: String,
    pub profile_id: String, pub storages: Vec<DeviceStorage> }

// devices/identity.rs  (new)
pub enum StorageMatch { Sure { path: PathBuf }, Ask { why: AskWhy, path: PathBuf, options: Vec<String> },
    Offline }
pub enum AskWhy { Alike, OtherCard, ChangedALot { found: usize, sample: usize }, IdAndContentDisagree,
    SharedId, Empty, MaybeCopy, OlderCopy, OtherBranch } // the last three from A2
pub fn resolve_storage(db: &LibraryDb, r: &dyn VolumeResolver, storage_id: &str,
    answers: &Answers) -> Result<StorageMatch, DeviceError>;

// devices/card_file.rs  (new): V45 to V47
pub enum CardFile { Absent, Newer, Damaged, Ok { id: CardId, index: Option<CardIndex> } }
pub fn read_card_file(root: &dyn CardStore) -> CardFile;             // never fails the read
pub fn write_index(root: &dyn CardStore, id: &CardId, files: &[IndexEntry]) -> Result<Written, CardFileError>;

// devices/evidence.rs  (new)
pub enum Evidence { Full { crc32: u32, read_at: i64 }, Listed { crc32: u32, size: u64 },
    Chd { sha1: String }, Title { id: String, version: Option<String> },
    Serial { id: String, disc: Option<u8> }, Prefix { crc32: u32 },
    Whole { yes: bool },                                      // V51; not there: unknown
    Sheet { names: Vec<String> }, Folder { console: bool } } // these two: the scan's memory, never compared
// From C1, `Full` also has `sha256: Option<String>`: the cable can only prove that sum (V40).
pub fn cheap_evidence(system: &str, name: &str, bytes: &mut dyn ReadAt, size: u64) -> Vec<Evidence>;

// devices/compare.rs  (new, pure: no disk and no database)
pub enum Proof { Full, Declared, Title, Prefix }
pub enum PairState { Same(Proof), OtherFormat, OtherVersion, Unsure, OnlyLibrary, OnlyDevice }
pub fn compare(library: &[SideGame], device: &[SideGame], hints: &PairHints) -> Vec<GamePair>;
```

`compare` receives facts and returns facts, so every row of V13 is tested without a disk, and Android (tanda E) uses it unchanged. `CardStore` reads and writes the three files of V45 and nothing else; the disk and the cable each have one. The exact signatures of tanda A1 are in its [plan](../plans/2026-12-22-devices-1.md).

## 6. What goes on each device

### 6.1 First, correct the frontends (tanda B1)

Copying to the wrong folder is worse than not copying. The [layouts dossier](../../02-research/devices-storage-layouts.md) found gaps to close first:

**V18. Games and art go to the folder each frontend uses.**

- **ROM folders.** `SYSTEM_FOLDERS` gets the rows it lacks for ES-DE, Batocera and Knulli (dossier §3.1). A folder already on the card that resolves to the same system wins over the table. Systems with no match (`hbmame`, `ons`, `pgm2`, `varcade`) are `Absent`: they are not copied, and the reason is shown.
- **Art folders** are a separate table, because ES-DE and muOS name them apart (dossier §3.2, §3.3). A system without a confirmed name copies no art and says so. On muOS, several systems share one catalogue folder: two games that would write the same picture are listed, and the second keeps the first one's.
- **Art and lists can live in another root.** ES-DE reads `ES-DE/downloaded_media/<system>` and `ES-DE/gamelists/<system>/gamelist.xml`, and RetroArch on Android reads `RetroArch/thumbnails`. By default those folders are in the console's internal memory, not on the card. The slots render from the device's `art` and `gamelists` places. If that place is not known or not connected, no art is copied and it is left out of the total: «Las carátulas de esta consola están en su memoria interna. Se copiarán con el cable».
- Covers Coverly already wrote in the wrong folder are found and offered as a move with undo. They are never moved unasked.
- **Settled in the plan of B1,** 2026-12-24:
  1. B1 is two tandas. **B1a** is the folders, Knulli apart and the offer to move covers. **B1b** is formats and playlists in Organizar (V20). What only a device needs goes to the first tanda that reads it ([plan of B1b](../plans/2026-12-25-devices-b1b.md), §1): the dash for covers (V19) to B2; copying to «Anbernic con Android», and the rule of V20 for a device, to C1a; rendering the art of a device from its own places to C1b.
  2. ES-DE's art folder follows the folder the game is in when ES-DE lists that name, and the table only when it does not: it has two systems for some of ours (`megadrive` and `genesis`).
  3. Where ES-DE's art root is: the `MediaDirectory` of `ES-DE/settings/es_settings.xml` if it is inside the root; `ES-DE/downloaded_media` if there is an `ES-DE` folder; `downloaded_media` if it exists; `ES-DE/downloaded_media`. A `MediaDirectory` outside the root leaves everything as it was, and nothing is offered.
  4. The folder of a system, in this order: the name the user chose, the frontend's current name, an older name of the same frontend, and any other folder that resolves to the system. The last kind goes on being used, and the preview says that the frontend does not show it.
  5. A device with Batocera's profile keeps it, and is not asked about: no released version has devices. Changing it by the mark of the card would undo, at every read, the choice of somebody who corrected it. Its window has «Usa» to change it.
  6. The root of the art can change later, when ES-DE or RetroArch runs for the first time or the user sets another folder. So the old places are every root a version could have used, each with the current name and with Coverly's id. What is in any of them counts as had, and the offer includes it.
  7. The offer belongs to a folder opened as a library. The «Dispositivos» screens write nothing but the card's own file until C1a.
- **Settled in C1b,** 2026-12-26 ([plan](../plans/2026-12-26-devices-c1b.md), §2):
  1. The art root is looked for on the card at each plan (`fit_art`). No `art` or `gamelists` place is stored, and one in the console's memory is for the cable (F).
  2. ES-DE gets no list entries: it finds pictures by the name of the file. Only Batocera and Knulli need them. Miguel said on 2026-12-26 that Coverly may add lines to that list, with a copy of it on the computer first (C1b-3).
  3. A picture is an item of its own. If it fails, or changed on the console, its game is not affected.
  4. Games that were on the card from the first day, and covers removed on the console, get one only if the user says so.
- **On Miguel's Android consoles** ES-DE's own folder, **if he uses ES-DE,** is likely in the internal memory, so the cover arrives with the cable (tanda F), not with the card. Which program opens his games on each one is asked in §16.2.
- The text about the internal memory is shown only for profiles whose art place is known (ES-DE, RetroArch). For any other, the text is that of V19.

**V19. Knulli becomes its own profile,** separate from Batocera, whose names changed in recent versions. A device of the shared profile is detected again, and asks when that is not clear.

**«Anbernic con Android» is another new profile.** The launcher it comes with has no fixed folder names: each system is pointed at a folder by hand ([guide](https://joeysretrohandhelds.com/guides/anbernics-rglauncher-setup-guide/), read 2026-12-22, about Anbernic's Android consoles in general). So the profile uses the folders that are there, by the names Coverly knows, and asks for the rest once (`device_systems`).

- **In A1 it only reads.** The window says «Hay 4 carpetas que no reconocemos» [Decir qué sistema es cada una], so a full card never shows «0 juegos» without a reason. It is a profile of devices only: it is not offered for organising or filling a folder.
- **C1a adds copying.** Its formats are not known. It creates no folder for a new system without saying which, because the user must then point the launcher at it.
- **It has no known place for art.** Nothing was found about where that launcher keeps its pictures. So covers are not copied to it, they take no space in the figure, and the part shows a dash with «Todavía no sabemos dónde guarda las carátulas esta consola». Miguel's answer was that each new game brings its cover, so this is one of the first things to find out (§16.2). If he opens his games there with ES-DE or RetroArch, the profile is that one, and V18 applies.

**V20. Formats and playlists only where they work.** Each profile gets a table of formats its frontend does **not** list, per system (dossier §4): for example `cia` for 3DS, `nsz` for Switch and `vpk` for Vita on ES-DE. A game is shown when **one** of its files is listed: PS2 in `cue` and `bin` is, by its `bin`. A game with none listed is not copied to a device (C1a), and the reason is shown; Organizar takes it and says it (B1b). Where nothing is known (Anbernic with Linux, as sold), it is copied and says «No sabemos si esta consola lo abre». The same table says where an `.m3u` is not listed: there none is written and the discs are copied as they are. Such a file hides nothing; it is only useless. An archive the frontend does not list is extracted when it holds one game that is listed and nothing else, except an arcade set.

### 6.2 The choice

**V21. Which games go** (tanda B2; the system level is B3). The first that says something wins:

1. The game: «este sí» or «este no» (`device_picks`).
2. The system: «PS2 no». An explicit no beats a collection, because copying less is safer.
3. A collection the device follows. Smart collections are evaluated with `members_of` at each comparison, so a game that enters later is offered and never copied by itself.
4. The device: everything, or only what is chosen. It starts at **only what is chosen**.

**The first time,** the games that are on both sides are picked with `as_is`: they stay as they are. If some lack an update, a DLC or art, one line outside the main count offers it: «A 340 juegos les falta algo. Verlo», with nothing ticked. So the screen really starts with nothing to copy and nothing to remove. Accepting the offer for a game clears its `as_is`.

**Choosing from the table.** Ticking a row of «Solo en la biblioteca» is a lasting choice: «Llevar a Mi Anbernic». What goes with it is asked there too, for one game or for all (V48). Unticking a row of «Por copiar» only leaves it out of this copy; «No llevarlo más» is in its menu. The library's multiple selection and context menu get «Llevar a…» with the devices.

**V22. What of each game goes.** Device and game in B2, then system in B3, over these parts:

| Part | «Normal» at the start | Note |
|---|---|---|
| `updates` | Yes, only the newest | «Solo la última», «todas», or one by one |
| `dlc` | Yes, all | All, none, or one by one |
| `demo` | No | |
| `mods` | No | |
| `cheats` | No | |
| `art` | Yes, in the frontend's place | Where that place is not known, a dash and why (V19) |
| `extras:soundtrack`, `extras:manuals`, `extras:artwork`, `extras:videos`, `extras:themes`, `extras:guides` | No | One tick for all of `extras` that opens into them |
| `extras:user:<name>`, `extras:root` | No | The user's own categories and the files directly in `Extras/`. «Otras categorías tuyas» for device and system, each by name in a game. The general tick includes them |
| `saves` | Cannot be chosen yet | «Llegará con las partidas» |

The base always goes with its discs and tracks; whether the game goes is V21, and is not a part.

`resolve(rules, device, system, game, part) -> Resolved { take, from }` (**new**, pure) returns the value **and where it comes from**. The interface always shows both, as in «No, como en PS2». «Volver a lo de PS2» deletes the row, so nothing is stored for what is inherited. Changing the value of the device never touches the exceptions, which are counted and listed: «12 juegos y 1 sistema con su propia elección». Exceptions are rules on parts or items of a system or a game, and an explicit «este no». A pick is not one, or the count would be the whole card from the first day.

An extras category marked `sync: Some(true)` or `Some(false)` in its own file wins over the device and the system, and loses to the game. `None` means «like the device». Names are matched as `sync_for` does.

**V23. Single items.** Inside an opened game each update and DLC has its own tick from B2, and each mod and extra from B3 (`device_item_rules`). A new DLC that arrives later follows the general rule, and is offered, never copied by itself. If a chosen item disappears from the library, the choice is kept and shown as «ya no está en la biblioteca».

**V48. Everything can be answered one by one or for many at once.** Miguel asked for it on 2026-12-22, for games and for their updates and DLC. It is one pattern, the same in every list of this block:

1. **Choose the games.** One tick per row, or many: the tick of the header takes every row of the current filter, not only the ones in view, and says so («Elegidos los 4.210 de este filtro»). A system, a collection or a search is a filter first and then that tick. Shift extends a range.
2. **Say what goes with them, once for all.** One line per part (updates, DLC, cover) with how many of the chosen games have it and what it takes. It starts at the device's normal: the newest update, all the DLC and the cover.
3. **Correct any of them.** Under it, the same games one by one, with their updates and DLC as single ticks. The line for all then shows a half tick, and counts: «2 juegos con su propia elección».

Rules:

- **The answer for all never overwrites a game the user answered on its own,** unless «Aplicarlo también a esos 2» is pressed.
- **The answer is kept only as far as it is asked.** If it is the same as the device's normal, nothing is stored. If it differs, it is stored for those games, or as the normal of the device when «Usarlo también para los próximos» is ticked. That tick is off at the start.
- **It is a panel, not a chain of questions.** Coverly never asks game by game in a row of windows. Whoever does not care presses the button and the normal applies.
- **What is new later uses the same panel.** «14 juegos tienen algo nuevo: 3 actualizaciones y 20 DLC» opens it with those games, following the device's normal. The games that were already there (`as_is`, V21) open it with nothing ticked.
- **What the console installs inside the emulator** has no tick here (V24). It is counted apart: «6 actualizaciones se quedan en la biblioteca, porque se instalan dentro del emulador».
- Conflicts (§9.2), removing (§8.1) and bringing back (§9.1) use the same ticks. In them «para todos» starts at the option that changes nothing.

**V24. What the console cannot use is explained, not hidden.** The plan asks `translate` with `TranslateScope::Full` and the emulator of the device, and follows its answer.

- `NotSupported`: the option stays visible with its reason and copies nothing: «Este dispositivo no usa mods en SNES. No se copiarán».
- `InstallInEmulator`: the translator keeps the file in the library, and so does the copy: «Se instala dentro del emulador. Se queda en la biblioteca». Beside the game it would do nothing, and could show up as another game. It is never counted as missing. Copying them to a separate folder to install them by hand is not offered: Miguel decided on 2026-12-22 that they stay in the library.
- `Destination::EmulatorData`: mods and cheats need the emulator's own folder. It is asked for only when the user turns such a part on. Without a known and reachable one, the part shows a dash and «No sabemos dónde guarda sus datos este emulador» [Elegir carpeta], and takes no space in the total. On Android no emulator is assumed where the profile has no confirmed one.

**V25. Space before anything else.** The bar shows what is used now, what will be added and what will be left. The figure on screen and the check before copying are the **same function** (`device_space_needed`, **new**): sizes rounded up to whole blocks (`cluster_size`), new folders, art, lists, temporaries, the reserve (`SPACE_RESERVE`), and for each version change the larger of its two orders (V30). It counts the whole group before the first journal, and what is left of it before each one. `check_space` of organising is not enough: it adds 1 % to the plain bytes and looks at one journal.

If it does not fit, the button to copy is disabled and the text says how much is missing and what takes the most. If the free space is unknown it says so, and copying asks first. What will pass to the computer (V33) is checked against the computer's disk in the same way.

**V26. Templates are starting points** (B3). «Mínimo» (only the game; saves when block 5 arrives), «Completo» (everything the console can use) and «Poca tarjeta» (the game and its newest update, no art except the cover) are built in. The user can save their own. Applying one copies its values and shows first what changes; it is not a link, so editing a template later changes no device. A template never changes which games go, and says so. Exceptions are kept unless the user ticks «quitar también las excepciones».

**V27. One version of each game.** With several revisions in the library, the one that goes is the default the user chose (`revision_default`), or the newest without one. V31 can change it.

## 7. Copying to the device (tandas C1 and C2)

> **As built in C1a** (2026-12-25, [plan](../plans/2026-12-25-devices-c1a.md) §2 and §3), where it differs from the text below: the plan is a type of its own, `DevicePlan`, and not an `OrganizePlan`; there is one journal for each job; `device_left` keeps SHA-1 and CRC-32, not SHA-256; and an answer «Sí, es esta» allows reading only. Writing asks again for each job, unless the card's own file proves which card it is.

**V28. One plan, the same one that is shown and applied, by card or by cable.** The cable changes only who carries it out (V40). `plan_sync` (**new**, `devices/plan.rs`) builds one `OrganizePlan` per library location and storage from the rows, as `plan_leg` does for moves: mode `TransferMode::Copy`, `OnTaken::Refuse`, and a list of exact files. It names its target storage. All its journals share one group (`new_group_id`), so the history shows one job and undoes it whole. The plan is made again if the device, the library or the choice changed since it was shown.

Every path in it is relative to the storage, and the builder refuses one that leaves it, that is a save, a licence or a BIOS file, or whose type the plan does not know. A folder game is planned from a fresh listing, never from stored rows.

**A game is copied whole or not at all.** All its files are written with temporary names, a folder game inside a temporary folder. They get their final names together when the last one is verified, with the sheet or the playlist last. If one file fails, the files of that game are taken away and **the game** is listed, not the file.

- The journal opens and closes each game. One that is open when the card leaves is «Falta terminar» in the comparison: never «Al día», never a source for a copy, never imported.
- Undo and going back count a file that could not be deleted because the disk is gone as **still there**, and leave it pending.
- Reused code does not do this today: a folder copy (`copy_tree`) writes final names one by one and takes them back only if the disk is still there.

What each game brings:

- Its files, placed by `translate` for the device's emulator, in the folder of V18.
- A container the frontend does not open is extracted while copying (`Transfer::Extract`). There is no other conversion: Coverly does not make CHD.
- Its art, from `chosen_art` through `process_image`, at the size and place of the slot. The art of updates and DLC goes only if the profile has `child_art`.
- Its entry in the frontend's list, with `merge`. Entries are added only for games that finished copying.

**Art and lists do not replace what the user has.** A picture is written only where the slot is empty, or where the file is byte for byte what Coverly left. Any other stays, and the preview counts it: «6 ya tienen otra carátula. Se quedan como están». A list is edited entry by entry, on the file as it is at that moment.

**New journal kind, `JobKind::Device`.** It is used for every journal of the group. An older Coverly does not know it and refuses to undo it, which is what we want: its undo trusts size and date (§2). `JournalTag` gets `device` (**new**), with the device and storage ids, the nickname, and what recognises the card without its row (V44).

**A device group is kept whole while any of these is true:** it is among the newest 10 device jobs, it is younger than 90 days, it is paused, or its `devices-kept` folder has files. Its backups of lists and pictures live as long as it does. `prune_jobs_at` changes to decide by all the members of a group.

**V29. What was removed on the console is not copied back unasked.** It is shown, and the user decides (Miguel, 2026-12-22). It rests on the last complete read of this computer, not on who put the game there nor on the card's own file. A picked game that was present and is missing at the next complete read, on a card recognised without a question, goes to `device_held` if the card had that game, whole (not another version, nor a cut copy), and shows as «Lo quitaste de {dispositivo}», with «Volver a copiarlo» and «No llevarlo más». «Quitar» from Coverly writes «este no» in the same transaction, and its undo takes it back.

**V30. Changing a version is its own action, with its own confirmation** (C2), as removing is. It is never part of the copy, because it takes a file off the card: «Cambiar 1 juego de versión…» lists what leaves and what comes. «Otra versión» and «Mismo juego, otro formato» start at **leave both as they are**. If the user picks the library's, first the library's file is read whole and its checksum kept, and every reason to refuse the new file is looked at (name taken, over 4 GB, licence inside, format, incomplete). What happens to the old one is V33's rule, and the screen says which: «El anterior está igual en tu biblioteca» or «Del anterior guardamos una copia en este ordenador». Then:

- **If both fit,** the new one is copied under its temporary name and verified, the old one is set aside (V33), and the new one is renamed into place. The console never lacks the game.
- **If they do not,** the old one is set aside first and the preview says so: «No caben los dos a la vez. Durante la copia, el juego no estará en la tarjeta».

If the copy fails with the card still there, the old one is put back and it is reported. If the card leaves in the middle, the game appears as «Falta terminar», with «Continuar» and «Deshacer». If there is no room even so, that game is skipped with its old version in place.

The new entry in the game list takes the favourite, the play count and the last played of the old one. A change of format warns that some consoles name the save after the whole file name, so an existing save could stop appearing. Coverly does not rename saves before block 5.

**V31. RetroAchievements, optional and off** (C2). With «Preferir la versión compatible con RetroAchievements», when a game has several versions in the library and one is known to be compatible, that one goes. It uses only what is already known (`game_achievements.compatible`); it downloads nothing and hashes nothing. With no information, or if the user chose a version by hand for that game, V27 applies. The preview names each game this changes.

**V32. Small rules that avoid a half-done copy.**

- One game with a damaged or missing file does not stop the rest: it is listed at the end with its reason.
- A name already taken on the card is never overwritten. It is shown as a conflict.
- **Every copied file is read back from the card, not from the computer's memory.** Organising reads it back normally after saving (`crc_of` in `write/transfer.rs`), and the system may answer from memory. Device jobs use the reading of `organize/extract.rs` (`F_NOCACHE` on macOS, `POSIX_FADV_DONTNEED` on Linux) for copies, changes of version, what is kept on the computer and step 5 of V12. Windows has no such reading in the code today, and there Coverly does not claim it: the next rule is what covers it.
- **The first time the card comes back after a job, a little of that job is read again:** up to 12 pieces of 4 MiB, from its start, its middle and its end, against the same pieces of the library's files (or a small file whole, against its sum, if it was extracted). This finds a card that is failing, or that claims more space than it has. If one piece differs, every file of that job loses «comprobado» (`verified = 0`), and the screen says: «Esta tarjeta no guarda bien lo que se copia. No borres esos juegos de tu biblioteca». It is reading only, so it can be done by itself. The same is done when a large job ends, before «Ya puedes expulsar».
- Its size, date and both sums are stored in `device_left`.
- Very large jobs ask the existing question (`large_transfer`, `LargeConfirm`).
- At the end it says «Ya puedes expulsar la tarjeta» only after everything is written, the index included. Coverly does not eject it by itself. It offers [Expulsar] (**new**, C1), which asks the system and waits: only then it says «Ya puedes sacarla». If the system refuses, it says which program may be using it. This matters more than it seems: one analysis of a sister model reports that an Anbernic with its original system **formats the games partition when it cannot mount it**, for example after pulling the card out ([consoles](../../02-research/devices-consoles.md) §2.2, not confirmed on the RG SP). So for that profile the text adds: «Expúlsala siempre antes de sacarla».
- **Names a console obeys are never written.** Anbernic's original system is said to run `update/update.sh` from the card as administrator. The plan refuses to create `update/`, `dmenu.bin` and `appfs.img` at the root. If the profile has a step to do on the console, from a confirmed source, it follows. On Knulli: «En la consola, elige «Update gamelists» para ver los juegos nuevos» (dossier §5.3).

### Order of a job

1. Check identity, space for the whole group, and that the plan is still valid. Take out of the card's index the paths that will be written (V46).
2. Copy the new games, system by system, each one whole (V28).
3. Art and game lists.
4. Read again only the touched folders, and store the result and the new sample.
5. The card's own file, if it has one (V46).

Removals and changes of version never belong to this job (V30, §8.1), so the button that copies never takes anything away.

## 8. Removing, interruptions and surprises

### 8.1 Removing

**V33. Removing is a separate action, with its own confirmation, and never loses the only copy.** The main button never removes. «Quitar de {dispositivo}…» (C2) lists the games and their space, and can be undone while what it needs is still there.

What happens to each file is decided right then, with both files read whole:

| The file on the card | What is done |
|---|---|
| The library has the same bytes, now, in a connected location, does not look incomplete (V51), and it is **proven to be another file** | Removed, with no copy. The journal notes its two sums, its size and where the library's is, and undo copies it back from the library |
| It is one of the game's own files (ROM, disc, update, DLC), and any of that is missing | Moved to the computer with a verified copy |
| Anything else beside it: saves, states, licences, unknown files | Stays, and is listed |

**Proven to be another file** means that both are on volumes that are not on the network and have an identity of their own, and the two identities are different. A card read by cable counts as one, when the library's file is on a volume of this computer that is not on the network. In every other case a copy is kept, whatever the user answered in V9: a network folder seen by two routes gives two numbers to one file, and the comparison of bytes would then compare the file with itself. Miguel's answer was a copy only if the library does not have the same; here Coverly cannot know that it does. The text says it: «Guardamos una copia porque tu biblioteca está en la red».

**Then, for each file, in this order.** Each step is saved to the disk before the next.

1. If a copy is kept: write it with a temporary name in `devices-kept`, save it, read it back without the system's memory, rename it, save the folder.
2. Write a new `manifest.json` with that file added, save it, and put it in the place of the old one.
3. Set the card's file aside, with a temporary name in its own folder.
4. **Look at the library's file again.** If it is no longer there, or not with its size and date, they were the same file: the card's gets its name back and the game is listed.
5. Delete the one set aside, and note it.

A kept file that the manifest does not name is found at the next start and listed. By cable the order is the same, with the copy brought back and compared by `sha256` in step 1.

- The confirmation says it with three counts: «48 están iguales en tu biblioteca. De 2 guardamos una copia en este ordenador (900 MB). 1 de ellos es la única copia que conocemos». What is not proved counts with the only copies, with its reason: the library's disk is not connected, the file is gone, the bytes differ, or the pair was made by hand.
- **Folder games** (DOS, PC ports, engines) write their saves with any name inside their own folder. If one has files Coverly did not leave there and does not find in the library, the default is **not to remove it**: «Esta carpeta tiene 3 archivos que no conocemos. Pueden ser tus partidas». The user can keep it, or remove only what is known.
- Saves are recognised with `is_save_suffix`, which includes states, plus the game's `Saves/` folder and the `saves` and `states` places. The text does not promise that every save was recognised: «Lo que Coverly no reconoce se queda en la tarjeta».
- A file that another game on the card also uses stays.
- The picture Coverly left goes too, if its bytes are still the same. The game's entry in the list is taken out with `remove_games` and kept for the undo.
- Un-choosing a game never removes it: it shows as «Ya no lo has elegido» and can be selected for removal. Removing a game from the library never removes it from a device, and the reverse.
- If the computer has no room for what must be kept, those games are not removed, and the text says so.

**The undo lasts as long as the library's files.** For what was removed without a copy, undo looks for those bytes by size and sum, not only by path: in every connected location, among the duplicates set aside and in `devices-kept`, following the moves Coverly made. If a disk is not connected, it waits and names it. If nothing has them, that game is listed: «Tu biblioteca ya no lo tiene». So the confirmation says «Puedes deshacerlo mientras sigan en tu biblioteca» for that group. And when something is about to be deleted for good from the library that such an undo still needs, that screen says so: «Es la única copia que queda de un juego que quitaste de Mi Anbernic».

**What is kept on the computer** goes to `devices-kept/<device>/<job>` inside Coverly's data folder (**new**), with a `manifest.json` beside it: device, card, original place, checksum, game, list entry, and whether another copy is known. Putting a file back needs only the manifest, not the journal. The folder never empties by itself. Settings shows what it takes and has «Vaciar…», which lists apart the games with no other known copy and asks about them separately. It refuses while the job is paused.

### 8.2 Interruptions

**V34. A job that stops waits for the user.** If the card leaves, the job pauses at once and says what was copied. It never continues by itself on reconnection: it shows «Continuar» and «Deshacer». The unfinished file has its temporary name and is redone. If the card is full, the job pauses with the same options. Continuing and undoing go through `resolve_storage` (V8), so another card with the same games makes Coverly ask, never act.

**Undoing a copy reads each file whole before deleting it** and compares it with the checksum stored when it was copied. It also reads the library's file:

- Other bytes: the file stays and is listed. It may be the user's own.
- It is not there: nothing to do, and it stays pending and listed (V8). It does not count as undone.
- The library no longer has the same bytes: the copy stays, with «Es la única copia».
- The game list is edited entry by entry, taking out only the entries Coverly added. The whole file is never restored over one that changed. What could not be edited is reported.

**The card returns at another path** (`/Volumes/SD 1`, another drive letter). **Settled in C1b:** the paths of a copy's journal are relative to the card, so nothing is rewritten: once the card is recognised, the copy goes on or is undone there. A copy whose undo stopped is not copied again: the undo is finished or closed.

When the card is a **source** (C2, D1), after `resolve_storage` answers, `rebase_device_job` (**new**) moves the group to the new path:

1. It writes a small record beside the journals: storage, old path, new path.
2. It rewrites each journal of the group, whether the card is its root or its source, and its plan, tag and disks. Each file is replaced in one step, and doing it twice changes nothing.
3. It deletes the record.

A record found at the next start is finished first. A job does not run while its plan and its journal name different places. Neither path may be inside the other.

If the right card cannot be confirmed for undoing a removal, the user can still put the files back on the card they name, without overwriting, or «Guardar en otra carpeta». A file that is already there with the same bytes is left, and its step stays pending until the user says «Darlo por terminado».

### 8.3 Surprises

| What happened | What Coverly does |
|---|---|
| The card was changed outside Coverly | The next read finds it: added, missing and changed files. Nothing is copied over a changed one without asking |
| Many games are missing at once: 20 % or more of the last read of that storage, with a minimum of 10, or a system folder that had 10 or more and now has none | Stops before drawing conclusions: «Faltan 340 de los 900 juegos que había. ¿Los quitaste tú?». Until answered nothing is held and nothing copied |
| The card is another one, in the same slot | V7: it is not taken as the first |
| The card was formatted | Usually it has a new id and no file of Coverly's, so it is unknown. «Es la tarjeta de Mi Anbernic, la formateé» links it, keeping the choice and dropping the old read |
| Another program is writing | The files that differ from the plan are left out and listed |
| The card is read-only (lock tab, damaged) | It compares, and its own file is not updated; copying is disabled with the reason |
| Android keeps the card as its own internal storage | It is encrypted and only that console reads it ([Android](https://source.android.com/docs/core/storage/adoptable), read 2026-12-22). «Esta tarjeta es de la consola y no se puede leer aquí. Usa el cable». Coverly never offers to initialise it. It is only a guess when the card shows no readable partition |
| The console and Coverly changed the same game list | Edited entry by entry on the current file, with a backup. By cable the console is on, and V40 adds more |
| A symbolic link in the way | Refused, as moves do today |
| The library location is disconnected | Its games show the last known state and are left out of the copy: «En un disco sin conectar» |
| The device's other card is not connected | Its games show «En la otra tarjeta, sin conectar» and are never offered for copying (V42) |

### 8.4 Limits of the card

- **4 GB per file on FAT32.** `file_system_is_fat32` decides, and each larger file is refused before starting, with its name. It suggests exFAT only when the profile says that firmware reads it; Onion asks for FAT32 ([Onion, "Fresh install"](https://github.com/OnionUI/Onion/blob/main/website/docs/02-installation/01-fresh-install.mdx), read 2026-12-22).
- **Names.** The characters FAT and exFAT do not accept are replaced by `safe_file_name`, and two names that differ only in case count as the same (`name_key`). A track named inside a `.cue` is never renamed: that game is refused with the reason.
- **Files per folder.** `fat_dir_slots` limits a FAT32 folder, as when organising.
- **macOS companions** (`._*`) that a copy creates are cleaned with `clean_apple_doubles`.
- **ext4 cards.** macOS and Windows do not mount them. Coverly explains it («El ordenador no puede leer la partición de juegos de esta tarjeta», never «vacía») and suggests no driver.

### 8.5 Licences, keys and BIOS

**V35. They never travel by themselves.** Files recognised by name (`prod.keys`, `.rap`, `.tik`, `.zrif`…) are not read, copied, moved or compared. The preview counts them: «2 archivos de licencia se quedan en la biblioteca. Cópialos tú si tu consola los necesita».

- For devices the name rule is stricter than `is_key_material`: `never_travels` (**new**) also catches copies and added endings, such as `prod (1).keys`, `prod.keys.bak` and `prod.keys.txt`.
- Only file types the plan knows are copied. An unknown file, such as a text that holds a zRIF, is never opened to find out; it stays.
- **Archives.** Every name listed inside is checked when planning and again when extracting. An archive that would travel whole and has a licence inside is not copied, with the reason. One that is extracted leaves that entry out and says so.
- Content that carries its ticket inside its own file is copied unchanged, and Coverly does not look for it.
- A game folder that contains them is copied file by file without them. BIOS files are left out the same way, by the rule organising uses (`LeftReason::Bios`).
- On the device they are neither listed nor touched, and removing a game leaves them in place. The same rule applies when bringing a game back (V36).

## 9. Bringing back, both ways, several devices (tandas D1 and D2)

### 9.1 From the device to the library

**V36. It is the import that already exists,** started from the comparison with the chosen games: `preset` in copy mode, `OrganizeOptions::only` with their paths, `check_source` and the duplicates check. The device keeps its files. The user sees which library location each game goes to, by the library's rules. Then the pair is linked, and shows «Al día, comprobado» because the copy was read whole.

Today that import takes saves along with their ROM. It gets an option, `OrganizeOptions.leave_saves` (**new**), that takes saves and states out of the companions and counts them as left. The preview says «Su partida se queda en Mi Anbernic». Licences stay by V35. A game with `odd_sheet`, or that is «Falta terminar», is not imported. One that seems incomplete (V51) is listed apart and comes only if the user asks for it.

### 9.2 Conflicts

Each one starts at the option that changes nothing.

| Conflict | Options (first is the default) |
|---|---|
| Other version | Leave both; use the library's; bring the device's to the library as another version |
| Other format | Leave both; use the library's |
| Changed on the device after Coverly copied it | Leave it; keep it in the library too; put back the library's |
| Changed on both sides | Leave both; choose one by one |
| Name taken by a different game | Do not copy; copy with another name |
| May be the same | Not decided; they are the same; they are different |
| Removed on the console | Do not copy; copy again |
| Removed from the library, still there | Leave it; bring it back; remove it (§8.1) |
| Another picture in the slot | Leave it; use the library's |

An answer can be used for all of the same kind («Hacer lo mismo con los otros 14»), always visible in the preview before anything runs. There is no mirror mode: no option makes one side equal to the other by deleting.

**Both ways** is one preview with two lists, «Se copiará a Mi Anbernic» and «Se traerá a la biblioteca», run as two jobs in that order, each with its own undo.

### 9.3 Several devices, and devices with several cards

- The «Dispositivos» section of the start screen shows each device with its state, how much is pending and its space.
- «Ver todos» opens one table by game with a column per device, from what is stored, with no card connected. Each column says when it was last read.
- The library gets the filter «En {dispositivo}» and «En ningún dispositivo», and the game sheet a line «Está en Mi Anbernic y Mi Ayaneo».
- Two connected devices have a plan and a job each. Jobs run one after another, as today.
- Copying one device's choice to another shows the differences first, as with a template.

**V42. Each firmware has its own rule for two cards** (dossier §8), stored in the profile. «Añadir otra tarjeta» is offered only where it makes sense.

| Firmware | Rule | What Coverly does |
|---|---|---|
| muOS | ROMs of all cards are shown together. Each `MUOS/<x>` folder is taken whole from the second card if it exists there, even if empty | From C1 on, it never creates a missing `MUOS/<x>` folder without asking. On a second card it would hide the one on the first. The default is to copy the games without art and say why. With only one card connected, it says that the other may have the art that is shown |
| Knulli | One card at a time, each complete | A second card is another device. «Añadir otra tarjeta» is not offered |
| Anbernic with Linux, as sold | It has two slots and mounts both, but whether it joins their games is not confirmed (§16.2) | Each card is added apart until Miguel's check answers. The window says so (11.2) |
| ES-DE and RetroArch on Android | One folder of ROMs, and the app's data elsewhere | Two places of one device (V18), and two storages by cable: the internal memory and the card |

**V52. A profile says whether somebody tried it on a console.** Miguel approved the order Anbernic, muOS, Knulli, but none of his consoles is known to run muOS or Knulli, and Knulli on the RG SP is doubtful: its latest stable version has no image for it ([consoles](../../02-research/devices-consoles.md) §2.2). Building them in that order still holds; saying they work would not. Each profile starts as «Sin probar en una consola», and becomes «Probado en una RG SP» with the model when Miguel's list passes. It is shown when choosing it (11.2) and in the preview of a copy (11.4): «Nadie ha probado todavía Coverly en una consola con muOS. Empieza con pocos juegos». The table of §16.2 says what each check proves.

With several storages:

- A new game goes to the storage that already has its system. If both or neither have it, the user picks.
- A game last seen on a card that is not connected is «En la otra tarjeta, sin conectar»: not missing, not pending.
- A game on both cards is removed from the one the user names.
- Two devices that are the two cards of one console can be joined: the picks are added together, and rules that disagree are asked about.

## 10. Place for saves (block 5)

Ready for it, with no behaviour: the roles `saves` and `states` in `device_places`, the part `saves` in the matrix with its text, a last column in the comparison that is not drawn yet, and `save_files`, which already exists.

What this block does guarantee: no plan copies, overwrites, renames or removes a file that `is_save_suffix` recognises, that is in a game's `Saves/` folder, or that is in the `saves` or `states` places. Saves with other names (memory cards, folder games) cannot be recognised by a list, so the guarantee for them is the general one of V33: what Coverly does not know, stays.

## 11. Screens (tandas A to D)

The look is the current one: `--cr-*` tokens, petrol for the main action, the manila tag only for a short notice, the slot mark (`slot-mark.tsx`) for the state of each game. Tables and lines, not a grid of cards. No capitals for labels. State is always written and never only a colour. Everything works at 900 × 600 and with the keyboard. Below are the sketches at that width; the wide window only adds air and the columns named.

`Screen` in `navStore.ts` gains `'device'`. New components go in `src/components/devices/`.

### 11.1 Start: «Dispositivos»

Replaces the text `start.devices.soon`.

```
Dispositivos                                        [Añadir dispositivo]

 [icon] Mi Anbernic        Conectado    12 por copiar      18 GB libres   [Abrir]
 [icon] Mi Ayaneo          Sin conectar Leído el 14 de dic 212 GB libres  [Abrir]

 Conectado y sin añadir
 [disk] SIN TITULO         64 GB        Parece muOS                       [Añadir]
 [cable] Consola Android   Por cable    Coverly todavía no la ha mirado   [Añadir]
        BATOCERA           256 MB       Es la partición de arranque. Los
                                        juegos están en otra.
```

| State | What it shows |
|---|---|
| Empty | «Conecta la tarjeta de tu consola y compárala con tu biblioteca.» [Añadir dispositivo] |
| Not connected | Last read, still opens |
| Reading | «Leyendo… 340 de 900 juegos» in the row |
| Needs an answer | Manila tag «¿Qué tarjeta es?» and [Resolver] |
| Paused job | «Copia a medias» and [Ver] |
| Same as last time | «Igual que en la última lectura», with its date |
| No library | «Primero elige tu biblioteca», with its button |

Disks with games go first. Under the list, one line: «Si tu ordenador ofrece inicializar o formatear la tarjeta, di que no». In tanda A the column «12 por copiar» says how many games there are instead («903 juegos»). A game on another device of the same profile shows its name in the opened row.

Connecting a card or a known console only notifies and reads. It never opens a window, never copies, and writes nothing, not even the card's own file (V46). The line of the cable appears from E. Importing from a disk and opening it on its own stay where they are today.

### 11.2 Add a device

One window with everything detected, not a series of steps.

```
Añadir dispositivo                                                    [x]

 Dónde      /Volumes/SIN TITULO                             [Cambiar…]
 Nombre     [ Mi Anbernic              ]   Solo se usa en Coverly.
 Icono      [icon v]
 Usa        [ muOS                    v]   Lo hemos reconocido por su
                                           carpeta MUOS.
 Juegos en  ROMS                                            [Cambiar…]
 Partidas   MUOS/save      Coverly no las toca todavía.

 [x] Guardar una ficha en la tarjeta
     Una carpeta pequeña, de 4 MB como mucho, para reconocerla y no leer
     todos los juegos cada vez. Guarda la lista de los juegos que hay en
     la tarjeta. Es lo único que Coverly escribe ahora. Puedes borrarla
     cuando quieras.

 Encontrado: 903 juegos de 14 sistemas.
                                          [Cancelar]  [Añadir y comparar]
```

The tick and its text arrive with A2. In A1 its place says «Coverly no escribe nada en la tarjeta».

| State | What it shows |
|---|---|
| Tick of the file off | «Coverly no escribirá nada en la tarjeta. Al conectarla en otro ordenador tardará más y puede preguntarte cuál es.» |
| The card already has a file of Coverly's | «Ya tiene una ficha de otro ordenador con Coverly. Usaremos la misma.» The tick stays, and off means not writing it |
| Read-only card | The tick is off and disabled: «La tarjeta está protegida contra escritura» |
| The user chooses «Anbernic» in «Usa» | «¿Tu Anbernic lleva Android?» [Sí] [No, Linux] [No lo sé], with the model as an example: «La RG Rotate lleva Android; la RG SP, Linux». [Sí] chooses «Anbernic con Android», [No, Linux] «Anbernic (Linux, de fábrica)», and [No lo sé] chooses the first when the card has an `Android` folder and otherwise explains how to find out. The device can be added after any of the three |
| Folders without a known system | «Hay 4 carpetas que no reconocemos» [Decir qué sistema es cada una]: one line per folder with a list of systems and «No es de juegos». The button does not wait for it, and the count says «y 4 carpetas sin mirar» |
| A profile nobody tried (V52) | «Nadie ha probado todavía Coverly en una consola con muOS» |
| Another device has the same profile | «De momento cada tarjeta se añade por separado», with the names «Mi Anbernic, tarjeta 1» and «tarjeta 2» proposed |
| The games of a known one on another card | «Tiene los juegos de Mi Anbernic, pero es otra tarjeta, o la misma formateada» [Es otra] [Es la de Mi Anbernic] (V7) |
| Frontend not recognised | «No sabemos qué usa. Elígelo para copiar cada cosa en su sitio.» The button waits |
| Two possible | Both, with why |
| Empty card | «No hay juegos todavía.» It can be added |
| It is a library location | «Esta carpeta es de tu biblioteca» and no button |
| It looks like the library by another route | «Esto parece tu biblioteca vista por otro camino» [Es otra carpeta] (V9) |
| It is a boot partition | «Es la partición de arranque. Los juegos están en otra» and no button |
| Its id is that of another device | «¿Es una copia de la tarjeta de Mi Anbernic?» [Es la misma] [Es una copia] (V7) |
| Already added | «Ya está añadida como Mi Anbernic» [Abrirla] |
| Seems to be a known one | «Se parece a Mi Anbernic» [Es la misma] [Es otra] |
| No permission | The system's reason and how to give it |

### 11.3 A device: compare

One table by game, not two file trees.

```
< Inicio   [icon] Mi Anbernic   muOS   Conectado  [Comparar ahora] [Qué se lleva…] [...]

 [=========================######..........]  40 GB usados, 6 GB por copiar,
                                              18 GB quedarán libres

 [Por copiar 12] [Por actualizar 3] [Solo en la biblioteca 4.210]
 [Solo en Mi Anbernic 31] [Al día 856] [Otra versión 4]  Más v
 A 340 juegos les falta algo. Verlo           [Buscar…]  [Sistema v]

 [-] Juego                 En la biblioteca  En Mi Anbernic   Qué pasará      Tamaño
 [x] Chrono Trigger        USA, zip          No está          Se copiará      3 MB
 [x] Metroid Fusion        Europa            Europa           Falta 1 DLC     8 MB
 [ ] Final Fantasy VII     3 discos, PBP     3 discos, CUE    Nada. Decidir…  1,3 GB
 [ ] Mi homebrew           No está           nes              Nada. Traer…    40 KB

 12 juegos, 6 GB.                                        [Copiar 12 juegos…]
```

The tick of the header takes every row of the filter, and the line at the foot says it: «Elegidos los 4.210 de este filtro» [Quitar la selección]. With rows of «Solo en la biblioteca» ticked, the button is [Llevar 38 juegos…] and opens 11.5.1 when any of them has an update or a DLC to choose. With none, it adds them and says so.

«Comparar ahora» reads what is new or changed and, from A2, updates the card's own file. The rest of the time the screen shows what the read by itself found.

At 900 the two «En…» columns move into the opened row:

```
 v [ ] Final Fantasy VII     Mismo juego, otro formato               1,3 GB
       En la biblioteca   3 discos en PBP, 1,3 GB
       En Mi Anbernic     3 discos en CUE y BIN, 2,1 GB
       Se quedan los dos como están.        [Cambiar por el de la biblioteca…]
       [Comprobar del todo]   [No son el mismo juego]
```

[Cambiar por el de la biblioteca…] arrives with C2 and opens its own confirmation (V30).

«Más» holds «Parece incompleto», «Puede ser el mismo», «Otro formato», «Cambió en Mi Anbernic», «Lo quitaste», «Sin comprobar», «Su lista de discos no cuadra», «En la otra tarjeta» and «En un disco sin conectar». Each «Al día» row says how it is known (V13).

**In tanda A** the screen has no ticks, no space to be added and no «Qué pasará»: only «Comparar ahora», the filters «Solo en la biblioteca», «Solo en Mi Anbernic», «Al día», «Otra versión», «Otro formato», «Puede ser el mismo», «Parece incompleto» and «Sin comprobar», the opened row, «Comprobar del todo» and pairing by hand. «Por copiar», «Por actualizar» and the line of missing parts arrive with B2, and the copy button with C1.

| State | What it shows |
|---|---|
| Same as last time | «Igual que en la última lectura, el 14 de diciembre.» |
| It seems incomplete | «En Mi Anbernic parece incompleto: tiene 1,2 GB y debería tener 3,6 GB.» and what each side has |
| From the file of another computer | «Según la ficha de la tarjeta» in each such row (V47) |
| The file is missing | One line: «La ficha ya no está en la tarjeta» [Crearla otra vez] [No usar ficha] |
| First read | The table fills by system; «Leyendo SNES, 3 de 14 sistemas» [Parar] |
| Checking contents | The table works; one line at the foot with the progress |
| Everything up to date | «Mi Anbernic está al día.» and how many games it has |
| Nothing chosen | «Todavía no has elegido qué llevar.» [Elegir qué se lleva] |
| Empty library | «Tu biblioteca no tiene juegos. Puedes traer los de Mi Anbernic.» |
| Not connected | «Esto es lo que había el 14 de diciembre.» The choice can be edited, copying waits |
| Could not be read whole | «No pudimos leer 2 carpetas de la tarjeta. No sacamos conclusiones de lo que falta.» [Ver carpetas] [Reintentar] |
| It changed a lot | The question of §8.3, above the last known table |
| Which card is it? | «¿Es Mi Anbernic o Mi Ayaneo?» with one button for each, above the last known table. Nothing is read into it until then |
| Read after an answer | «Has dicho que es Mi Anbernic.» [No era esta tarjeta] [Sí, es esta] |
| Filter without results | «Ningún juego coincide» [Quitar filtros] |

### 11.4 Copy: preview, progress and end

```
Copiar a Mi Anbernic                                                  [x]

 Se copiarán 12 juegos y 9 carátulas, 6 GB. Quedarán 18 GB libres.
 3 juegos ya tienen otra carátula. Se quedan como están.
 No se quitará ni se cambiará nada de lo que hay.

 v SNES, 8 juegos                  a ROMS/SNES                       22 MB
 > PlayStation, 4 juegos           a ROMS/PS                         5,9 GB
 > No se copiarán 2                Un archivo pasa de 4 GB, y esta
                                   tarjeta no lo admite
 > Se quedan en la biblioteca      2 archivos de licencia

                                       [Cancelar]  [Copiar 12 juegos]
```

| State | What it shows |
|---|---|
| The card was recognised by an answer | «Vas a escribir en esta tarjeta de 64 GB. Tiene Juego A, Juego B y Juego C. ¿Es Mi Anbernic?» [Sí, es esta] [No], above everything (V7) |
| A profile nobody tried (V52) | Its line, with «Empieza con pocos juegos» |
| Some seem incomplete | «No se copiarán 2: parecen incompletos en tu biblioteca» [Verlos], each with [Copiarlo de todas formas] |
| By cable | «Cierra el juego y el menú de juegos de la consola antes de seguir», and again before the lists (V40) |
| Copying | `ApplyProgress`: game, count, bytes, time left once there is a measure. [Parar] «No desconectes la tarjeta» |
| Card removed | «Se desconectó Mi Anbernic. Se copiaron 7 de 12 juegos.» [Continuar] (when it returns) [Deshacer] |
| Card full | «No queda sitio. Se copiaron 7 de 12.» [Continuar] [Deshacer] |
| The job is not of this card, or it changed a lot (V8) | «Este trabajo no se hizo en esta tarjeta, o ha cambiado mucho desde entonces.» [Ver los archivos] |
| Undone in part | «Deshecho en 9 de 12 juegos. 3 ya no están en la tarjeta.» [Verlos] [Darlo por terminado] |
| What was written does not read the same (V32) | «Esta tarjeta no guarda bien lo que se copia. No borres esos juegos de tu biblioteca.» [Ver qué juegos] |
| Does not fit | «Faltan 3 GB. Lo que más ocupa: PlayStation, 5,9 GB.» [Cambiar qué se lleva] |
| The plan expired | «Mi Anbernic cambió. Esta es la lista nueva.» with what changed marked |
| Finished | «12 juegos copiados. Ya puedes expulsar la tarjeta.» [Expulsar] [Deshacer] [Ver detalles], and the step to do on the console, if the profile has one (V32) |
| Finished with problems | «Se copiaron 11 de 12.» and the one that failed, with why and [Reintentar] |

### 11.5 What goes

```
< Mi Anbernic      Qué se lleva                       [Plantilla v]

 Se llevan  (o) Solo lo que elija   ( ) Toda la biblioteca
 Colecciones que sigue   Favoritos, Para el tren              [Cambiar…]

                 Va    Act.   DLC   Mods  Trucos Extras  Arte   Ocupa
 Mi Anbernic      -    [x]    [x]   [ ]   [ ]    [ ]     [x]    46 GB
 SNES            sí     x      x     no    no     [-]     x      1,2 GB
 PS2             [no]   x      x     [x]   no     no      x      0
 ...
 Marcado en negrita lo que cambiaste. El resto es como en Mi Anbernic.

 12 juegos y 2 sistemas con su propia elección   [Verlos]
 [================######..........]  Cabe. Quedarán 18 GB libres.
```

- An inherited value is plain text, an own one is a box. Its accessible name says it whole: «Mods en PS2: sí, elegido aquí».
- Focusing a cell shows the origin and «Volver a lo de Mi Anbernic».
- «Va» is whether the games of that system go (V21). It is not a part.
- A part the console cannot use has a dash and its reason on focus. So has one whose folder is not known, with [Elegir carpeta] (V24).
- B2 draws the row of the device, and games have their own answer in 11.5.1 and in their sheet. B3 adds the rows of systems and the rest of the matrix.
- «Extras» opens the six categories, the user's own and the loose files. «Partidas» is the last row: «Llegará con las partidas».
- In the sheet of a game the same list has one more level, with its items:

```
 En Mi Anbernic
 Juego            Sí, por la colección Favoritos            [Cambiar v]
 Actualizaciones  La última, como en Mi Anbernic            [Cambiar v]
 DLC              2 de 3, elegido aquí          [Volver a lo de PS2]
    [x] Mapas extra   [x] Traje dorado   [ ] Banda sonora
 Mods             No, como en PS2                           [Cambiar v]
```

| State | What it shows |
|---|---|
| Not connected | Everything can be edited; space uses the last figure, with its date |
| It does not fit | The bar goes past its end, with «Faltan 3 GB» and the three systems that take the most |
| Sizes still being measured | «Calculando…» instead of a number that would change |
| Template | A window with what changes, before applying it |

#### 11.5.1 What goes with each game: for all, or one by one (V48)

The same panel for games to take, for what is new and for what is missing. It takes the place of the table, inside the device's screen, with the space bar always in view. It is not a window over another.

```
< Mi Anbernic      Llevar 38 juegos

 Para todos
 [x] Actualizaciones   La última v     24 juegos tienen              1,8 GB
 [-] DLC               30 de 31        9 juegos tienen               4,1 GB
 [x] Carátula                          38 juegos                       6 MB
 > Mods, trucos y extras               No van

 Uno por uno    [Todos] [Con actualización o DLC 27]          [Buscar…]
 v [x] Juego de ejemplo A    Actualización 1.3    DLC 2 de 3         1,1 GB
        [x] Actualización 1.3                                        400 MB
        [x] DLC  Mapas extra                                         300 MB
        [ ] DLC  Banda sonora                                         90 MB
 > [x] Juego de ejemplo B    Sin actualización    Sin DLC              3 MB
 > [ ] Juego de ejemplo C    No se llevará

 6 actualizaciones se quedan en la biblioteca: se instalan en el emulador.
 1 juego con su propia elección   [Verlo]   [Aplicar lo de todos también a ese]
 [ ] Usarlo también para los próximos juegos de Mi Anbernic
 [================######..........]  Cabe. Quedarán 12 GB libres.
                                          [Cancelar]  [Añadir a la copia]
```

- It opens on «Con actualización o DLC» when there are more than 20 games: the others have nothing to decide.
- «Para todos» acts on every game of the panel, not only on those of the filter in view, and the count beside it changes at once.
- A half tick is said with words too: «DLC, 30 de 31 elegidos». Pressing it ticks them all, except in games with their own answer.
- Unticking a game here leaves it out of what is being added. «No llevarlo más» is in its menu.
- Nothing is copied from here. The button adds to «Por copiar», and the preview of 11.4 is still the only step before writing. It also has «Cambiar qué va con ellos», which comes back here.
- Keyboard: arrows move, Space ticks, Shift with arrows and Space ticks a range, right and left open and close a game. The list is virtual, with 4,000 games as with 10.

| State | What it shows |
|---|---|
| What is new | Title «Novedades para 14 juegos», ticked as the device's normal |
| What was already missing (`as_is`) | Title «A 340 juegos les falta algo», nothing ticked, and «Para todos» with its three lines ready to tick |
| None has updates or DLC | The panel does not open |
| Sizes still being measured | «Calculando…» in that line only |
| It does not fit | The bar of V25, and the lines that take the most first |
| The answer changes the normal of the device | «Desde ahora, los DLC no van a Mi Anbernic salvo que lo digas» beside the tick, before pressing |

### 11.6 Remove, all devices, settings of one

```
Quitar 5 juegos de Mi Anbernic                                         [x]
 Se liberan 2,1 GB.
 3 están iguales en tu biblioteca. Puedes deshacerlo mientras sigan en ella.
 De 2 guardamos una copia en este ordenador (900 MB). Puedes deshacerlo.
   1 no está en tu biblioteca: es la única copia que conocemos.
 Lo que Coverly no reconoce se queda en la tarjeta. Pueden ser partidas.
 > No se quitará 1 más: su carpeta tiene 3 archivos que no conocemos.
                                                 [Cancelar]  [Quitar 5]
```

```
Todos los dispositivos                              [Buscar…] [Sistema v]
 Juego                    Mi Anbernic          Mi Ayaneo
                          Leído hoy            Leído el 14 de dic
 Chrono Trigger           Al día               Al día
 Final Fantasy VII        Otro formato         No está
```

The «...» menu of a device has: Nombre e icono, Qué usa, Carpetas, Sistemas y emuladores, Añadir otra tarjeta (tanda D2), Leer todo otra vez, Ficha de la tarjeta, Historial, Quitar juegos…, Olvidar este dispositivo…. The history uses `JobHistoryView` filtered by the device.

```
Ficha de la tarjeta
 Actualizada hoy a las 18:20. Ocupa 1,2 MB.
 Sirve para reconocer la tarjeta y no leer todos los juegos cada vez.
 Guarda la lista de los juegos que hay en la tarjeta. No guarda tu nombre,
 tus partidas ni el nombre de tu consola.
 [Actualizar]   [Borrar la ficha]
 [ ] No usar ficha en esta tarjeta
```

«Borrar la ficha» needs the card connected and asks nothing: no game is lost, and it can be made again. It leaves the tick on «No usar ficha», or it would come back by itself.

### 11.7 Texts

They live in `locales/{es,en}/ui.json` under `devices.*`, with the plural forms i18next uses. The base words:

| Spanish | English |
|---|---|
| Dispositivo | Device |
| Qué se lleva | What goes on it |
| Por copiar / Por actualizar | To copy / To update |
| Otra versión / Otro formato | Different version / Different format |
| Solo en la biblioteca / Solo en {name} | Only in the library / Only on {name} |
| Al día, comprobado / Al día, sin comprobar del todo | Up to date, checked / Up to date, not fully checked |
| Al día, copia igual | Up to date, identical copy |
| Parece incompleto en {name} / en la biblioteca | Seems incomplete on {name} / in the library |
| Cambiar por el de la biblioteca… | Replace with the library's… |
| Anbernic con Android / Anbernic (Linux, de fábrica) | Anbernic with Android / Anbernic (Linux, as sold) |
| Decir qué sistema es cada una | Say which system each one is |
| Darlo por terminado | Mark as finished |
| Sin probar en una consola | Not tried on a console yet |
| Al día, según el propio archivo | Up to date, according to the file itself |
| Mismo juego y versión, sin comprobar | Same game and version, not checked |
| Igual que en la última lectura | Same as the last time it was read |
| Llevar a {name} | Take to {name} |
| Puede ser el mismo | May be the same game |
| Cambió en {name} | Changed on {name} |
| Como en {name} / Elegido aquí | Same as {name} / Chosen here |
| Copiar {count} juegos | Copy {count} games |
| Quitar de {name}… | Remove from {name}… |
| Traer a la biblioteca | Bring to the library |
| Falta terminar | Not finished |
| Ya puedes expulsar la tarjeta | You can eject the card now |
| Comparar ahora | Compare now |
| Ficha de la tarjeta | Card file |
| Guardar una ficha en la tarjeta | Keep a small file on the card |
| Según la ficha de la tarjeta | According to the card file |
| Para todos / Uno por uno | For all / One by one |
| Con su propia elección | With their own choice |
| Usarlo también para los próximos juegos | Use it for the next games too |
| Conectar por cable | Connect with a cable |

## 12. Android with a cable (tandas E, F and G)

Facts and sources: [devices-adb](../../02-research/devices-adb.md) for debug mode, [devices-android-access](../../02-research/devices-android-access.md) for MTP. All read on 2026-12-22. Nothing was tried on an Android console.

As sold, and to be confirmed with his cards, the Ayaneo Pocket DS runs Android 13 and the RG Rotate Android 12, so the cable should serve both. The RG SP, as sold, runs Linux: for that one, the card.

**V37. The main route is the console in debug mode (ADB), as Miguel asked on 2026-12-22.** The evidence supports him. Against MTP, ADB gives real paths, sizes over 4 GB, a checksum worked out **on the console** (so a copy is proved without bringing it back through the cable), renaming, and the card's own id. The reason this spec gave against it was wrong: Google's program is not needed. The protocol is public, and Coverly can speak it on its own.

- **The library: `libadb`,** version 0.9.0 exactly, MIT ([crates.io](https://crates.io/crates/libadb)). It is written in Rust, opens the USB port with `nusb`, installs nothing and starts no program in the background. About 1 MB more in the app, measured on macOS.
- **Why not the better known one, `adb_client` 4.0.1:** in a test against a fake device it said «done» to a copy the device had refused for lack of space, read a 5 GB file as 1 GB, and gave no result code for commands. It also brings a C library.
- **What worries us of `libadb`:** it is four months old, has one author and few users, its own tests run only on Linux, and it depends on `rsa` 0.9, which has a [published weakness](https://rustsec.org/advisories/RUSTSEC-2023-0071.html) of medium level that over a local cable looks hard to use (our reading, not proved). That is why nothing goes into the app before the trial of §16.2.
- **If its author stops,** nothing breaks in what is installed. The version is fixed, one file of Coverly uses it (`devices/adb.rs`, **new**), and the rest only sees `DeviceFs`. Then, in this order: keep the version, with a copy of ours that its licence allows, corrected where needed; write our own small client over `nusb`, because Coverly needs few parts of the protocol; and meanwhile the card, which always works.

`DeviceFs` (**new**, modelled on `ListingFs`) lists, reads, uploads, renames and deletes with relative paths, and **says what it can do**: checksum on the console, rename, id of the card, exact free space. The comparison (§5) and the choice (§6) do not change. The scan of today walks folders of the computer, so E teaches it to work over a listing already made.

**V38. Tanda E: connect, recognise, compare.**

- **Nothing is touched before the user says so.** Coverly sees that something with debug mode is plugged in from what the USB port announces, without opening it. It opens it when the user presses «Añadir», or by itself when it is one they already added.
- **Identity.** The serial number of the USB port, stored only as a hash with a salt of this installation. Known placeholders are ignored. It says which console; the volume, its content and Coverly's own file say which card (V7). It is never logged or exported in clear.
- **What it reads.** One request per folder for the listing, with sizes over 4 GB. If the console cannot give those, it asks file by file, and never trusts the old short sizes. Then 128 KiB of what is new or changed. The whole read of step 5 is done by the console itself with `sha256sum`, and compared with the library's file, read here with the same sum. (`sha2` is already in `Cargo.lock` through others; E makes it a direct dependency.)
- **An unreadable folder inside the chosen places makes the read incomplete** (V11). «No deja entrar» is never «vacío». Any other folder is not even tried.
- **Both storages of the console are looked at:** the internal memory and the card, each with its own file and read. The folders of V5 are looked for in both **by name, one by one**, without listing what else is there (V11). That answers where Miguel's `ES-DE` folder is without him having to know.
- **What the volume says of itself by cable** (id, size, file system) is kept apart from what the reader said, and never compared with it (V7).
- **Coverly's own file** is read, and written with the rules of V46, straight over the older copy: the good one is still there if the cable is pulled.
- `Android/data` should be reachable on Android 12 and 13 as they come, and a maker can close it. It is tried only when the user turns on a part that needs it (V24), never from the version.

**V49. Debug mode gives the computer much more than Coverly needs, so Coverly limits itself.** Android does not enforce this limit; Coverly does, and a test guards it.

- **It says so before the user accepts:** «Con la depuración activada, este ordenador puede hacer mucho más que copiar juegos: instalar aplicaciones, leer datos y cambiar ajustes. Coverly busca por su nombre las carpetas de juegos, mira y copia solo en las que elijas, y guarda allí su ficha si la aceptas. Apágala cuando termines».
- **It reminds the user to turn it off** whenever the console disconnects and when a comparison or a job ends, not only after copying. While it is connected, its screen shows «Depuración activada».
- **Two services only:** files, and a closed list of commands: `sha256sum`, `head -c`, `mv -n -T`, `mv -f -T`, `rm -f`, `rmdir`, `mkdir -p`, `stat`, `stat -f`, `sync`, and `getprop` for the model and the Android version. Each is a function with its arguments. There is no «run this». `mv -f -T`, which replaces, accepts only game lists and pictures of Coverly's, never a game.
- **Paths** only inside the chosen folders, quoted and without line breaks. The exceptions are exactly these: `stat` over the fixed list of names of V11 at the root of each storage; `stat -f` of each storage; one level of the root, when the user presses [Elegir carpeta]; and the three files of `.coverly`. A test fails on any other.
- **A link is refused, not followed,** as on a disk (§8.3): `stat` tells one, and no command to resolve it is needed.
- **Never:** installing or removing apps, settings, screen, logs, administrator mode, restarting the console, other ports, or debugging without a cable.
- **A key for each console,** made by Coverly. Whoever has it can do on that console all that debug mode allows, so it is kept in the system's own store (Keychain, Credential Manager, Secret Service), with the `keyring` crate the app already uses for the keys of its sources. Only if there is none does it go to a file that only the user can read, left out of the system's backups where that is possible, and the screen says so: «Este ordenador no tiene un almacén de claves. La guardamos en un archivo». Never the one of other programs (`~/.android/adbkey`), never in an export, a log or the card.
- **The key does not last for ever.** Coverly deletes it when the console is forgotten and after 90 days without use; the next time, the console asks again. «Olvidar» explains that deleting it here does not cut access to a copy of it: «Para quitar el permiso del todo, usa «Revocar autorizaciones» en la consola».
- **The console asks once.** Coverly first asks in silence whether it is known, and the console shows its question only after the user presses [Conectar]. Android forgets a computer after 7 days without connecting: seeing the question again is normal, and the screen says so.
- **It never starts or stops an `adb` program.** If another one has the console, it says so (V39).

**V39. What can be in the way, and what the screen says.** Coverly closes no other program.

| What happens | Text |
|---|---|
| No console seen | The steps below |
| The console is asking | «Mira la consola: pregunta si permites la depuración. Comprueba que la huella es esta y toca Permitir» with the fingerprint |
| The user said no there, or it expired | «La consola no ha dado permiso.» [Volver a pedirlo] |
| Another program has it | «Otro programa de Android, por ejemplo Android Studio, está usando la consola. Ciérralo y vuelve a intentarlo.» |
| Windows without a driver | «Windows no tiene el controlador de esta consola. Puedes usar la tarjeta.» with the maker's page if there is one. Coverly installs none. Android 12 and later should not need it (not tried) |
| Linux without permission | «Linux no deja a Coverly usar este aparato», with the steps. The `.deb` brings a rule for this kind of port only; an AppImage cannot. systemd 258 and later give it by themselves |
| Locked or asleep | «Desbloquéala para seguir» |
| A folder refused | «Coverly no puede entrar en la carpeta de este emulador. Los mods de sus juegos no se copiarán» |

```
Conectar una consola Android                                          [x]

 La consola tiene que estar en modo de depuración. Se hace una vez.

 1. Ajustes, Información del teléfono (o de la tableta).
    Toca «Número de compilación» siete veces.
 2. Ajustes, Sistema, Opciones para desarrolladores.
    Activa «Depuración por USB».
 3. Conéctala con un cable que pase datos, y desbloquéala.

 Con la depuración activada, este ordenador puede hacer mucho más que
 copiar juegos. Coverly busca las carpetas de juegos por su nombre, y
 mira y copia solo en las que elijas. Apágala cuando termines.

 Buscando la consola…                [Usar la tarjeta]  [Conectar]
```

The names of the menus are Android's own in Spanish; a maker can change them, and the text says «puede llamarse distinto en tu consola». «Cómo deshacerlo» opens the three steps back: «Revocar autorizaciones de depuración por USB» (it removes all computers, not only this one), turn off the debugging, and «Olvidar» in Coverly. After connecting, the window is the one of 11.2 with both storages.

**V40. Tanda F: copying by cable, with its own record.** `Writer` needs paths of the computer, so a cable job keeps its own list of steps here: before each step it writes what it is about to do, and after it what happened. The plan, the preview and the texts are those of C1.

The unit is the game (V28), and these steps are done whole for each one before the next:

1. It checks that the names are free and that there is room.
2. It uploads its files with temporary names in the same folder. **Never straight over a file:** Android's service deletes the old one before it starts, so a pulled cable would lose both.
3. It asks the console to save (`sync`).
4. The console works out the `sha256sum` of each, and it must be the library's. The message «copied» of the protocol is never enough.
5. It renames without overwriting, and looks again: that command says nothing when the name was taken.
6. It asks to save again (`sync`), and only when that ends well does the record say «done», with `verified = 1`.

- **The sum may come from the console's memory,** not from the card, and nothing in the closed list avoids it. So `verified = 1` means that the console received it well and was told to save it. What finds a card that did not keep it is the second look of V32, at the next connection. No old version and nothing set aside is ever deleted before the second `sync`.
- **After any cut,** of the cable or of the console, everything recorded since the last `sync` that was seen to end is summed again before continuing. What differs is sent again. Temporaries are deleted and sent again.
- **The console is on, and its frontend may be open.** It could write its game list over Coverly's entries, or lose a favourite saved in between. (What ES-DE keeps in memory and when it saves was not checked.) So the preview asks to close the frontend and any game, and asks again before the step of the lists. Each list is read and prepared, and its sum is asked for again just before replacing it: if it changed, that list starts again. The previous one is kept on the computer. When the job ends, and at the next connection, Coverly looks whether its entries are still there: «La consola volvió a escribir su lista. Faltan 3 juegos en ella» [Añadirlos otra vez].
- **Undo, and from C2 removing and changing a version,** compare that sum before deleting or replacing. If it cannot be done, the file stays and is listed. A change of version puts the old one aside, renames the new one and deletes the old one last.
- What must be kept on the computer (V33) is brought back and checked with the same sum before it is removed there, in the order of V33.
- The same `sha256` is stored for what the reader copied, so a game that arrived with the card can be undone or removed by cable, and the reverse.
- Each job is tied to the console, the storage and its sample. On another one it refuses, even with the same games.
- Archives are extracted and art is prepared on the computer first, and its space is checked.
- No speed is promised. The only figure found is of the library's author (18.7 MB/s up, 40.5 down, USB 2.0). The screen shows what it measures.
- If a Knulli or muOS console offers a cable, it is not used: the card is.

**V50. Tanda G: the cable without debug mode (MTP), last.** Asking everyone for debug mode only to copy games is too much, so the usual «Transferencia de archivos» stays in the plan with `mtp-rs`, the library Miguel asked about (his answer and the explanation are in §20.1). It comes last, reads first, and only writes when reading works. What the research says of it still rules:

- One maintainer, no stable version: an exact version and one file, as with `libadb`.
- `DeviceFs::list` counts what it could not read, built on `collect_objects`. Every call has a time limit, and the USB device is never reset.
- It has no id for the card, so the content and Coverly's own file recognise it. Its dates are not reliable and never let a read wait: there the own file helps only to recognise.
- It never sends a name that is taken: it uploads with a temporary one and renames. It gives no checksum, so what is checked only by size has `verified = 0`, and nothing calls it the same bytes. Undo and removal read the file back whole, or leave it.
- On macOS a service of the system often holds the console. Coverly explains it and ends no service.
- On Knulli it never writes over MTP: its documentation reports damaged file systems ([Knulli, USB](https://knulli.org/play/add-games/accessing-via-usb/), read 2026-12-22).
- **One route per connection.** ADB and MTP are never used together.

**V41. No SMB or WebDAV client.** A shared folder already mounted in the system is a folder and works from tanda A, slower and with a weak identity, so V7 and V9 apply to it. ADB was in this decision until Miguel's answer of 2026-12-22 (V37). Debugging without a cable stays out too: it leaves the console open to the network.

## 13. Command line

**No command writes on a device without `--apply`, or without naming that write.** Those that only change Coverly's database (`add`, `set`, `forget`, `pair`, `split`, `pick`, `rules`, `template`) act at once and say so; `--json` everywhere. New group `coverly device`:

| Command | Does | Tanda |
|---|---|---|
| `device list` | Devices, connected or not, last read | A1 |
| `device add PATH [--name N] [--profile ID] [--icon ID] [--folder SYSTEM=NAME]…` | Adds it, in the database only; without a sure profile it refuses and lists the possible ones | A1 |
| `device set ID [--name] [--icon] [--profile] [--folder SYSTEM=NAME] [--emulator SYSTEM=ID]` | Corrects it, in the database; `--emulator` from B2a | A1 |
| `device forget ID` | Deletes it from Coverly only | A1 |
| `device compare ID [--status S] [--system X] [--check] [--stored] [--fresh]` | Reads the card and shows the table; `--check` reads whole files, `--stored` shows the last read, `--fresh` ignores what is stored. It writes nothing on the card. From A2, `--update-card-file` updates Coverly's own file at the end | A1 |
| `device pair ID GAME LIBRARY-GAME`, `device split ID GAME` | They are, or are not, the same game | A1 |
| `device card-file ID [--create \| --update \| --delete \| --off] [--apply]` | Shows it. With an option, prints what it would write or delete, and does it only with `--apply` | A2 |
| `device pick ID (--game G… \| --system X \| --collection C \| --search T) [--no] [--updates latest\|all\|none] [--dlc all\|none] [--art yes\|no] [--item PATH=yes\|no]` | One game or many, with what goes with them (V48). `--collection` from B2b | B2 |
| `device missing ID [--take updates,dlc,art] [--game G…]` | What the games there lack, and takes it for all or for some. `art` from C1b, the first that knows which covers are missing | B2 |
| `device rules ID [--games all\|chosen] [--system X] [--game G] [--take PART] [--skip PART] [--inherit PART]` | Reads or changes what goes; `--games` is «toda la biblioteca» or only what is chosen; `--system` from B3 | B2 |
| `device template list`, `apply ID NAME`, `save ID NAME` | Templates | B3 |
| `device sync ID [--apply] [--resume JOB] [--large]` | Copies. Conflicts stay as they are; it never removes and never changes a version | C1a |
| `device change ID --game G… [--apply]` | Changes a version for the library's (V30) | C2 |
| `device remove ID --game G… [--apply]` | Removes; what the library does not have is copied to the computer first | C2 |
| `device import ID --game G… [--apply]` | Brings to the library | D1 |
| `device connect` | Consoles with debug mode, and connects one | E |

Undo is the existing `coverly undo`. Exit codes are the ones in use: 2 for a wrong command, 3 for not connected. A device that needs an answer (V7, §8.3) ends with an error and says which option answers it (`--same-as ID`, `--is-copy`, `--other-folder`, `--accept-missing`); no command assumes it, and the answer is only for that command.

### App commands (new, in `src-tauri/src/devices.rs`)

Tanda A1: `list_devices`, `probe_device`, `add_device`, `update_device`, `forget_device`, `read_device`, `stop_device_read`, `check_device_game`, `answer_device`, `device_comparison`, `pair_device_game`. A2: `device_card_file`. B2a: `pick_device_games`; each page of `device_comparison` brings the space. Later: `device_choice` (the panel of 11.5.1), `device_rules`, `set_device_rule`, `device_space`, `device_templates`, `plan_device_sync`, `apply_device_sync`, `plan_device_removal`, `devices_overview`. Every one enters `contract.sample.json`, `contract.requests.json` and the mock (`src/ipc/mock/mockDevices.ts`, new). Card arrivals reuse `LocationMonitor`. The table travels in pages, already filtered and sorted by the core.

## 14. Errors

`DeviceError` (**new**) in the core; the texts are the interface's.

| Error | Text |
|---|---|
| `NotConnected` | «Conecta {name} para continuar.» |
| `NeedsAnswer` | The question of V7 or §8.3, with its options |
| `NotTheSame` | «Esta no es la tarjeta de {name}. No hemos escrito nada.» |
| `Incomplete` | «No pudimos leer toda la tarjeta. No hemos cambiado nada.» |
| `Changed` | «La tarjeta cambió mientras la leíamos. Vuelve a intentarlo.» |
| `IsLibrary` | «Esta carpeta es de tu biblioteca.» |
| `LooksLikeLibrary` | The question of V9 |
| `NotAllowed` | «Esta carpeta no puede ser un dispositivo.» with the reason of V9 |
| `Busy` | «{name} tiene una copia a medias. Continúala o deshazla primero.» (V44) |
| `ReadOnly` | «No se puede escribir en la tarjeta. Mira su pestaña de bloqueo, si sus archivos son de otro usuario, o si está dañada y hay que repararla.» |
| `CardFile` | «La ficha de la tarjeta no se pudo actualizar. Tus juegos están bien.» It is a notice, never stops anything |
| `ConsoleRefused`, `ConsoleBusy`, `ConsoleNoPermission` (E) | The texts of V39 |
| `NotDoneHere` (C1a) | «Este trabajo no se hizo en esta tarjeta, o ha cambiado mucho desde entonces.» (V8) |
| `NoSpace` | «Faltan {size}.» |
| `NoRoomToKeep` | «Este ordenador no tiene sitio para guardar la copia. No hemos quitado {count} juegos.» |
| `PlanExpired` | The new list is shown, not an error |
| `LibraryFileMissing` | «{game} ya no está en la biblioteca como en la última lectura.» |

## 15. Performance

Targets for 12,000 games and 40,000 files. They are goals, **not measurements**; each tanda measures them and writes the figure in TRACKER.md, as `src-tauri/tests/library_scale.rs` does.

| What | Target | How |
|---|---|---|
| Open a known device, not connected | 300 ms | Stored rows, one page |
| Compare facts already in memory (`compare`) | 500 ms | Hash maps, never pairs against pairs |
| Filter, sort or search | 100 ms | In SQL, by pages |
| Read again with no changes | The listing plus 2 s until the table is usable; **at most 32 game files opened**, and from A2 the 3 of Coverly | The 32 at random (V47), for 12,000 games as for 100 |
| Read again with 50 games changed | The same, plus those games' files | V12 |
| The second look after a job | Under 48 MB read, apart from the 32 | V32 |
| Write the card's own file | 1 s per copy; for 40,000 files under 2 MB each copy and under 4 MB in all | V46 |
| First read on a second computer | As «read again», if the card brings its file | V47 |
| First read | Usable after the listing; at most 1.5 GB in the background | V16 |
| Resolve what goes for everything | 200 ms | Rules once in memory, pure function |
| Change one tick | 100 ms until the new space figure | Totals per game kept in memory |
| Plan | 2 s | One query per table, not per game |
| Database after a read | 3 s | One transaction |
| Scroll | No long frames | The virtual list the library uses |

**Why the file is worth it,** measured on 4 GB images on an SSD, so only the proportion counts ([index dossier](../../02-research/devices-card-index.md) §3): with 12,000 files, listing took 3.1 to 4.5 s on FAT32 and 0.9 to 1 s on exFAT; comparing with the index added about 3 ms; opening each file took 20 to 60 s. Listing cannot be avoided, and it is what a normal connection costs. On one computer the database alone already gives the same saving. The card's file gives it to a second computer and to a reinstalled one, and recognises the card by reader and by cable.

A copy of thousands of small files is limited by the safe write of each one: the [code map](../../02-research/devices-code-map.md) gives around a minute for 12,000. A card will probably be slower, and the interface shows no estimate until it has measured. Removing and undoing read files whole, so they take about as long as copying them; the confirmation says so when it is more than a few GB.

## 16. Tests

### 16.1 Without hardware

| What | How |
|---|---|
| Rules of V13, V21 and V22 | Tables of cases over the pure functions. For inheritance, also random rules checked against a simple slow version |
| Identity | `FakeResolver`: strong, weak, changed path, another card on the same mount, Windows ids. **Two weak cards with the same games:** reading, undo and continuing A with B inserted ask. **A clone with only one card connected** asks. Two new empty cards ask |
| Two cards filled with the same games | Only one stored, both with their own volume id: the other asks `OtherCard`, and nothing is written. Both stored: each is recognised by its id |
| One card by two routes | Same card id and content, volume id of another shape, other total size: only the question of V9, never the one of a clone |
| A folder seen by two mounts | The library on a network folder, and `roms/SNES` of it mounted apart, with other device and file numbers: adding it asks. With `apart_ok` answered wrongly, removing keeps a copy, and the library's file is not lost: it is put back when it vanishes with the card's |
| The card leaves or is swapped inside a journal (from C1a) | The mount folder stays after a forced detach; another card takes the same path, also with the same volume number. Not one file is written there, and none is noted as done. In the core and in the command line |
| Undo on a clone (from C1a) | Copy to A, or remove from A, then insert clone B, with and without the card's file: nothing changes, and A can still be undone |
| Identity with the card's own file | It breaks a tie when the volume id agrees. **The file copied to a second card asks**, with another volume id, with another size, and with no volume id and the same games. An older index asks, and so does a newer one from another branch; one damaged copy does not. Without the file, everything above gives the same |
| The card's own file | Missing, one and both copies damaged, newer format, of another card, with `..`, links, repeated and huge entries, full card, read-only card. In every case the result of the comparison is the one of a card with no file, or the row says «Según la ficha». Cut at each step of the write: one valid copy is left |
| What the file never does | A crafted index says that a changed file is the same: no removal, replacement, «comprobado» or «ya está en la biblioteca» comes from it |
| When it is written | A card that connects and is read by itself: not one byte changes. With the tick off, neither at any other time. Nor with `device compare` without options |
| Two computers with one card | Clocks one day apart, both writing in turn: no path that one took out comes back from the other. After a removal, neither copy names the game |
| What is outside | An `Android` folder, `DCIM` and a closed folder beside the games: the read is complete, and none of those names is in the database, a log, an error or `--json` |
| Is it whole? | `.iso`, `.bin`, `.cia`, `.3ds`, `.nsp`, `.chd`, `.zip` and `.7z` cut at a third and at the last block; a file of the right size filled with zeros at the end; a missing track; the same cut on both sides. None is «al día», none is a source by itself, and the good ones of the fixtures are never called incomplete |
| Dates | A change of 5 h and of 1 h for the whole card: nothing is read again. One file with another shift is. Same size changed within 2 s is read the next time |
| Identity after a removal | Remove 60 of 120 games on a weak card, then undo |
| Reading | Temporary folders per frontend; a nested folder without permission inside a folder game; the volume gone in the middle; an empty listing after a full one |
| Sheets | `..`, absolute paths, links, missing tracks, two playlists that share a disc, sheets that name each other |
| Cheap evidence | A `ReadAt` that counts bytes: asserts that no card file is read whole, and the ceiling of V16. **The second read of 12,000 games opens at most 35 files**, sheets and folder games included. A cut CHD is not «al día» |
| Undo and same-size twins | A file replaced by another of the same size and date survives the undo and is listed. If the library's file is gone, the copy stays |
| Removing | A DOS folder with a save of an odd name stays. The same file seen by two paths is not removed. A cut at each of the five steps of V33: the game is on the card, in `devices-kept` or in both, and the manifest names it or the next start finds it |
| Undoing a removal later | The library's file moved to another location, set aside as a duplicate, on a disk that is away, and deleted: found, found, waits, listed. After forgetting the device, it can still be undone |
| One game of several files | A failure at each file of a cue with 3 tracks and of a folder game: no part of it has its final name. With the card gone, the game is «Falta terminar» |
| A card that keeps nothing | A disk that answers from memory and loses what was written: the second look finds it, and the job loses «comprobado» |
| One route copies, the other undoes | Copied by reader, undone by cable, and the reverse, only with the stored sums |
| One by one and in bulk | For all, then one game apart, then for all again: the one apart stays. The header's tick takes the whole filter. An answer equal to the normal stores no row |
| Held games | A game that was there before Coverly and disappears is not offered again. Nor is one removed from Coverly; undoing the removal brings it back |
| Keeping the undo | 11 fills after a version change: its journal, backups and kept files are still there |
| Game list | Copy, change the list as a console would, undo: favourites and other entries stay |
| Two cards | One of two connected: nothing of the other is pending or missing |
| Export and import | The exported file has no text of a device, not even in its free pages. A crafted file with `..` in a device path is harmless |
| Frontend tables | For every system a profile accepts, the folder is in that frontend's list, and `Absent` for those with no match. One format per gap |
| FAT32 | `set_fat32_override`; on macOS also a real FAT32 and an exFAT image, as `src-tauri/tests/move_dmg.rs` does, always in a temporary folder. Space with thousands of small files |
| Copy and undo | The tree before and after is identical, byte by byte. Journals written today can still be undone |
| Interruptions | A failure injected at each step, then continue and undo, also at another path and with a cut in the middle of the change of path. The result is always the old state, the new one or a listed «falta terminar» |
| What must never happen | One test per promise: no recognised save, licence or BIOS copied or removed, also from inside an archive; nothing outside the plan touched; no file of Coverly's left but `.coverly/`, and not even that when refused; the library's bytes intact; nothing deleted or changed by the button that copies; no picture of the user replaced |
| Migration | A real v7 library opens as v8 with the same data |
| Interface | Mock with every state of §11 at 900 and 1440, both languages, light and dark, keyboard and reading names |
| Scale | 12,000 generated games against §15 |
| ADB | A fake console on this computer, as in the research: refuses at the end after accepting everything, cuts, takes a name, gives sizes over 4 GB, lacks the new listing, gives the same serial number as another. **One test records every service, command and path opened and fails on any outside V49**, with the search of folders and `.coverly` included. A cut after each step of V40, and a console that switches off and loses what it had not saved: «Continuar» finds and repeats it. The list changed between reading and replacing it |
| MTP | A fake `DeviceFs` that also refuses repeated names, changes ids between connections, cuts the upload, loses dates and **drops objects from a listing**, because the virtual device of `mtp-rs` does not reproduce all of it |

No test names, lists or opens a real disk or device.

### 16.2 Checks for Miguel's consoles

Miguel has an Anbernic RG SP, an Anbernic RG Rotate and an Ayaneo Pocket DS. Only he runs these. Each list comes as a script that says what to do, never as loose commands.

| Console | As sold (published, not read from his) | What it tests |
|---|---|---|
| RG SP | Linux, two card slots, system on a card | The card tandas (A, C1, C2) |
| RG Rotate | Android 12, system inside | Cards of games, and the cable |
| Ayaneo Pocket DS | Android 13, system inside, one card slot | Cards of games, ES-DE if he uses it, and the cable |

**What each check proves** (V52). Until the analysis of the cards says otherwise, two of the profiles he approved have no console:

| Profile | Which console proves it |
|---|---|
| Anbernic (Linux, as sold) | The RG SP |
| Anbernic with Android | The RG Rotate |
| ES-DE or RetroArch on Android | The Ayaneo or the RG Rotate, if he uses them there |
| muOS | **None known.** The RG SP could run it from another card, only if Miguel wants to |
| Knulli | **None known,** and it is not confirmed that it runs on the RG SP |

**First of all: analyse the cards.** The script follows the procedure of the [consoles dossier](../../02-research/devices-consoles.md) §4: the lock tab of the adapter, a small program that stops macOS from mounting the card on its own, a read-only mount, and a count that must end in zero bytes written. It lists names and sizes, never opens games, saves, settings, accounts or licences, and keeps the result on his computer until he has read it. **Until that script exists, the cards of the consoles should not go into the computer:** macOS writes on a card just by mounting it. It is tried first on a spare card. It answers:

1. Which system each card has, and with which partitions. A console that was changed shows here.
2. FAT32 or exFAT; the exact names of the folders; where the saves are.
3. If the RG SP has one card or two, and which holds the games.
4. If the Ayaneo's card has the `ES-DE` folder. If not, it is inside the console, and the cable or ES-DE's own menu tells.
5. How long listing takes, and how many files over 4 GB there are.
6. **Asked to Miguel, not read from the card:** which program opens his games on the RG Rotate and on the Ayaneo, and where that program says its folder of games and its pictures are.

**The cable, before starting E.** A small program outside the app, with a folder made for it and files that do not matter, first on the Ayaneo and then on the RG Rotate:

1. Is there a debug option, and does the question show the same fingerprint?
2. Does it open on the Mac without closing anything? And on Windows without a driver?
3. Which new services does it offer: long listing, long sizes, result codes?
4. Does it list the internal memory and the card? Which id, size and file system does the console give for the card, beside what the reader gave?
5. Does it write on the card? 20 files, with their sums compared.
6. A file over 4 GB on exFAT, and the exact message on FAT32.
7. MB per second up, down and working out the sum.
8. Pull the cable in the middle of a replacement. Is the old file whole?
9. Cancel, lock the screen, let it sleep.
10. `Android/data`: listed, read, written?
11. Is the serial number its own, and the same after restarting?
12. With an `adb` program running, is the message the right one?
13. Switch the console off right after a copy that ended with `sync`, and compare the sums after starting it.

It passes with 1 to 5, 7, 8 and 13. If `libadb` is what fails, the next try is our own client or a corrected copy of it. If it is the console, MTP is tried earlier than planned.

**After tanda A1,** on a spare card and then on the RG Rotate's

1. Does Coverly recognise the system? How many disks appear, and does the boot one have no button? Does the computer offer to initialise any? **Say no.**
2. Take it out and connect it again. Does Coverly know it without asking? How long does it take?
3. With the RG Rotate's card: can its folders be told, and does the number of games look right?

**After tanda A2,** on a spare card

4. Put the card with `.coverly` back in the RG SP. Does it show it anywhere? Is it still there after turning it off and on? Nothing was found about the original system. And with the tick off, is there no `.coverly`?

**Before merging C1a** (5, 6, 8, 9, without covers) **and C1b** (5, 7, 10)

5. Copy one game of three systems with its cover. Do they appear, with the cover and once each?
6. A game of several discs: does it appear as one?
7. Mark a favourite on the console, copy another game, and check the favourite is still there.
8. Pull the card out in the middle of a copy, **only on the spare one**: an Anbernic may format it. Does it say what is missing, and does «Continuar» finish?
9. Undo everything. Is the card as it was?
10. With two cards in the RG SP, does it join both, or take the folders of one?

**Before merging F**

11. The same as 5 to 9 by cable, on both Android consoles. The covers are checked where his answer says he opens the games: ES-DE's or RetroArch's in the internal memory. If it is Anbernic's own launcher, there are none to check until its place is known (V19).
12. Copy two games with ES-DE open. Are the entries there after closing it? Is a favourite marked in the middle still there?

**Before merging C2**

13. Change the version of a game with a save. Does the save still appear?
14. Remove a game and undo it. By card and by cable.

**Before G,** the list for MTP is in [devices-android-access](../../02-research/devices-android-access.md) §12.

## 17. Risks

| Risk | What reduces it |
|---|---|
| Losing something of the user's on the card | The job that copies takes nothing away: removing and changing a version have their own confirmation. Files read whole before any deletion, copies of what the library does not have, undo, conflicts that start at «leave it» |
| Taking one card for another | §4, checked before each write |
| A twin card Coverly has never seen | It cannot be told apart by itself. The preview shows what will be written, nothing taken is overwritten, undo needs the card to look as the job left it (V8), and removal compares the bytes of each file |
| The device is the library, seen by another route | Asked in both directions (V9), a copy kept whenever it is not proven to be another file, and the library's file looked at again before the last step (V33) |
| A card that fails or lies about its size | Read back without the computer's memory, and a second look at the next connection (V32) |
| A cut or half-copied game taken as good | V51, and one game whole or nothing (V28) |
| Photos and documents of an Android console | Only named folders are looked for, and nothing outside is listed, stored or logged (V11, V49) |
| Saying «up to date» when it is not | Each row says how it is known, and only a whole read in this connection is «comprobado» |
| Saves with names no list knows | What is unknown stays; folder games are not removed by default |
| A profile with a wrong folder | B1 before copying, small fixtures per frontend, Miguel's test |
| Losing saves when changing the format | Warning in V30; saves are not touched |
| An older Coverly opened on the same computer | It cannot open the library or undo a device job. It could still prune an old journal; the manifest in `devices-kept` is enough to put files back |
| Trusting the card's own file too much | It only lets a read wait (V47), the 32 at random, and tests with files made to deceive |
| A file copied to another card | The volume id, the size and the content must agree, or Coverly asks (V7) |
| `libadb` changes, fails or stops | V37: exact version, one file, a copy of ours or our own client, and the card |
| Debug mode left on | Said before and after; a closed list of commands (V49); the way back is on the same screen |
| A copy by cable that says «done» and is not | The console saves it and works out its sum before it counts as done, and a little is read again later (V40, V32) |
| A profile that no console of ours has tried | It says so where it is chosen and before copying (V52) |
| A console that formats a card it cannot mount | Ejecting offered and explained (V32); the tests that pull the card use a spare one |
| `mtp-rs` changes or stops | It comes last (V50), in one file |
| Too much in one screen | Rare states inside «Más», one main button |
| The storage fixes (#83 to #88) changed what this block builds on | §2 was checked again on 2026-12-24, before tanda A1 |

## 18. Left for later

- Saves and states on devices (block 5).
- A device connected to another linked computer (block 10, approved and not to be built yet).
- Making CHD or other formats.
- Copying by itself when a card is connected.
- SMB and WebDAV clients, and debugging without a cable.
- Copying to a separate folder the updates that install inside the emulator (Miguel, 2026-12-22: they stay in the library).
- Sending the BIOS files.

## 19. Order of work

Each step ends with its tests green, and each tanda with its measured figures, its Spanish and English texts, and its entry in TRACKER.md.

**0. Trials.** 1. The script that analyses a card, tried on disk images and then on a spare card. 2. The small program for the cable. 3. Their answers, in the consoles dossier, and the profiles corrected.

*Done when* the three consoles have an answer to the first list, and the cable passes or fails on two of them. Tanda A1 does not wait for it.

**A1. Devices and comparison** ([plan](../plans/2026-12-22-devices-1.md))

1. Schema v8, `KNOWN_TABLES`, and nothing of devices in the export (V43).
2. The rows of devices, and what can be one, looked at in both directions (V9, V44).
3. The stricter licence rule (V35).
4. Markers and detection, «Anbernic con Android» for reading, folders pointed at by hand; fixtures per frontend.
5. Identity: sample and `resolve_storage`, with volume and content.
6. The listing of the device's places that reports every error, and sheets that stay in their folder (V11).
7. Cheap evidence, with the byte-counting reader, and whether a file is whole (V51).
8. `compare`, pure, with the table of cases.
9. Reading, storing, the rule of the incomplete read, and the memory in the database that leaves unchanged files closed (V11, V12, V15).
10. `coverly device list|add|set|forget|compare|pair|split`.
11. App commands, contract and mock.
12. Screens 11.1, 11.2 and 11.3, without actions that touch games.
13. Scale test at 12,000.

*Done when* a card can be added, removed, connected again and compared, the RG Rotate's too; the second read opens at most 32 game files; and a test proves that not one byte of the card changed.

**A2. The card's own file**

1. The columns of A2, and the question to devices already added.
2. The format, reading it without trust, writing it in two copies, its ancestors (V45).
3. Its clues in `resolve_storage`.
4. When it is written (V46), and a second computer that uses it (V47).
5. `device card-file` and `compare --update-card-file`; the tick of 11.2 and the panel of 11.6.

*Done when* a second library knows the card and opens at most 35 files, and a test proves that nothing outside `.coverly/` changed, and nothing at all with the tick off or when it is only connected.

**B1. Correct frontends**

1. The ROM folder table, and the art folder table apart (V18).
2. Art and lists in another root.
3. Knulli apart (V19). Formats and playlists in Organizar (V20).
4. The offer to move misplaced covers, with undo.

*Done when* every system of every profile has a folder that frontend knows, or a reason.

**B2. Choose**

1. `device_picks`, `device_rules` for the device and the game, `device_item_rules` for updates and DLC, followed collections; the first time with `as_is`.
2. `resolve`, with its random test already for three levels.
3. `device_space_needed`. The dash for covers where their place is not known (V19).
4. `coverly device pick`, `missing` and `rules`.
5. Counters «Por copiar» and «Por actualizar», «Llevar a…», the tick of the whole filter, the panel of 11.5.1, and 11.5 with the row of the device only.

*Done when* the space figure matches a real copy within 1 %, and 38 games with their DLC can be chosen both with three clicks and one by one.

**C1a. Copy games**

1. `MasterGame` from library rows, compared in tests with the one from the survey.
2. `JobKind::Device`, its tag, how long a group is kept, `StorageWatch` at every file, and the undo that reads whole and first looks whether this is the card (V8).
3. `plan_sync`; what is left out: licences by name, saves, BIOS, unknown types, archives that would need extracting, what seems incomplete, and formats the frontend does not list (V20), with the ones only Android lacks. «Anbernic con Android»: which folder a new system gets, and «No sabemos si esta consola lo abre» (V19).
4. Copy, one game whole or nothing (V28), read back from the card; `device_left`, `device_held`, new read of the touched folders, and the second look (V32).
5. Continue and undo at the same path. At another one it says that it needs the next version, and changes nothing. Ejecting (V32), and the card's own file at both ends of a job.
6. `coverly device sync`.
7. Screen 11.4, history.
8. Failures injected at each step; disk images on macOS.

**C1b. Copy the rest**

1. Art and game lists, entry by entry, rendered from the device's `art` and `gamelists` places (V18).
2. Archives: extracted while copying, and looked at for licences inside (V35).
3. Continue and undo at another path (§8.2).
4. Failures injected at each step of the three.

*Each is done when* every promise of §16.1 about what it copies has its test, Miguel has passed its part of the list of §16.2, and the profiles he tried say so (V52). muOS and Knulli can be merged «sin probar en una consola», with that text. Nothing here removes or replaces a file of the user's.

**E. Android by cable, reading**

1. The cable trial passed, and the approval of `libadb` with its measured size on the three systems.
2. `DeviceFs`, the fake console and the real one; the closed list of commands and its test (V49).
3. The scan over a listing, giving the same result as today's over folders.
4. Keys, connecting, and the screens of V39. The rule for Linux in the `.deb`.
5. Identity by cable, internal memory and card, and one storage by two routes (V9).
6. Reading and comparing, with the sum made on the console. The card's own file by cable.
7. `coverly device connect`.

*Done when* the console that passed the trial is compared by cable, its card gives the same result in the reader, and Coverly knows both are the same card with at most the question of V9.

**F. Android by cable, copying**

1. The record of steps, over the fake console, with a cut at each one.
2. Upload, save, sum, rename, save again; continue, undo.
3. Art and lists in the internal memory, with the frontend closed and the list summed again (V40).
4. Miguel's list.

*Done when* the promises of C1 hold with the cable, test by test.

**B3. Choose, in detail.** 1. The system level. 2. Single mods and extras. 3. Templates. 4. `coverly device template`. 5. The full matrix of 11.5 and the block in the game sheet.

*Done when* each value says where it comes from.

**C2. Change and remove**

1. `devices-kept`, its manifest, putting back, emptying.
2. Removing, with its three outcomes and its five steps (V33), and its undo, by card and by cable, with the library's file found where it is now.
3. Changing versions, as an action of its own (V30).
4. RetroAchievements rule.
5. `coverly device remove` and `change`, screen 11.6 and the one of changing.
6. Failures injected at each step.

*Done when* no test finds a way to lose the only copy, and Miguel has passed the third list.

**D1. Bring back, both ways**

1. Import of chosen games, `leave_saves`, and linking.
2. Conflicts and «hacer lo mismo con los otros».
3. Both ways in one preview.
4. `coverly device import`.

*Done when* a game made only on one console reaches the other through the library, with no file lost in any conflict.

**D2. Several devices and cards**

1. Second card and joining two devices (V42).
2. Overview, library filter, game sheet.
3. Devices in the library export, with its tick (V43).

*Done when* the two cards of one console are one device, and nothing of the card that is away is pending or missing.

**G. Android by cable without debug mode.** 1. The MTP list with a script. 2. Approval of `mtp-rs`, with its measured size. 3. `DeviceFs` over MTP, reading only. 4. Its connection screens. 5. Writing, when reading works on both consoles.

*Done when* a console compares and receives games without debug mode, and says which checks it cannot make.

## 20. Miguel's answers and questions

### 20.1 Answered on 2026-12-22

These are fixed. The rest of the spec follows them.

| Subject | Answer | Where |
|---|---|---|
| A game deleted on the console | It is shown, and he decides | V29 |
| Removing a game | Checked whole first; a copy on the computer only if the library has not the same. Where Coverly cannot prove that they are two files, such as a library on the network, it keeps one and says why | V33 |
| **A file of Coverly's on the card** | **Yes** (the default was no). Small, updated, so that many games are not read many times | V10, V45 to V47 |
| Connecting a card | Only notify and read | V46, §11.1 |
| What is chosen when adding a console | What is on both sides, as it is. What is missing is offered | V21, V48 |
| When to stop and ask | 20 % and at least 10 games gone | §8.3 |
| Covers in the wrong folder | Offered, and it can be undone | V18 |
| Prefer the RetroAchievements version | Off, per console | V31 |
| Order | Anbernic, muOS, Knulli; then ES-DE and RetroArch on Android | §1 |
| **Android by cable** | **Yes, with the console in debug mode**: «si se comunica por cable estaría genial» | V37 to V40, V49 |
| New games bring | The game, its latest update, its DLC and the cover. No mods, cheats or extras | V22 |
| **How it is asked** | **One by one or in bulk** | V48, 11.5.1 |
| Updates that install inside the emulator | They stay in the library. No separate folder | V24 |
| First copying, then changing and removing | Yes | §1 |
| His consoles | Anbernic RG Rotate, Anbernic RG SP, Ayaneo Pocket DS. He will bring the cards to be analysed | §16.2 |
| **System of the three** (2026-12-23) | **As sold, nothing changed**: Linux on the RG SP, Android on the RG Rotate and the Pocket DS. The analysis of the cards still checks it | V52, §16.2 |
| **How much he knows** (2026-12-23) | At home with Linux, not with Android: every Android step (debug mode, permissions, finding a folder) is told one by one, with the words on the screen | §11, §16.2 |

He also asked what the extra library for the cable was. In plain Spanish, for him:

> La que te nombramos era `mtp-rs`. Sirve para hablar con una consola Android por cable en el modo normal, «Transferencia de archivos». Como prefieres el modo de depuración, ya no es la principal: ahora sería `libadb`, que habla el idioma de ese modo. Las dos son gratuitas, van dentro de Coverly y tú no instalas nada. `libadb` la mantiene una sola persona y tiene cuatro meses. Si la dejara, la que ya tienes seguiría funcionando, podemos guardar nuestra propia copia y arreglarla, y siempre queda la tarjeta.

### 20.2 New questions

In Spanish because they are for him. Each says what is done if there is no answer.

1. **Para el cable con depuración usaríamos `libadb`, gratuita, nueva y de una sola persona. ¿La aceptas?** Si no dices nada: la probamos primero fuera de Coverly, con tus consolas. Si la prueba sale bien, entra, porque ya dijiste que sí al cable. Si sale mal, te lo contamos antes de seguir.
2. **Contestada (2026-12-23):** las tres siguen con el sistema de fábrica.
3. **¿Con qué programa abres los juegos en la RG Rotate y en la Ayaneo?** El 2026-12-23 dijo que todo sigue de fábrica, así que lo más probable es que use el menú que trae cada una; falta confirmarlo. Si no dices nada: lo miramos contigo al analizar las tarjetas. Mientras tanto, a la RG Rotate se le copiarán los juegos sin carátula, porque no sabemos dónde las guarda.
4. **Ninguna de tus consolas lleva muOS ni Knulli, que sepamos. ¿Los hacemos igual, con el aviso «Sin probar en una consola»?** Si no dices nada: sí, en el orden que ya aprobaste.

Y una petición: **no metas todavía las tarjetas de las consolas en el ordenador.** El Mac escribe en ellas nada más conectarlas. Te daremos un script que lo evita, y empezaremos con una tarjeta que no importe.

BIOS and licence files are not a question: the rule in TODO.md is that they never travel by themselves.

## 21. Reviews of this spec

**First pass,** by the same author:

| Found | Changed |
|---|---|
| Storing the start-of-file evidence in `games.content_key` would make `sync` join two different games as one that moved | Own table, `file_evidence` (§2) |
| A collection could bring a game of a system the user had said no to | The system's «no» wins (V21) |
| «Continuar» was promised for a card that returns at another path, which the code cannot do today | Work of tanda C1 (V34) |
| Setting old versions aside on the card itself frees nothing | They go to the computer (V33) |
| «Many games are missing» with 3 games on the card would ask every time | A minimum of 10 (§8.3) |
| Copying a game folder whole would take saves and licences | A list of exact files (V28, V35) |

**Independent review,** two reviewers, on safety and on use. Each finding was checked against the merged code before changing anything. All of them were real; the changes are in the decisions named.

| Subject | Changed |
|---|---|
| Twin and cloned cards, empty cards, evidence destroyed by a removal, a mistake that becomes the reference | V7, V8 |
| Saying «al día» from size and date, or from a header | V12, V13 |
| Undo that trusts size and date | V34, `JobKind::Device` |
| Saves with odd names, folder games | V33, §10 |
| How long the undo and the kept files last | V28, V33 |
| Card at another path during a removal | V34 |
| Reads that hide errors, sheets that name other paths | V11 |
| Writing over MTP by size | V38 and V40 then, V50 now |
| Replacing the user's pictures and lists | V28, V34 |
| Licences inside archives and with other names | V35 |
| The library seen by another route | V9 |
| The only-copy warning, the order of a version change, the space check | V25, V30, V33 |
| Two cards | V2, V42 |
| Private data in the sample and the export; crafted imports | V7, V43 |
| Forgetting a device with work pending | V44 |
| Folders, art roots, formats, detection | V5, V18, V20 |
| What the first screen shows, how to choose, what counts as an exception | V17, V21, V22 |
| Updates that install in the emulator, mods without a place | V24 |
| Size of the tandas | §1, §19 |

**Revision with Miguel's answers,** 2026-12-22, over three new dossiers.

| Subject | Changed |
|---|---|
| «Nothing of Coverly's is left on the card» | V10 now allows one folder, and V45 to V47 limit it. V7, V11, V12, V15, V43 and V44 follow |
| Steps 3 and 4 ran again after each absence | Only on what is new, changed or doubtful, and 32 at random (V12) |
| Any shift of dates was accepted for each file | One for the whole card (V15) |
| «ADB needs Google's program» | Wrong. V37 and V41 rewritten |
| The cable was last | After C1, and its trial now (§1) |
| Tandas E and F were MTP | They are ADB; MTP is G (V50) |
| Single updates and DLC came in B3 | B2, with the bulk panel (V23, V48) |
| «Anbernic» was one Linux profile | Two, by system (V5, V19) |
| Nothing said about ejecting | V32 |

**Second independent review,** 2026-12-22, two reviewers, on safety and on use: 34 findings, checked against `main` (`0e09bd79`), the unmerged `fix/storage-safety-2` and the dossiers. All were real. Those marked with an asterisk were solved in another way than proposed, as said below.

| Subject | Changed |
|---|---|
| The library seen as a device through another mount: the only copy could go | V9 looks both ways *, V33 keeps a copy unless they are proven to be two files, and looks at the library's file again |
| Nothing checked the card between one file and the next | V8, `StorageWatch` |
| Undo accepted on a clone | V8: the card must look as the job left it; nothing done, nothing undone |
| A cut game shown as «al día», copied or imported | V51, V13, V36 |
| By cable, the sum came before the data was saved | V40, per game, with two `sync` |
| The check could read the computer's memory | V32, reading past it, and a second look later |
| Another card with the same games and its own id | V7, `OtherCard`, and what «contradicts» means |
| One card gives other ids and sizes by cable | V7, one set per route |
| A game left half copied looked like a game | V28, whole or nothing |
| A clone used on another computer, with a newer index | V45, ancestors |
| A wrong answer left a job under the wrong card | V7: it only reads until confirmed in the first preview |
| Undoing a removal after the library changed | V33, by size and sum, and a warning before deleting for good |
| Forgetting a device took its undo away | V44, the journal carries what recognises the card |
| The order between the kept copy, its manifest and the deletion | V33, five steps |
| ES-DE open while its list is edited by cable | V40 |
| What is looked at on an Android console, and what the window promised | V11, V38, V49 |
| A closed folder outside the games made every read incomplete | V11, only the places |
| The key of the console was a plain file | V49, the system's store, 90 days |
| Links in the closed list of commands | V49, refused * |
| Two indexes joined by clock | V46, one base by number * |
| The card's file named games that had left, with times | V45, V46, 11.6 |
| Commands that wrote without `--apply` | §13 |
| The RG Rotate could not be added in A | V5, V19, 11.2 |
| Covers on the RG Rotate's own launcher | V18, V19, §16.2 |
| No column for the sum of the cable | `device_left.sha256`, `Evidence::Full` |
| The copy button changed versions, and always promised a copy | V30, §7, 11.3, 11.4 |
| muOS and Knulli without a console to try them | V52, §16.2 |
| Tandas too big | A1 and A2, C1a and C1b, D1 and D2 |
| The RG SP with games on two cards | §1, 11.2 * |
| «Two of three run Android» as a fact, and the gate of E | §1, §12, §19 |
| The size shown for the card's file | 11.2, §15 |
| Stale references | Header, V50 |

What was done in another way, and why:

- **Asking whenever 80 % of the device's files are in the library.** A card filled by copying from the library, which keeps the dates, is the normal case and would always get the question. It is not asked when the two are on different volumes of this computer with their own identities, which is proof enough. In every doubtful case it is asked as proposed.
- **Marks of «removed at number N» in the index.** With one base chosen by number, and nothing older ever put over it, there is no merge that could bring a path back except falling back to the other copy after damage. That is closed by writing both copies without those paths before a job.
- **A command to resolve links by cable.** The rest of Coverly refuses links on a disk (§8.3). Refusing them by cable too gives one rule and one command less.
- **A second card of the same device in tanda A.** The tables allow it, but the screen, the choice and the copy would need to speak of cards from the first day, in a tanda that the same review found too big. The simple option it offered is the one taken: each card apart, said in the window, with its name proposed, and joined in D2.
- **Comparing the size an ISO declares, to the sector.** Some good dumps are a little shorter than they say, and calling them broken would teach the user to ignore the warning. There is a tolerance, to be checked in A1, and `unknown` is an answer.
- **`--read-only` kept as an option that does nothing.** It was never published, so nobody depends on it. It is gone.

The index dossier suggested one listing shared with the scan. It was not taken for cards: the two walks check each other (V11), and the second one is cheap. By cable there is one listing, and the scan works over it (E).

Parts of the proposed fixes that were not taken, with the reason:

- **Storing the sample as salted hashes of path, size and date.** The date needs a tolerance (FAT), which a hash does not allow. Limited to recognised games, the sample holds the same names `device_files` already has. The leak is closed by not exporting it (V43).
- **Refusing any folder inside the home folder.** It would forbid a normal folder such as `~/Tarjetas/RG`, which V41 needs. The home folder itself, and what holds it, are refused.
- **Storing device paths in journals as storage and relative path.** `Writer` and the undo work with absolute paths, and changing them would touch the code #83 has just made safe. The other option the review gave, a change of path that can be repeated, is the one in V34.
- **Scoring by a weight for each file.** Files that no other storage has go first into the sample, and a lead of 20 points is required. That gives the same protection with a rule that can be explained.

Not settled here, to be proven in its tanda: how much the card's file saves on a real card, whether an Anbernic keeps or shows it, whether `libadb` works on Miguel's Mac and consoles, whether the content sample is enough for cards whose games change a lot, the real cost of the first read on a slow card, and all of §16.2.
