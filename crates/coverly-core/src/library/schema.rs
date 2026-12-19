//! Schema of the library database (library spec §5.2). Each step brings
//! the file one version up; `migrate` applies the missing steps in order
//! inside one transaction, after a backup (D2, D3).

/// Schema version stored in `PRAGMA user_version`.
pub const SCHEMA_VERSION: i32 = 2;

/// v0 → v1. `IF NOT EXISTS` so a file that only has `meta` (an older
/// build's) migrates too.
pub(crate) const SCHEMA_V1: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);

CREATE TABLE IF NOT EXISTS libraries (
  id          TEXT PRIMARY KEY,
  name        TEXT NOT NULL,
  layout      TEXT NOT NULL,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS roots (
  id             TEXT PRIMARY KEY,
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  position       INTEGER NOT NULL,
  volume_id      TEXT NOT NULL,
  volume_weak    INTEGER NOT NULL,
  rel_path       TEXT NOT NULL,
  last_path      TEXT NOT NULL,
  volume_label   TEXT,
  added_at       INTEGER NOT NULL,
  last_seen_at   INTEGER,
  last_scan_at   INTEGER,
  games          INTEGER NOT NULL DEFAULT 0,
  bytes          INTEGER NOT NULL DEFAULT 0,
  UNIQUE (library_id, position),
  UNIQUE (volume_id, rel_path)
);

CREATE TABLE IF NOT EXISTS games (
  id             TEXT PRIMARY KEY,
  root_id        TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
  system_id      TEXT NOT NULL,
  title          TEXT NOT NULL,
  rel_path       TEXT NOT NULL,
  kind           TEXT NOT NULL,
  region         TEXT,
  version        TEXT,
  title_id       TEXT,
  content_key    TEXT,
  version_group  TEXT,
  first_seen_at  INTEGER NOT NULL,
  last_seen_at   INTEGER NOT NULL,
  missing_since  INTEGER,
  UNIQUE (root_id, rel_path)
);
CREATE INDEX IF NOT EXISTS games_system ON games (root_id, system_id);
CREATE INDEX IF NOT EXISTS games_content ON games (content_key);
CREATE INDEX IF NOT EXISTS games_title_id ON games (title_id);

CREATE TABLE IF NOT EXISTS files (
  id             INTEGER PRIMARY KEY,
  game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  root_id        TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
  rel_path       TEXT NOT NULL,
  role           TEXT NOT NULL,
  size           INTEGER NOT NULL,
  mtime_ns       INTEGER NOT NULL,
  crc32          TEXT,
  version        TEXT,
  last_seen_at   INTEGER NOT NULL,
  missing_since  INTEGER,
  UNIQUE (root_id, rel_path)
);
CREATE INDEX IF NOT EXISTS files_game ON files (game_id);

CREATE TABLE IF NOT EXISTS art_assets (
  id          INTEGER PRIMARY KEY,
  game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  slot        TEXT NOT NULL,
  file_id     INTEGER REFERENCES files(id) ON DELETE SET NULL,
  store_sha1  TEXT,
  source      TEXT,
  chosen      INTEGER NOT NULL DEFAULT 0,
  added_at    INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS save_files (
  id          INTEGER PRIMARY KEY,
  game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  file_id     INTEGER REFERENCES files(id) ON DELETE SET NULL,
  emulator    TEXT,
  added_at    INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS imports (
  id             TEXT PRIMARY KEY,
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  root_id        TEXT REFERENCES roots(id) ON DELETE SET NULL,
  job_id         TEXT,
  source_path    TEXT NOT NULL,
  source_volume  TEXT,
  mode           TEXT NOT NULL,
  status         TEXT NOT NULL,
  counts_json    TEXT,
  started_at     INTEGER NOT NULL,
  finished_at    INTEGER,
  undone_at      INTEGER
);
";

/// v1 → v2 (tanda B spec §6.5): the game sheet (fields per source, external
/// ids, gather state) and the chosen art kept by the library. Only adds:
/// no v1 row is rewritten.
pub(crate) const SCHEMA_V2: &str = "
CREATE TABLE IF NOT EXISTS game_fields (
  game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  field       TEXT NOT NULL,
  qualifier   TEXT NOT NULL DEFAULT '',
  source      TEXT NOT NULL,
  value       TEXT,
  fetched_at  INTEGER NOT NULL,
  PRIMARY KEY (game_id, field, qualifier, source)
);
CREATE TABLE IF NOT EXISTS game_ext_ids (
  game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  kind        TEXT NOT NULL,
  source      TEXT NOT NULL,
  value       TEXT,
  updated_at  INTEGER NOT NULL,
  PRIMARY KEY (game_id, kind, source)
);
CREATE TABLE IF NOT EXISTS game_sheet_state (
  game_id       TEXT PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
  gathered_at   INTEGER,
  refreshed_at  INTEGER,
  refresh_note  TEXT
);
ALTER TABLE art_assets ADD COLUMN ext        TEXT;
ALTER TABLE art_assets ADD COLUMN url        TEXT;
ALTER TABLE art_assets ADD COLUMN asset_id   INTEGER;
ALTER TABLE art_assets ADD COLUMN author     TEXT;
ALTER TABLE art_assets ADD COLUMN style      TEXT;
ALTER TABLE art_assets ADD COLUMN width      INTEGER;
ALTER TABLE art_assets ADD COLUMN height     INTEGER;
ALTER TABLE art_assets ADD COLUMN animated   INTEGER NOT NULL DEFAULT 0;
ALTER TABLE art_assets ADD COLUMN chosen_at  INTEGER;
CREATE UNIQUE INDEX IF NOT EXISTS art_assets_one_chosen ON art_assets (game_id, slot) WHERE chosen = 1;
CREATE INDEX IF NOT EXISTS art_assets_game ON art_assets (game_id);
CREATE INDEX IF NOT EXISTS game_fields_game ON game_fields (game_id);
";

/// The step that brings a file at version `from` to `from + 1`.
pub(crate) fn step(from: i32) -> Option<&'static str> {
    match from {
        0 => Some(SCHEMA_V1),
        1 => Some(SCHEMA_V2),
        _ => None,
    }
}
