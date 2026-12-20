# RetroAchievements and rcheevos: licence and terms check (block 3, tanda D, 2026-12-19)

Checked for block 3 tanda D (spec [`2026-12-20-library-d-design.md`](../superpowers/specs/2026-12-20-library-d-design.md) §4, decisions T1–T4) **before** any RetroAchievements code was written. Nothing was sent to RetroAchievements: no account, no key, no request to its API. Every page below was read from its official repository or documentation site.

## Verdict

**No blocker.** The hash library is MIT, the API documentation describes exactly the use Coverly plans (each user's own web API key, low volume, cached), and the site terms forbid nothing in it. Two limits from the terms shape the design: achievement **trigger logic** must never be stored or shown, and the API must be cached aggressively and never hit in bulk.

## rcheevos (the hash: `rc_hash_generate`)

- Official repository: https://github.com/RetroAchievements/rcheevos, read at commit `5af87f64e4ed649d6dca2bd7a51caf79b379a0da` (branch `develop`, 2026-12-18).
- Licence: **MIT** (GitHub's licence detection `MIT`, and the `LICENSE` file read in full): «Copyright (c) 2018 RetroAchievements.org». Permission to use, copy, modify, merge, publish, distribute, sublicense and sell, on the condition that «the above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software».
- Compatibility with Coverly (AGPL-3.0-only, CLA for the owner's other terms): MIT code may be ported into AGPL code and into code offered on other terms. Nothing more is asked.
- What Coverly does: a **port to Rust** of the hash rules in `src/hash/rc_hash.c`, `rc_hash_rom.c` and `rc_hash_disc.c` (no C linked, no new crate). The ported module carries the MIT notice in its header comment, the `LICENSES/MIT-rcheevos.txt` copy, a line in `THIRD-PARTY-NOTICES.md` and a `rcheevos` row in `credits/credits.json` (library group).
- The test vectors ported from `test/hash/test_rc_hash_rom.c` and `test/hash/hash_data.c` (synthetic generated images with their expected MD5) are MIT too, under the same notice.

## RetroAchievements web API

- Documentation: https://api-docs.retroachievements.org/ (repository https://github.com/RetroAchievements/api-docs, MIT, read at `bde28a2a2c4fa911ca03863fdc19d52bf30a7f53`).
- Keys: each person copies their own **web API key** from their RetroAchievements control panel («Keys») and passes it as the `y` query parameter. The docs say to keep it secret «like a password».
- Usage guidelines (`docs/index.md`, «API Access»), quoted: «Rate limiting is enabled.» «Just because you _can_ hit the API for N requests a second does not mean that you should.» «… it is expected of you to be reasonable about your usage and consider how often you really need to hit the site, as well as if it's possible to cache/preload data. Some content data, such as game data, tends to be very static.»
- `API_GetGameList` (all games and hashes of one system): «Consider aggressively caching this endpoint's response. The response size for some system IDs can be huge. The data doesn't change very often. Frequent calls to this endpoint may prompt us to look into your bandwidth usage.»
- Users: «As of 2025, users can change their usernames. Initially querying by username is a good way to fetch a ULID.» Every user endpoint accepts the username or the ULID in `u`.
- Nothing in the docs restricts third-party desktop apps or asks for an app registration; partners with higher needs are told to ask on Discord.

## RetroAchievements site terms

- https://retroachievements.org/terms answers automated clients with a Cloudflare challenge (HTTP 403); it was **not** bypassed. The same page's source was read from the official site repository: https://github.com/RetroAchievements/RAWeb, `resources/js/pages/terms.tsx`, commit `3ca25ef8af5540393c65995edc44b0730bf9351a` (branch `master`, GPL-3.0).
- Achievement data, quoted: «Achievement titles, descriptions, and related metadata may be referenced or reused by third parties (eg: for tracking sites or community tools).» «Achievement trigger logic (the code and conditions that define how achievements are evaluated) is proprietary to the RetroAchievements community and may not be reused, redistributed, or reproduced without explicit permission. The GPL-3 license covering the RetroAchievements web application source code does not extend to achievement data.»
- Copyright, quoted: «The company names, product names, service names, logotypes, boxart, and screenshots on this web site are for identification purposes only.»
- Privacy: «We maintain API usage logs for a period deemed appropriate to ensure optimal service.»

## Decisions for Coverly ROMs

1. RetroAchievements is **optional and off without a key**. The username and web API key are typed in Integraciones; «Probar clave» looks the username up once and keeps the account's **ULID** and the key in the **system keychain** (never the username, never on disk, never in logs or URLs Coverly prints).
2. Coverly reads only: game lists with hashes (one system at a time, only systems the library has, kept 30 days), the person's progress for the games of their library (batched), and one game's details when its sheet asks. No writes, no unlocks, no rich presence, no leaderboards.
3. **Trigger logic is never stored, shown or exported**: the `MemAddr` field of the game answers is dropped when parsed, and no other trigger data is requested.
4. Titles, descriptions, points and badge names are shown («may be referenced or reused by third parties»). Badge and game icons are fetched on demand into the disposable cache, shown for identification, and never written into the library, a frontend folder or an export.
5. `API_GetGameHashes` returns a `PatchUrl` for some versions: Coverly **never** keeps or shows it. For «versión no compatible» it names the compatible versions only.
6. Credits: rows `retroachievements` (metadata source, with the site link) and `rcheevos` (library, MIT) in `credits/credits.json`.

## Open points (recorded for Miguel, safe defaults applied)

- Whether RetroAchievements would like a named User-Agent or an app registration for a desktop client: the docs ask neither; Coverly sends its normal `CoverlyROMs/<version>` agent.
- Showing badge icons inside the app counts as «identification purposes»; if Miguel prefers no remote images, the sheet can show the counts without icons (setting off by default would also be safe).

## Sources

- rcheevos: https://github.com/RetroAchievements/rcheevos (LICENSE, `src/hash/`, `test/hash/`, `include/rc_consoles.h`)
- API docs: https://api-docs.retroachievements.org/ and https://github.com/RetroAchievements/api-docs (`docs/index.md`, `docs/v1/get-game-list.md`, `get-game-hashes.md`, `get-game-info-and-user-progress.md`, `get-user-progress.md`, `get-user-profile.md`)
- Terms page source: https://github.com/RetroAchievements/RAWeb/blob/master/resources/js/pages/terms.tsx
