# ADR-0012: The library database lives apart from the cache

## Status

Accepted (implemented in block 3, tanda A)

## Date

2026-12-18

## Context

Until now Coverly ROMs had no library of its own: it opened whatever folder or card the user picked, and everything it remembered about it lived in the cache (`<cache dir>/coverly.sqlite3`). The cache is disposable by design. `Cache::open` sets aside a corrupt or newer file and rebuilds it without asking, and «Vaciar caché» deletes it.

Block 3 gives the user one library on this computer: its root folders (on the boot disk or on external drives), a snapshot of what each root holds so it can be seen while its drive is unplugged, stable game ids that later work (metadata, collections, saves) attaches to, and a record of imports. That is the user's own data. Losing it silently, or rebuilding it from nothing, is never acceptable. The full design is in [the library spec](../superpowers/specs/2026-12-18-library-a-design.md).

## Decision

- **A separate database** (spec D1): `<app data dir>/library/library.sqlite3`, opened by both the app and the CLI (`--library-dir` overrides the folder). `<app data dir>` is the platform data dir (where `identity-overrides.json` lives). It never follows `safety.backup_dir`, the job data folder the user can move to another disk, so the library cannot "disappear" with that disk.
- **Versioned schema, refused loudly** (D2): `PRAGMA user_version`, starting at 1, migrated forward in one `BEGIN IMMEDIATE` transaction. A newer schema is refused with `library-newer`. A corrupt file is never moved or rebuilt: the app reports `library-corrupt` and offers the newest backup, and nothing changes until the user restores it.
- **Rolling backups** (D3): `VACUUM INTO library/backups/library-<YYYYMMDD-HHMMSS>.sqlite3` before every migration and at most once a day before the first write, keeping the newest 7. Restoring one keeps the damaged file beside it.
- **Concurrency** (D21): WAL mode and a 5 s busy timeout, the same as the cache. A write that still finds the database locked fails with `library-busy`.

## Consequences

### Positive

- «Vaciar caché», a corrupt cache or a cache from a newer version never touch the library.
- A damaged library is recoverable from the last daily copy, and the user decides when.
- The app and the CLI see the same library; `coverly library status` describes what Inicio shows.

### Negative

- Two SQLite files to reason about. Some facts (system ids, title stems) exist in both, the cache as a memo and the library as the user's record.
- Restoring a backup loses the changes made since that copy (at most one day of scans and imports).

### Risks / Open Questions

- A root on a volume without a UUID is identified by its path only (spec D6). A marker file in each root would make that sturdier, but tanda A writes nothing into roots (D7, owner question Q1).
- The database allows several libraries; tanda A creates exactly one (D4, Q4).
