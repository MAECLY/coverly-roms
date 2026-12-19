# IGDB fixtures are synthetic

No IGDB (Twitch) credentials exist for this project, so these answers were
**written by hand** (2026-12-19) after the IGDB API v4 reference
(api-docs.igdb.com): the Twitch `client_credentials` token answer
(`access_token`, `expires_in`, `token_type`), `POST /v4/games` with
expanded fields (`involved_companies.company.name`, `genres.name`,
`franchises.name`, `age_ratings.organization.name`,
`age_ratings.rating_category.rating`, `external_games.external_game_source`,
`external_games.uid`) and `POST /v4/external_games`. Ids and values are
illustrative. The reader (`metadata::igdb`) is lenient: check it against a
real answer before relying on every field (tanda B, Q-B10).
