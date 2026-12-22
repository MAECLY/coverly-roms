# Name and art sources: licence and terms check (block 3.1, tanda 2, 2026-12-22)

Checked for block 3.1 tanda 2 (spec [`2026-12-22-sources-2-design.md`](../superpowers/specs/2026-12-22-sources-2-design.md)) **before** any of its code was written. Pages were read with the user agent `CoverlyROMs/0.5`, no account and no key. This is a reading by the project, not legal advice.

Fixed rules for every source: downloaded on demand on the person's computer, 30 days of cache for dumps, nothing bundled in the repository or the installer, visible credit with a link, publisher images kept on that computer only.

## Verdict

| Source | Verdict | Default |
| --- | --- | --- |
| GameTDB | Built (Miguel's decision of 2026-11-01), with the robots note below | Off |
| Wikidata | Built, CC0 confirmed | Off |
| xdb | **Not built**: no licence, and the credits cannot link its repository | — |
| x360db | Built, text only | Off |
| titledb images | Built, under the existing optional Switch catalogue | Off |
| No-Intro | Terms clear; reached through libretro-database as today | As today |
| Redump | No direct download; reached through libretro-database as today | As today |
| TOSEC | No direct download; libretro-database only | As today |
| ScreenScraper | Built, with the person's account as today | Off, as today |
| Microsoft Store catalogue | **Not built**: its terms forbid it | — |
| Steam `library_hero` | **Not built**: needs Valve's consent | — |
| TheGamesDB | **Not built**: no published terms found | — |
| RetroAchievements images as art | **Not built**: conflicts with the tanda D decision | — |
| IGDB images | **Not built**: IGDB values are not stored (tanda B) | — |
| RAWG | **Left out**: last resort, and its link duty is per page | — |
| SerialStation, DBox | Still pending, not used | — |

No source here needs an answer before the others can ship.

## GameTDB

- FAQ (https://www.gametdb.com/Main/FAQ), on using the database and artwork in software: «Yes, please add a link to GameTDB», and it asks to be told about the project. The site describes itself as open to «anyone to use in any game-related project».
- Its download page says the best way to get the game list is «to download it from a program that supports it».
- `https://www.gametdb.com/robots.txt` disallows `/*tdb.zip` and `/*tdb.txt` and sets `Crawl-Delay: 30`. `https://art.gametdb.com/robots.txt` is `Disallow: *.*`. These rules address crawlers; the FAQ addresses programs. Both cannot be satisfied to the letter.
- What Coverly does: off until the person turns it on; one XML per platform at most every 30 days; one request at a time, 30 seconds apart, on both hosts; an image only when it was chosen, never a listing or a probe of what exists; credit and link.
- **The disallowed paths were not requested for this check.** Their formats come from public documentation, so the fixtures are hand-made and the first live run is still to be done.
- For Miguel: tell GameTDB about Coverly, as the FAQ asks, and ask about the robots rules in the same message.

## Wikidata

- https://www.wikidata.org/wiki/Wikidata:Licensing: structured data in the main, property and lexeme namespaces is CC0. https://www.wikidata.org/wiki/Wikidata:Data_access says the same.
- The Wikimedia user-agent policy wants a way to reach the operator (email, website or wiki user) and may block generic agents. Coverly sends `CoverlyROMs/<version> (https://github.com/MAECLY/coverly-roms)` to Wikidata only: the public project address, no personal data.
- Checked live with a few requests: `haswbstatement:P11072=…` and `haswbstatement:P5944=…|P5971=…` each found one game; `wbgetentities` returns the ids. Properties: P11072 Switch title ID, P5944/P5971/P5999 PlayStation Store ID (NA, EU, JP), P12332 concept ID, P12561 SteamGridDB, P5885 Microsoft Store, P1733 Steam, P5794 IGDB (a slug, not a number).
- `maxlag=5`, one request at a time.

## xdb (original Xbox)

- https://github.com/xemu-project/xdb: **no licence file**. The README describes it as a database for identification that may grow other uses; its artwork comes from MobyGames, which Coverly does not use.
- The credits screen must link every source, and its rules (`credits.rs`) refuse a link to this organisation because it publishes an emulator.
- **Not built.** For Miguel: may the credits link this database, or name it without a link?

## x360db (Xbox 360)

- https://github.com/xenia-manager/x360db: **no licence file**, but `docs/USAGE.md` explains how to use it in other projects. Its data comes from DBox, Redump and the Xbox marketplace.
- What Coverly does: one `info.json` per title ID, on demand: name, developer, publisher, genres. Its date is that of the digital shop, not of the release, and is not used. **No artwork**, because it was collected from Microsoft. Off by default.

## titledb images

- https://github.com/blawar/titledb is MIT. The images themselves are on Nintendo's CDN and belong to their owners: fetched one by one for a game the person has, kept locally only, under the Switch catalogue the person already has to turn on.

## Microsoft Store catalogue

- https://www.microsoft.com/en-us/legal/terms-of-use: «You may not modify, copy, distribute, transmit, display … any information … obtained from the Services»; «No logo, graphic, sound or image from any Microsoft website may be copied or retransmitted unless expressly permitted by Microsoft»; content may not be obtained by means not intentionally made available.
- **Not built**, not even off by default with a notice. The Store id from Wikidata (CC0) is still kept.

## Steam `library_hero`

- https://store.steampowered.com/subscriber_agreement/ §2.G: without Valve's consent one may not «copy, photocopy, reproduce, publish, distribute …» the content and services. The Web API terms do not cover the images on the CDN.
- **Not built.** The Steam app id from Wikidata finds the game in SteamGridDB instead, whose heroes are what its community made for that purpose.

## TheGamesDB

- `terms.php` answers 404 and the key page needs an account, so no terms could be read. LaunchBox was discarded for this same reason.
- **Not built.**

## RetroAchievements images

- Site terms: boxart and screenshots there are «for identification purposes only» ([full check](retroachievements.md)). Tanda D decided its images are never written to the library, a frontend folder or an export, which is exactly what an art source does.
- **Not built.**

## IGDB artworks and logos

- Coverly shows IGDB values and never stores them ([check](igdb-mobygames.md)). Filling a slot stores the image for good. The Twitch agreement could not be read, so the safe reading holds.
- **Not built.**

## RAWG

- https://rawg.io/tos_api: free for personal use with attribution and an active link on every page that shows its data; no redistribution. IGDB already covers the text. **Left out.**

## No-Intro, Redump, TOSEC

- No-Intro data usage licence (2026-09-11): the data «may be freely used, copied, reproduced, modified … by anyone for any lawful purpose», with no attribution required. This closes the pending check in `TODO.md`.
- Redump: redump.org did not answer; redump.info disallows `/datfile/`, `/downloads/` and `/api/` to robots. Coverly keeps reading the DATs that libretro-database publishes. **Disc keys are never downloaded, read or linked.**
- TOSEC: «All Rights Reserved» on its site. Only what libretro-database publishes is used.

## ScreenScraper

- https://www.screenscraper.fr/webapi2.php documents `serialnum`, `romtype` (`rom`, `iso`, `dossier`), `maxrequestskoperday`, `requestskotoday`, and `maxwidth`, `maxheight`, `outputformat` for images. `box-3D` and `support-2D` are not in the official table, so Coverly reads them only when an answer lists them.
- No developer key exists in this checkout: everything is tested with fixtures.
