# `jeu_infos_sheet.json` is synthetic

No ScreenScraper account is available to record a real `jeuInfos.php`
answer with text fields, so this file was **written by hand** (2026-12-19)
after the API v2 field list and the reader in ES-DE's ScreenScraper
scraper: `synopsis[{langue,text}]`, `editeur{text}`, `developpeur{text}`,
`joueurs{text}`, `note{text}` (0–20), `dates[{region,text}]`,
`genres[{noms[{langue,text}]}]`, `familles[{noms[…]}]`,
`classifications[{type,text}]`, `rom{romcrc,romregions,romlangues}`.

The parser (`sources::screenscraper::parse_sheet`) is lenient on purpose:
every field is optional, a string or a number is accepted where either
may appear, and an array or a single object is accepted for lists. Check
it against a real answer before relying on every field (tanda B Q-B3,
risk RB2).
