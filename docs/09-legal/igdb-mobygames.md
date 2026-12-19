# IGDB and MobyGames: terms check for the game sheet (tanda B, 2026-12-19)

Checked for block 3 tanda B (spec [`2026-12-19-library-b-design.md`](../superpowers/specs/2026-12-19-library-b-design.md) §4.2, decisions B10 and B11). Nothing here was sent to either service.

## IGDB

What the API documentation says (https://api-docs.igdb.com/, read 2026-12-19):

- An account on Twitch with two-factor authentication, and an application registered in the Twitch Developer Console as «Confidential», which gives a Client ID and a Client Secret.
- Access tokens come from OAuth2 `client_credentials` (`https://id.twitch.tv/oauth2/token`) and expire (`expires_in`).
- 4 requests per second, up to 8 open at once; 429 past it. Requests straight from a browser are not allowed.
- «The IGDB.com API is free for non-commercial usage under the terms of the Twitch Developer Service Agreement.» Commercial use needs a partnership (partner@igdb.com).

The Twitch Developer Services Agreement (https://legal.twitch.com/legal/developer-agreement) only renders with JavaScript and could not be read here. Community threads on discuss.dev.twitch.com quote it as forbidding stored copies of Twitch content, with an exception for caching for 24 hours. **Not verified.**

Decision for Coverly ROMs (free, open source, non-commercial):

- IGDB is an **optional** source, **off by default**, used only with the person's own Client ID and Secret, kept in the system keychain. The access token is kept in memory only.
- IGDB values are **shown, never stored** in the library: they live in the disposable cache for at most 24 hours: expired answers are deleted (when the cache opens and before every IGDB request), and every IGDB answer is deleted when IGDB is turned off or one of its keys is removed. Only the IGDB game id is stored, so the person can see and correct which IGDB game it is.
- Requests stay under 4 per second and 4 open at once.
- The sheet labels every IGDB value «De IGDB, en vivo: no se guarda», and the credits name IGDB with a link.

To confirm before storing anything else from IGDB: the current text of the Twitch Developer Services Agreement on storage, and whether IGDB considers a desktop app where each user brings their own key as «non-commercial usage».

## MobyGames

- https://www.mobygames.com/info/api/ answers **403** to automated clients; it was not bypassed.
- From search results and MobyGames' MobyPro page: a free API key is available from a MobyGames account's profile for **not-for-profit use**; commercial use is by e-mail; the free tier has an hourly rate limit whose number is not published there (MobyPro doubles it). **Not verified against the terms.**
- `TODO.md` §3.1 already lists MobyGames among the discarded sources («por ser de pago»).

Decision: **not integrated in tanda B.** Before any integration, someone has to read the API terms in a browser and confirm: (1) that a free, open-source desktop app may let each user use their own non-profit key; (2) what may be cached or stored and for how long; (3) the attribution required; (4) the rate limit.

## Sources

- IGDB API docs: https://api-docs.igdb.com/
- Twitch Developer Services Agreement: https://legal.twitch.com/legal/developer-agreement
- Twitch forum, data storage: https://discuss.dev.twitch.com/t/storage-of-data-from-twitch-api/63884
- MobyGames API docs: https://www.mobygames.com/info/api/
- MobyPro: https://www.mobygames.com/mobypro/
