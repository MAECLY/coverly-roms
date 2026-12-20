# RetroAchievements fixtures

Hand-written from the sample answers in RetroAchievements' own API
documentation (`api-docs.retroachievements.org`, read 2026-12-19; tanda D
spec §4). No live request was made to write them and none is made by the
tests: there is no RetroAchievements key in this repository.

| File                | `_source`                                                                                                                                                                  |
| ------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `profile.json`      | `API_GetUserProfile.php` sample answer, as published.                                                                                                                      |
| `gamelist-7.json`   | `API_GetGameList.php?i=<console>&h=1` sample shape; titles, ids and hashes adapted to console 7 (NES) for the tests; one entry with 0 achievements and one with no hashes. |
| `gamehashes-1.json` | `API_GetGameHashes.php?i=1` sample answer, as published (it carries a `PatchUrl`, which Coverly drops).                                                                    |
| `progress.json`     | `API_GetUserProgress.php?u=…&i=1,2,3` sample shape; counts changed for game 2 (partial) and 3 (none).                                                                      |
| `game-info.json`    | `API_GetGameInfoAndUserProgress.php?g=1&u=…` sample answer (it carries `MemAddr`, trigger logic Coverly never keeps); a second, unearned achievement added.                |
| `error.json`        | An error object answered with HTTP 200, as hostile input.                                                                                                                  |
