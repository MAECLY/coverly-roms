# Collections and a library overview for Coverly ROMs: research note

Date: 2026-12-19. Scope: user-made collections (like Steam's) and a "library home" overview mode for Coverly ROMs (Tauri + React). Every factual claim has a source link. If something could not be confirmed from a source, it is marked **[unverified]**. Use those items as hypotheses to check in a real Steam client, not as facts.

How reliable the sources are: Valve has **no** official support page that documents collections. The most authoritative Valve sources are the 2019 library update page (`store.steampowered.com/libraryupdate`), the Steamworks library-asset docs and the Steam Deck verified page. The rest comes from the press (PC Gamer, Windows Central, GamingOnLinux), third-party guides and Steam Community threads. The other managers (ES-DE, RomM, LaunchBox, Playnite, Apple, Plex) have official docs, and those are cited directly.

---

## 1. Steam collections in detail

### 1.1 What they are and where they came from
- Collections replaced Steam's old "Categories" system in the 2019 library redesign, and existing categories were carried over. — https://www.pcgamer.com/steam-library-redesign-date-preview
- The redesign went into public beta on 17 September 2019. The beta had ended and the library was live for everyone by late October 2019. — https://www.pcgamer.com/steam-library-redesign-date-preview , https://www.gamingonlinux.com/2019/10/valve-rolls-out-the-new-steam-library-and-remote-play-together-for-everyone
- Valve's own summary: "the new library home gives you quick access to game updates, recently played games, friends' activity and collections." — https://store.steampowered.com/libraryupdate

### 1.2 Manual (static) collections
- You can drag games into collections, and you can drag a game onto the collections button to create a new collection. — https://store.steampowered.com/libraryupdate
- Collections are opened from the "four squares" icon next to the library Home button. Hovering it shows "Your Collections". — https://www.alphr.com/steam-how-to-make-a-collection/ , https://www.windowscentral.com/heres-quick-look-new-steam-library-page-design
- A game can belong to several collections: collections are labels, not folders. This is implied by Steam's design: dynamic collections overlap by tag, and the same game shows up in several. **[unverified as an explicit Valve statement]** ES-DE states the same property explicitly for its collections (see §3.4).
- Empty collections are hidden from the left game list. — https://store.steampowered.com/libraryupdate

### 1.3 Dynamic collections (Steam's "smart" collections)
- **How to create one:** name the collection, then choose "Create Dynamic Collection" and set criteria in "Edit Collection Filters". Dynamic collections are marked with a lightning icon. — https://www.alphr.com/steam-how-to-make-a-collection/ , https://www.thegamer.com/steam-how-to-sort-your-games-into-genres-and-tags/
- **Filter groups (as reported):** Play State, Genre, Hardware Support, Features, Players (friends), Store Tags. — https://www.thegamer.com/steam-how-to-sort-your-games-into-genres-and-tags/ , https://www.alphr.com/steam-how-to-make-a-collection/
  - Play State covers things like installed and ready to play. A Deck user reports a play-state filter for installed games. — https://steamcommunity.com/discussions/forum/1/3183486320472303311
  - Hardware Support includes Steam Deck compatibility. A user describes "hardware support" → the Steam Deck compatibility option inside a dynamic collection, but another user could not see it. — https://steamcommunity.com/discussions/forum/1/3183486320472303311
  - Friends: since a 2022 beta, a collection can filter by games that you and your friends own. — https://gamingonlinux.com/2022/09/steam-beta-lets-you-create-a-collection-filtered-by-games-you-and-friends-own
- **Live membership:** games you buy later that match the criteria are added automatically ("basically Gmail filters for games"). — https://www.pcgamer.com/steam-library-redesign-date-preview , https://www.engadget.com/2019-09-04-steam-library-update-september-2019-micro-trailers-events.html
- **Logic:** criteria combine with **AND only**. There is no OR between tags and no exclusion. Users have asked for Boolean operators since 2019. — https://www.pcgamer.com/steam-finally-lets-you-take-control-of-your-game-collection-but-needs-more-options , https://steamcommunity.com/groups/SteamClientBeta/discussions/3/1629664606987326398
- **Snapshot:** "Snapshot" freezes a dynamic collection into a static one that keeps its current games and stops updating. — https://www.thegamer.com/steam-how-to-sort-your-games-into-genres-and-tags/
- **Store tags are noisy:** they are community or developer tags, so a dynamic collection is only as good as the tags. — https://steamcommunity.com/discussions/forum/10/601902145259748358

### 1.4 Favorites and Hidden
- Both are special, system-owned collections. A beta changelog lists a fix so that "favorites" and "hidden" collections roam between machines. — https://store.steampowered.com/libraryupdate
- Hiding: right-click → Manage → "Hide this game". Hidden games are reached from the View menu and restored with "Remove from hidden". — https://www.howtogeek.com/413055/how-to-hide-or-remove-a-game-from-your-steam-library/ , https://www.pcgamer.com/steam-client-beta-update-allows-you-to-hide-games-from-your-library
- An empty Favorites collection has been reported to show as a blank tile. — https://steamcommunity.com/groups/SteamClientBeta/discussions/0/4416424085348125904/?l=german

### 1.5 Ordering, sorting, collapsing
- Sort options reported for shelves and collections include alphabetical, number of friends playing, hours played and release date. — https://www.pcgamer.com/steam-library-redesign-date-preview (as quoted in search results; the full article text was truncated when fetched), https://steamcommunity.com/discussions/forum/10/2941371547495986667
- Users complain that the sort options are hidden and cannot all be seen at once. — https://steamcommunity.com/discussions/forum/10/601902145259748358
- Manual drag-to-reorder of games inside a collection, and manual ordering of the collection list itself, are not documented. The left list appears alphabetical. **[unverified]**
- In the left list, each collection is a collapsible group header. **[unverified: observed client behaviour, no source found]**

### 1.6 Sync, storage and data loss
- Steam's Cloud FAQ is titled "Steam Cloud". Collections are cited as cloud-saved settings, but the fetched page body was empty. — https://help.steampowered.com/faqs/view/68D2-35AB-09A9-7678
- Collections are no longer stored in `sharedconfig.vdf`. The local cache sits in the client's htmlcache "Local Storage/leveldb" folder. — https://steamcommunity.com/discussions/forum/1/3814039462152551232
- **Losing collections is a recurring complaint.** The community workaround is to copy the `leveldb` folder from an up-to-date machine (Dec 2024). Other users say toggling Big Picture mode fixed it. — https://steamcommunity.com/discussions/forum/1/601892123631957358 , https://steamcommunity.com/groups/SteamClientBeta/discussions/0/600766842748846128
- Older users restored `sharedconfig.vdf` from `userdata`. That method predates the cloud move. — https://steamcommunity.com/discussions/forum/1/1631916406861007318
- **Lesson for Coverly:** store collections in a plain, inspectable, exportable format, and never only in an opaque cache.

### 1.7 Limits and complaints
- **No nesting:** users keep asking for sub-collections or folders (2021, 2024), and Valve has made no statement about adding them. — https://steamcommunity.com/discussions/forum/10/6257258483704538902 , https://steamcommunity.com/discussions/forum/10/3119273879042801616
- **AND-only dynamic rules** (see §1.3). A third-party tool, SteamLibraryManager, exists specifically to add AND/OR/NOT and nested groups, and it writes the results back as static collections. — https://awesome.ecosyste.ms/projects/github.com%2Fswitch-bros%2Fsteamlibrarymanager
- No documented maximum number of collections. Valve did improve Collections View performance "for users with many collections" and added a scrollbar to the shelf dropdown. — https://store.steampowered.com/libraryupdate

### 1.8 Steam Deck differences
- The Deck library uses tabs. "Great on Deck" lists the games Valve verified, and "Installed" is another tab. — https://kotaku.com/steam-deck-valve-lock-screen-graphics-battery-framerate-1849970296/10
- Any library view can be filtered by compatibility rating (Verified, Playable, Unsupported, Unknown). — https://steamdeck.com/verified
- There is a "Collections" tab. Users build "installed + non-Steam" collections in desktop mode to get the view they want, and they ask for collections to be pinnable as tabs. — https://steamcommunity.com/app/1675200/discussions/2/4629231855272500559
- The TabMaster plugin (Decky, third party) adds custom tabs from filters such as "Collection" and "Installed". — https://github.com/Tormak9970/TabMaster , https://steamdeckhq.com/tips-and-guides/custom-library-tabs-on-steam-deck/
- **Lesson:** on a controller-first surface, users want *pinned* collections as top-level tabs.

---

## 2. Steam library Home (the overview)

### 2.1 Shelves
- Home is made of shelves. The top row is game news/updates, then recent games, then customizable shelves. — https://www.windowscentral.com/heres-quick-look-new-steam-library-page-design , https://store.steampowered.com/libraryupdate
- **What's New / Updates:** "alerts you when games in your library receive an update or host an event". The number of items per game can be changed in the right-click menu. — https://store.steampowered.com/libraryupdate
- **Recent Games:** shows recently played or purchased games, with a large resume button. It uses the 920×430 "Library Header" asset. — https://store.steampowered.com/libraryupdate , https://partner.steamgames.com/doc/store/assets/libraryassets
  - Day or period grouping inside the shelf ("Today", "Yesterday", "This week"…): **[unverified]**. No source confirms the exact labels. One user notes that "Recently played" seems to cover only about a month. — https://steamcommunity.com/discussions/forum/1/4406292068724798630
- **Play Next:** a shelf of unplayed or lightly played games, added from Steam Labs to the stable client in May 2020. It can be moved or removed like any shelf. — https://gamingonlinux.com/2020/05/play-next-is-live-on-steam
- **Custom shelves:** "add a custom shelf or ten". Each shelf features one collection (or filter) with its own sort order. Delete a shelf with the trash icon and reorder shelves by dragging the header. — https://store.steampowered.com/libraryupdate , https://www.pcgamer.com/steam-library-redesign-date-preview
- Recent Games and Recent Friend Activity were turned into normal shelves during the beta. — https://store.steampowered.com/libraryupdate

### 2.2 Collections view
- The four-squares button opens a grid where every collection is a tile. — https://www.windowscentral.com/heres-quick-look-new-steam-library-page-design , https://www.alphr.com/steam-how-to-make-a-collection/
- An "Uncategorized" bucket of everything not in a collection is mentioned by one guide only. **[weakly sourced]** — https://www.alphr.com/steam-how-to-make-a-collection/

### 2.3 Left sidebar list
- A text list of games that can be grouped by collection, with a search box and filter buttons. On macOS and Linux it has a "filter by platform" button. — https://store.steampowered.com/libraryupdate
- Empty collections are hidden from it. — https://store.steampowered.com/libraryupdate

### 2.4 Game details page: hero and logo
- The hero is 3840×1240 and the logo a transparent PNG layered on top. They "move independently when the page is scrolled" (parallax). The logo can be placed bottom-left, top-centre, middle-centre or bottom-centre. If both are missing, a store screenshot is used. — https://partner.steamgames.com/doc/store/assets/libraryassets
- Users can set a custom hero and logo and reposition the logo by right-clicking the header. — https://store.steampowered.com/libraryupdate
- The page also shows a post-game summary, "Friends Who Play", an activity feed and community content. — https://store.steampowered.com/libraryupdate

### 2.5 Tiles and hover
- Portrait "Library Capsule" (600×900): "primarily used in the library overview and collection views". — https://partner.steamgames.com/doc/store/assets/libraryassets
- A tile-size slider, and hover showing a play button and playtime: **[unverified, no source found]**.

---

## 3. How other managers handle collections and overviews

### 3.1 Playnite
- Filters are set in the Filter Panel. **Filter presets** are saved filter combinations, created with the save button and usable from the Filter Panel, the top panel or the Explorer Panel. In Fullscreen (controller) mode, presets marked "Show as quick filter" appear at the top and are switched with the bumpers. — https://api.playnite.link/docs/manual/features/filtersAndFiltersPresets.html
- The **Explorer Panel** switches filters quickly by any field. — https://api.playnite.link/docs/manual/features/filtersAndFiltersPresets.html , https://api.playnite.link/docs/manual/gettingStarted/playniteDesktopMode.html
- Presets are renamed and reordered in the Library Manager, which also renames, merges and cleans unused categories and tags. — https://api.playnite.link/docs/manual/library/libraryManager.html
- Grouping the list by category, genre or year: only a third-party guide sources this. — https://boar-error.pages.dev/posts/unify-and-make-sense-of-your-games-collections-with-playnite-on-windows/
- **Pattern:** a smart collection is just a *saved filter*, and pinned presets double as controller tabs.

### 3.2 LaunchBox / Big Box
- Three playlist kinds: **manual**, **auto-populated** (rules against metadata, live) and **filter-based** (save the current filters as rules, or as a static snapshot if they cannot be expressed as rules). — https://feedback.launchbox-app.com/help/articles/1792544-playlists-manual-auto-populated-and-filter-based
- Rule logic: different fields combine with AND, and several rules on the same field with OR. — same source. Users still ask for NOT. — https://bitbucket.org/jasondavidcarr/launchbox/issues/4563/playlist-auto-populate-suggestions-and-or
- Placement: a playlist has **Parents** (several places in the Platform Categories tree, without duplication), a shorter "Nested Name" and a "Sort Title". — same help article
- Ordering: "Sort Games By" a field. Moving a game by hand switches it to Manual. Reordering or removing a game in an auto playlist asks to convert it into a static snapshot. — same help article
- Adding a game to a playlist never copies or moves files. Deleting a playlist never deletes games. — same help article
- Playlists are XML files in `Data/Playlists`. Users share them, and games missing from the library are ignored on import. — https://forums.launchbox-app.com/topic/38028-import-playlist , https://forums.launchbox-app.com/files/category/23-playlists

### 3.3 RomM
- Three collection types: **Standard** (manual, private or public), **Smart** (saved filters) and **Virtual** (auto-generated per genre, developer, publisher and franchise; read-only; very small ones are hidden). — https://docs.romm.app/4.9.0/using/collections/ , https://docs.romm.app/4.9.0/using/smart-collections/ , https://docs.romm.app/4.9.0/using/virtual-collections/
- Smart collection fields: platform, genre, franchise, title substring, personal play status, age rating and browser playability. Values within one field can match any or all; different fields combine with AND. No OR across fields, no negation, no numeric thresholds, no nesting. They refresh on ROM add, remove or edit and on scan. — https://docs.romm.app/4.9.0/using/smart-collections/
- For backlog it recommends a personal status flag rather than a collection. — https://docs.romm.app/4.9.0/using/collections/

### 3.4 ES-DE (EmulationStation Desktop Edition)
- **Automatic collections:** *All games*, *Favorites* and *Last played* (the last 50 games launched), each toggleable. — https://gitlab.com/es-de/emulationstation-de/-/raw/master/USERGUIDE.md (§ Game collections)
- **Custom collections:** create one, then enter edit mode and press Y on any game in any system. "A game can also be part of multiple collections, there is no real limit". In edit mode, members show a tick. You finish editing from any list. Only files can be added, not folders, and hidden games are excluded. — same
- Grouped under one "Collections" pseudo-system, with the game count and a random game shown. The "Group custom collections" setting is recommended so the system list stays uncluttered. — same
- **Name conflicts:** a duplicate name gets " (1)" appended, and the characters `*",./:;<>\|` are stripped. — same
- **Storage:** one plain-text file per collection, `~/ES-DE/collections/custom-<Name>.cfg`, listing ROM paths with a `%ROMPATH%` placeholder and written immediately on change. Copying the file to a new machine does not enable the collection; you must enable it in the menu. — same
- Optional "Sort favorites on top" inside collections, off by default because collections should mix freely. — same
- **Relevance for Coverly:** ES-DE is a sync target in block 4. Its collection format is trivial to export to (path list with `%ROMPATH%`).

### 3.5 GOG Galaxy 2.0
- Apply filters, tags and sort, then **bookmark** the view to pin it to the sidebar. Bookmarks can be renamed and reordered, and new matching games are added automatically. — https://www.gog.com/news/6_cool_things_you_can_do_in_gog_galaxy_20_that_you_might_have_missed
- User tags. An early FAQ capped them at 50 per user, and users asked for a union/intersection toggle. — https://gog.com/forum/general_beta_gog_galaxy_2.0/frequently_asked_questions/page1
- The "Recent" home view became customizable (Proteus update). — https://www.gog.com/forum/general/gog_galaxy_update_proteus_brings_customization_options_gog_wishlist_and_more_e360f/page1
- Hidden games are excluded from the owned list and from search. — https://www.gog.com/news/6_cool_things_you_can_do_in_gog_galaxy_20_that_you_might_have_missed

### 3.6 Plex
- A smart collection is built from a filter or sort and saved as a collection. Its order is the sort chosen in the filter, and a smart collection cannot be built on another smart collection. — https://support.plex.tv/articles/201273953-collections/ , https://forums.plex.tv/t/smart-collections/821265
- Any collection can be made "Visible On" Home, the library's Recommended tab or Shared Users' Home. This is the hub/row pattern (equivalent to Steam shelves). — https://support.plex.tv/articles/publishing-collections/ , https://support.plex.tv/articles/manage-recommendations/
- Users report smart collections vanishing from Home rows (bugs). — https://forums.plex.tv/t/plex-smart-collection-no-longer-showing-up-on-home-screen/734999

### 3.7 Apple Music (and Photos)
- The Smart Playlist editor has an "any/all" switch, **nested rule groups** (Option-click "Nest"), optional limits (size or count, selected by a criterion such as "most recently added") and "Live updating". — https://support.apple.com/guide/music/mus1712973f4/mac
- **Folders of playlists** exist (File > New > Playlist Folder). They group playlists and do not change membership. — https://discussions.apple.com/thread/250865442?page=1
- Deleting a smart playlist never deletes the items. — https://support.apple.com/guide/music-windows/create-edit-and-delete-smart-playlists-mus1712973f4/1.4/windows/10

---

## 4. Patterns and pitfalls

| Topic | What the field does | Takeaway for Coverly |
|---|---|---|
| Collection = label, not folder | Steam, ES-DE, LaunchBox and RomM all let one game be in many collections, with no file copies ([ES-DE](https://gitlab.com/es-de/emulationstation-de/-/raw/master/USERGUIDE.md), [LaunchBox](https://feedback.launchbox-app.com/help/articles/1792544-playlists-manual-auto-populated-and-filter-based)) | Membership is a DB row (`collection_id`, `game_id`). It never touches disk layout. |
| Nesting | Steam: none, and it is a top user request ([forum](https://steamcommunity.com/discussions/forum/10/6257258483704538902)). LaunchBox: placement under parents. Apple: folders of playlists plus nested rule groups. RomM: no nesting ([docs](https://docs.romm.app/4.9.0/using/smart-collections/)) | One level of **folders that only group collections** (Apple style) covers most of the demand. Avoid collections that contain collections, because their membership semantics get confusing. |
| Manual vs smart | Everyone ships both. Snapshot converts smart → manual (Steam, LaunchBox) | Ship both and include "Convert to manual (snapshot)". |
| Rule editor | Steam: AND only, the top complaint. LaunchBox: AND across fields and OR within a field. RomM: same plus any/all per field. Apple: any/all plus nested groups plus limits | Do field-level AND, value-level OR plus "is not" first. Add a top-level any/all switch later, then nested groups. Show a live match count while editing. |
| Smart = saved filter | Playnite presets, GOG bookmarks, Plex "save filter as smart collection", LaunchBox "filter-based" | Reuse the library's existing filter model. "Save current filter as collection" from the filter bar. |
| Special collections | Steam Favorites and Hidden. ES-DE All, Favorites and Last played. Galaxy hidden | Favorites and Hidden as system collections (cannot be renamed or deleted). "Last played" is a shelf, not a collection. |
| Order inside a collection | LaunchBox: field sort or manual, and a manual move switches to Manual. Plex smart: sort fixed by the filter | Per-collection sort setting. Manual drag order only for manual collections. |
| Export / import | ES-DE plain `.cfg` path lists, LaunchBox XML in `Data/Playlists` ([forum](https://forums.launchbox-app.com/topic/38028-import-playlist)) | Store in SQLite and export to JSON (by stable id plus hash). Add exporters for ES-DE `.cfg` and RetroArch `.lpl` for block 4. On import, skip and report games that are missing. |
| Robustness | Steam collections lost in an opaque leveldb cache ([forum](https://steamcommunity.com/discussions/forum/1/601892123631957358)) | Collections live in the library DB and are included in library backup and export. Show undo after deleting a collection. |
| Naming conflicts | ES-DE appends " (1)" and strips illegal characters ([guide](https://gitlab.com/es-de/emulationstation-de/-/raw/master/USERGUIDE.md)) | Refuse duplicates case-insensitively with an inline error, or auto-suffix. When exporting to a device, sanitize names for the target filesystem. |
| Empty states | Steam hides empty collections from the list ([libraryupdate](https://store.steampowered.com/libraryupdate)). RomM hides virtual collections that are too small | Show empty manual collections in the collections grid with a "drag games here" hint, and hide them from the sidebar grouping. Show smart collections with 0 matches, with an explanation. |
| Device tie-in | Deck users want collections as tabs ([forum](https://steamcommunity.com/app/1675200/discussions/2/4629231855272500559)). ES-DE collections are per-machine files | Block 4: "sync this collection to device X" as a selection source. Collections stay library-level, and a device *subscribes* to them. |
| Performance | Steam had to improve Collections View for users with many collections ([libraryupdate](https://store.steampowered.com/libraryupdate)) | Compute smart membership in SQL with indexes, and cache counts. Virtualize the grids. Lazy-load shelf art (each shelf shows N tiles, then "See all"). |
| Controller / keyboard | Playnite: presets as bumper-switched tabs in Fullscreen ([docs](https://api.playnite.link/docs/manual/features/filtersAndFiltersPresets.html)). ES-DE: Y toggles membership in edit mode | A "Pin to overview" flag on a collection. Keyboard: a shortcut to add the selection to a collection (a picker with type-ahead), and arrow-key navigation across shelves. |

---

## 5. Recommendation for Coverly

### 5.1 Feature set

**Must (part of tanda C)**
1. Manual collections: create, rename, delete with undo, and set a colour or icon. A game can be in any number of them. Add from the context menu, from multi-select ("Add to collection…" with type-ahead and "New collection…"), and by drag and drop onto a sidebar entry.
2. System collections: **Favorites** (a star toggle on tile and detail page) and **Hidden** (excluded from every view unless "Show hidden" is on). They cannot be deleted.
3. Smart collections = saved filter. Fields: system, genre, region, language, year, location/disk, players, has/missing art (portada, logo, hero), verification status, player status, tags, favorite. Logic: AND across fields, OR within a field, plus an "is not" option per field. Show a live count while editing. Offer "Save current filter as collection" from the filter bar, and "Convert to manual (snapshot)".
4. A **collections view**: a grid of all collections as tiles (a 2×2 mosaic of member covers, or a user-chosen cover). Show the count on each tile, and mark smart collections with an icon.
5. Group-by-collection in the existing list and grid views (a game appears under each collection it belongs to), plus an "Uncategorized" group.
6. Per-collection sort (title, system, year, recently added, last played, manual). Manual order only for manual collections.
7. Persist in the library SQLite DB and include it in library export and backup.

**Should (overview mode, same tanda or C.2)**
8. The **overview mode**, a shelves page for the library:
   - default shelves: "Seguir jugando / Recent" (when player status exists), "Añadidos recientemente / Recently added", "Favoritos", and "Sin jugar / Play next" (unplayed, random or rotated);
   - one shelf per pinned collection;
   - add, remove and reorder shelves, each with its own sort;
   - hero detail page with the logo over the background, already planned in TODO §3 (arte por juego).
9. Pin a collection to the sidebar (top-level entry), the GOG-bookmark style.
10. One level of **folders of collections** (grouping only, no membership semantics).
11. Export a collection to ES-DE `custom-*.cfg` and to RetroArch `.lpl` playlists, plus JSON export and import (by game id and hash, reporting missing games).

**Later**
12. Rule groups with nested any/all (Apple style), and limits ("the 25 most recently added").
13. Virtual or automatic collections per franchise/saga, developer and publisher (RomM style), hidden below N games. TODO §3 already lists "por saga ordenada" and "con logros".
14. Device subscriptions (block 4): a device tracks a set of collections, and syncing copies their members.
15. Controller "couch mode" with pinned collections as bumper tabs.

### 5.2 Data model hints
- `collection(id uuid, library_id, kind: manual|smart|system, system_key: favorites|hidden|null, name, name_norm unique per library, icon, color, cover_game_id?, folder_id?, sort_field, sort_dir, rule_json?, pinned bool, position, created_at, updated_at)`
- `collection_member(collection_id, game_id, position?, added_at)` with PK (collection_id, game_id). Used only for manual and system collections.
- `collection_folder(id, library_id, name, position)`. One level only.
- `shelf(id, library_id, source: builtin_key|collection_id, sort_field, sort_dir, position, visible)`.
- Membership is keyed by the **stable game id** (the library's game entity), never by path. The same game survives moves between locations and disks. Exports also carry hash or serial so another machine can match them.
- Smart collection = `rule_json` evaluated by the same filter engine as the library view. Compile it to SQL, and do not store membership; cache only counts, and invalidate them on scan or metadata edits.
- Games on offline disks stay members (shown greyed out, consistent with block 3).

### 5.3 A name for the overview mode (not "Steam")
The app already uses "Inicio" for its home screen, with "Mi biblioteca" and Dispositivos. The overview is a *mode of the library*, so it needs its own name.

| ES | EN | Why |
|---|---|---|
| **Vitrina** | **Showcase** | A glass case where you display your best pieces. It fits a collector's ROM library and the art-centric product. It does not clash with "Inicio" or with the sibling product "Coverly Shelf". **Recommended.** |
| Estantes | Shelves | The most literal (rows of games), and the industry word. But it collides with "Coverly Shelf" (the hShop extension) and is close to Steam's own term. |
| Panorama | Overview | Neutral and clear. Less charming, and it reads like a dashboard. |
| Sala | Lounge / Den | Warm and "couch" feeling. It fits a later controller mode better than a desktop view. |

Switching between views: `Vitrina | Cuadrícula | Lista | Columnas` (or the existing view names).

### 5.4 Open questions for the owner (with safe defaults)
1. **Folders of collections in v1?** Default: no. Ship flat collections plus pinning, and add folders in "Should" once people have more than about 15 collections.
2. **Smart rule depth in v1?** Default: AND across fields, OR within a field, plus "is not". Already better than Steam, without a rule-group UI.
3. **Can a smart collection be reordered by hand?** Default: no. Offer "Convert to manual" instead, as LaunchBox does.
4. **Hidden games: excluded from search and counts too?** Default: yes, everywhere, unless "Show hidden" is on (as GOG does).
5. **Is the overview the default landing view of Biblioteca?** Default: no. Keep the current grid as the default and remember the last view used.
6. **Built-in shelves before player status exists (tanda C)?** Default: "Añadidos recientemente", "Favoritos", "Sin portada" (a useful nudge for an art tool) and pinned collections. Add "Seguir jugando" when play time is imported (RetroArch `.lrtl` / `content_history.lpl`, already in TODO).
7. **Import favorites from RetroArch / ES-DE into Favorites?** Default: yes, as an explicit import with a preview, never automatically.
8. **Do device sync targets (block 4) subscribe to collections?** Default: yes, as a selection source. The device never owns collections.
9. **Overview name:** default "Vitrina / Showcase".

### 5.5 Interplay with existing plans
- **Tanda C** already lists manual and smart collections, favorites, tags and player status (TODO §3 "Colecciones manuales, inteligentes y favoritos; etiquetas", "Colecciones inteligentes: por género…, por saga…, por hardware…, «con logros»"). This note adds the overview mode, the collections grid, pinning, snapshots, system Hidden, and export to ES-DE and RetroArch.
- **Block 4** (device sync) consumes collections as selection sources ("lo que quiero en la Anbernic", TODO §4). Keep collection identity library-level and device-agnostic.
- **Art (§3.1)**: the overview's value depends on the hero, logo and capsule art already planned. Shelves should use wide or header art where it exists and fall back to the cover.
