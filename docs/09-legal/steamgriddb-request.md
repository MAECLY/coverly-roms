# Request to SteamGridDB about Coverly's use of the API

A draft for Miguel to send himself. Coverly has not contacted
SteamGridDB. Background: the terms of use (2019-07-31) allow «personal,
non-commercial use» and forbid «automated use» and scraping, while the
same site publishes API v2 for developers (art slots spec §4.2). Until
SteamGridDB answers, Coverly keeps SteamGridDB off by default and only
uses it with each user's own API key.

## Cómo enviarlo (nota en español)

Envíalo tú desde tu correo de MAECLY, por el canal de contacto que
SteamGridDB tenga publicado en https://www.steamgriddb.com en ese momento
(no se ha comprobado cuál es; si es su Discord, mejor un mensaje directo
a un administrador que un canal público).
Copia el texto de abajo tal cual, cambia solo la firma si quieres, y
guarda aquí (en este archivo, en la sección «Answers», con la fecha)
lo que contesten. Si conceden una clave propia para Coverly, no la
pongas en el repositorio: avisa y se decide cómo se mete en la build,
igual que las credenciales de desarrollador de ScreenScraper.

## Message

> **Subject:** Coverly ROMs: is our use of the SteamGridDB API OK, and could
> we have an app key?
>
> Hi SteamGridDB team,
>
> I'm Miguel, from MAECLY. We make **Coverly ROMs**, a free, open-source
> (AGPL) desktop app for macOS, Windows and Linux that helps people put
> box art on their own game collections for handheld consoles and
> frontends (ES-DE, Batocera, muOS, RetroArch and others):
> https://coverly-roms.maecly.com
>
> Coverly has an optional SteamGridDB source, and we'd like to make sure
> we use it the way you want. Here is exactly what it does:
>
> - **Off by default.** It only runs after the user turns it on and
>   pastes **their own API key** from their SteamGridDB preferences. We
>   don't ship a shared key, and the key is kept in the system's
>   credential store.
> - **API v2 only**, never the website: `/search/autocomplete/{term}`,
>   `/games/id/{id}` and `/games/steam/{appid}`, and `/grids`, `/heroes`,
>   `/logos` and `/icons` for one game at a time, with the user's
>   `nsfw`, `humor` and `epilepsy` choices (off unless they turn them on).
> - **Small and cached.** Results are cached locally (search answers for
>   7 days, grids and heroes for 2 days, logos and icons for 7 days, and
>   downloaded images until the user's cache limit). Requests go through
>   one polite client with a small number of connections, back off on
>   429 and pause instead of retrying in a loop. A gallery asks for one
>   image type only when the user opens it, up to 4 pages.
> - **For the user's own library only.** Images go to the user's own
>   folders and cache on their computer. We never redistribute them,
>   bundle them in the app or host them anywhere.
> - **Credit.** SteamGridDB is credited by name with a link in the app's
>   credits and next to the images it supplies, and we show each image's
>   author where the API gives one.
>
> Two questions:
>
> 1. Is this use fine with you under your terms? If you'd like us to
>    change anything (limits, caching, how we credit you or the artists),
>    we're happy to.
> 2. Could Coverly have its **own app key**, so people can use
>    SteamGridDB without creating one? We'd keep all the limits above. If
>    that isn't possible, we'll keep asking each user for their own key.
>
> And one small technical question: the `eshop` platform is in the API's
> platform list, but we couldn't find which id it takes (a Nintendo
> Switch title id, an nsuId, something else). If you can tell us, we'll
> look games up by it instead of by name.
>
> Thank you for SteamGridDB and for the API.
>
> Miguel
> MAECLY · https://coverly-roms.maecly.com

## Answers

None yet.
