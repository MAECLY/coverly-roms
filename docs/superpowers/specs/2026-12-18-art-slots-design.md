# New art slots and full SteamGridDB (block 3.1, tanda 1)

Status: design spec, 2026-12-18. Branch `feat/art-slots-sgdb`, worktree
`../coverly-roms-art-slots`, from `main` at `5fe10387` (v0.5.2). Roadmap
item **3.1 Fuentes de nombres y arte por title ID**, tanda 1 (`TODO.md`):
the art slots of `docs/02-research/source-capabilities.md` §4.1 that
SteamGridDB can fill, and «SteamGridDB completo». The library model
(block 3) is built in parallel on `feat/library-a`; this spec does not
build it, and §6.5 says how the two meet.

The UI parts are designed and will be built with the `impeccable` skill
(Operate mode: precision and restraint) and the
`frontend-design:frontend-design` skill, on the incumbent «Buckram &
Manila» tokens (`design/tokens.json`, `docs/08-brand/brand.md`). There is
no `DESIGN.md` or `PRODUCT.md` in the repo; the brand document is the
design source of truth.

---

## 1. Goals

1. `Media` gains five slots, each with its own size limit: **wide cover**
   (`CoverWide`), **square cover** (`CoverSquare`), **background**
   (`Background`, the hero), **logo** (`Logo`) and **icon** (`Icon`).
2. The SteamGridDB source asks for every asset type the API has: grids
   (vertical, wide, square), heroes, logos and icons; with styles, static
   or animated, the NSFW / humor / epilepsy filters, the tie-break by
   `verified` and `release_date`, and a lookup by platform id when an
   exact id is known. Answers stay cached, requests stay polite and the
   key stays the user's.
3. Ajustes shows which art types are active, the preferred SteamGridDB
   styles, whether animated art is wanted and the three content filters.
4. The game panel has a **gallery** to choose between the options of each
   type (like the Decky SteamGridDB plugin). The choice survives a rescan.
   The panel header shows the **logo over the background**, and the
   Detalles list can show the **wide cover** as its thumbnail.
5. Writing art into a layout writes only the slots that layout has. ES-DE,
   Batocera, RetroArch and the Coverly library layout gain the new slots
   they already have a folder for; every other built-in layout is
   unchanged.

## 2. Non-goals

- The library database, the game entity, metadata fields, collections
  (block 3, `feat/library-a`).
- New providers: Wikidata, GameTDB, titledb art, Xbox catalogues, IGDB,
  TheGamesDB, Steam, RAWG (later tandas of 3.1).
- Art read from the game itself (`pic1.png`, GDK/ERA): the background
  task of 3.1 does it later through `sources/embedded.rs`.
- The other §4.1 slots: `Marquee`, `BoxBack`, `BoxSpine`, `Box3D`,
  `Physical` and `Bezel` (see D2 for why).
- Video, manual, map and flyer attachments.
- Cropping heroes to 16:9 (D9).
- Huecos de arte filter «sin fondo» and a «Fondo» column in the CSV for
  layouts without the slot (they come with the background task).
- Any change to Organizar's plan: Organizar moves ROMs and never writes
  a game's own art slots today (the only art it writes is an update's or
  DLC's icon and banner, `ChildMedia`, in the library layout,
  `organize/apply.rs` `read_child_art`, which this spec does not touch);
  it only re-keys the stored choices when it moves a ROM (§6.4), as it
  already does for manual identities.
- New views of the art: the Galería view's media tabs, Estanterías, the
  view filters and Huecos de arte keep the three legacy media
  (`LEGACY_MEDIA` in TS, §6.6); only the panel, Ajustes, the profile
  editor and the Detalles thumbnail (D15) see the new slots.
- A release.

## 3. What exists today (read before changing)

| Layer | Where | What matters here |
|---|---|---|
| Art model | `crates/coverly-core/src/profiles/mod.rs` `enum Media { Cover, Screenshot, Title }` (derives `Ord`: declaration order is `BTreeMap` order), `Media::ALL`, `#[serde(rename_all = "lowercase")]`; `MediaSlot { template, format, max_size }` | Three slots. 72 Rust files name `Media::`; exhaustive `match`es in `csv_util.rs` (`media_name`), `custom.rs` (`media_key`; `media_of` iterates `Media::ALL`), `coverly-cli/src/main.rs` (`media_name`), `coverly-cli/src/audit.rs` (`MediaArg`, also used by `fill.rs`), `libretro.rs` (`named_dir`), `screenscraper.rs` (`media_type`, `MEDIA_TYPES`), `src-tauri/src/library/art.rs` (`media_name`), `library/view.rs` (`ArtMarks::from_states`). |
| Built-in layouts | `profiles/builtin.rs` | `anbernic-stock`, `garlicos`, `onion`, `minui`: one slot (`HANDHELD_COVER` 250×360). `muos`: cover (`box/`) and screenshot (`preview/`). `esde`: covers, screenshots, titlescreens under `downloaded_media/<system>/`. `batocera`: `images/<stem>-image.png`, `-screenshot`, `-titleshot`, plus `gamelist.xml`. `retroarch`: `Named_Boxarts`, `Named_Snaps`, `Named_Titles`. `coverly-library`: `.media/<stem>.png`, `-screenshot`, `-title`. |
| Art settings | `settings/model.rs` `ArtSettings { media: Vec<Media> (default Media::ALL), single_slot_media, output_format, max_size per profile, keep_aspect, jpeg_quality, overwrite }`; `settings/apply.rs` `art_profile` applies the output format and the per-profile `max_size` to **every** slot, and `fit()` gives `Fit::Stretch` when `keep_aspect` is off; `settings/load.rs` `parse_tolerant` resets one unparsable field to its default (it never renames the file aside) and `keep_good_entries` drops bad entries one by one only for the listed fields | Default `media` is `Media::ALL`: growing `ALL` would silently widen every new install's fills (D4). The per-profile `max_size` override would squash a logo into a cover box and `Stretch` would distort it (D7). |
| Sources | `sources/mod.rs` `ArtSource`, `ArtQuery { system, media, canonical, rom, stem, by_name, fuzzy, min_score, max_candidates, hash, size, file_name, rom_path }` (23 struct literals across the workspace), `Candidate { source, media, name, url, fallback_url, regions, kind, score, votes, consensus, origin }` | No thumbnail, style, author, size or animated flag on a candidate. `max_candidates` (gather default 5) also caps SteamGridDB images per game. |
| SteamGridDB | `sources/steamgriddb.rs` | `/search/autocomplete/{term}` then `/grids/game/{id}?dimensions=600x900,342x482&types=static&nsfw=false&humor=false&epilepsy=false`, Cover only, up to 2 games, up to 50 grids parsed per game but only `max_candidates` (5) kept per game, cache `sgdb-search-2` (7 days; the cached `Game` is only `{ id, name }`) and `sgdb-grids-2` (2 days), image URLs only on `steamgriddb.com` hosts over HTTPS (`net::hosts` registers `www.` and `cdn2.`), `MAX_IMAGE_BYTES` 16 MB per image. `SgdbConfig { base, search_ttl_secs, grids_ttl_secs, nsfw, humor, epilepsy }`; `FillEnv::sources(refresh, ttl)` builds it from defaults, so nothing sets the filters from the settings. |
| ScreenScraper | `sources/screenscraper.rs` | `media_type(media, arcade)`; `parse_game` keeps only `MEDIA_TYPES = ["box-2D", "flyer", "ss", "sstitle"]` **before** caching the game under `ss-game-1`, so new types need a new namespace (D24). |
| Gather | `gather/mod.rs` | Candidate lists cached under `candidates-3`, key built from the options (`cache_key`). `add_consensus` asks every **other** `Media::ALL` listing of a source whether it has the same name (D9 b): a new `Logo` listing on libretro would change cover rankings (D5). |
| Fill | `fill/mod.rs` | The only writer of a game's art into a layout (journaled, undoable). `FillSettings { media, sources, overrides_dir, … }`; `spec_for` fails with `ArtError::NoSlot` when the profile lacks the slot; `candidate_image` re-encodes a preview through the art store (`<cache dir>/art`); `ImageLimits::default()` caps input at 20 MB and 8192 px. Manual writes from the panel: `set_entry_art` (a candidate), `set_entry_art_from_file`, `remove_entry_art`, `set_entry_art_from_search`. |
| Panel commands | `src-tauri/src/state.rs` `entry_candidates` (refuses with `BadRequest("this layout cannot store that media")` when the slot is missing; runs a whole `env.plan` for one entry and keeps it as the single `EntryPick`), `entry_candidate_art` (full image re-encoded, used by each tile), `set_entry_art` (decides the kept plan and applies it) | The gallery reuses these; slots the layout lacks need a path that does not go through the layout's slot (§7). |
| Manual identities | `identify/overrides.rs` (`MAX_OVERRIDES_BYTES` 8 MB, `load_for_update` renames a bad file aside as `.bad-<unix>`), `identity-overrides.json` in the app data dir (`FillSettings.overrides_dir`, set by the app and the CLI), keyed by the ROM's NFC absolute path; `organize/apply.rs` `rekey_override` moves the key when Organizar moves the ROM and journals it (`write/mod.rs` `record_override_moved` → `Op::OverrideMoved`, undone in `write/undo_organize.rs`) | The pattern the art choices follow (§6.4). |
| Library layout `.media/` | `builtin.rs` `library_profile`: `.media/<stem>.png`, `-screenshot`, `-title`; `art/children.rs`: an update's or DLC's own `<childstem>-icon.png` / `-banner.png` in the `.media/` beside the child | The game's new `Icon` uses the same `-icon` suffix on the game's own stem: one naming rule, two owners kept apart by stem (tested, §10). |
| Wire | `src-tauri/src/library/view.rs` `ArtMarks { cover, screenshot, title }` of `ArtMark = present \| missing \| unsupported`, mirrored in `src/ipc/types.ts` (`Media`, `MEDIA`, `ArtMarks`), pinned by `contract.sample.json` + `contract.test.ts`; `library/art.rs` `read_art_bytes(entry, media)` reads only paths the scan found, inside the root | «Ids, never paths» stays. |
| Panel | `src/components/library/DetailDrawer.tsx` (`.drawer`, 22 rem = 352 px aside, `drawer-header` with the `h2`), `ArtWorkspace.tsx` (Radix `Tabs` with one trigger per `MEDIA` in a 3-column grid, each an `ArtThumb` + name + `SlotMark`; triggers of slots the layout lacks are `disabled`; candidates as `button`s with `aria-pressed` and an inline «Reemplazar / Cancelar» confirm; the existing `drawer.inUse` badge; skeleton tiles; auto-advance to the next missing slot after a write, `nextMissing`; auto-load after `AUTO_LOAD_DELAY_MS`) | The gallery extends `ArtWorkspace` and keeps its interaction model; `usePanelSection` + `viewStore.PanelSection` (`'version' \| 'extras' \| child-n`) already place panel sections; the panel layouts of block 9 come later (§8.6). |
| Views | `views/DetailsView.tsx` (the «Detalles» treegrid; `thumb` column 40 px wide in `lib/detailsColumns.ts`, rows 34 px comfortable, 24 px compact), `GalleryView` (media tabs and a slot list over `MEDIA`), `CoversView`, `ShelvesView` (`artMedia: MEDIA`), `ColumnsView`, `MountsView` («Huecos de arte», its own `MOUNT_MEDIA`); `lib/viewPrefs.ts` (`art: pick(MEDIA, …)`), `lib/artCache.ts` (`dropArtUrls` loops `MEDIA`), `lib/settingsRules.ts`, `lib/profileTemplate.ts`, `ProfileEditor.tsx`, the mock (`mockJobs`, `mockOrganize`, `mockSettings`) | Every `MEDIA` loop would silently grow to eight: §6.6 says which ones do. The wide cover goes in the Detalles thumbnail (D15). |
| Settings UI | `components/settings/ArtSection.tsx` (`setting-art-media-*` checkboxes, single slot select), `SourcesSection.tsx`, `IntegrationsSection.tsx` (SteamGridDB card with the key), `registry.ts` (search ids) | New SteamGridDB group in Fuentes (§8.5). |
| Credentials | `credentials/keychain.rs`, service `com.maecly.coverlyroms`, account `steamgriddb-api-key` | Checked on 2026-12-18 with `security find-generic-password` (attributes only, no secret read): **no key is stored on this machine**, so §10 uses recorded fixtures and the live checks stay for Miguel (Q3). |

## 4. External research

### 4.1 SteamGridDB API v2 (verified 2026-12-18)

Source: the official OpenAPI file that the docs page renders,
[`https://www.steamgriddb.com/static/openapi.yml`](https://www.steamgriddb.com/static/openapi.yml)
(version 2.10.0; the page [`/api/v2`](https://www.steamgriddb.com/api/v2)
loads it with Redoc). Cross-checked with the Rust client
[`steamgriddb_api` 0.3.1](https://docs.rs/crate/steamgriddb_api/0.3.1/source/src/query_parameters.rs)
and the official Node client
[`SteamGridDB/node-steamgriddb`](https://github.com/SteamGridDB/node-steamgriddb).

| Asset | By game id | By platform id | `styles` | `dimensions` | `mimes` |
|---|---|---|---|---|---|
| Grids | `/grids/game/{gameId}` | `/grids/{platform}/{id}` | `alternate`, `blurred`, `white_logo`, `material`, `no_logo` | `460x215`, `920x430`, `600x900`, `342x482`, `660x930`, `512x512`, `1024x1024` | `image/png`, `image/jpeg`, `image/webp` |
| Heroes | `/heroes/game/{gameId}` | `/heroes/{platform}/{id}` | `alternate`, `blurred`, `material` | `1920x620`, `3840x1240`, `1600x650` | `image/png`, `image/jpeg`, `image/webp` |
| Logos | `/logos/game/{gameId}` | `/logos/{platform}/{id}` | `official`, `white`, `black`, `custom` | none | `image/png`, `image/webp` |
| Icons | `/icons/game/{gameId}` | `/icons/{platform}/{id}` | `official`, `custom` | square sizes 8–1024 (`32`, `256`, `512`…) | `image/png`, `image/vnd.microsoft.icon` |

- Every image endpoint also takes `types` (`static`, `animated`; default
  `static`), `nsfw`, `humor`, `epilepsy` (`false` filters out, `true` only,
  `any` both; default `false`), `oneoftag`, `limit` (default 50, more is
  ignored) and `page` (default 0).
- **Platforms:** `steam`, `origin`, `egs`, `bnet`, `uplay`, `flashpoint`,
  `eshop`. The `eshop` value is in the official enum, which settles the
  `platformId` of eShop that `source-capabilities.md` marked [NV]. What id
  it takes (title id or nsuId) is not documented: Q4.
- `/games/{platform}/{platformId}` and `/games/id/{gameId}` return
  `{ id, name, types, verified }`. Several ids in one platform call return
  only the top grid per game, so Coverly never batches.
- Image objects: `id`, `score`, `style`, `url`, `thumb`, `tags`, `author
  { name, steam64, avatar }`; the live API also sends `width`, `height`,
  `mime`, `language`, `notes`, `nsfw`, `humor`, `epilepsy`, `upvotes`,
  `downvotes` (already parsed by `steamgriddb.rs`). `release_date` is in
  the search answers the live API sends but not in the OpenAPI file; it
  is read when present and ignored when not (D11).
- Auth: `Authorization: Bearer <token>`, key generated by each user in
  their SteamGridDB preferences. No rate limit is published.

**Live check (2026-12-18, Miguel's key, about 30 requests, nothing
stored but trimmed, scrubbed fixtures `tests/fixtures/steamgriddb/live_*`).**
`tests/real_m6.rs` (`live_every_type_size_style_and_filter`,
`live_search_tie_break_fields_and_platform_ids`, plus the two older
checks) passes against the real API. What it showed:

- Every type answers for Super Mario World (game 36886): portrait 50,
  wide 50, square 35, heroes 28 (1920x620 and 3840x1240 only), logos 36,
  icons 12 (256 and 512). Sizes always match the `dimensions` asked for;
  icons with `mimes=image/png` never return ICO.
- `styles=material` on heroes returns only `material`; `types=animated`
  returns WebP and APNG originals (`image/webp`, `image/png`).
- `nsfw`/`humor`/`epilepsy`: `false` and `any` are accepted; `nsfw=true`
  returns only flagged images (4), which confirms D14's «on» = `any`.
- **Differs from the fixtures: votes.** Every image of every type came
  with `upvotes: 0`, `downvotes: 0`, `score: 0`. Votes cannot rank, so
  the source now keeps each image's place in the answer (`pos`, cache
  namespace `sgdb-assets-2`) and uses it after style, votes, size,
  language and static/animated; an image with no vote at all carries
  `votes: None`, so the gallery no longer prints «0 votos» on every tile.
  The Popularity strategy then follows SteamGridDB's own order.
- **Differs from the fixtures: animated thumbnails** are `.webm` videos
  (`…/thumb/<hash>.webm`). Thumbnails that are not image files are
  dropped, so the gallery uses the original instead of a wasted fetch.
- Search answers carry `id`, `name`, `verified`, `types` (platforms the
  game is linked to, e.g. `["eshop"]`) and, for most games,
  `release_date` (Super Mario World: 659145600 → 1990). Both tie-break
  fields of D11 are real.
- `/games/steam/220` → game 2254 «Half-Life 2» with `release_date`,
  `types` and, with `platformdata=steam`, `external_platform_data`
  (ignored). Assets by that game id work.
- **eShop (Q4):** `eshop` is in the platform enum and in games' `types`,
  but no id format is documented (the OpenAPI `platformdata` covers only
  `steam` and `flashpoint`; `platformdata=eshop` returns `{}`), and
  `/games/eshop/{id}` answered 404 «Game not found» for every form tried
  on games tagged `eshop`: Switch title id (upper and lower case),
  nsuIds (US and EU), a store slug and a numeric id. So the path stays
  built and tested but **never sent**; it is wired the day SteamGridDB
  documents the id (a question in the request of §4.2).

### 4.2 SteamGridDB terms (read 2026-12-18)

The page [`https://www.steamgriddb.com/terms`](https://www.steamgriddb.com/terms)
is rendered with JavaScript, so the text was read from the site's own
bundle (`/static/assets/ed6b9cabbbcb8e2128d3.js`, the chunk the router
loads for `/terms`; downloaded as data, never run). «SteamGridDB, LLC
Terms of Use (Effective as of 2019-07-31)». The clauses that matter:

- You may not «access the Service for any reason other than your personal,
  non-commercial use solely as permitted by the normal functionality of
  the Service».
- You may not «distribute any part or parts of the Site or the Service
  without our explicit written permission».
- You may not «make any automated use of the Site, the Service or the
  related systems, or take any action that we deem to impose […] an
  unreasonable or disproportionately large load on our servers».
- You may not «use any software, technology, or device to scrape, spider,
  or crawl the Service or harvest or manipulate data».
- Uploaders keep ownership of their images and grant each user a licence
  «to the extent permitted by the Service».

The same site publishes the API for developers and lists, in the API
description of `openapi.yml`, «cool applications using the API» that fill
whole libraries automatically (Steam ROM Manager, steamgrid, Steam
Tinker Launch, the Playnite extension). Other projects read the same
terms as a reason to gate the source behind consent
([botchris/game-vault#23](https://github.com/botchris/game-vault/pull/23),
[boburning/portcove#527](https://github.com/boburning/portcove/issues/527)).

**How this spec reads it, pending Miguel (Q1):** use through the official
API with the user's own key, for the user's own library, is the
«normal functionality» the site offers developers. What Coverly must
not do: ship a shared key, redistribute images (they stay in the user's
cache and folders), crawl the website, or create load. So: SteamGridDB
stays **off by default and needs the user's key** (as today), every
answer is cached, every request goes through the polite client, the
gallery asks for one asset type only when its tab opens, and a fill asks
only for the types the user made active. This is the safest reading
that keeps the work moving; a written permission from SteamGridDB, or
the app key the TODO mentions, would settle it.

### 4.3 Frontends' folders for the new slots

| Layout | Logo | Background | Wide | Square | Icon | Source |
|---|---|---|---|---|---|---|
| ES-DE | `downloaded_media/<sys>/marquees/` | `…/fanart/` | · | · | · | [ES-DE user guide](https://gitlab.com/es-de/emulationstation-de/-/blob/master/USERGUIDE.md), `layouts.md` row 20 |
| Batocera / Knulli | `images/<stem>-marquee.png`, `<marquee>` in `gamelist.xml` | `images/<stem>-fanart.png`, `<fanart>` | · | · | · | [batocera-emulationstation `Scraper.cpp`](https://github.com/batocera-linux/batocera-emulationstation/blob/master/es-app/src/scrapers/Scraper.cpp), `layouts.md` row 18, `skyscraper-output-config.md` rows 22 and 24 |
| RetroArch | `thumbnails/<db>/Named_Logos/` | · | · | · | · | [libretro-thumbnails README](https://github.com/libretro-thumbnails/libretro-thumbnails), `layouts.md` row 24 |
| muOS | · | `catalogue/<sys>/splash/` (mapped after Miguel's answer to Q5, §17) | · | · | · | [muOS artwork](https://muos.dev/help/artwork) |
| Anbernic, GarlicOS, Onion, MinUI | one slot only (D16) | | | | | `builtin.rs` |
| Coverly library | `.media/<stem>-logo.png` | `.media/<stem>-background.png` | `-wide.png` | `-square.png` | `-icon.png` | this spec (D17) |

## 5. Decisions

| # | Topic | Decision | Why |
|---|---|---|---|
| D1 | New `Media` values | `CoverWide`, `CoverSquare`, `Background`, `Logo`, `Icon`. Serde moves from `lowercase` to `kebab-case`, which keeps `cover`, `screenshot`, `title` byte for byte and names the new ones `cover-wide`, `cover-square`, `background`, `logo`, `icon`. `Media::ALL` order (display order): Cover, CoverWide, CoverSquare, Background, Logo, Icon, Screenshot, Title. A new `Media::LEGACY = [Cover, Screenshot, Title]`. | The five slots this tanda can fill; kebab names match the wire style of the rest of the app. |
| D2 | The other §4.1 slots | **Not defined now.** `Marquee`, `BoxBack`, `BoxSpine`, `Box3D`, `Physical` and `Bezel` have no source in this tanda; defining them would add an always-«unsupported» column to Huecos de arte, six more checkboxes in Ajustes and arms in every exhaustive `match` with nothing behind them. They come with the tanda that brings their source (ScreenScraper box and support types, GameTDB). | Cheap in code, not harmless in the UI. |
| D3 | Size limit per slot | A `Media::default_box()`: CoverWide 920×430, CoverSquare 1024×1024, Background 1920×1080, Logo 800×400, Icon 256×256 (Cover, Screenshot, Title keep the profile's box). A profile slot can still set its own `max_size`; the built-in slots of §4.3 use these. Input caps: static 16 MB (`MAX_IMAGE_BYTES`, as today; the image pipeline's own `ImageLimits::default()` stays 20 MB), animated 24 MB (D12) through a separate `MAX_ANIMATED_BYTES` and `ImageLimits { max_input_bytes: 24 MB, .. }` used only for animated originals. | One limit per slot, as asked; sizes are the largest each frontend shows well and the largest SteamGridDB size of that shape. |
| D4 | Defaults of `art.media` | `ArtSettings::default().media` becomes `Media::LEGACY.to_vec()`, not `Media::ALL`. Saved settings keep what they have; `normalise` keeps the `ALL` order. Unknown names cannot reach `normalise` (serde refuses the whole array), so `load.rs` `keep_good_entries` gains an `("art", "media")` arm that drops unknown names one by one, reporting the field as fixed, and a future slot name never resets the user's list. The new types are opt-in in Ajustes › Arte. | A fill never starts writing new folders on an existing ES-DE or Batocera card because of an update. |
| D5 | Consensus | `add_consensus` counts only `Media::LEGACY` listings. | Otherwise libretro's new `Named_Logos` listing would change the rank of every cover (D9 b of the main spec). |
| D6 | Which sources fill which slot | SteamGridDB: Cover, CoverWide, CoverSquare, Background, Logo, Icon. libretro: Logo from `Named_Logos` (no key; first in the §4.1 logo order). ScreenScraper: `wheel-hd` then `wheel` → Logo, `fanart` → Background, `steamgrid` → CoverWide (its `parse_game` already keeps region-less media since PR #35). Embedded: none of the new slots. The order between sources stays the user's order in Fuentes. | Existing sources learn the new slots at the cost of a mapping each; new providers wait. If the ScreenScraper mapping grows past a mapping and its fixtures, it moves to its own PR (§12). |
| D7 | Output format, size overrides and fit | `art_profile` applies the per-profile `max_size` and the JPG output format to Cover, Screenshot and Title only. Logo and Icon are always PNG (they carry transparency); CoverWide, CoverSquare and Background follow the output format. `keep_aspect = off` (`Fit::Stretch`) applies to the legacy three and CoverWide/CoverSquare only: Background, Logo and Icon are always `Fit::Contain` (a new `Settings::fit_for(media)`; `fit()` stays for callers that have no media). | Keeps today's behaviour for the three old slots, never flattens a logo onto black and never stretches a 3:1 hero to 16:9 or a logo to a box. |
| D8 | Game matching on SteamGridDB | An automatic match is **not** written anywhere new: the search answer is cached (`sgdb-search-3`, 7 days) and the match is deterministic (D11), so every type of a game reuses the same search without a new request, and a fill of thousands of ROMs never rewrites the choice file. Only the user's correction in the gallery («No es este juego») is stored, as `sgdb_game` (`set_by: user`) in the choice store (§6.4), and fed to the source as an `ExtId` of kind `SteamGridDb` (D10), which skips the search. When an exact platform id is known, `/games/{platform}/{id}` replaces the search. The pinned id is part of gather's cache key, so changing it never reuses the old lists. | One search per game, not one per type; the user fixes a wrong match once; no write per ROM during fills. |
| D9 | Heroes in a 16:9 slot | Written whole, contained in the slot box (`Fit::Contain`), never cropped. | Cropping 3:1 to 16:9 throws away two thirds of the width; ES-DE and Batocera themes already cover-fit fanart. Q6. |
| D10 | Exact ids | `ArtQuery` gains `ext_ids: &[ExtId]` with `ExtId { kind: ExtIdKind, value: String }`, `ExtIdKind = SteamGridDb \| Steam \| Origin \| Egs \| Bnet \| Uplay \| Flashpoint \| Eshop` (exactly the OpenAPI platform enum of §4.1 plus `SteamGridDb`; the TODO's `gog` is not in the API and is left out). Filled today from the choice store only (the user's `sgdb_game`, or a Steam app id typed in the gallery and resolved once). Wikidata fills it in a later tanda. `eshop` lookups are built but not sent until Q4 is answered. | The lookup path exists and is tested; its feed arrives later. |
| D11 | Tie-break | Among several **exact-title** games: `verified` first, then a `release_date` whose year equals the year the ROM's DAT or name carries (when one is known), then the **earliest** `release_date` (retro titles predate their remakes), then the lowest id. Among images of one game: net votes, then the slot's preferred dimension, then the preferred style order (D13), then the user's languages for logos (`matching.languages`, then `en`, then untagged), then id. | The TODO's «desempatar por release_date y verified», made deterministic. |
| D12 | Animated art | Off by default. When on, the gallery also asks `types=static,animated`, shows an «Animada» tag and plays it only on hover or focus (and never with reduced motion; the static `thumb` stands in). A chosen animated image is kept **as downloaded** in the choice store (format sniffed: WebP, APNG or GIF only; 24 MB cap; dimensions checked from the header against the 8192 px limit) for the app to show; `read_art` serves a kept animated file with that 24 MB cap (legacy art keeps `MAX_ART_BYTES` 20 MB). When it is written into a layout, the first frame is written as a still, because no built-in frontend slot plays animation; the panel says so. Fills never pick animated images on their own. | «Animadas con su propio límite», without sending animation where it is not shown. |
| D13 | Styles | Per asset family, an ordered preference list (empty = any): grids `alternate`, `blurred`, `white_logo`, `material`, `no_logo`; heroes `alternate`, `blurred`, `material`; logos `official`, `white`, `black`, `custom`; icons `official`, `custom`. Defaults: grids, heroes and icons empty; logos `official` first. The list is a **preference**, not a filter: preferred styles rank first, others follow, so a game with only `custom` logos still gets one. The gallery can narrow to one style. | Never an empty gallery because of a setting. |
| D14 | Content filters | `nsfw`, `humor`, `epilepsy` booleans in Ajustes (all off), sent as `false` or `any`, and re-checked on every answer as today. | Same safety as now, made visible. |
| D15 | Wide cover in Detalles | The Detalles view options gain «Miniatura: Portada / Portada ancha» (default Portada). With Portada ancha the thumbnail column is 2.14:1 (72×34 at comfortable density, 52×24 compact); a game without a wide cover shows its cover centred on the wide mount, and without either the dashed missing mount. Other views keep the cover. | The list is the only view whose rows are wide; mixing shapes inside one column reads as noise, so it is one shape per choice. |
| D16 | Handheld single-slot layouts | `single_slot_media` accepts Cover, CoverSquare, Screenshot, Title. Logo, Icon, Background and CoverWide are refused by `validate` (`art.single_slot_media`, `Invalid`; the tolerant loader then falls back to Cover). The slot keeps its 250×360 box; a square image is contained in it. A fill only writes media that are in `art.media` (today's rule, `chosen_media` and gather's filter), so choosing «Portada cuadrada» in the single-slot select also adds `cover-square` to `art.media` in the same settings patch (UI rule in `ArtSection`, tested); a settings file edited by hand keeps today's behaviour (nothing written for a single-slot media that is not active, as with Screenshot today). | «Las portátiles usan portada o cuadrada»; nothing changes unless the user picks Cuadrada, and picking it actually fills. |
| D17 | New built-in slots | ES-DE: Logo `{root}/downloaded_media/{system_id}/marquees/{rel_dir}/{stem}.png`, Background `…/fanart/{rel_dir}/{stem}.png`. Batocera: Logo `{system_dir}/images/{stem}-marquee.png`, Background `{system_dir}/images/{stem}-fanart.png`, and `gamelist.xml` `<marquee>` and `<fanart>` with the same merge rules as the old three. RetroArch: Logo `{root}/thumbnails/{libretro}/Named_Logos/{libretro_stem}.png`. `coverly-library`: all five under `.media/` (§4.3). muOS, the handhelds and MinUI: unchanged. | Only where the frontend already has the folder (§4.3). muOS `splash/` is a launch screen: Q5. |
| D18 | Where a choice lives | `art-choices.json` in the **app data dir**, beside `identity-overrides.json`: not in the cache (Clear cache must not forget choices), not in the job data folder (moving backups must not forget them). Keyed like manual identities by the ROM's NFC absolute path; Organizar re-keys it when it moves a ROM, journaled (§6.4). The bytes of a chosen image the layout cannot store live in `art-choices/<sha1>.<ext>` beside it, content-addressed and removed when no choice points to them. | The pattern users already trust for manual identities; survives rescans, Clear cache and moves. Block 3 imports it (§6.5). |
| D19 | What «Usar esta» does | Always records the choice (pinned). If the active layout has the slot, it also writes the file like today (journaled, `undo`). If it has not, the processed image (PNG, `Media::default_box`, `Fit::Contain`) is kept by Coverly (new mark `kept`) and the panel says which layout lacks the folder. A later fill (app or CLI: both read the store from `FillSettings.overrides_dir`, the app data dir), in any scope, uses a pinned choice as the only candidate for that slot and never replaces it with another; scope `missing` still skips a slot whose file exists. «Desde archivo…» on a slot the layout has writes as today and **clears** the slot's pinned choice (the file is now the truth); on a slot the layout lacks it is kept like a pick (`source: "file"`, no URL). «Quitar» (`remove_entry_art`) clears the pinned choice too. | One action, one rule; the user's pick wins over automation, and a later manual action is never overridden by an older pick. |
| D20 | New mark | `ArtMark` gains `kept`: «Coverly has a chosen image for this slot, but this layout has no folder for it». Only produced for a slot the layout lacks and the choice store has. | Without it the panel would show a chosen logo as «not supported». |
| D21 | Logo over background | The panel header gets a hero band when the game has a Background (in the layout or kept): background cover-fit in a 3:1 band across the panel's width (352×117), the logo bottom-left inside it, at most 60% of the width and 56 px high. Without a background, no band (the panel stays short). Without a logo, the background alone. The game's name stays as the `h2` below; the logo image is decorative (`alt=""`). | The PS5/Xbox dashboard look the TODO asks for, at the size of today's panel. |
| D22 | Gallery requests | The gallery asks SteamGridDB for one asset type when its tab is first opened for a game, then reads the cache. Page 0 comes from the entry's normal listing (`entry_candidates`, every enabled source) with `GatherOptions.max_assets = 50` for SteamGridDB (fills keep 5: `ArtQuery` gains `max_assets`, which SteamGridDB uses instead of `max_candidates`, and gather's `cache_key` includes it). «Cargar más» asks SteamGridDB only, `page=n+1` of the game already matched (at most 4 pages = 200 images per type), and **appends** to the kept `EntryPick`, so candidate indices never shift. No prefetch of other tabs; the auto-advance after a write (`nextMissing`) only moves to slots that are in `art.media`, so applying a cover never opens a logo list on its own. Thumbnails load only when visible (`IntersectionObserver`, at most 4 in flight). | Polite load (§4.2). |
| D23 | Thumbnails | Gallery tiles show SteamGridDB's `thumb` URL (same host rules as `url`), fetched by Rust and sent as bytes like every image (the webview never gets a remote URL). | Small downloads; same safety path as today. |
| D24 | Cache namespaces | New `sgdb-assets-1` for every family, Cover included (key = base + full path with every filter and page, 2 days, 7 days for logos and icons, which change less; `sgdb-grids-2` is no longer read and ages out), `sgdb-games-1` (platform and id lookups, 7 days), `sgdb-search-3` (the cached `Game` gains `verified` and `release_date`; an old `sgdb-search-2` entry would read with both missing for 7 days and silently skip D11). ScreenScraper `ss-game-2` (`MEDIA_TYPES` gains `wheel-hd`, `wheel`, `fanart`, `steamgrid` and the filter runs before caching). Gathered candidate lists move to `candidates-4` (the `Candidate` shape grows). | A changed filter never reuses another answer; no cached answer parsed by an older parser is read; old entries age out. |
| D25 | Settings shape | `SourcesSettings` gains `steamgriddb: SgdbSettings { styles: SgdbStyles { grids, heroes, logos, icons }, animated: bool, nsfw: bool, humor: bool, epilepsy: bool }`, `#[serde(default)]`; style lists hold only the family's known names (`validate`: unknown → `Invalid`; `normalise` drops duplicates). `SETTINGS_VERSION` stays 3 (the field defaults; no migration needed). The settings reach the source through `FillSettings.sgdb` (filled by `Settings::fill_settings`) and a new `FillEnv::sources_with(refresh, ttl, &SgdbSettings)`; `FillEnv::sources(refresh, ttl)` keeps its signature and uses the defaults (previews and `fetch` do not depend on filters). | Additive and readable by this version; one path from Ajustes to the request. |
| D26 | Listing a slot the layout lacks | `entry_candidates` no longer refuses a media the layout lacks when the media is one of the five new ones: it plans against `Settings::kept_profile(profile, media)`, the layout plus one virtual slot for that media with the `coverly-library` naming (`{system_dir}/{rel_dir}/.media/{stem}-logo.png`…, rendered only to list; `Media::default_box`, PNG). That plan is **never applied**: `set_entry_art` on such a slot takes D19's kept path and never calls `env.apply`, and a test asserts the virtual path is never created. `FillEnv::candidate_image` uses `Media::default_box` and PNG when the profile has no slot instead of failing with `NoSlot`. Legacy media the layout lacks stay refused as today. | The gallery works for every type on every layout without a second listing pipeline and without any write outside the layout's folders. |
| D27 | Views keep the legacy media | TS gains `LEGACY_MEDIA = ['cover', 'screenshot', 'title']`; `GalleryView` tabs and slot list, `ShelvesView` `artMedia`, `viewPrefs` `art`, the art filters, `lib/audit.ts` and `MountsView` use it, so those views look exactly as today. `MEDIA` (eight) is used by `ArtWorkspace`, `ArtSection`, `ProfileEditor`, `profileTemplate`, `settingsRules`, and `artCache.dropArtUrls` (which must forget every slot of a rewritten entry). | The new slots appear where the TODO asks (panel, Ajustes, Detalles) and nowhere by accident. |

## 6. Data model

### 6.1 `Media` and slots (`crates/coverly-core/src/profiles/mod.rs`)

```rust
#[serde(rename_all = "kebab-case")]
pub enum Media { Cover, CoverWide, CoverSquare, Background, Logo, Icon, Screenshot, Title }

impl Media {
    pub const ALL: [Media; 8] = [/* D1 order */];
    pub const LEGACY: [Media; 3] = [Media::Cover, Media::Screenshot, Media::Title];
    /// Box written when the slot sets none (D3).
    pub fn default_box(self) -> Option<(u32, u32)>;
    /// Always PNG, whatever the output format (D7).
    pub fn needs_alpha(self) -> bool; // Logo, Icon
    /// The SteamGridDB asset family that serves it, if any.
    pub fn sgdb_family(self) -> Option<SgdbFamily>;
}
```

`custom.rs` `media_key` gains the five kebab names; a custom profile file
with a slot name this version does not know is reported and its slot
skipped, never a load failure (today's parser is checked for this in the
implementation and fixed if it fails).

### 6.2 Candidate and query (`sources/mod.rs`)

`Candidate` gains, all `#[serde(default, skip_serializing_if = …)]` so an
old cached candidate still reads (as the existing
`a_candidate_cached_before_m6_still_reads…` test pins):

```rust
pub thumb_url: Option<String>,
pub style: Option<String>,        // cleaned, ≤ 32 chars
pub size: Option<(u32, u32)>,
pub animated: bool,
pub author: Option<String>,       // cleaned display name only, ≤ 64 chars; never steam64 or avatar
pub language: Option<String>,     // two-letter, logos
pub asset_id: Option<u64>,        // SteamGridDB image id
```

`ArtQuery` gains `ext_ids: &'a [ExtId]` (D10). Styles, animated and the
filters do not travel in the query: the source gets them in `SgdbConfig`
(§6.3), as it gets the filters today.

### 6.3 SteamGridDB source (`sources/steamgriddb.rs`)

```rust
pub enum SgdbFamily { Grids, Heroes, Logos, Icons }
pub struct SgdbConfig {
    pub base: String, pub search_ttl_secs: i64,
    pub grids_ttl_secs: i64,          // existing field, now the TTL of every family but logos/icons
    pub stable_ttl_secs: i64,         // logos and icons: 7 days (D24)
    pub nsfw: bool, pub humor: bool, pub epilepsy: bool,
    pub animated: bool,
    pub styles: SgdbStyles,           // D13 preference order per family
    pub max_pages: u8,                // 4 (D22)
}
// `FillEnv::sources` with `refresh` keeps zeroing every TTL, the new one included.
/// `/{family}/game/{id}?…` or `/{family}/{platform}/{id}?…`
pub fn assets_path(family: SgdbFamily, target: &SgdbTarget, media: Media, cfg: &SgdbConfig, page: u8) -> String;
```

Per media: Cover asks grids `dimensions=600x900,342x482` (today's
string; `660x930` is not requested so the path stays byte-identical);
CoverWide grids `920x430,460x215`; CoverSquare grids `1024x1024,512x512`;
Background heroes (no dimensions filter, all three sizes); Logo logos
`mimes=image/png,image/webp`; Icon icons `mimes=image/png` and
`dimensions=256,512,128` (ICO is not decoded by the image pipeline, so it
is never asked for). `types=static` unless `animated`; `nsfw`, `humor`,
`epilepsy` as `false` or `any`; `limit=50`. `grids_path` (the Cover path)
keeps producing today's string when the new options are at their
defaults, so `cli_fill.rs` and `fill_sources.rs` keep matching their
mocks.

Every answer is parsed element by element and capped as today: at most
50 images a page kept, URL and thumb only on `steamgriddb.com` hosts over
HTTPS (or the loopback mock base in tests), MIME limited to the family's
list, text cleaned with `clean_text`.

### 6.4 Choice store (`crates/coverly-core/src/art/choices.rs`, new)

```rust
pub const CHOICES_FILE: &str = "art-choices.json";
pub const CHOICES_DIR: &str = "art-choices";

#[derive(Serialize, Deserialize)]
pub struct ArtChoices { version: u32 /* 1 */, entries: BTreeMap<String /* NFC abs ROM path */, GameChoices> }

pub struct GameChoices {
    pub sgdb_game: Option<SgdbGameRef>,      // { id, name, verified }: only the user's correction (D8)
    pub slots: BTreeMap<Media, ArtChoice>,
}
pub struct ArtChoice {
    pub source: String, pub asset_id: Option<u64>, pub url: String,
    pub style: Option<String>, pub size: Option<(u32, u32)>, pub animated: bool,
    pub author: Option<String>,
    pub sha1: Option<String>,              // kept bytes, when the layout lacks the slot or the image is animated
    pub chosen_at: i64,
    pub previous: Option<Box<ArtChoice>>,    // one level, for «Deshacer» (§9)
}
```

- Read like `Overrides`: bounded (8 MB), a file that does not parse is
  renamed aside (`.bad-<unix>`) before the next save, never lost.
- Written atomically (temp file + rename) on every choice.
- An animated kept image (D12) is stored with a PNG still of its first
  frame beside it (`<sha1>.still.png`), made by the same image
  pipeline; the still is what a layout gets and what reduced motion
  shows.
- Kept bytes: `art-choices/<sha1>.<ext>`, written only after the image
  passed `process_image` (static) or the animated checks (D12); total
  size capped at 1 GB, and a choice that would pass it is refused with a
  clear error (never an eviction of another choice).
- **Organizar:** next to `rekey_override`, a `rekey_choice(from, to)`
  that moves the entry and journals it with the same writer: a new
  `Op::ChoiceMoved { from, to }` (`write/mod.rs`, written by
  `record_choice_moved`, beside `Op::OverrideMoved` in every exhaustive
  `match`), undone in `write/undo_organize.rs` exactly like
  `OverrideMoved`, so undoing the organise run moves it back. A journal
  with the new op is not readable by v0.5.x (downgrade note, §9).
  `OrganizeApply` gets the choices path the way it gets
  `overrides_path`.
- The store is a plain module in `coverly-core` with no Tauri
  dependency, so the CLI fill reads it too (`FillSettings.overrides_dir`
  is its folder, D19).
- **Never** stores a key, a steam64, an avatar URL or a ROM's bytes.

### 6.5 Meeting block 3

The library database of block 3 will own «art per game». When it lands,
it imports `art-choices.json` once (keyed by path → its game id), keeps
the file as a read-only backup, and `art/choices.rs` becomes a thin
adapter over the database. Nothing in this spec stores a game id of its
own, so the import has no conflicts. This is noted for the block 3 spec
on `feat/library-a`; no code depends on it now.

Checked against `feat/library-a` (`accc4222`, spec only, 2026-12-18):
its `art_assets.slot` is opaque text «owned by the art track», so **the
kebab serde names of D1 are the contract** (`cover`, `cover-wide`,
`cover-square`, `background`, `logo`, `icon`, `screenshot`, `title`) and
must never be renamed. Its content-addressed column is `store_sha1`; this
store names kept files by SHA-1 like the existing art store
(`jobs/mod.rs` `ArtStore`, `sha1` is already a dependency; no `sha2`
crate is added), so the import copies the hash as it is.
Its D20 keeps `ArtMark`/`ArtMarks` unchanged and expects this track's
`kept`; offline roots send `unsupported` marks, which the optional keys
of §6.6 already allow. Neither track edits the other's files except
`organize/apply.rs` (this one adds `rekey_choice` beside
`rekey_override`; library-a adds `descend_sorted` to the walk), a merge
both sides can keep.

### 6.6 Wire (`src-tauri/src/library/view.rs`, `src/ipc/types.ts`)

- `Media` in TS: `'cover' | 'cover-wide' | 'cover-square' | 'background' |
  'logo' | 'icon' | 'screenshot' | 'title'`; `MEDIA` in D1 order;
  `LEGACY_MEDIA` for the views of D27. Every `entry.art[m]` read for a
  new media goes through `artMark(entry, m)`, which returns
  `'unsupported'` for a missing key.
- `viewStore.PanelSection` gains `'art'` (the gallery section) so a view
  can open the panel at the gallery.
- `ArtMark` gains `'kept'` (D20).
- `ArtMarks` keeps `cover`, `screenshot`, `title` required and adds the
  five new keys as **optional**, left out when the mark would be
  `unsupported` and nothing is kept (so a retro entry on an Anbernic card
  has today's exact shape). `contract.sample.json` gains one entry with
  every key.
- `CandidateView` gains `has_thumb`, `style`, `size`, `animated`,
  `author`, `language` (all optional, left out when empty, so
  `contract.sample.json` entries without them still match); never a URL.
- `SettingsView.sources` gains `steamgriddb` (D25), mirrored in
  `src/ipc/types.ts`, the mock's defaults and `settingsRules.ts`.

## 7. Interfaces and commands

New or changed Tauri commands (ids, never paths; every network call off
the UI thread with the existing `blocking`):

| Command | Shape | Notes |
|---|---|---|
| `entry_candidates` | `(generation, entry_id, media, opts?: { page?: u8, style?: string }) → CandidateView[]` | Existing. Page 0 (no `opts`, or `page: 0`) behaves as today, plus D22's `max_assets = 50` and D26 for slots the layout lacks. `page ≥ 1` asks SteamGridDB only for the matched game and returns **only the new** candidates, appended to the kept `EntryPick` with continuing indices. `style` narrows the SteamGridDB request (`styles=<one>`) and replaces the SteamGridDB part of the pick. |
| `entry_candidate_art` | `(generation, entry_id, media, candidate, thumb?: bool)` → bytes | Existing (full image re-encoded for the slot). With `thumb: true` it fetches the candidate's `thumb_url` (D23) through the art store and re-encodes it within 512×512 PNG; a candidate without a thumb falls back to the full image. Gallery tiles always pass `thumb: true`; the existing preview keeps the full image. |
| `set_entry_art` | unchanged signature → `EntryArtUpdate[]` | Records the choice (D19); writes when the layout has the slot, keeps it otherwise (D26). |
| `sgdb_games` | `(generation, entry_id, query?: string) → SgdbGameView[] { id, name, year?, verified, current }` | New: «No es este juego». Search by the ROM's title, or by `query`. |
| `set_sgdb_game` | `(generation, entry_id, game: { id: u64 } \| { steam: string } \| null)` → `()` | New: stores `sgdb_game` (`set_by: user`), or forgets it with `null`; a Steam app id (digits only, ≤ 10) is resolved through `/games/steam/{id}`. The cached candidate lists are not deleted: the pinned id is in gather's key (D8), so the next listing misses and asks again. |
| `clear_entry_choice` | `(generation, entry_id, media) → EntryArtUpdate[]` | New: «Quitar elección». Restores `previous` if any; never deletes a file in the layout (that is `remove_entry_art`, journaled, as today). |
| `read_art` | unchanged | For a `kept` slot it serves the kept bytes from `art-choices/` (the path comes from the store, never the webview, and must resolve inside the canonical app data dir; caps of D12). |
| `set_entry_art_from_file`, `remove_entry_art` | unchanged signatures | Clear the slot's pinned choice (D19); from file on a slot the layout lacks keeps the image. |

CLI (`coverly-cli`): `--media` (`MediaArg`, shared by `audit` and
`fill`) accepts the five new names; `coverly fill` uses `art.media` from
the settings as today and honours pinned choices (D19). `coverly audit`
CSV/JSON columns follow the media asked for, filtered by the layout's
slots as today, so the CSV of an Anbernic card is unchanged byte for
byte and an ES-DE card gains `logo` and `background` columns only when
those media are asked for or active. `coverly profiles` lists the new
slots in its MEDIA column.

## 8. UI

Built with `impeccable` (Operate) and `frontend-design`. Design plan, then
the review against generic defaults (§8.7).

### 8.1 Design plan

- **Color:** the incumbent tokens only. The chosen tile keeps today's
  treatment (`aria-pressed`, the `drawer.inUse` badge, the existing focus
  ring); greyboard neutrals for tile mounts. «Animada» is a neutral
  greyboard tag with mono text: Manila is reserved by `brand.md` for the
  «applied this run» tab, source labels and the `ROMs` tag («Manila =
  you can still undo it»), and Buckram for slot spines and rules, so
  neither gets a new meaning here. No new hues, no new tokens
  (`pnpm tokens:check`).
- **Type:** Atkinson Hyperlegible Next for everything; the mono for
  dimensions (`920 × 430`) as the app already does for sizes.
- **The one memorable thing: the slot grammar learns shapes.** Today a
  slot is a 3:4 mount (dashed when missing, filled when present). Each new
  type gets its real proportion in the same grammar: wide 2.14:1, square
  1:1, hero 3:1, logo a free box on a neutral mount, icon 1:1 small. The
  type picker in the panel is a row of these miniature mounts, so you see
  at a glance which shapes the game has and which are missing.
- **Layout:** left-aligned, the panel's existing 352 px column, no cards
  inside cards. At the 900×700 minimum window the panel keeps 352 px and
  the gallery scrolls inside it; no horizontal scroll.

### 8.2 Panel header (D21)

```
┌ panel 352 ─────────────────────────────┐
│▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│  background, cover-fit, 3:1
│▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
│▓ ╔══════════╗ ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│  logo bottom-left, ≤60% w, ≤56px h
│▓ ╚══LOGO════╝ ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓│
├────────────────────────────────────────┤
│ Lantern Harbor (USA)        [⌕][▢][×] │  h2 as today
│ PS4, EE. UU.  CUSA01234                │
```

- A bottom scrim (transparent → `--cr-surface` at 0.0–0.55 alpha over the
  last 40%) only behind the logo, so a white logo reads on a bright hero;
  no scrim without a logo.
- The band is decorative (`aria-hidden`), so the heading order and screen
  reader output are unchanged. In dark and light themes the band is the
  same image; only the scrim colour follows the theme.
- Animated background: shown animated only when animated art is on and
  reduced motion is off; otherwise its still (§6.4 keeps a PNG still next
  to an animated original).

### 8.3 Gallery (in `ArtWorkspace`)

```
Arte
┌────────┬────────┬────────┬────────┐  type picker: today's Radix Tabs,
│  ▯     │  ▭     │  ▢     │  ▬     │  4 × 2 instead of 3 × 1; each
│Portada │Portada │Portada │Fondo   │  trigger = mini mount at the
│        │ancha   │cuadrada│        │  type's shape + full name (wraps,
│◦ falta │● pres. │◦ falta │◆ guard.│  never abbreviated) + SlotMark;
├────────┼────────┼────────┼────────┤  the mark word stays in
│  ◧     │  ▪     │  ▭     │  ▭     │  aria-describedby as today
│Logo    │Icono   │Captura │Pantalla│
│        │        │        │de tít. │  (sketch abbreviates for width;
└────────┴────────┴────────┴────────┘   the UI never does)
──────────────────────────────────────────────
Logo de «Lantern Harbor» (2016) ✓ en SteamGridDB  [No es este juego]
Estilo: (Todos) (Oficial) (Blanco) (Negro) (Personal)
┌──────────────┐ ┌──────────────┐
│   [logo]     │ │   [logo]     │   2 columns for logos, covers,
│              │ │              │   square, icons (3 for icons);
└──────────────┘ └──────────────┘   1 column for wide and hero
 Oficial, 800×310, ▲42             meta: style, size (mono), votes,
 por «author»                       author; «Animada» tag
...
[Cargar más]          [Desde archivo…]  [Buscar por título]
```

- Types the active layout cannot store still appear, with the mount
  outline in the «unsupported» stroke and a one-line note under the
  gallery: «Este diseño (Anbernic) no tiene carpeta para logos. Coverly
  la guarda y la muestra aquí.»
- Tiles keep today's model: one `button` per candidate inside a
  labelled `group`, `aria-pressed` when the slot has art, the inline
  «Reemplazar / Cancelar» confirm when it would replace a file and the
  overwrite policy is not «backup», the existing `drawer.inUse` badge on
  the image in use. No new keyboard model (Tab moves between tiles as
  today). Tiles are grouped under a small caption per source, in the
  Fuentes order (the list mixes libretro, SteamGridDB and ScreenScraper
  candidates as today); the SteamGridDB controls (game line, style
  chips, «Cargar más») sit with the SteamGridDB group only and appear only
  when that source is enabled and has a key.
- Triggers of types the layout cannot store are **enabled** for the five
  new types (D26) and stay disabled for the legacy three, as today.
- Logo tiles pick their mount from the style: `white` on the dark
  greyboard mount, `black` on the light one, others on the mid neutral,
  so no logo disappears into its tile.
- Loading: skeleton tiles at the type's shape (no spinner in the middle).
  Empty: «SteamGridDB no tiene logos de este juego.» with «Buscar por
  título» and «Desde archivo…». No key: the existing integration notice
  linking to the SteamGridDB card.
- «No es este juego» opens an inline list (not a modal) of
  `sgdb_games` results with year and a «Verificado» tag, plus a field
  «ID de SteamGridDB o de Steam».

### 8.4 Detalles thumbnail (D15)

View options (existing popover) gain «Miniatura» with two radio items,
«Portada» and «Portada ancha». The `thumb` column width follows the
shape; the column header keeps its label.

### 8.5 Ajustes

- **Arte › «Tipos que rellena Coverly»**: the existing checkbox group
  grows to eight, in D1 order, with the hint «Solo se escriben en los
  diseños que tienen carpeta para ese tipo; en los demás, Coverly guarda
  tu elección y la muestra en la ficha.» «Una sola imagen por juego»
  (single slot) gains «Portada cuadrada».
- **Fuentes › SteamGridDB** (a group under the source order, with a
  `SettingsLink` to its Integraciones card for the key): «Estilos
  preferidos» with four chip rows (Portadas, Fondos, Logos, Iconos;
  order = preference, drag or arrows as `ListSetting` does); «Incluir
  imágenes animadas» switch with «Hasta 24 MB cada una. Al escribirlas en
  la carpeta de un frontend se usa el primer fotograma.»; «Contenido»:
  three switches «Contenido para adultos», «Humor», «Puede provocar
  crisis epilépticas», all off, with «Las imágenes marcadas así no se
  piden ni se muestran.»
- Every new control has a `registry.ts` id (`setting-art-media-<media>`,
  `setting-sgdb-styles-<family>`, `setting-sgdb-animated`,
  `setting-sgdb-nsfw`, `setting-sgdb-humor`, `setting-sgdb-epilepsy`) so
  the settings search finds «logo», «fondo», «animadas», «nsfw».

### 8.6 Block 9

The eight panel layouts of block 9 are not built here. The hero band and
the gallery are written as panel sections (`data-panel-section="art"`,
the header as its own component) so block 9's section registry can place
them without rework.

### 8.7 Review against generic defaults

- First idea: a modal «Elegir arte» with a big masonry grid. Rejected:
  modal as first thought, and it hides the game it is for. The gallery
  stays inline in the panel.
- First idea: text tabs «Portada | Ancha | …». Eight words do not fit in
  352 px without scrolling. Replaced by the shape mounts (the brand's own
  object) with the type name as a small label under each and as the
  `aria-label`.
- First idea: a dark gradient over the whole hero with the title in
  white on it. Rejected: it duplicates the heading and fights light
  themes; the scrim is only behind the logo.
- Removed accessory: a «Fuente» badge on every tile. Tiles are grouped by
  source with one caption per group instead.
- First idea: one row of eight tiny tabs with abbreviated names. Rejected:
  abbreviations fail i18n and screen readers; 4 × 2 keeps full names.
- First idea: a new radiogroup for tiles. Rejected: the panel already has
  a tested button-and-confirm model; a second model for the same action
  would be inconsistent.

### 8.8 Copy (es / en)

| Key | es | en |
|---|---|---|
| `art.media.cover-wide` | Portada ancha | Wide cover |
| `art.media.cover-square` | Portada cuadrada | Square cover |
| `art.media.background` | Fondo | Background |
| `art.media.logo` | Logo | Logo |
| `art.media.icon` | Icono | Icon |
| `art.mark.kept` | guardada en Coverly | kept in Coverly |
| `drawer.gallery.notThisGame` | No es este juego | Not this game |
| `drawer.gallery.loadMore` | Cargar más | Load more |
| `drawer.gallery.animated` | Animada | Animated |
| `drawer.gallery.empty` | SteamGridDB no tiene {media} de este juego. | SteamGridDB has no {media} for this game. |
| `drawer.gallery.noFolder` | Este diseño ({layout}) no tiene carpeta para {media}. Coverly la guarda y la muestra aquí. | This layout ({layout}) has no folder for {media}. Coverly keeps it and shows it here. |
| `drawer.gallery.firstFrame` | En la carpeta del frontend se guarda el primer fotograma. | The frontend folder gets the first frame. |
| `drawer.gallery.idField` | ID de SteamGridDB o de Steam | SteamGridDB or Steam ID |
| `drawer.choiceUndone` | Elección deshecha | Choice undone |
| `views.thumb.cover` / `.wide` | Portada / Portada ancha | Cover / Wide cover |
| `settings.sgdb.*` | as in §8.5 | Preferred styles; Include animated images; Up to 24 MB each. Frontend folders get the first frame.; Adult content; Humor; May cause seizures; Images marked like this are not requested or shown. |

Style names are shown translated: alternate «Alternativa», blurred
«Desenfocada», white_logo «Logo blanco», material «Minimalista»
(SteamGridDB's own label is «Minimal»), no_logo «Sin logo», official
«Oficial», white «Blanco», black «Negro», custom «Personal».

## 9. Error handling and safety

- **Read-only data:** nothing in this tanda writes outside the opened
  library's layout folders (through the existing journaled writer) and
  the app data dir. Tests write only to `cp -RXp` copies under `target/`
  and leave no `._` files.
- **Undo:** layout writes are journaled as today (`undo` restores the
  previous file or removes the new one). Choices are not journaled jobs;
  each change keeps one `previous` and the toast offers «Deshacer», which
  calls `clear_entry_choice`. Organizar's re-key of choices is journaled
  and undone with the organise run.
- **Errors:** 401/403 → the source is refused for the run (existing
  `Auth`), the gallery shows the integration notice; 404 → empty list;
  429 or offline → the gallery shows «SteamGridDB no responde ahora.
  Vuelve a intentarlo en un momento.» with «Reintentar», and a fill pauses
  as today; a hostile or oversized answer → `BadResponse`, nothing
  cached; an image over its cap or not decodable → that tile shows «No
  se pudo leer la imagen» and cannot be applied.
- **Never:** a shared or bundled key (the Decky plugin's key is
  exclusive to it), a key in logs, URLs or the choice file; a remote URL
  in the webview; an image outside `steamgriddb.com` from this source;
  console keys or licences (no file named like one is ever opened).
- **Downgrade:** a v0.5.x build reading settings whose `art.media`
  contains a new name cannot parse that one field: its tolerant loader
  (`parse_tolerant`) resets `art.media` to its default (the legacy three
  plus nothing else, since v0.5.x's `ALL` is those three) and reports it
  as fixed; `single_slot_media: cover-square` falls back to `cover`, and
  `sources.steamgriddb` is ignored as an unknown field. A custom profile
  file with a new slot fails v0.5.x's profile validation
  (`slots.logo` → `Unknown`), and an organise journal holding
  `Op::ChoiceMoved` cannot be undone by v0.5.x. `art-choices.json` is
  ignored by v0.5.x. All noted in the CHANGELOG entry (§11).

## 10. Testing strategy

Rust (`cargo test --workspace`):

- `Media` serde: old names unchanged, new kebab names, unknown name
  rejected; `ALL` order; `LEGACY`; `default_box`; `needs_alpha`.
- Settings: defaults keep `art.media == LEGACY`; a saved file with the
  old three loads unchanged; `normalise` orders new media; an unknown
  name inside `art.media` is dropped alone (`keep_good_entries`) and the
  rest kept; `validate` refuses Logo as single-slot media; `SgdbSettings`
  defaults; unknown style names refused; `fill_settings()` carries
  `sgdb`.
- `art_profile`: max size and JPG apply only to the legacy three; Logo
  stays PNG under JPG output; `fit_for(Background | Logo | Icon)` is
  `Contain` with `keep_aspect` off.
- Built-ins: ES-DE, Batocera, RetroArch and library slots of D17 render
  the expected paths; every other built-in has exactly today's slots
  (snapshot of `slots` keys per profile); Batocera gamelist writes
  `<marquee>` and `<fanart>` only when those media were written.
- `add_consensus` counts only legacy listings (a libretro mock whose
  `Named_Logos` has the name does not raise a cover's consensus).
- Library layout: a game's `<stem>-icon.png` and an update's
  `<childstem>-icon.png` in the same `.media/` are each read only as
  their owner's art (scan and `children.rs`).
- Duplicates: on ES-DE, a duplicate's `marquees/` and `fanart/` files now
  follow its keeper like its cover (dedupe companions iterate
  `Media::ALL` over the profile's slots).
- SteamGridDB (mock server, recorded fixtures built from the OpenAPI
  schema and the existing fixtures' live field set): every family's path
  and query per media and setting; Cover path string identical to today
  at default settings (the namespace changes, D24); `max_assets`
  respected and part of the gather key; an old `sgdb-search-2` entry is
  not read; filters sent as `false`/`any` and re-checked; styles
  rank as a preference, never filter; tie-break D11 (verified, matching
  year, earliest date, id); platform lookup path; `eshop` not sent;
  animated only when on; ICO never asked; hostile answers (wrong host,
  bidi in URL, 10 000 items, wrong MIME) dropped; cache keys differ per
  filter; pages capped at 4.
- libretro `Named_Logos` → Logo (`named_dir` returns `None` for the
  other new media: no request); ScreenScraper `wheel-hd`, `wheel`,
  `fanart`, `steamgrid` mapping from a recorded `jeuInfos` fixture, under
  `ss-game-2`.
- Choice store: round trip, bounded read, bad file renamed aside, atomic
  save, content-addressed bytes and their removal, 1 GB cap refusal,
  re-key on Organizar move and its undo, no secret-looking field ever
  serialised.
- Fill: a pinned choice is used in scope `all` and never replaced; a
  kept choice for a slot the layout lacks writes nothing; listing a
  slot the layout lacks (D26) never creates the virtual path; from file
  and remove clear the pin.
- CLI: `--media logo` accepted; audit CSV of an Anbernic fixture
  unchanged byte for byte; ES-DE fixture gains `logo` and `background`
  columns.
- Real checks (`tests/real_m6.rs`, `#[ignore]`, `COVERLY_SGDB_KEY`):
  one request per family for three known games, asserting the variants
  of §4.1 exist; run by Miguel (Q3).

Vitest: `MEDIA` order and i18n parity for every new key; `LEGACY_MEDIA`
views unchanged (Galería tabs, Estanterías, view prefs, filters);
`artCache.dropArtUrls` drops all eight; `ArtMarks` optional keys
(`artMark` helper); picking «Portada cuadrada» as single slot also
activates it; `kept` mark rendering; gallery tiles keep the button-and-confirm model; style
chip narrowing; «Cargar más»; «No es este juego» flow with the mock
backend; hero band present only with a background, decorative, still
under reduced motion; Detalles thumbnail option persisted through
`sanitisePrefs` with unknown values falling back; settings search finds
the new ids. `contract.test.ts` with the new sample.

Rendered checks (Chrome DevTools MCP or Playwright, mock backend served
with `pnpm dev --port 1481 --strictPort`; never `make web`, which uses
port 1431; stopped only by port): panel with and without background and logo, gallery
on every type, Detalles with wide thumbnails, Ajustes › Arte and Fuentes ›
SteamGridDB; es and en, light and dark, 1440×900 and 900×700. Screenshots
in `/private/tmp/claude-501/s/115731894289/scratchpad/art-slots/`. The
`impeccable detect` pass on the changed files.

Gate before the PR: `make check` plus `pnpm check-all` (it adds
`notices:check` and `credits:check`, which `make check` does not run)
and `pnpm build`, with no test weakened.

## 11. Migration

- Settings: additive (`SgdbSettings` defaults); no version bump; old
  `art.media` untouched (D4).
- Cache: new namespaces (D24); old entries expire; `candidates-4` means
  the first fill after the update gathers again (as every candidate
  shape change has done).
- Layouts: existing art in ES-DE `marquees/`/`fanart/`, Batocera
  `-marquee`/`-fanart` and RetroArch `Named_Logos` is now **recognised**
  by the scan (shown in the panel; Batocera's were already never orphans,
  `art/mod.rs` `BATOCERA_POSTFIXES`); nothing is written there until the
  user makes the type active or picks an image. Duplicates now carries
  those files with their game (§10), which is the one visible change on
  layouts that already had the folders.
- Custom profiles: a saved profile keeps its slots; the profile editor
  offers the new slots.
- CHANGELOG: new slots, SteamGridDB types and settings, the gallery, the
  downgrade note of §9.

## 12. Risks

| Risk | Mitigation |
|---|---|
| SteamGridDB's terms forbid «automated use» (§4.2) | Off by default, user's key, cache, polite client, lazy per-type requests, fills only for active types; Q1 asks Miguel to confirm or to ask SteamGridDB for written permission. |
| Undocumented rate limits | Existing limiter (concurrency and minimum interval per host), 429 handling with `Retry-After`, one game per type after the first match (D8). |
| `release_date` or `width/height` missing from some answers | Read when present; the tie-break and the dimension rank fall back to the next key. |
| The `Media` change touches many files | One commit per layer (core enum and exhaustive matches; settings; sources; store; Tauri; UI), each green. |
| Scope creep from ScreenScraper mapping | Split into a follow-up PR if it needs more than the mapping and its fixtures (D6). |
| Block 3 builds a different art store | §6.5: one import path, no ids of our own. |
| Animated images are large | Off by default, 24 MB cap, never chosen by a fill, played only on hover/focus. |
| Kept images grow without bound | 1 GB cap with a clear refusal; unreferenced files removed on save. |

## 13. Order of work (commits, conventional and granular)

1. `docs(spec): art slots and full SteamGridDB design` (this file).
2. `feat(core): add wide, square, background, logo and icon art slots`
   (enum, `LEGACY`, boxes, exhaustive matches, consensus on legacy only,
   libretro `named_dir` as `Option`).
3. `feat(core): keep legacy art defaults and per-slot format rules`
   (settings default, `keep_good_entries` for `art.media`, `art_profile`,
   `fit_for`, single-slot validation, `SgdbSettings` and
   `FillSettings.sgdb`).
4. `feat(profiles): logo and background slots for ES-DE, Batocera and RetroArch`
   plus the library layout and Batocera gamelist tags.
5. `feat(sources): request every SteamGridDB asset type with styles and filters`.
6. `feat(sources): SteamGridDB tie-break, platform lookup and paging`.
7. `feat(sources): libretro logos and ScreenScraper wheel, fanart and steamgrid`.
8. `feat(core): art choice store re-keyed by Organizar`.
9. `feat(app): gallery commands, kept mark and choice-aware fills`.
10. `feat(ui): art gallery with shape picker in the game panel`.
11. `feat(ui): logo over background in the panel header`.
12. `feat(ui): wide cover thumbnails in Detalles`.
13. `feat(ui): SteamGridDB styles, animated and content filters in Ajustes`.
14. `docs: credits inventory with verified SteamGridDB terms; TODO ticks`.

The implementation plan
([`../plans/2026-12-18-art-slots.md`](../plans/2026-12-18-art-slots.md))
splits these into smaller test-first tasks; the order above stays.

The SteamGridDB credit already exists (block 7); no new source is added,
so no credit changes beyond marking its terms as read in
`docs/02-research/credits-inventory.md`.

## 14. Questions for Miguel (defaults implemented)

| # | Question | Default |
|---|---|---|
| Q1 | SteamGridDB's terms (2019) ban «automated use» and allow only personal, non-commercial use, while the same site publishes the API and lists bulk tools that use it. Is the reading of §4.2 acceptable, or do you want to write to SteamGridDB (and ask for the Coverly app key the TODO mentions) before this ships? | Ship as opt-in with the user's key and the limits of §4.2. **Answered «both»:** stays opt-in with the user's key, and Miguel sends the request in [`docs/09-legal/steamgriddb-request.md`](../../09-legal/steamgriddb-request.md) himself (§17). |
| Q2 | New types off by default in fills (D4)? | Off; the gallery works for every type. **Confirmed by Miguel**; pinned by `new_art_types_stay_off_in_fills_by_default`. |
| Q3 | No SteamGridDB key is stored on this machine, so the real checks of §10 did not run. Can you run `tests/real_m6.rs` with your key, or store it in the app so the next run can? | Fixtures from the official OpenAPI file. **Answered:** Miguel's key ran the live checks on 2026-12-18 (§4.1, §17). |
| Q4 | SteamGridDB's `eshop` platform: which id does it take (title id, nsuId)? | Path built and tested, never sent. **Checked live 2026-12-18:** undocumented and no form resolves; stays unsent (§4.1). |
| Q5 | muOS `splash/` as Background? It is shown while a game launches, not behind the menu. | Not mapped. **Answered yes:** muOS Background = `{root}/MUOS/info/catalogue/{system_id}/splash/{stem}.png`, flat like `box/` and `preview/`, default box; the other muOS slots are unchanged (§17). |
| Q6 | Crop heroes from 3:1 to 16:9 for `fanart`? | No crop; contained (D9). **Answered «both»:** a setting, default contained (§17). |
| Q7 | «Logo sobre el fondo en Detalles»: this spec reads «Detalles» as the game panel (the ficha), because the «Detalles» view is a list of 34 px rows. Right? | Panel header (D21); the Detalles view gets the wide thumbnail (D15). |
| Q8 | The TODO's background task also asks for «fondo en Detalles y Galería». The Galería view is left as it is in this tanda (D27) so its tabs do not grow to eight. Add a «Fondo» tab to Galería now, or with the background task? | With the background task. |
| Q9 | With ES-DE and Batocera, Duplicates will now carry a duplicate's marquee and fanart with it (they become known slots). Is that wanted, or should those slots stay out of Duplicates until the user activates them? | Carry them: they are that game's art. |

## 15. Self-review (2026-12-18)

- Placeholders: none; every path, name, size and key is concrete. The
  only open values are the nine questions, each with its default.
- Contradictions checked: D4 (legacy defaults) vs goal 5 (new slots in
  layouts) — slots exist, writes need the type active or a pick; D7 vs D3
  — boxes come from D3 and the per-profile override only touches legacy
  slots; D19 «always records» vs D20 — `kept` only when the layout lacks
  the slot; D12 animated in the store vs §9 «remote URL never in the
  webview» — kept bytes are local.
- Ambiguity resolved: «Detalles» (Q7, D15, D21); «Organizar writes only
  the slots the profile asks for» — the writer is Fill and the panel's
  manual writes; Organizar only re-keys choices (§2, §6.4).
- Scope: no library model, no new providers, no other §4.1 slots, no
  release.

## 16. Adversarial review (2026-12-18, stage 2)

Checked against `TODO.md` 3.1, the code at `5fe10387`, the research
docs, the safety rules and `feat/library-a` (`accc4222`). Fixed in place:

1. `entry_candidates` refuses a media the layout lacks and `spec_for`
   fails with `NoSlot`: the gallery could not list or preview kept slots.
   → D26 (virtual slot, listed only) and `candidate_image` fallback.
2. SteamGridDB keeps `max_candidates` (5) images per game, so the gallery
   would show 5. → `ArtQuery.max_assets` (D22), in gather's key.
3. «Cargar más» would rebuild the single `EntryPick` and shift indices.
   → pages append (§7).
4. Cached `Game` is `{ id, name }`: `sgdb-search-2` would hide
   `verified`/`release_date` for 7 days. → `sgdb-search-3` (D24).
5. ScreenScraper filters `MEDIA_TYPES` before caching under `ss-game-1`.
   → `ss-game-2` (D24).
6. `FillEnv::sources` builds `SgdbConfig` from defaults; nothing would
   carry the new settings. → `FillSettings.sgdb`, `sources_with` (D25).
7. `keep_aspect = off` stretches every slot. → `fit_for` (D7).
8. `art.media` with an unknown name fails the whole field before
   `normalise`. → `keep_good_entries` arm (D4); downgrade note rewritten
   (the loader resets the field, it does not set the file aside).
9. Single slot «Portada cuadrada» with legacy defaults would fill nothing.
   → the select also activates it (D16).
10. Writing the automatic SteamGridDB match on every fill would rewrite
    the choice file per ROM. → only the user's correction is stored (D8).
11. `gog` is not a SteamGridDB platform. → removed (D10).
12. Kept files used SHA-256, a new dependency. → SHA-1 like `ArtStore`,
    which also matches library-a's `store_sha1` (§6.5).
13. «From file» and «Quitar» did not say what happens to a pin. → they
    clear it (D19).
14. Every TS `MEDIA` loop (Galería, Estanterías, view prefs, art cache…)
    would grow to eight. → `LEGACY_MEDIA` for views (D27, §2).
15. The panel's auto-advance would open logo lists on its own. → only
    active types (D22).
16. The gallery mixed sources but said «one source»; tiles proposed a new
    radiogroup; `drawer.inUse` was duplicated; abbreviated tab names;
    Manila and Buckram given new meanings against `brand.md`. → §8.1,
    §8.3, §8.7, §8.8.
17. Organizar does write child icon and banner art in the library layout;
    `named_dir` (not `media_dir`); Batocera marquee/fanart were already
    not orphans; the journal needs `Op::ChoiceMoved`. → §2, §3, §6.4, §11.
18. `make web` serves on port 1431, which this track must never touch;
    `make check` lacks `notices:check`/`credits:check`. → §10.

## 17. Miguel's answers and follow-ups (2026-12-18)

Implemented on `feat/art-followups`:

1. **Live checks (Q3, Q4).** Run with Miguel's key; findings and the
   two code changes (API order when votes are 0, video thumbnails
   dropped) are in §4.1. New ignored live tests in `tests/real_m6.rs`
   cover every type and size, a style filter, animated images, the
   content filters, the tie-break fields, search by name and the Steam
   platform id; eShop stays unsent (no documented id).
2. **Terms (Q1): both.** SteamGridDB stays off by default and needs
   each user's key. A short request for Miguel to send (who we are, what
   is used, limits, credit; asks whether the use is fine, for an app key
   and for the eShop id) is in
   [`docs/09-legal/steamgriddb-request.md`](../../09-legal/steamgriddb-request.md).
   Coverly has not contacted SteamGridDB.
3. **New types off by default (Q2): confirmed.** Pinned by
   `settings_file::new_art_types_stay_off_in_fills_by_default`.
4. **Backgrounds (Q6): both, as a setting.** `art.backgrounds` =
   `contain` (default, «Fondos: Enteros» / "Whole", the behaviour of
   D9) or `crop-16x9` («Recortados a 16:9 (centro)» / "Cropped to 16:9
   (centre)"; renamed from «Completos (encajar)» / «Recortar a 16:9» in
   review, the old words did not say what changes). The crop is a new
   `Fit::Crop { w, h }` (centre crop to the ratio, then contained, never
   upscaled) used only when a background slot is written (fills, the
   panel's manual writes, and a background picked in the gallery:
   `FillEnv::apply_candidate` takes `fit`, `background_fit` and
   `jpeg_quality` from `ManualOptions`), in the gallery preview
   (`candidate_image` previews with the same fit) and in the panel header
   band, which becomes 16:9. With `contain` the band takes the loaded
   image's own ratio (never taller than 16:9, letterboxed past that) and
   shows it whole (`object-fit: contain`); before the review fix it was a
   fixed 3:1 cover crop, so «whole» was not whole in the panel. Every built-in background slot (ES-DE `fanart/`, Batocera
   `-fanart`, muOS `splash/`, the Coverly library) has the 16:9 default
   box, so the setting covers all of them. Non-destructive: the art
   store keeps the downloaded original, kept choices stay whole (D26),
   and switching back affects the next write. The writers now take the
   per-media fit (`image::fit_for_media`), which also makes D7 real:
   logos and icons were stretched by jobs when «keep aspect» was off.
5. **muOS (Q5): yes.** Background =
   `{root}/MUOS/info/catalogue/{system_id}/splash/{stem}.png`, flat like
   `box/` and `preview/`; the muOS cover and screenshot slots are
   unchanged.
6. **«Quitar» on an image kept only by Coverly stays non-undoable**, with
   the dialog's warning («This can't be undone, but you can pick it again
   from the gallery»). Approved by Miguel: there is no file in a layout
   to journal, and the gallery can bring the image back.
7. **Windows.** A manual checklist for a real PC (x64 and ARM): volume
   GUID identity and drive-letter changes, the import lease, the offline
   view, the gallery and SteamGridDB, the installer and WebView2 on ARM,
   and placeholders for A.2's live drive detection:
   [`docs/07-build-and-release/windows-manual-tests.md`](../../07-build-and-release/windows-manual-tests.md).

### 17.1 Review fixes (2026-12-19)

- **Gallery picks ignored the background fit.** `apply_candidate` built
  its `ApplyOptions` from the defaults, so «Cropped to 16:9» wrote a
  picked 1920×620 hero whole. It now passes the settings' fits and JPEG
  quality; `fill_env::a_background_picked_in_the_gallery_follows_the_fondos_setting`
  pins the 1102×620 write and preview.
- **The panel's «whole» band was a 3:1 crop.** Fixed as described in
  item 4, with plainer option names.
- **Windows checklist.** Steps that read a volume id and a weak flag
  from `coverly library status --json` (it prints neither) now check the
  root's `id` staying the same across a letter change; the CLI download
  (`coverly_<V>_windows_{x64,arm}.exe`, not shipped with the installer)
  is step 0.4; the second-import refusal is exit code 1 with the CLI's
  own text; installer names follow the release-names spec; and step 6.6
  covers the unverified ARM64-over-x64 in-place replacement (release-names
  D7, §10).
