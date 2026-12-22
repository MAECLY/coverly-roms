# Coverly ROMs — Name and art sources by title ID, new art slots and provenance (Design Spec, block 3.1, tanda 2)

- Date: 2026-12-22. Branch `feat/sources-2`, from `dd1957ab`.
- Covers the unticked tasks of `TODO.md` §3.1, «Auditoría de capacidades» included.
- Terms of every source: [`docs/09-legal/sources-2-terms.md`](../../09-legal/sources-2-terms.md). Research: [`metadata-sources-by-title-id.md`](../../02-research/metadata-sources-by-title-id.md), [`source-capabilities.md`](../../02-research/source-capabilities.md), [`background-art-sources.md`](../../02-research/background-art-sources.md).
- Plan: [`2026-12-22-sources-2.md`](../plans/2026-12-22-sources-2.md).

## 1. Purpose

Find a game by what it **is** (serial, title ID, content ID) and not only by its file name, ask more sources with those ids, and keep six more kinds of art, each with a record of where it came from.

## 2. What the code has today (verified at `dd1957ab`)

| Need | Today |
| --- | --- |
| Ids in art queries | `ArtQuery` (`sources/mod.rs`) has `hash`, `ext_ids`; no serial, title ID or content ID. `FillEnv::plan` fills `ext_ids` only from the user's SteamGridDB pick |
| Identify by serial | Only Duplicates: `CacheDats::by_serial` in `dedupe/source.rs`. `Identifier::identify` tries hash, then name. `DatStore::by_name_prefix` (STFS) exists and has no caller outside tests |
| Header readers | `sources/embedded.rs::console_on_disk` and `dedupe/disc.rs::ReaderDiscProbe`; Organizar's memo through `organize/plan.rs::memoised_console` |
| XBE, STFS, LIVE, CON, GoD | Title ID and name read; STFS thumbnail read. **Missing:** the XBE title image |
| GameTDB | `metadata/gametdb.rs` reads the DATs libretro-database hosts (GameCube, Wii, Wii U, PS3). No 3DS or DS, no images |
| Art slots | `Media` has 8 |
| Embedded art | `EmbeddedSource` gives covers only; `pic1.png` is used for DLC banners only |
| ScreenScraper | Hash, then title; `romtype` always `rom`; md5 and sha1 already sent for raw files in a fill, not from Organizar (`organize/online.rs` sends the CRC only); 429 already retried by `PoliteHttp`; quota shown without the error quota |
| Provenance | `art_assets` has url, author, style, size in pixels, sha1, ext; no language, no byte length |
| Region order | `MatchingSettings.regions`, default `rom, world, usa, europe, japan`, already editable |
| Redump, No-Intro, TOSEC | Through libretro-database's DATs, for nearly every system |

## 3. Decisions

| # | Decision | Why |
| --- | --- | --- |
| N1 | «Identify when scanning» is a **background pass after the scan**, never part of it | A 12,000-game scan opens no game file today; it must stay so |
| N2 | Read ids are memoised by path, size and mtime in the cache (`kv`, namespace `title-ids-1`). No cache schema change | The same memo rule as `quick_ids` |
| N3 | Order: manual, arcade set, hash, **serial or STFS prefix**, name. Only under `HashThenName`: `HashOnly` and `NameOnly` keep their exact meaning | A hash proves the dump, a serial the game |
| N4 | A serial that names several games is accepted only when all share the same parsed title; then the one matching the file's region and disc wins, else the first by name. Different titles: no identity | Never guess |
| N5 | Every new source is **off by default**, also for existing settings files | None is both keyless and free of doubt for automatic use (§6) |
| N6 | GameTDB lives in its own database, `gametdb.sqlite` in the cache folder | Same reason as `catalog.sqlite`: a long import must not lock the shared cache |
| N7 | GameTDB's image URLs are **candidates, not promises**: nothing is asked while planning; at apply a 404 tries the next URL of the same candidate | Its art host does not want crawling |
| N8 | Six new `Media`: `Marquee`, `BoxBack`, `BoxSpine`, `Box3d`, `Physical`, `Bezel`. Off by default when filling, never consensus media, always `Contain` | Scope; art slots D27 |
| N9 | GameTDB's full wrap is not a slot: it is cut into back and spine | Coverly's slots hold one face each |
| N10 | ES-DE's `marquees` and Batocera's `marquee` stay the **logo**. The arcade marquee is written only by the library layout and custom layouts | Those frontends expect a wheel there; two images cannot share a file |
| N11 | Bezel ratio is a field of the slot (`bezel_ratio`), 16:9 for built-in layouts, 4:3 or 16:9 in a custom one | «Según el perfil» |
| N12 | The Wikidata bridge runs before art is asked, for games with an id and no SteamGridDB game yet; answers, also «nothing», are cached 30 days | One lookup per game per month |
| N13 | A SteamGridDB id from Wikidata counts like a hash match (canonical, 100); the person's own pick always wins | The id is exact |
| N14 | Provenance is stored for picks and uploads (library schema v7) **and** for automatic fills (table `art_origins`) | «Con cada imagen» |
| N15 | Not built, by terms: Microsoft Store catalogue, Steam `library_hero`, TheGamesDB, RetroAchievements images, IGDB images. RAWG left out | Legal note |
| N16 | xdb and x360db give text only | No licence; third-party images |
| N17 | The GDK/ERA splash is the **last** embedded background and only when it is at least 960 px wide | It is often a plain logo on a colour |
| N18 | The filter «sin fondo» and the gaps columns show the legacy three plus the types that are active in Ajustes › Arte and that the layout can store | Six new columns nobody asked for would hide the useful ones |

## 4. Data model

### 4.1 Title ids (`crates/coverly-core/src/identify/title_ids.rs`, new)

```rust
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleIds {
    pub serials: Vec<String>,        // normalised, disc order, at most 8
    pub title_id: Option<String>,
    pub content_id: Option<String>,
    pub stfs_prefix: Option<String>, // consoles::xbox::dat_name_prefix
    pub disc_no: Option<u8>,
    pub kind: TitleKind,
}
pub fn read_title_ids(path: &Path, system: &System, cache: &Cache) -> TitleIds;
```

Order inside: the memo; Organizar's memo; `console_on_disk`; for disc systems `ReaderDiscProbe`. Key material is refused by name before anything is opened, and a cloud placeholder is never read (both rules are already in those readers). Folder games are stamped by the newest mtime of the folder and its probe file, and never memoised when that cannot be read.

`Identity` gains `ids: TitleIds`; `IdMethod` gains `Serial` (wire `serial`, confidence 0.95). `ArtQuery` gains `ids: Option<&TitleIds>`.

### 4.2 CRC to serial

`metadata/libretro_meta.rs` gains `serial_path(system)` (`metadat/serial/<libretro name>.dat`), `parse_serial_dat(text)` and `MetadatStore::serial_of(system, crc32)`. Rows go to the existing `metadat_rows` table under that path. The serial feeds ScreenScraper `serialnum` and GameTDB (DS). It is not used to identify: the CRC already did.

As built after the review: the list is downloaded once per system and only when ScreenScraper is on, during a fill or when a sheet is refreshed; opening a sheet only reads what is stored. ScreenScraper is asked by that serial when it does not know the hashes of a game its DAT names.

### 4.3 GameTDB (`metadata/gametdb_xml.rs`, `sources/gametdb.rs`, new)

`gametdb.sqlite`: `meta(db PRIMARY KEY, etag, fetched_at, rows)`, `games(db, id, json, PRIMARY KEY (db, id)) WITHOUT ROWID`. JSON holds `names[(lang, title)]`, `developer`, `publisher`, `date`, `genres`, `players`, `rating (org, value)`, `languages`, `region`. A file with another `user_version` is deleted and rebuilt.

| Systems | File | Id asked |
| --- | --- | --- |
| `wii`, `gamecube` | `wiitdb.zip` | ID6 |
| `wiiu` | `wiiutdb.zip` | ID6, then ID4 from `WUP-P-XXXX` |
| `3ds` | `3dstdb.zip` | ID4 of `CTR-P-XXXX` |
| `nds` (DSiWare included) | `dstdb.zip` | ID4 |
| `ps3` | `ps3tdb.zip` | `BLUS30443` form |

Wii U product codes and Wii WADs may carry four of the six characters: a fill downloads the list that completes them once, at the start, and says so when it does not come. A request is tried once per 30-second turn (no automatic repeats), a failed list waits an hour, and a cancelled job stops waiting its turns within 100 ms.

Images: `https://art.gametdb.com/<platform>/<kind>/<LANG>/<ID>.<ext>`, kinds in one constant table marked «to be confirmed live».

### 4.4 Settings

`KNOWN_SOURCES` gains `gametdb` and `titledb` at the end, disabled. `MetadataSourcesSettings` gains `gametdb`, `wikidata`, `xdb`, `x360db`, all `false`. `SETTINGS_VERSION` stays 3: every field is `serde(default)` and `normalise` already appends unknown sources as off. One switch per service in the UI sets both the art and the text side of GameTDB.

`SourceId` gains `Wikidata`, `Xdb`, `X360db`. `GameIdKind` is unchanged; the IGDB slug of P5794 is stored nowhere, because `GameIdKind::Igdb` takes digits; it is resolved to a number only when IGDB is on.

### 4.5 Library schema v7

```sql
ALTER TABLE art_assets ADD COLUMN language TEXT;
ALTER TABLE art_assets ADD COLUMN bytes    INTEGER;
CREATE TABLE IF NOT EXISTS art_origins (
  game_id  TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  slot     TEXT NOT NULL,
  source   TEXT NOT NULL,
  url      TEXT,
  author   TEXT,
  language TEXT,
  format   TEXT,
  width    INTEGER,
  height   INTEGER,
  bytes    INTEGER NOT NULL,
  sha1     TEXT NOT NULL,     -- of the file written
  source_sha1 TEXT,           -- of the original received
  crc32    TEXT,              -- of the original (ScreenScraper asks for it)
  written_at INTEGER NOT NULL,
  PRIMARY KEY (game_id, slot)
);
```

It only adds, after the usual backup. An older Coverly refuses a v7 file with its current message. `art_origins` joins the known tables of `library/export.rs` and `library/moves.rs`. URLs are stored without a query for ScreenScraper beyond its game, system and media, so **no credential is ever stored** (`Candidate::url` already has none). `art-choices.json` gains optional `language` and `bytes`.

A row whose `sha1` no longer matches the file is shown as «changed since», not as its origin. `coverly library game show` checks it too: `state` in the JSON is `current`, `changed`, `missing` or `unknown` (the location is away).

### 4.6 The new slots

| `Media` | Key | Box (px) | Alpha | Sources, in order |
| --- | --- | --- | --- | --- |
| `Marquee` | `marquee` | 1280 × 400 | no | ScreenScraper `marquee`, `screenmarquee` (arcade family) |
| `BoxBack` | `box-back` | 1024 × 1024 | no | ScreenScraper `box-2D-back`; GameTDB wrap |
| `BoxSpine` | `box-spine` | 256 × 1024 | no | ScreenScraper `box-2D-side`; GameTDB wrap |
| `Box3d` | `box-3d` | 1024 × 1024 | yes | GameTDB `cover3D`; ScreenScraper `box-3D` when listed |
| `Physical` | `physical` | 1024 × 1024 | yes | GameTDB `disc`; ScreenScraper `support-texture`, `support-2D` when listed |
| `Bezel` | `bezel` | 1920 × 1080 | yes | ScreenScraper `bezel-16-9` or `bezel-4-3` |

| Layout | Written |
| --- | --- |
| ES-DE | `backcovers/`, `3dboxes/`, `physicalmedia/` |
| Batocera | `images/{stem}-boxback.png`, `-cartridge.png`, `-bezel.png`, with `<boxback>`, `<cartridge>`, `<bezel>` in `gamelist.xml` |
| Library | all six under `.media/` (`{stem}-marquee.png`, `-box-back`, `-box-spine`, `-box-3d`, `-physical`, `-bezel`) |
| RetroArch, muOS, Anbernic, Onion, GarlicOS, MinUI | none |

A slot a layout cannot store is kept in Coverly (`ArtMark::Kept`), as today.

## 5. Behaviour

### 5.1 The pass after a scan

`AppState::spawn_ids_pass(root_id)`, next to `spawn_ra_pass`: one thread, over the games of a location whose system has a header reader, in path order. It makes no request. It stops when the library closes, the location leaves or a job starts, and goes on at the next scan from the memo. An error on one file is a debug line, never a message.

### 5.2 Wikidata

1. Ids: Switch title ID (base, upper case, P11072); PlayStation content ID (P5944, P5971, P5999). On PS3 a DLC has its own content ID, told apart by its suffix: only an id whose header `kind` is `Base` or `Demo` is asked, and an item found through a DLC id is never taken for the game.
2. `haswbstatement`, up to 20 ids joined with `|` per request, on properties fixed in code. Values pass `^[A-Z0-9_-]{1,40}$` first.
3. `wbgetentities`, up to 20 items, `props=labels|claims`. A second one for publisher and developer labels.
4. SPARQL only when more than 200 ids are waiting, in batches of 100, `query.wikidata.org`.
   As built, from 40 ids. Lookup properties are read at every rank except deprecated, in both queries, so an edition that is not the preferred one is found.
5. More than one item for one id: nothing is taken. 429 or `maxlag` waits as asked (at most 60 s), then the bridge pauses for this run and the fill goes on without it, with the answers it already had.
6. Labels are always asked for in Spanish and English, so one kept answer serves both languages. An id the person marked as «none» is not brought back by the bridge. Errors never show the ids asked.

Rows: title (label in the UI language, then English), publisher, developer, date (`P577`, day, month or year precision kept). Ids: `Wikidata`, `Steamgriddb`, `Steam`, `Store`.

### 5.3 ScreenScraper

- Search: known `gameid`; hash; `serialnum` (with `systemeid`, no hash and a serial read from the file); title. A serial answer must be for the same system.
- `romtype`: `dossier` for folder games; `iso` for `iso`, `bin`, `cue`, `chd`, `cso`, `rvz`, `wbfs`, `gdi`, `pbp`; else `rom`. `romnom` stays the name of what was hashed.
- The `gameid` of an answer is remembered per file (`ss-gameid-1`, 30 days) and from the library's `Screenscraper` id.
- Organizar passes the full `RomHashes` when it has them. The answer rules of `identify_by_hash` do not change.
- Quotas: `SsQuota` gains `errors_today`, `max_errors_per_day` (optional, absent in old answers). Used up: the source stops for the run, as today. Five failed lookups from the error limit: only games with a known `gameid` or hash are asked. The others are not searched, nothing is kept about them, and the run says how many there were.
- 429: `PoliteHttp` keeps its retries; after them the job pauses, as today. A test fixes it.
- Images: `maxwidth`, `maxheight` and `outputformat` from the slot, only on the request, never in `Candidate::url`, so the art store key does not change with the layout. The store then keys these by url plus size and format. The local original's CRC goes in `crc`; `CRCOK` means «same image» and the stored original is reused.

### 5.4 Embedded art

| System | Background | Icon |
| --- | --- | --- |
| PS4 | patch `pic1`, game `pic1`, then `pic0`; in a PKG only entries 0x1006 (`pic1`) and 0x1220 (`pic0`) without the encrypted flag | — |
| PS5 | `sce_sys/pic0.png`, then `pic1.png` | — |
| Xbox One, Series | GDK `SplashScreenImage`, ERA `SplashScreen/@Image` (N17) | manifest logo |
| Xbox | — | XBE `$$XTIMAGE` |
| Xbox 360 | — | STFS thumbnail |

`ConsoleId` gains `backgrounds: Vec<ArtLocator>` and `icons: Vec<ArtLocator>`; `art` keeps its meaning. Backgrounds use the banner limits (8 MiB, 32 MiB alloc) with a side of 4096. Nothing is decrypted. The XBE image is an XPR0 container: DXT1, DXT5 or swizzled ARGB, at most 256 px a side; anything else gives no icon.

### 5.5 Regions

The existing order of Ajustes › Coincidencias also orders GameTDB languages, ScreenScraper names and dates in the sheet, and Wikidata's PlayStation ids. No new setting.

### 5.6 Hostile input

- ZIP: exactly one `.xml` entry read, chosen by extension, at most 64 MiB packed, 300 MiB unpacked and a ratio of 100; the entry name is never used as a path.
- XML: `quick-xml` streaming; a `DOCTYPE` other than a bare `<!DOCTYPE datafile>` without an internal subset stops the import; no entity beyond the five predefined and numeric ones; depth 16; 64 KiB per text, comment, CDATA or tag; 200,000 games.
- JSON: 4 MiB for Wikidata, 256 KiB for xdb and x360db.
- Ids that go into a URL are validated by shape and percent-encoded. Hosts are in `ENDPOINTS`; redirects only inside the same host. HTTPS only: every source used answers over HTTPS.
- Text from any source goes through `clean_text`. No `&str` is cut by byte offset.

## 6. Defaults and why

| Source | Default | Reason |
| --- | --- | --- |
| GameTDB | off | Robots rules, large download |
| Wikidata | off | Sends the ids of the person's games to a third party |
| xdb, x360db | off | No licence |
| titledb images | off | Follows the Switch catalogue, which is off |
| ScreenScraper | off, as today | Needs an account |
| Serial and STFS identification, embedded art | on | Local only |

## 7. UI

Skills `impeccable` (Operate) and `frontend-design` apply. Existing tokens and primitives only.

**Ajustes › Integraciones**, five cards move from «planned» to working (`gametdb`, `wikidata`, `xdb`, `x360db` new); Microsoft Store, TheGamesDB and RAWG stay in the planned list with «Sus condiciones no lo permiten» or «En revisión».

```
┌ GameTDB ─────────────────────────────── [ ○ Desactivado ] ┐
│ Nombres, fechas, portadas, cajas 3D y discos de Wii,       │
│ GameCube, Wii U, 3DS, DS y PS3.                            │
│ Descarga una lista por consola (hasta 60 MB) cada 30 días  │
│ y pide las imágenes de una en una, cada 30 segundos.       │
│ Datos e imágenes de GameTDB ↗                              │
└────────────────────────────────────────────────────────────┘
┌ ScreenScraper ───────────────────────── [ ● Activado ] ───┐
│ Hoy: 1.204 de 20.000 peticiones                            │
│ Sin resultado: 37 de 2.000                                 │
└────────────────────────────────────────────────────────────┘
```

**Ajustes › Arte**, the type list in two groups; the second starts closed when nothing in it is on.

```
Arte que rellenar
 [x] Portada  [x] Captura  [x] Pantalla de título
 [ ] Portada ancha  [ ] Portada cuadrada  [ ] Fondo  [ ] Logo  [ ] Icono
▸ Caja, soporte y arcade (0 de 6)
   [ ] Trasera  [ ] Lomo  [ ] Caja 3D  [ ] Cartucho o disco
   [ ] Marquesina  [ ] Marco
```

**Ficha › Arte**, the same grouping, and the origin of the image:

```
Trasera          ┌──────┐  De GameTDB · inglés · JPEG
                 │      │  1024 × 717 · 212 KB
                 └──────┘  Ver el origen ↗      [Cambiar] [Quitar]
```

**Filtros › Arte** gains «Sin fondo» and «Sin logo» and one entry per other active type. **Huecos de arte** gains the same columns (N18). The method chip gains «Por número de serie».

Copy lives in `locales/{es,en}/ui.json`: `art.media.*`, `settings.art.boxGroup`, `art.origin.*`, `filters.artOptions.missing-*`, `integrations.*`, `fill.method.serial`.

## 8. CLI

- `--media` of `fill` and `audit` takes `marquee`, `box-back`, `box-spine`, `box-3d`, `physical`, `bezel`.
- `coverly catalog gametdb status|update|remove [--system <id>]`, with the shape of `coverly catalog switch`: `update` with the setting off is an error (exit 1) that says how to turn it on.
- `coverly integrations` lists the new services with their state.
- `coverly library game show` prints the ids read from the file and, per slot, the origin; `--json` has `ids` and `art_origins`.
- `coverly fill` prints how many games each method identified: `identified: 412 hash, 1,038 serial, 96 name`.

## 9. Performance

- The scan opens no more files than today: the 12,000-game test asserts it with the console open log, and its time stays within 5 % of `main` on the same machine (measured, written in the PR; no time limit in CI beyond the existing one).
- The pass: at most 16 reads and 4 MiB per file (existing budget); target under 60 s for 12,000 local files on this Mac.
- A second fill reads no headers.

## 10. Risks

| Risk | Answer |
| --- | --- |
| GameTDB formats not seen live | Constants in one place, 404 is normal, hand-made fixtures said so in the PR; off by default |
| A serial shared by two games | N4 |
| Existing plans change because serials identify more games | Only games that were «by name» change; coverage is measured before and after on `/Volumes/TinyExt`, read-only |
| Stale cached candidates | `CANDIDATES_NS` to `candidates-5`, `NS_GAME` to `ss-game-3` |
| Wikidata sees which games someone has | Off by default, the card says it, 20 ids per request, nothing else sent |
| Exhaustive `match` on `Media` in many files | The compiler lists them; wire keys fixed by tests |

## 11. Not built here

By terms or decision (N15): Microsoft Store catalogue, Steam `library_hero`, TheGamesDB, RetroAchievements images, IGDB images, RAWG, xdb and x360db artwork. Also: SerialStation and DBox (still pending), TOSEC beyond libretro's DATs, writing the arcade marquee to ES-DE or Batocera, moving art already on disk (§6 of `TODO.md`), blocks 4 and 5 and §10. Each returns to `TODO.md` as an open task.

If time runs out, tasks leave from the end of the plan: x360db and xdb first, then titledb images, then the XBE icon.

## 12. Questions for Miguel (built with the safe default)

1. GameTDB asks to be told about programs that use it, and its robots rules contradict its FAQ. Will you write to them? Until then: off by default.
2. Wikidata wants a contact in the user agent. Coverly sends the public repository address. Is that fine?
3. Microsoft Store catalogue: its terms forbid copying. Not built. Drop it for good?
4. Steam `library_hero` needs Valve's consent. Not built. Drop it?
5. TheGamesDB publishes no terms. Will you ask them, or is it discarded like LaunchBox?
6. RetroAchievements images as a last resort: not built, tanda D says they are never written. Keep it so?
7. IGDB artworks and logos: not built, because IGDB values are not stored. Can you read the Twitch agreement in a browser?
8. xdb and x360db have no licence. Text only, off by default. Will you ask their authors?
9. ES-DE and Batocera keep the logo as their marquee, also for arcade. Do you want the arcade marquee there instead?

## 12.1 Differences found while building

- **xdb is not built.** The credits refuse links to its organisation, and every source needs a linked credit. New question 10: may they link it, or name it without a link? The x360db link is kept; its organisation also publishes a launcher, so please confirm it.
- x360db's date is the digital shop's, not the release's, and is not used.
- Wikidata: searches of at most 280 characters, SPARQL from 40 waiting ids (not 200), 10 entities per request and up to 8 MiB of JSON.
- ScreenScraper's `crc` and `CRCOK` are not used: when the original is stored, Coverly reuses it and asks nothing.
- `art_origins` has the key `(game_id, slot, sha1)` and keeps the newest 4 rows per slot; it has no `source_sha1` or `crc32`. The job reports what it wrote in `JobReport.written`.
- PS4: a patch PKG beside the game is not searched for its background.
- The audit and the reports count cover, screenshot and title plus the types that are active.

## 13. Self-review against the code

- Every existing name above was searched at `dd1957ab`; new ones are marked new or «gains».
- Item 9's region order and the 429 retry already exist: they are tested and ticked, not rebuilt.
- STFS, LIVE, CON and GoD headers are already read (item 7): only the XBE image and the icon slot are new.
- `ArtQuery` has no `Default` (it holds a `&System`), so its new field touches every test that builds one: one mechanical task.
- `art_assets` keeps one chosen row per slot, so the origin of automatic art needs its own table.
- `games.title_id` stays unwritten by the scan: `snapshot::sync` uses it to follow moved games, and filling it would change that matching.
