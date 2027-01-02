//! Schema of the library database (library spec §5.2). Each step brings
//! the file one version up; `migrate` applies the missing steps in order
//! inside one transaction, after a backup (D2, D3).

/// Schema version stored in `PRAGMA user_version`.
pub const SCHEMA_VERSION: i32 = 14;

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

/// v2 → v3 (tanda 3.3 spec §6.1): collections (manual, smart and the two
/// system ones), their members by stable game id, the Vitrina shelves and
/// the collection undo log. Only adds. System rows keep a control
/// character in `name_norm`, so a user collection typed «favorites» never
/// clashes with them (a validated name has no control character).
pub(crate) const SCHEMA_V3: &str = "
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
";

/// v3 → v4 (tanda C spec §6.1): free tags per game and their undo log,
/// the variant labels kept per source, the player state per field and
/// source, and the play-import undo log. Only adds: no v3 row is
/// rewritten. Every row is keyed by the stable game id, so a rescan keeps
/// it; it leaves only with its game (a removed location, cascade).
pub(crate) const SCHEMA_V4: &str = "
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
";

/// v4 → v5 (tanda D spec §6.1): the dump status of each game against the
/// DAT, the RetroAchievements state of each game, and the mark of a file
/// whose size or mtime changed since the scan before (`files.changed_at`).
/// Only adds: no v4 row is rewritten. Both tables are keyed by the stable
/// game id and leave with their game (cascade).
pub(crate) const SCHEMA_V5: &str = "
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
";

/// v5 → v6 (storage spec §5): the size of each part of a game, the last
/// known size of each location's disk, hard-link keys, the full game of a
/// demo, one rule per system and the games an import moves between two
/// locations. Only adds: no v5 row is rewritten. `game_parts.shared` holds
/// bytes another game already counts (S5).
pub(crate) const SCHEMA_V6: &str = "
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
";

/// v6 → v7 (sources tanda 2 §4.5): where every image came from. A row is
/// of one written file: an undo that puts an older image back finds the
/// row of that image again.
pub(crate) const SCHEMA_V7: &str = "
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
";

/// v7 → v8 (devices spec §3): the user's consoles and cards, what was on
/// each at its last complete read, and what is known of the files of both
/// sides without reading them again. A device is never a location (V1), and
/// none of it leaves in an export (V43).
pub(crate) const SCHEMA_V8: &str = "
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
";

/// v8 → v9 (devices spec §3, V45): Coverly's own file on a card, whether the
/// user wants it, and what it said when it was last read or written.
pub(crate) const SCHEMA_V9: &str = "
-- 'ask': added before there was one, still to be asked.
ALTER TABLE device_storages ADD COLUMN card_file TEXT NOT NULL DEFAULT 'ask'
  CHECK (card_file IN ('ask','on','off'));
ALTER TABLE device_storages ADD COLUMN card_id TEXT;       -- the id in its card.coverly
ALTER TABLE device_storages ADD COLUMN card_shared INTEGER NOT NULL DEFAULT 0; -- that id was seen in two cards
ALTER TABLE device_storages ADD COLUMN card_index TEXT;    -- the last index read or written: a Lineage
-- 'card': nobody read the file here, the card's own file says it (V47).
ALTER TABLE device_files ADD COLUMN evidence_from TEXT NOT NULL DEFAULT 'read'
  CHECK (evidence_from IN ('read','card'));
";

/// v9 → v10 (devices spec §3, V21 to V23): what goes on each device. Which
/// games, which parts of them, and which updates and DLC one by one. No row
/// is what is inherited.
pub(crate) const SCHEMA_V10: &str = "
ALTER TABLE devices ADD COLUMN take_all INTEGER NOT NULL DEFAULT 0
  CHECK (take_all IN (0, 1));                -- 1: the whole library goes
-- The next two are of the last read: a card that is away is not asked.
ALTER TABLE device_storages ADD COLUMN cluster INTEGER;    -- bytes of a block of the disk
ALTER TABLE device_storages ADD COLUMN art_place TEXT      -- where its frontend keeps covers
  CHECK (art_place IN ('card','internal','unknown'));

-- Does this game go? Apart from the rules on its parts (V21).
CREATE TABLE IF NOT EXISTS device_picks (
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  take           INTEGER NOT NULL CHECK (take IN (0, 1)),
  as_is          INTEGER NOT NULL DEFAULT 0, -- was already there: counts only while it is
  PRIMARY KEY (device_id, game_id)
);
CREATE INDEX IF NOT EXISTS device_picks_game ON device_picks (game_id);

-- Of a device, of a system or of a game: never of the last two at once.
CREATE TABLE IF NOT EXISTS device_rules (
  id             INTEGER PRIMARY KEY,
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  system_id      TEXT,
  game_id        TEXT REFERENCES games(id) ON DELETE CASCADE,
  part           TEXT NOT NULL,              -- V22
  take           INTEGER NOT NULL,           -- 0: no; 1: yes, of updates the newest; 2: every update
  CHECK (take IN (0, 1) OR (take = 2 AND part = 'updates')),
  CHECK (system_id IS NULL OR game_id IS NULL)
);
CREATE UNIQUE INDEX IF NOT EXISTS device_rules_scope ON device_rules
  (device_id, COALESCE(system_id, ''), COALESCE(game_id, ''), part);
CREATE INDEX IF NOT EXISTS device_rules_game ON device_rules (game_id);

-- An update or a DLC, by its path inside the game (V23).
CREATE TABLE IF NOT EXISTS device_item_rules (
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  item           TEXT NOT NULL,
  take           INTEGER NOT NULL CHECK (take IN (0, 1)),
  PRIMARY KEY (device_id, game_id, item)
);
CREATE INDEX IF NOT EXISTS device_item_rules_game ON device_item_rules (game_id);

CREATE TABLE IF NOT EXISTS device_collections (
  device_id      TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  collection_id  TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
  PRIMARY KEY (device_id, collection_id)
);
";

/// v10 → v11 (devices spec §3, V28, V29): what Coverly left on each device,
/// and what the user removed there.
pub(crate) const SCHEMA_V11: &str = "
-- 1: the card has another version or format of it, and both stay (V30).
ALTER TABLE device_picks ADD COLUMN beside INTEGER NOT NULL DEFAULT 0 CHECK (beside IN (0, 1));
ALTER TABLE device_storages ADD COLUMN android INTEGER;     -- it was in an Android console; NULL: not looked at yet
ALTER TABLE device_storages ADD COLUMN accepted_at INTEGER; -- the first copy the user said yes to (V7)

-- What Coverly left, to know it again.
CREATE TABLE IF NOT EXISTS device_left (
  storage_id     TEXT NOT NULL REFERENCES device_storages(id) ON DELETE CASCADE,
  rel_path       TEXT NOT NULL,
  game_id        TEXT REFERENCES games(id) ON DELETE SET NULL,
  part           TEXT NOT NULL,
  size           INTEGER NOT NULL,
  mtime_ns       INTEGER NOT NULL,
  crc32          TEXT NOT NULL,
  sha1           TEXT NOT NULL,              -- both worked out in the same pass (V40)
  verified       INTEGER NOT NULL CHECK (verified IN (0, 1)), -- read back from the card (V32)
  job            TEXT NOT NULL,
  PRIMARY KEY (storage_id, rel_path)
);
CREATE INDEX IF NOT EXISTS device_left_game ON device_left (game_id);

-- Removed on the console: not copied again until the user says so (V29).
CREATE TABLE IF NOT EXISTS device_held (
  storage_id     TEXT NOT NULL REFERENCES device_storages(id) ON DELETE CASCADE,
  game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  since          INTEGER NOT NULL,
  PRIMARY KEY (storage_id, game_id)
);
CREATE INDEX IF NOT EXISTS device_held_game ON device_held (game_id);
INSERT OR IGNORE INTO device_held (storage_id, game_id, since)
  SELECT storage_id, game_id, min(missing_since) FROM device_games gone
  WHERE missing_since IS NOT NULL AND game_id IS NOT NULL
    AND relation = 'same' AND COALESCE(whole, '') NOT IN ('no-device', 'no-both') AND NOT EXISTS (
    SELECT 1 FROM device_games g WHERE g.storage_id = gone.storage_id
      AND g.game_id = gone.game_id AND g.missing_since IS NULL)
  GROUP BY storage_id, game_id;
";

/// v11 → v12 (devices spec V26): the templates that the user saved.
pub(crate) const SCHEMA_V12: &str = "
CREATE TABLE IF NOT EXISTS device_templates (
  id             TEXT PRIMARY KEY,
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  name           TEXT NOT NULL,
  rules_json     TEXT NOT NULL               -- [[part, take], …]
);
";

/// v12 → v13 (devices spec V31).
pub(crate) const SCHEMA_V13: &str = "
-- 1: of several versions, the one known to be compatible with RetroAchievements.
ALTER TABLE devices ADD COLUMN prefer_ra INTEGER NOT NULL DEFAULT 0 CHECK (prefer_ra IN (0, 1));
";

/// v13 → v14 (devices spec §9.3).
pub(crate) const SCHEMA_V14: &str = "
-- Folders beside the ones of the systems that no system claims, at the last read. NULL: not known.
ALTER TABLE device_storages ADD COLUMN folders_json TEXT;
";

/// The step that brings a file at version `from` to `from + 1`.
pub(crate) fn step(from: i32) -> Option<&'static str> {
    match from {
        0 => Some(SCHEMA_V1),
        1 => Some(SCHEMA_V2),
        2 => Some(SCHEMA_V3),
        3 => Some(SCHEMA_V4),
        4 => Some(SCHEMA_V5),
        5 => Some(SCHEMA_V6),
        6 => Some(SCHEMA_V7),
        7 => Some(SCHEMA_V8),
        8 => Some(SCHEMA_V9),
        9 => Some(SCHEMA_V10),
        10 => Some(SCHEMA_V11),
        11 => Some(SCHEMA_V12),
        12 => Some(SCHEMA_V13),
        13 => Some(SCHEMA_V14),
        _ => None,
    }
}
