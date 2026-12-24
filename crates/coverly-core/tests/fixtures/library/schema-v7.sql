-- Library schema v7 as shipped at 3e5e643e (sources tanda 2): v1 … v6, then the v7 step.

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
CREATE TABLE IF NOT EXISTS collections (
  id             TEXT PRIMARY KEY,
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  kind           TEXT NOT NULL CHECK (kind IN ('manual','smart','system')),
  system_key     TEXT CHECK (system_key IN ('favorites','hidden')),
  name           TEXT NOT NULL,
  name_norm      TEXT NOT NULL,
  icon           TEXT,
  color          TEXT,
  cover_game_id  TEXT REFERENCES games(id) ON DELETE SET NULL,
  sort_field     TEXT NOT NULL DEFAULT 'name',
  sort_dir       TEXT NOT NULL DEFAULT 'asc',
  rule_json      TEXT,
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
  position       INTEGER,
  added_at       INTEGER NOT NULL,
  PRIMARY KEY (collection_id, game_id)
);
CREATE INDEX IF NOT EXISTS collection_members_game ON collection_members (game_id);

CREATE TABLE IF NOT EXISTS showcase_shelves (
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  key            TEXT NOT NULL,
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
  op             TEXT NOT NULL,
  collection_id  TEXT,
  before_json    TEXT
);

INSERT OR IGNORE INTO collections (id, library_id, kind, system_key, name, name_norm, position, created_at, updated_at)
  SELECT lower(hex(randomblob(16))), id, 'system', 'favorites', '', char(1) || 'favorites', 0, strftime('%s','now'), strftime('%s','now') FROM libraries;
INSERT OR IGNORE INTO collections (id, library_id, kind, system_key, name, name_norm, position, created_at, updated_at)
  SELECT lower(hex(randomblob(16))), id, 'system', 'hidden', '', char(1) || 'hidden', 1, strftime('%s','now'), strftime('%s','now') FROM libraries;
CREATE TABLE IF NOT EXISTS tags (
  id          TEXT PRIMARY KEY,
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
  op          TEXT NOT NULL,
  before_json TEXT
);

CREATE TABLE IF NOT EXISTS game_variants (
  game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  source      TEXT NOT NULL CHECK (source IN ('user','nointro','screenscraper')),
  value       TEXT NOT NULL,
  updated_at  INTEGER NOT NULL,
  PRIMARY KEY (game_id, source)
);

CREATE TABLE IF NOT EXISTS game_play (
  game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  field       TEXT NOT NULL CHECK (field IN ('status','rating','notes','play_time','last_played','play_count')),
  source      TEXT NOT NULL CHECK (source IN ('user','retroarch','retroarch-history','esde')),
  value       TEXT,
  updated_at  INTEGER NOT NULL,
  PRIMARY KEY (game_id, field, source)
);
CREATE INDEX IF NOT EXISTS game_play_game ON game_play (game_id);

CREATE TABLE IF NOT EXISTS play_import_undo (
  id          INTEGER PRIMARY KEY,
  library_id  TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  at          INTEGER NOT NULL,
  source      TEXT NOT NULL,
  before_json TEXT NOT NULL
);
ALTER TABLE files ADD COLUMN changed_at INTEGER;

CREATE TABLE IF NOT EXISTS game_integrity (
  game_id     TEXT PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
  status      TEXT NOT NULL CHECK (status IN ('good','bad','unknown')),
  reason      TEXT NOT NULL,
  dat         TEXT,
  dat_game    TEXT,
  detail      TEXT,
  stamp       TEXT NOT NULL,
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
  compatible       TEXT,
  resolved_at      INTEGER NOT NULL,
  progress_at      INTEGER
);
CREATE INDEX IF NOT EXISTS game_achievements_ra ON game_achievements (ra_game_id);

ALTER TABLE roots ADD COLUMN disk_total INTEGER;
ALTER TABLE roots ADD COLUMN disk_free INTEGER;
ALTER TABLE roots ADD COLUMN disk_seen_at INTEGER;
ALTER TABLE files ADD COLUMN link_key TEXT;
ALTER TABLE games ADD COLUMN demo_of TEXT;
ALTER TABLE imports ADD COLUMN from_root TEXT REFERENCES roots(id) ON DELETE SET NULL;
ALTER TABLE imports ADD COLUMN settled INTEGER NOT NULL DEFAULT 1;

CREATE TABLE IF NOT EXISTS game_parts (
  game_id  TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  part     TEXT NOT NULL CHECK (part IN ('base','updates','dlc','demo','mods','cheats','extras','art')),
  bytes    INTEGER NOT NULL,
  files    INTEGER NOT NULL,
  shared   INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (game_id, part)
);

CREATE TABLE IF NOT EXISTS location_rules (
  system_id  TEXT PRIMARY KEY,
  root_id    TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS import_games (
  import_id  TEXT NOT NULL REFERENCES imports(id) ON DELETE CASCADE,
  game_id    TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  item       INTEGER NOT NULL,
  from_rel   TEXT NOT NULL,
  to_rel     TEXT NOT NULL,
  unit_from  TEXT NOT NULL,
  unit_to    TEXT NOT NULL,
  size       INTEGER NOT NULL,
  PRIMARY KEY (import_id, game_id)
);
CREATE INDEX IF NOT EXISTS import_games_game ON import_games (game_id);

ALTER TABLE art_assets ADD COLUMN language TEXT;
ALTER TABLE art_assets ADD COLUMN bytes INTEGER;

CREATE TABLE IF NOT EXISTS art_origins (
  game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  slot        TEXT NOT NULL,
  sha1        TEXT NOT NULL,
  source      TEXT NOT NULL,
  url         TEXT,
  author      TEXT,
  language    TEXT,
  format      TEXT NOT NULL,
  width       INTEGER NOT NULL,
  height      INTEGER NOT NULL,
  bytes       INTEGER NOT NULL,
  written_at  INTEGER NOT NULL,
  PRIMARY KEY (game_id, slot, sha1)
);
