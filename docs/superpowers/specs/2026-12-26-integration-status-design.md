# Integration status, honest fills, and one scene per process

Design spec for Coverly ROMs. Base: `feat/integration-status` at `3a8bbcc2` (main). Published version: `v0.6.3`.
Date: 2026-12-26. Approved the same day, with the change noted in section 3.2.

Marks used below: **[measured]** = tried against a local fake server or read from the public service while designing; **[prop]** = a proposal that nobody has built or tried yet. File and line references are to the base commit.

**This work changes no database schema:** status, counts and `search` live in memory.

---

## 1. What happened, and the fix

### 1.1 Cause

libretro was down and SteamGridDB had no key, so no online source could answer. Coverly knew both facts and showed neither. It then offered «Ejecutar (0)» and, when run, ended as «Terminado».

| # | Break in the chain | Where |
|---|---|---|
| A | The gather records the outage in `out.troubles` and the plan keeps it, but `PlanSummaryView` has no `troubles` field. The screen never receives it. | `crates/coverly-core/src/gather/mod.rs:290-300`, `src-tauri/src/jobs/view.rs:103-131` |
| B | The wizard does read `job.plan.troubles` (`SourcesDown`, `noticesFromTroubles`), so tests pass: the mock and the tests supply a field that Rust never sends. | `src/components/fill/FillWizard.tsx:622-641`, `src/ipc/mock/mockJobs.ts:909` |
| C | A missing SteamGridDB key is only a line of text in `plan.warnings`. The source is removed before anybody asks it, so `MissingKey` is never raised. No fill screen shows `warnings`. | `crates/coverly-core/src/fill/mod.rs:271-298`, `:230` |
| D | The run button is disabled only by `pending`. | `FillWizard.tsx:782-791` |
| E | `JobManager::run` accepts any planned job, including one that writes nothing. | `src-tauri/src/jobs/mod.rs:1224-1243` |
| F | Every item without art becomes `SkippedNoMatch`, and `recount` counts it as skipped. «Sin arte 2212» in the dry run turns into «Omitidas 2212, Sin arte 0» in the result. | `crates/coverly-core/src/jobs/mod.rs:350-358`, `:613-630` |

The report was a fill of 158 games that ended with 2212 images skipped: 158 × the 14 image types of `Media::ALL` (`crates/coverly-core/src/profiles/mod.rs:174`).

The whole chain was reproduced against a fake server that answers 200 with an empty root: planned, 0 automatic, run accepted, «done», everything skipped [measured]. The fill code is the same in v0.6.3 and main; `git diff v0.6.3` over fill, gather, plan and sources is empty, and only `view.rs` and `JobsPanel.tsx` changed, not in this respect.

A full outage is not cached. Searching again after the server returns works [measured]. **A half-recovered server is**: if the root already lists a system but its `Named_*` folder still gives 404 and there is no kept list, `ask_files` stores `NS_MISSING` and returns an empty list, and `source_candidates` stores that empty answer too. Both live two days, and `FillRequest` (`src-tauri/src/jobs/view.rs:21-30`) has no refresh, so a repeat would say «no source has it». Nobody has seen the real server in that state; the code allows it.

### 1.2 The fix (PR 1)

1. `PlanSummaryView` gains `troubles: Vec<SourceTrouble>` (omitted when empty), filled in `of` and joined without repeats in `merge`.
2. `Sources::enabled` returns structured troubles beside its text warnings: `{steamgriddb, missing-key}`, and a new kind `not-in-build` for ScreenScraper. The CLI keeps printing the text.
3. `PlanSummaryView` gains `search`, computed in Rust from **what happened, not from who had a trouble**. A trouble marks a whole source, while the same source may have answered for other systems (`gather/mod.rs:276-300`), so it cannot decide this.
   - A *unit* is (online source, system, image type) with at least one image to fill, where the source is enabled and offers that type for that system. This needs `ArtSource::offers(media, system) -> bool`, so `offers()` moves into PR 1. A source without its key keeps its units.
   - A unit counts as **searched** if the source gave at least one usable answer for it, empty or not, asked now or read from the gather cache or a kept list. `plan.answered` alone is not enough: it leaves out cached answers on purpose.
   - `nothing`: there was nothing to fill, so nothing is computed. `no-source`: no online source is on. `no-offer`: some are on, but none offers these types for these systems. `none`: there are units and none was searched. `partial`: some were. `full`: all were.
   - Art inside the games (`embedded`) and other local sources never count.
4. `JobManager::run` refuses when the summed `apply_weight` (`jobs/mod.rs:453`) is 0 over all parts, with its own error code `nothing-to-write`. The check goes after the state check in `run()`. `resume()` stays as it is, so a paused job with nothing left can still close.
5. The wizard replaces the run button when there is nothing to write (section 1.3).
6. The contract sample of `JobView` carries a non-empty `troubles` and a `search`, checked from Rust and from TypeScript. This is what stops the mock and the app from drifting again.
7. **Repeating really asks again.** `FillRequest` gains `refresh_sources: Vec<String>`; «Buscar otra vez» and «Buscar las {n} pendientes» send the sources that had a problem. `FillSettings.refresh` exists but is all or nothing (`crates/coverly-core/src/fill/mod.rs:467-529`). Also: a `Named_*` folder that gives 404 counts as missing only if another folder of the same system gives names now. Otherwise the server is half recovered: it counts as not responding, and nothing is kept.

### 1.3 The last step of the wizard, case by case

`n` = automatic + decided − skipped. The run button exists only when `n > 0`. First match wins.

| Case | Title (es / en) | Text (es / en) | Buttons, last one primary |
|---|---|---|---|
| total 0 (`nothing`) | No hay nada que rellenar aquí / There is nothing to fill here | Todos los juegos elegidos tienen ya el arte que has pedido. / Every chosen game already has the art you asked for. No source list, no word about keys. | **Cerrar** |
| `n = 0`, review > 0 | (table as today, with the notice if there were troubles) | Todavía no se ha escrito nada. / Nothing has been written yet. | Descartar el plan, Cerrar, **Revisar ({n})** |
| `n = 0`, `search: none` | No se ha podido buscar arte / Art could not be searched | Ninguna de tus fuentes en línea puede responder ahora. No se ha escrito nada. / None of your online sources can answer right now. Nothing was written. | Cerrar, Buscar otra vez, **Configurar SteamGridDB** (if a key or account is missing; otherwise **Buscar otra vez** is primary) |
| `n = 0`, `search: no-source` | No hay ninguna fuente en línea activada / No online source is on | Coverly solo ha mirado dentro de tus juegos. No se ha escrito nada. / Coverly only looked inside your games. Nothing was written. | Cerrar, **Elegir fuentes** / Choose sources |
| `n = 0`, `search: no-offer` | Tus fuentes no ofrecen este arte / Your sources do not offer this art | Ninguna fuente activa tiene estos tipos de imagen para estos sistemas. No se ha escrito nada. / No active source has these image types for these systems. Nothing was written. | Cerrar, **Elegir fuentes** |
| `n = 0`, `search: partial` | No se ha encontrado arte, y falta alguna fuente / No art found, and a source is missing | Las fuentes que respondieron no tienen estas imágenes. No se ha escrito nada. / The sources that answered do not have these images. Nothing was written. | same as `none` |
| `n = 0`, `search: full` | Ninguna fuente tiene el arte que falta / No source has the missing art | Se ha buscado en {sources}. No se ha escrito nada. / Searched in {sources}. Nothing was written. | **Cerrar** |
| `n > 0`, with troubles, even with `search: none` (art from inside the games) | (table as today, notice above) | see section 4 | as today, **Ejecutar ({n})** |

For `none` and `partial` a list shows each source with its state, **the time it was checked**, one line of cause, and no buttons of its own; the actions stay in the footer. No drawing goes above the title: in this case it adds no fact.

- libretro, down. es: «No responde · comprobado a las {time}. Ahora mismo su servidor no entrega ninguna imagen. El fallo es suyo: tu equipo y tus juegos están bien.» en: "Not responding · checked at {time}. Right now its server delivers no images. The fault is theirs: your computer and your games are fine." The same sentence serves an empty root and a 5xx; the technical difference goes to the log.
- SteamGridDB, no key. es: «Sin clave. Con una clave gratuita, Coverly busca ahí portadas, fondos, logos e iconos. Se guarda en el llavero de tu equipo.» en: "No key. With a free key, Coverly looks there for covers, backgrounds, logos and icons. It is kept in your computer's keychain."
- The number of images not searched, and of types nobody offers, is folded under «Ver detalle por imágenes» / "See details by image".

**A repeat that fails again must look different.** «Buscar otra vez» shows the search step («Preguntando a libretro…» / "Asking libretro…"), then the text becomes «Se ha vuelto a preguntar a las {time} y libretro sigue sin responder. No se ha escrito nada.» / "Asked again at {time}, and libretro is still not responding. Nothing was written.", and the title takes the focus again.

**Before the search.** The step with «Vista previa (simulación)» lists each active online source with what is known: «libretro: Sin comprobar. Se le pregunta al empezar la vista previa.» and «SteamGridDB: Sin clave. No se buscará ahí. Configurar SteamGridDB». After a restart the bar cannot know that libretro is down, so this step is where the user is warned. Pressing the button reads libretro's root first, unless every list this fill needs is kept and fresh, and shows the result at once. It is a request with a reason, so it respects rule 4 of section 2.1. A bad root alone is not an outage: if a root is kept, one folder that is needed is asked before the server counts as down. If no other online source can work, the search ends there. This belongs to PR 1.

«Configurar» already keeps the wizard: its choices are stored as a draft when the user goes to Settings (`FillWizard.tsx:235-241`). What is missing: on return, if the credentials changed, the old plan is stale. Show «Has cambiado las fuentes. Busca otra vez para usarlas.» / "You changed the sources. Search again to use them.", with **Buscar otra vez** as the primary button.

`shouldAutoRun` already refuses an empty plan (`src/lib/fill.ts:120-134`); no change.

### 1.4 The result (PR 1 minimum, PR 2 complete)

PR 1: a job with `search: none` **and nothing filled or replaced** reads «No se pudo buscar» / "Could not search" in Trabajos, never «Simulación lista» or «Terminado», with the same source list and buttons as the wizard. If images were written (art inside the games works with libretro down), it reads «Terminado en parte: {n} imágenes rellenadas».

PR 2 first says what the user counts, games: «{a} de {b} juegos sin portada ya la tienen; quedan {c}.» / "{a} of {b} games without a cover now have one; {c} are left." It is shown only when covers were among the chosen types.

Then it splits «Omitidas». The numbers always add up to what was asked for.

| Count | es | en | Second half of the line (es / en) |
|---|---|---|---|
| filled | Rellenadas | Filled | desde {sources} / from {sources} |
| replaced | Sustituidas | Replaced | con copia de seguridad / with a backup |
| not searched | Sin buscar | Not searched | nobody who offers it could answer: {source} no respondía, or solo las tiene {source}, y falta su clave / {source} was not responding, or only {source} has them, and its key is missing |
| not searched in one source | Sin buscar en {source} | Not searched in {source} | somebody else answered without art, and this one was down, limited or offline: su servidor no respondía / its server was not responding |
| to review | Por revisar | To review | eliges tú la imagen / you choose the image |
| failed | Fallidas | Failed | the first reason, as today |
| no art | Sin arte | No art | se buscaron y ninguna fuente las tiene / searched, and no source has them |
| type not available | Tipo no disponible | Type not available | ninguna fuente activa ofrece ese tipo de imagen / no active source offers that kind of image |
| skipped | Omitidas | Skipped | las saltaste tú / you skipped them |

A line at 0 is left out, except «Rellenadas».

Rule for an item with no candidate, in this order:

1. No enabled source offers this type → **type not available**.
2. None of the enabled sources that offer it answered → **not searched**.
3. Somebody answered, and another enabled source that offers it was down, limited or offline → **not searched in {source}**.
4. Somebody answered and the only gap is a missing or rejected key → **no art**, plus one line below the counts: «SteamGridDB podría tener más. Configurar» / "SteamGridDB might have more. Set up".
5. Everybody answered → **no art**.

When rules 2 and 3 have the same single source to blame, the screen adds them in one line, «Sin buscar en libretro».

The reported case: 1264 not searched (8 types that libretro or SteamGridDB offer × 158) and 948 not available (6 types × 158). With libretro working and no key, 632 (4 types that only SteamGridDB has × 158) are still «Sin buscar», because nobody who offers them could be asked. Covers and logos that libretro lacks are «Sin arte», not «Sin buscar».

Titles of the finished job:

- «Terminado: {n} imágenes rellenadas» / "Finished: {n} images filled"
- «Terminado en parte: {n} imágenes rellenadas» / "Partly finished: {n} images filled", when something was not searched because a source was down, limited or offline. A missing key alone does not make it partial.
- «No se pudo buscar» / "Could not search"

**Buttons.** The primary one is what works now: **Revisar ({n})** if there is something to review, otherwise **Cerrar**. «Buscar las {n} pendientes» / "Search the {n} pending" is secondary while its source was last seen down. It becomes primary when that source has answered since, or a key was saved.

It exists only when a repeat can change something: the source was down, limited or offline, or a key was saved after the run. It is not offered for a gap that only a key can close; there the button is «Configurar».

It checks the source first. If it is still down, no job starts and the panel says «Comprobado a las {time}: {source} sigue sin responder. No se ha empezado ningún trabajo.» / "Checked at {time}: {source} is still not responding. No job was started." If it answers, the same fill runs for those items only, with `refresh_sources`, and shows the dry run again before writing.

The dry-run table gains the column «Sin buscar» only when it is above 0.

---

## 2. The status model

### 2.1 Rules

1. **Availability and key are two facts.** «libretro no responde» and «la clave no vale» have different owners and different answers.
2. **Never claim more than was seen.** On is not the same as working. A service nobody has asked reads «Sin comprobar».
3. **Always say when.**
4. **No request without a reason.** Nothing is sent at launch, on a timer, or when the menu opens. This keeps decision D9 of `docs/superpowers/specs/2026-10-26-integrations.md`.
5. **Rust decides, screens show.** One function, one store, every screen the same answer.

### 2.2 States

New pure function `service_status()` in `crates/coverly-core/src/integrations.rs`, beside `state()`; cards keep working as they are. First match wins.

| Order | State | es | en | Tone and icon |
|---|---|---|---|---|
| 1 | `app-rejected` (ScreenScraper) | No acepta esta versión de Coverly | Does not accept this version of Coverly | warning, triangle |
| 1 | `not-in-build` | No disponible en esta versión | Not available in this version | neutral, slashed circle |
| 2 | `off` | Desactivado | Off | neutral, slashed circle |
| 3 | `keychain` | No se pudo leer el llavero | The keychain could not be read | warning, triangle |
| 4 | `not-set-up` | Sin clave / Sin cuenta | No key / No account | neutral, key |
| 5 | `limited-daily` | Cuota agotada por hoy | Quota used up for today | warning, clock |
| 5 | `limited` | Pide esperar | Asks to wait | warning, clock |
| 6 | `refused` | Clave rechazada / Cuenta rechazada | Key rejected / Account rejected | warning, triangle |
| 7 | `copy` (libretro only) | Con su copia de GitHub | Using its GitHub copy | neutral, info |
| 8 | `down` | No responde / No responden | Not responding | warning, triangle |
| 9 | `offline` | Sin conexión | Offline | warning, crossed wifi |
| 10 | `partial` | Responde, pero faltan {n} sistemas | Responding, but {n} systems are missing | warning, triangle |
| 11 | `ok` | Respondió {hace 4 min} | Answered {4 min ago} | success, tick |
| 12 | `unchecked` | Sin comprobar | Not checked | neutral, dashed circle |

While a check runs: «Comprobando…» / "Checking…", with the existing slot spinner.

- **The dashed circle means only «Sin comprobar».** A missing key has its own icon.
- **`copy` wins over `down`** when the server is down and the GitHub copy works: two facts are kept (`server`, `copy_ok`) and shown as one.
- **`app-rejected`:** ScreenScraper's 403 means bad developer credentials and 426 a blacklisted or obsolete program (`docs/02-research/screenscraper-api.md:55`), yet both map to `Auth` today (`sources/screenscraper.rs:852`). The user can fix neither. Text: «ScreenScraper no acepta esta versión de Coverly. Tu cuenta no tiene la culpa.» / "ScreenScraper does not accept this version of Coverly. Your account is not to blame.", action «Buscar actualización». 401 and 423 mean closed or saturated and today pause everything as a rate limit; they become `down` with «Cerrado por ahora por saturación» / "Closed for now, too busy". `refused` stays only for an answer proven to be about the user's account. How the API reports a wrong user password needs one real check.
- **A missing key is not a fault.** SteamGridDB is on by default, so a new user would otherwise see a permanent alarm. It uses the neutral tone.
- **Offline is one fact, not N.** If the last observation of every online service is `offline`, show one line about the connection. If one host failed and another answered later, that one is `down`. So is one that failed within a minute after another answered, if nobody else was lost since. When others were lost with it, closer in time than the first answer after, it was the connection: the service goes back to its last answer until somebody asks it. «Comprobar» on that line asks a second service before saying that there is still no connection.
- **The Switch catalogue and the updater** keep their own words («Listo, datos del {date}», «Al día, visto al abrir»), because their existing states are already good.
- **Do not use `publicCardState`** here: it shows «Activado» with a tick for a service nobody has contacted (`src/lib/integrations.ts`, `publicCardState`).

### 2.3 Where the facts come from

One observation type replaces the pair troubles + answered:

```
{ service, server: answered | partial{missing} | refused | app-rejected | limited{daily, until?} | down | offline, copy_ok, at, origin }
```

**One summary per run and service, not one per call.** In one fill libretro can answer for one system and fail for another; the last call must not decide. A root check that answers does not clear a `partial` seen in the last 15 minutes; a later run that uses those systems does.

It goes through one `AppState::observe()`. Callers: the fill (also when it pauses or is cancelled), single-game search, the SteamGridDB picker, sheet refresh, identification, organise lookups, the catalogue and list downloads, the RetroAchievements pass, the update check, and «Comprobar».

Corrections needed first:

- **libretro has no registry entry**, so `note_troubles` drops it, and `NotResponding` is ignored for everyone (`src-tauri/src/integrations.rs:368-377`). Add `libretro` to `integrations/integrations.json` (group `art`, no fields, test `libretro`). This is more than data: `problems()` rejects it today with «a test needs fields» (`crates/coverly-core/src/integrations.rs:230`), `TestKind` has no such value, `check_source` answers «this source has no key to test» (`src-tauri/src/sources.rs:122`), and a test pins the exact list of cards (`src-tauri/src/integrations.rs:500-514`). PR 4 allows a reachability check without fields, adds `TestKind::Libretro`, adds a `check_source` arm that reads the live root with `is_root` and never answers from a kept list, and updates the pinned lists, the CLI and the guide.
- **Its DAT host is a different service** on GitHub, `libretro-database`. It has no switch and no check, so it is a row in the dropdown and not a card in Settings.
- **Names.** Where both can appear they are «Imágenes de libretro» / "libretro images" and «Catálogos de libretro» / "libretro catalogues". Inside the fill, where only art sources are listed, «libretro» is enough.
- **`RateLimited` has no wait time:** `Retry-After` is used inside `PoliteHttp` and dropped (`net/mod.rs:89`, `:778`). Add `retry_after` to it.
- **libretro can «answer» from a list kept on disk** without contacting the server [measured]. It must report what it really saw in this run.
- **A 5xx from another source has no trouble kind** (`SourceError::trouble()` returns `None`, `sources/mod.rs:330-338`). Exhausted retries on two different addresses in a row mean `down` (section 4.1); a 404 never does, except under libretro's own root rule.
- **A job started with an old key** must not mark a new key as refused. Keep the key generation in the job and drop stale verdicts.
- **A denied keychain read** is fixed where keys are read. `read_keys` keeps only a successful read (`src-tauri/src/state.rs:704-719`), and `fill_config()` calls it on many paths. Keep the error in `KeyCache` with its generation, and clear it only on «Configurar», «Reintentar» or a saved key. On the start screen the status loads without touching the keychain. The status item must never cause a system prompt.

### 2.4 Age

Kept in memory only. After a restart «Sin comprobar» is the truth.

**Age changes the wording and the tone, never removes a warning.** Only an answer does.

| State | Shown as current for | Then, until something answers |
|---|---|---|
| `ok` | 30 min | Respondió a las {time} / Answered at {time}; the tick turns neutral |
| `down`, `partial` | 15 min | No respondía a las {time} / Was not responding at {time}; neutral tone, **still in the trigger** |
| `offline` | 5 min | Sin conexión a las {time} / Offline at {time}; neutral, still in the trigger |
| `limited` | `Retry-After`, else 10 min | Pedía esperar a las {time} / Asked to wait at {time}; neutral, «Comprobar» available |
| `limited-daily` | 24 h (existing rule) | Cuota agotada el {date} / Quota used up on {date}; neutral |
| `refused`, `app-rejected` | until the key or the app version changes, or an answer succeeds | |

These times are proposals, not measurements. «Desde las {time}» / "Since {time}" is the first time Coverly saw the current state, not when the service failed.

### 2.5 The check

| Service | Check | Never |
|---|---|---|
| libretro | One GET of the root, read with the existing `is_root` rule (`libretro.rs:166`): it must list known folders | A ping, a HEAD or the status code. Today the root answers 200 with an empty list |
| SteamGridDB, IGDB, RetroAchievements | The existing «Probar conexión» | |
| ScreenScraper | The same, one by one only. Left out of «Comprobar ahora» until somebody measures whether it uses quota | |
| Switch catalogue, updates | None here. They show their own state and date, and keep their buttons in Settings | As a check: the catalogue's update sends nothing before 7 days and then downloads about 90 MB (`catalog/mod.rs:58`, `:226-269`) |
| GameTDB, Wikidata, x360db, libretro catalogues | None. Status only from real use | An invented probe |

- 60 s of rest per service.
- «Comprobar ahora» covers only services that are on, set up and have a check, one after another. One that is `limited` is skipped until its wait ends, `limited-daily` for the day, and its row says so.
- Outcome is said by a toast that always names the service: «Las imágenes de libretro siguen sin responder.» / "libretro images are still not responding.", «Las imágenes de libretro ya responden.» / "libretro images are responding again.", «Sigue sin haber conexión.» / "Still no connection."

---

## 3. The status bar item

### 3.1 Place

`ServiceStatusButton` in three places, all fed by the same store:

1. `StatusBar`, right side, before «Comprobar la biblioteca…» (`src/components/library/StatusBar.tsx:132`).
2. `AppFooter`, on the start screen.
3. The header of Organizar, beside the Settings link.

The bar sits behind the fill wizard's modal, so the item alone would not have helped at the moment of deciding. The wizard and Trabajos show their own inline status from the same store.

Name: **Integraciones**, the word Settings already uses. «Servicios» would be a second name for the same thing.

### 3.2 Trigger

The visible trigger is always the state icon, the word «Integraciones» / "Integrations" and, when something needs attention, how many blocks need it. No sentence, no chevron, the same width in every state; at the narrowest bar the word goes and the icon and number stay. A full sentence in the bar was tried and was far too long. The sentences of the table below are its tooltip (hover and keyboard focus, hidden while open) and its accessible name.

A small text button. It counts only services that are on. First match wins.

| Condition | es | en | Tone |
|---|---|---|---|
| Checking | Integraciones: comprobando… | Integrations: checking… | neutral |
| All offline | Integraciones: sin conexión | Integrations: offline | warning |
| No online art source can answer | Integraciones: no se pueden buscar portadas | Integrations: covers cannot be searched | warning |
| One with a problem | Integraciones: {name} no responde (plural: no responden), {name} rechazó la clave, {name} pide esperar, cuota de {name} agotada | Integrations: {name} not responding, {name} rejected the key, {name} asks to wait, {name} quota used up | warning |
| Several with a problem | Integraciones: {n} con problemas | Integrations: {n} with problems | warning |
| One seen failing some time ago | Integraciones: {name} no respondía a las {time} | Integrations: {name} not responding at {time} | neutral, triangle |
| Using a copy | Integraciones: {name}, con su copia de GitHub | Integrations: {name}, using its GitHub copy | neutral |
| One without key or account | Integraciones: {name} sin clave | Integrations: {name} has no key | neutral |
| Somebody answered, and the last thing seen of every service that was asked is good | Integraciones: sin avisos | Integrations: nothing to report | neutral, tick |
| None asked yet | Integraciones: sin comprobar | Integrations: not checked | neutral |

Each service has a short name for the trigger and a plural flag, so the verb agrees: «imágenes de libretro no responden», «Actualizaciones» instead of «Actualizaciones de Coverly».

The bar never needs to measure itself for this item.

### 3.3 The dropdown

The existing `Popover` (`src/components/ui/popover.tsx`), `side="top"`, `align="end"`, 408 px wide, scrolling inside. Not a menu: it holds text and links. Opening it sends nothing.

1. **Needs attention**, first and without a heading. Each block: icon, name, state, since when, what it affects, one button.
2. **Las demás activas** / The others that are on; with nothing above, just **Activas** / On. One row each: name, what it is for, state with its time. The row opens its card in Settings.
3. **Desactivadas o no disponibles ({n})** / Off or not available ({n}). Folded.
4. **Footer.** «Una petición a libretro, SteamGridDB y RetroAchievements.» / "One request to libretro, SteamGridDB and RetroAchievements.", naming exactly those it will ask,, **Comprobar ahora** / **Check now**, «Ver todas» / "See all".

When offline, group 1 is a single block and group 2 is titled «Lo último que se supo» / "Last known".

**One action per service:**

| State | Action (es / en) |
|---|---|
| not-set-up, keychain | Configurar / Set up |
| refused | Cambiar clave / Change key |
| app-rejected | Buscar actualización / Look for an update |
| down, offline, limited with the wait over | Comprobar / Check |
| limited, limited-daily | Detalles / Details |
| services without a check | Detalles / Details |
| ok, partial, copy, unchecked | the whole row opens the details |

### 3.4 Services: purpose and effect

| Service | For (es / en) | When it fails (es / en) |
|---|---|---|
| libretro | Portadas, capturas, pantallas de título y logos / Covers, screenshots, title screens and logos | No se pueden buscar portadas, capturas, pantallas de título ni logos. / Covers, screenshots, title screens and logos cannot be searched. If SteamGridDB works: No se pueden buscar capturas ni pantallas de título; las portadas y los logos salen de SteamGridDB. / Screenshots and title screens cannot be searched; covers and logos come from SteamGridDB. |
| SteamGridDB | Portadas, fondos, logos e iconos / Covers, backgrounds, logos and icons | Los juegos que libretro no tiene se quedan sin portada, y no se buscan fondos ni iconos. / Games libretro does not have stay without a cover, and backgrounds and icons are not searched. |
| ScreenScraper | Capturas, cajas y discos, e identificación por contenido / Screenshots, boxes and discs, and identification by content | Los juegos se identifican sin su base; faltarán cajas y discos. / Games are identified without its database; boxes and discs will be missing. |
| GameTDB | Cajas y discos de Wii, GameCube, Wii U, 3DS, DS y PS3 / Boxes and discs for Wii, GameCube, Wii U, 3DS, DS and PS3 | Se usa su lista del {date}; las imágenes nuevas no se descargan. / Its list from {date} is used; new images are not downloaded. |
| Switch catalogue | Nombres de Switch al organizar / Switch names when organising | Se usan los datos del {date}, or los nombres de archivo. / Data from {date} is used, or file names. |
| libretro catalogues | Nombres oficiales y comprobación de copias / Official names and copy checks | Se usan los catálogos ya descargados; los demás juegos van por su nombre de archivo. / Catalogues already downloaded are used; other games go by file name. |
| IGDB | Resumen, fechas y valoración en las fichas / Summary, dates and rating in game sheets | Las fichas no muestran sus datos. / Sheets do not show its data. |
| Wikidata | Une cada juego con los demás servicios / Links each game to the other services | Algunos fondos y logos exactos no se encontrarán. / Some exact backgrounds and logos will not be found. |
| x360db | Datos de juegos de Xbox 360 / Xbox 360 game facts | Las fichas usan lo ya descargado. / Sheets use what was already downloaded. |
| RetroAchievements | Logros en las fichas de juego / Achievements in game sheets | Se muestran los logros guardados, con su fecha. / Kept achievements are shown, with their date. |
| Updates | Aviso de versiones nuevas / Notice of new versions | Coverly funciona igual; no sabrás si hay versión nueva. / Coverly works the same; you will not know about a new version. |

«Imagen incluida en el juego» (`embedded`) is local and is left out of the list.

### 3.5 Store and IPC

- `IntegrationView` gains `status`, `status_since`, `status_at` and `status_detail`. New event `integrations-changed`, sent only when something visible changes.
- `integrationsStore { views, checking, load(), check(id), checkAll(), connect() }`, connected in `App.tsx` as `jobStore` is. `IntegrationsSection` and `CheckDialog` move onto it.
- `App.tsx:88-111` finds the opener of Settings by its index among all `[data-settings-opener]`. A link inside a closed popover is gone on return, so that attribute goes on the trigger, and the links inside record the trigger as their opener.

---

## 4. Flow × service × failure

### 4.1 The rule

> Decide per source, not per job. Set aside the one that fails, record why, go on with the rest. Pause only when no online source is left. Never write «not found» when nobody could be asked.

Five answers: **GO ON** (use another source), **KEPT** (use stored data and say its date), **PAUSE** (stop and resume), **STOP** (nothing can be done, say why), **SET UP** (ask for the key or account).

Today a refused connection or a 429 from one source pauses the whole search even if another source works, while an empty 200 or a 500 goes on (`gather/mod.rs:283-287`, measured [measured]). PR 3 removes that difference.

**Precisely:**

- «Source» here means online: `is_local() == false`, enabled and with its key. `embedded` always answers, so counting it would mean a search without internet never pauses.
- `PoliteHttp` already makes 4 tries (`retries: 3`, `net/mod.rs:308`). So a 429, a refused connection or a timeout sets the source aside at the first exhausted try. A 5xx needs two different games in a row, at different addresses, because one broken page, or one broken game, is not an outage.
- When none is left: **pause** if at least one was set aside by the network or a wait, because resuming can help; otherwise **finish** and say why (section 1.3).
- The name catalogues have their own pause in the same loop (`gather/mod.rs:241` onwards, `DatError::Net`). If only they fail, the fill goes on by file name.

### 4.2 Shared sentences

| Id | es | en |
|---|---|---|
| S-key | {name} sin clave (exists) | {name} has no key |
| S-refused | {name} rechazó las credenciales (exists) | {name} rejected the credentials |
| S-quota | Cuota de {name} agotada por hoy (exists) | {name} quota used up for today |
| S-wait | {name} pide ir más despacio. Se ha seguido sin esa fuente; quedan {n} imágenes sin buscar. | {name} asked to slow down. The search went on without it; {n} images were not searched. |
| S-down | {name} no responde. Comprobado a las {time}. Se ha buscado solo en {others}; quedan {n} imágenes por buscar en {name}, y podrás repetirlas cuando vuelva. | {name} is not responding. Checked at {time}. Only {others} was searched; {n} images are still to be searched in {name}, and you can repeat them when it is back. |
| S-kept | {name} no responde; se usan sus listas del {date}. Puede faltar arte nuevo. | {name} is not responding; its lists from {date} are used. New art may be missing. |
| S-copy | El servidor de libretro no responde. Se ha usado su copia oficial en GitHub. | The libretro server is not responding. Its official copy on GitHub was used. |
| S-offline | No hay conexión a internet. | There is no internet connection. |

### 4.3 Table

| Flow | Service | Failure | What the app does | es | en |
|---|---|---|---|---|---|
| **Fill, search** | SteamGridDB | no key | GO ON + SET UP | S-key, «Configurar» | S-key, "Set up" |
| | SteamGridDB, ScreenScraper | refused | GO ON + SET UP; not asked again in this run | S-refused | S-refused |
| | ScreenScraper | 403, 426 | GO ON; not asked again in this run | ScreenScraper no acepta esta versión de Coverly. Tu cuenta no tiene la culpa. | ScreenScraper does not accept this version of Coverly. Your account is not to blame. |
| | ScreenScraper | 401, 423 | GO ON; set aside | ScreenScraper está cerrado por ahora por saturación. Se ha seguido sin esa fuente. | ScreenScraper is closed for now, too busy. The search went on without it. |
| | any | 429 | GO ON; set aside, asked once more at the end if the wait is short | S-wait | S-wait |
| | ScreenScraper | daily quota | GO ON | S-quota | S-quota |
| | any | 5xx for two games in a row | GO ON; not asked again in this run | S-down | S-down |
| | libretro | down, or one system folder broken; fresh kept list | KEPT, no notice needed | | |
| | libretro | same; no list, or one older than 2 days | the GitHub copy (PR 5) | S-copy | S-copy |
| | libretro | same, and the copy fails too (or before PR 5) | KEPT if there is an old list, else GO ON | S-kept or S-down | S-kept or S-down |
| | libretro + SteamGridDB | down + no key | STOP | section 1.3 | section 1.3 |
| | all | offline | PAUSE | En pausa: no hay conexión a internet. Reanuda cuando vuelva; no se ha escrito nada. | Paused: there is no internet connection. Resume when it is back; nothing was written. |
| | libretro catalogues | down or offline alone | GO ON by file name | Los catálogos de nombres no responden; se ha seguido sin ellos. Un juego que los necesitaba y se queda sin imagen cuenta como «Sin identificar» y se puede repetir. | The name catalogues are not responding; the search went on without them. A game that needed them and gets no image counts as «Not identified» and can be repeated. |
| | GameTDB | list not updated | KEPT | Se usa la lista de GameTDB del {date}. | The GameTDB list from {date} is used. |
| | eShop images | no Switch catalogue | GO ON + SET UP | Las imágenes de la eShop necesitan el catálogo de Switch. | eShop images need the Switch catalogue. |
| **Fill, write** | image host | offline or 429 | PAUSE, as today | existing text | existing text |
| | image host | 5xx on one image | try the alternatives, then «Fallidas» | Error de red (exists) | Network error |
| **Art of one game**, **search by title** | some | any | GO ON: show what was found, plus one line per source that failed | {name} no responde, así que aquí pueden faltar imágenes. | {name} is not responding, so images may be missing here. |
| | all | any | STOP | No se ha podido buscar: {reasons}. | Could not search: {reasons}. |
| | none | none | | No se han encontrado imágenes para esta ROM. (exists, only when somebody answered) | No images found for this ROM. |
| **SteamGridDB game picker** | SteamGridDB | no key | SET UP | Para buscar en SteamGridDB hace falta una clave gratuita. | Searching SteamGridDB needs a free key. |
| | | refused | SET UP | SteamGridDB rechazó la clave. | SteamGridDB rejected the key. |
| | | limited | wait | SteamGridDB pide ir más despacio. Inténtalo en unos minutos. | SteamGridDB asked to slow down. Try again in a few minutes. |
| | | down | retry | SteamGridDB no responde. Tu elección actual no cambia. | SteamGridDB is not responding. Your current choice does not change. |
| **Identify one game** | libretro catalogues | down, no data | GO ON by name + retry | No se han podido consultar las bases de datos; se usa el nombre del archivo. | The databases could not be checked; the file name is used. |
| | | down, with data | KEPT | Identificado con el catálogo del {date}. | Identified with the catalogue from {date}. |
| **Game sheet** | IGDB, ScreenScraper | no key | SET UP | {name}: sin clave | {name}: no key |
| | any | refused / limited / down | KEPT | {name}: rechazó la clave / pide esperar / no responde, datos del {date} | {name}: rejected the key / asks to wait / not responding, data from {date} |
| | all | failed | KEPT; the date does not move | No se ha podido actualizar. Ves los datos del {date}. | Could not refresh. You are seeing the data from {date}. |
| **Organise, import** | libretro catalogues | down | GO ON by name, said before anything moves | Falta el catálogo de {system}: no se pudo descargar. Los nombres salen del archivo. **Descargar y volver a leer** | The {system} catalogue is missing: it could not be downloaded. Names come from the file. **Download and read again** |
| | ScreenScraper | refused or down | GO ON | ScreenScraper no pudo identificar {n} archivos: {reason}. No se ha movido nada. | ScreenScraper could not identify {n} files: {reason}. Nothing was moved. |
| | Switch catalogue | failed, with data / without | KEPT / GO ON | Se usa el catálogo de Switch del {date}. / No se pudo descargar el catálogo de Switch; se usan los nombres de archivo. | The Switch catalogue from {date} is used. / The Switch catalogue could not be downloaded; file names are used. |
| **Duplicates** | libretro catalogues | down | GO ON; list the systems | {systems}: comparados sin catálogo porque no se pudo descargar. Puede haber más copias. **Reintentar** | {systems}: compared without a catalogue because it could not be downloaded. There may be more copies. **Try again** |
| **Library check** | libretro catalogues | download failed | KEPT; the previous verdict stays and no new one is stored | {n} juegos sin comprobar: no se pudo descargar su catálogo. | {n} games not checked: their catalogue could not be downloaded. |
| | | no catalogue exists | as today | No hay catálogo para este sistema. | There is no catalogue for this system. |
| **RetroAchievements** | RetroAchievements | offline, down, limited | KEPT, as today; also when limited | existing «comprobado {when}» | existing "checked {when}" |
| | | refused | SET UP; also updates the card | RetroAchievements rechazó las credenciales | RetroAchievements rejected the credentials |
| **Updates** | GitHub | failed at launch | silent, as today; recorded in the dropdown | No se pudo comprobar a las {time}. | Could not be checked at {time}. |
| | | failed on request | STOP | No se ha podido buscar una versión nueva. Coverly sigue funcionando igual. | Could not look for a new version. Coverly keeps working as before. |
| **Move, devices, extras, translation, art export** | none | | no network client found in this code [measured]; no notice added | | |
| **eShop icons, achievement badges** | public hosts | any | placeholder, as today | | |

CLI: the same rule and reasons. Exit code 5 when a network cause or a missing key left everything undone; today it is 0 [measured].

---

## 5. Mitigations per service

| Service | Automatic | The user's way out |
|---|---|---|
| libretro (images) | kept lists, then the GitHub copy | SteamGridDB key; repeat later |
| SteamGridDB | libretro and the others continue | set up or change the key |
| ScreenScraper | the others continue; numbers of the quota shown | wait until tomorrow; check the account |
| GameTDB | kept list, never replaced by an empty one | none needed |
| Switch catalogue | kept data, else file names | download again |
| libretro catalogues | kept data, else file names | download and read again |
| IGDB, Wikidata, x360db | kept sheet data | set up; refresh later |
| RetroAchievements | kept answers | set up; refresh later |
| Updates | none; Coverly works the same | check again |

Status pages exist for GitHub, Wikimedia and Twitch [measured]. They are not used: a green page does not prove that our request works, and it adds three more hosts.

### 5.1 The libretro copy on GitHub (PR 5)

**Why it helps.** The organisation `libretro-thumbnails` on GitHub is the project from which the server is built [measured]. Coverly already allows `raw.githubusercontent.com/libretro-thumbnails/` (`net/hosts.rs:19`) and already sets it as `fallback_url` for images (`libretro.rs:603`). In this outage that fallback is never reached: candidates come from the list, and the list comes only from the server that is down.

**What to add.** A second source for the *list*, used when libretro gives `NotResponding`, for the root **or for one system folder**: with a healthy root and one broken folder, `ask_files` also returns `down()`, and the copy has that system.

**One order everywhere:** fresh kept list → GitHub list → old kept list with its date. Today `or_kept` jumps to the old list at once; that changes here.

1. One request per system: `GET api.github.com/repos/libretro-thumbnails/{repo}/git/trees/HEAD?recursive=1`. It brings the four folders at once. Measured: Game Boy 2.1 MB, PlayStation 9.4 MB, neither truncated [measured]; the existing cap is 16 MB (`libretro.rs:28`).
2. If `truncated` is true or the cap is passed, ask per folder (`HEAD:Named_Boxarts`). Never treat a truncated list as complete.
3. Store it under its own cache name for the existing two days, so the two origins never mix.
4. In this mode the candidate carries `prefer_fallback: true` (serde default `false`) and the download tries `fallback_url` first. `url` does not change, because pins and the art store use it as their key (`crates/coverly-core/src/jobs/mod.rs:746-756`), and apply builds a new source object that would not know the mode. Without the flag, a server that times out costs all the retries for every image. Candidates found this way are not stored under the normal gather key.
5. No token inside the app. Without one, GitHub allows 60 requests an hour per address [measured]. When it runs out: «La copia de GitHub vuelve a estar disponible a las {time}. Se ha buscado en {n} sistemas.» / "The GitHub copy is available again at {time}. {n} systems were searched."
6. A 403 or 429 from GitHub must not pause the job. The network layer turns a 403 into a rate limit unless the request opts out with `forbidden_passes()` (`net/mod.rs:296`, `:808`).
7. Register the API prefix in `net/hosts.rs`, with the libretro-thumbnails credit, and mention GitHub in the privacy text of the libretro card.

**Two existing bugs to fix before it, in their own small commits:**

- **Aliases.** About 5 to 7 % of the entries are symbolic links; GitHub's raw host returns them as a line of text with status 200, and `fetch` would take that as an image [measured]. If the body is not an image but is a short single file name ending in `.png`, validate it with `safe_name()` and ask for that file, at most 3 hops; otherwise «not found».
- **Two repository names** are built wrong: `Nintendo_-_Nintendo_3DS_Digital` and `Sony_-_PlayStation_3_Downloadable` have no parentheses [measured]. Add them to `RAW_RENAMES` (`libretro.rs:41`).

**Limits to state.** No licence is declared for the art. That is the same position as the current server and is already written in `docs/09-legal/license.md`. Keep the current pace (4 at a time, 150 ms) and stop on a 429 from the image host. How many downloads the image host allows without a key is not published; test with a small batch before release.

---

## 6. Animations

### 6.1 Answer to «why are they not in the app?»

Three already are, since before 0.6.3: the first scan (`ScanStage`), organising and extracting (`ExtractStage`) and duplicates (`SetAsideScene`). Filling covers has none because of a written decision: D12 in `docs/superpowers/specs/2026-10-26-organize-ui.md:64`, «fill gets the readout only». Filling is the most used process. This spec replaces the fill half of D12.

The landing's drawings cannot be pasted in: they are short stories with fixed timings, and here they would be invented progress. The app takes their vocabulary (slot, shelf, Manila tab, Buckram) and moves it with real data.

### 6.2 Rules

1. **Data first.** Numbers, sentence and bar change on the event; the drawing follows. No result waits for an animation.
2. **A piece moves when something has finished,** never when it starts.
3. **Zero means still.** A run that finds or writes nothing shows a still shelf of empty slots.
4. **Paused, cancelling, hidden window or reduced motion: still.**
5. Only `transform` and `opacity`. At most one loop and 3 pieces in the air per scene (`FLY_CAP`, existing). No library, no canvas, no blur, no real covers loaded for the drawing.
6. `ease-ink` for landing. The brand forbids the spring on apply, undo and destructive actions.
7. The Manila tab only on art already written in this run, because it means «you can still undo it». A candidate in a dry run never carries it.

### 6.3 One scene per process

| Process | Scene | Driven by | Status |
|---|---|---|---|
| First scan | `ScanStage` | folders read | exists |
| Organise, extract | `ExtractStage` | entries | exists |
| Duplicates, set aside | `SetAsideScene` | done | exists; moves onto the shared hook last |
| **Fill, search** | `SeatStage mode="search"`: each game passes under the reading line. Image found: a cover rises above its slot without entering. Nothing found: empty slot. Not searched: «?» in the slot. Cover found but another type not searched: a raised cover with a small «?». Under it, one line per source with its state | `landed`, `troubles` | PR 6 |
| **Fill, write** | `SeatStage mode="write"`: a cover drops into its slot and gets the Manila tab. Failed: the slot stays dashed with a warning mark | `filled + replaced`, `failed` | PR 6 |
| **Move between disks** | `TransferStage`, built on the `move` variant of `ExtractStage`: one game crosses at a time; undo runs the other way | games done | PR 9 |
| Copy to a device, undo | `TransferStage` with a card as the second end | games done | PR 9 |
| **Check the library** | `CheckStage`: the reading line over the current game; read games stay whole and neutral. Shown in the check dialog, not in the status bar | games read | PR 10 |
| Organise and duplicates, planning | `ScanStage` reused in place of the lone spinner | done / total | PR 10 |
| Update, catalogue and list downloads, extras, device comparison | the slot bar as today | bytes | no scene: one file, the bar says it all |
| Integration checks, saving a key | the slot spinner | | no scene: a state change |

Do not paint good or bad in `CheckStage`: those counts exist only at the end. Do not draw «read back» as a step of a move: the core reports only finished games.

### 6.4 What Rust must send first

- `Item{done}` is sent before `apply_item`, from up to 6 threads (`crates/coverly-core/src/jobs/mod.rs:398-415`). So `done` means «started». A scene driven by it would seat covers that then fail.
- `Warning` and `Finished` are dropped at the bridge (`src-tauri/src/jobs/mod.rs:416`), so the wizard cannot learn of an outage while it searches.

`JobProgressEvent` gains optional running counts, updated after each item ends: `{ found, not_searched, filled, replaced, failed }`, plus `troubles` when they change, and one last event at the end. The 50 ms limit stays.

**Real speed.** The reported job took 10 s for 158 games, about 60 ms each, with nobody answering; a search with working sources may be slower. At that pace a belt that steps once per game never rests. So:

- `JobProgressEvent` also carries `landed`: the outcome code of each game finished since the last event (`cover`, `cover-partial`, `none`, `not-searched`), capped at 32. Codes only, no names or paths. If covers were not among the chosen types, the first chosen type takes their place.
- The belt moves at most once every 400 ms and jumps several games at once. Number and bar change on every event and are exact. The name shown is that of the game under the line, so it changes with the belt.

**As built (PR 6).**

- The codes are `found`, `found-partly`, `nothing`, `not-searched`, `filled`, `replaced`, `no-art`, `failed` and `kept`. "Found" means any of the chosen image types, so the text says «con imagen», not «con portada».
- The counts also carry `no_art`: while writing, an image that a source lists and does not have. What the search found no art for is only in the result, so the scene says «no disponibles» and the result «Sin arte».
- The counts of a write are only those of what it set out to write. They go on after a pause and in the next location, and start at zero in a write after a later review.
- `troubles` goes in every event while there is one, not only when it changes: a screen opened late still sees it.
- When a second pass finds what the first could not search, the counts are corrected.

### 6.5 Components

Extend `src/components/progress`. Do not create a second system.

- `useStage(progress)` around `stageReducer`: returns `{ landed, flying, still }`.
- `still` sets `data-still` on the frame; CSS stops every loop.
- One reduced-motion hook: `src/lib/useReducedMotion.ts`, which also covers macOS 11. Remove `src/hooks/useReducedMotion.ts`.
- A specimen of each scene in `src/dev/UiGallery.tsx`: running, source down, zero, paused, reduced.

---

## 7. Accessibility

- **Trigger.** `aria-haspopup="dialog"`, `aria-expanded`, and its full words as its name. Icon and words always together.
- **Announcements.** The footer is a polite live region (`StatusBar.tsx:93`); the trigger opts out with `aria-live="off"`, as `CheckStatus` does. A separate polite region speaks once when a service *becomes* a problem or recovers by itself. When the user started the check, only the toast speaks. Every sentence names the service. It never speaks on age changes.
- **Popover.** Focus enters its container; Escape closes it and returns to the trigger. «Comprobar» keeps the focus while it runs (`aria-disabled`, not `disabled`), and its accessible name includes the service. The attention block and its button stay mounted during the check. On recovery the block stays where it is, now in the success tone, until the popover closes; only then does the service move to the other group.
- **Wizard, nothing to write.** The title of the outcome takes focus when the search ends, and again after each repeat, so it is read first. No disabled button stands in for an explanation.
- **Scenes.** `role="img"` with a fixed name, or `aria-hidden`. The bar is the `progressbar`. A `role="status"` speaks only at the start, on a pause and at the end; the sentence with the counter is not live, because it changes many times a second.
- **Not searched** is a «?» and a word, never a colour alone.
- **Reduced motion.** `getAnimations()` inside a scene is empty, and the final state is the same.
- **Contrast.** Existing token pairs only, already checked by `pnpm tokens:check`.
- **Forced colours.** New shapes join the block at the end of `progress.css`.

---

## 8. Tests

Write each one first and see it fail.

**Rust**

1. Fill against an empty root: the JSON of `JobView.plan.troubles` contains `{libretro, not-responding}`.
2. SteamGridDB on and without a key: `{steamgriddb, missing-key}`; both together: `search: none`.
3. A plan that writes nothing does not run: `nothing-to-write`, and no journal.
4. A mixed job: the counts add up to the items asked for; one case per count of section 1.4.
5. Same cache: outage, outage, server back → the third run fills. Root back but the folder still 404, then the folder back → the next repeat fills.
   `search`: one bad folder with other systems healthy; kept lists for one system only; GameTDB on with no matching system; a second run served from cache; a complete library with and without a key; `embedded` filling images with libretro down.
   One test through `JobManager` with an empty root and no key checks both the JSON sent to the screen and the refused run.
6. For each source: 429, 5xx, timeout and refused, with another source healthy → goes on. All offline → pauses, also with `embedded` on. Catalogue host offline with libretro healthy → goes on by file name.
7. libretro check: 200 with an empty list is `down`; 200 with known folders is `ok`.
8. `service_status`: one test per row of the table, the precedence, the ages (`down` at 16 minutes is still in the trigger), «one offline, another answered later», and one run where libretro answers for one system and fails for another.
9. A verdict from a job with an old key does not touch the new one. A denied keychain is read once, extending the existing counting test. `limited` services get no request from «Comprobar ahora».
10. GitHub copy: normal, truncated, 403 with the quota used up, alias, broken alias, alias that points outside, both servers down.
11. Every libretro system name in `systems.toml` maps to a repository in the built-in list.

**Contract.** A `JobView` with `troubles` and `search`, a progress event with counts, and an `IntegrationView` with status, shared by Rust and TypeScript.

**UI**

1. `n = 0`: no run button in each case of section 1.3, and the right primary button.
2. Saving a key in Settings and returning: same wizard, «Buscar otra vez».
3. Trabajos never says «Terminado» when nobody could search.
4. Trigger: one test per row of section 3.2, in both languages. The bar on one line at 900 px with add-ons and a running library check.
5. Opening the popover calls no network command. «Comprobar ahora» calls one per service that can be checked.
6. Focus returns to the trigger from Settings (`src/screens/settingsLinks.test.tsx`).
7. Scenes: nothing moves at zero, paused, hidden or reduced; a failed item never seats a cover.

**By hand, before release.** With an isolated HOME: the wizard at 900 × 600 in both themes; processor use while filling with and without the scene, in the built app; a small batch against the GitHub copy.

---

## 9. Pull requests, in order of value

Each one can ship alone. PR 1 must not depend on `devices/`. The contract sample is regenerated from Rust, never merged by hand.

| PR | What | Size | Depends on |
|---|---|---|---|
| **1. The bug** | `offers()`, troubles and `search` reach the screen, structured missing key, no empty run, sources shown before the search, last step of the wizard with times, repeats that really ask again, «No se pudo buscar» in Trabajos, contract | M | |
| **2. Honest results** | The separate counts, the line about covers, titles, «Buscar las {n} pendientes», report and CLI exit code | M | 1 |
| **3. One source does not stop the others** | Trouble kinds for 5xx, 429 and offline; ScreenScraper's codes; set aside per run; pause only when no online source is left | M | 1 |
| **4. The status item** | `service_status`, `observe`, libretro entries, store and event, trigger and dropdown in the three places | M | 1; better after 3 |
| **5. The libretro copy** | Aliases and the two names first; then the list from GitHub | M | 1, 4 for its state |
| **6. Fill scenes** | `landed` and counts in the progress event, `useStage`, `SeatStage` in the wizard and Trabajos | M | 1 |
| **7. Gallery and searches** | Partial results, one line per source, separate errors in the picker | S | 3 |
| **8. Organise, check, duplicates, sheets, identify, updates** | The rest of table 4.3 | M, can be split per screen | 3 |
| **9. `TransferStage`** | Storage first, then devices | S | 6 |
| **10. `CheckStage`, planning, clean-up** | Also moves `SetAsideScene` and unifies the hook | S | 6 |

PR 1 and PR 2 answer the reported case. PR 5 would have let that fill find art without a key.

PR 1, 2, 3 and 6 touch `FillWizard.tsx`, `JobsPanel.tsx` and `src-tauri/src/jobs`: one after another, not in parallel. PR 5 can go beside them.

---

## 10. Still to be checked

- The ages of section 2.4, the 60 s rest and the 400 ms belt are proposals.
- Whether the real libretro server passes through the half-recovered state.
- How ScreenScraper reports a wrong user password, and whether its account check uses up its daily quota.
- How many images GitHub's raw host serves before limiting.
- Whether macOS asks again after a denied keychain read.
- A screen reader, forced colours, 200 % zoom, and the webviews of macOS, Windows and Linux.

---

## 11. Alternatives left out

| Alternative | Decision | Reason |
|---|---|---|
| Name «Portadas de libretro» | «Imágenes de libretro» | That source also gives screenshots, title screens and logos |
| Set a host aside at the first exhausted try, always | For 5xx, two different games in a row | One broken page on a healthy server must not remove the source from the whole run |
| Check libretro's root before every search | Not when every list needed is kept and fresh | The search would not contact the server, so the request would have no reason |
| Treat the drawing as a total | Send the outcome per game, as short codes | The scene stays true game by game; the event stays small |
| `n > 0` with `search: none` as a separate case | Merged into the row «with troubles» | Same screen: notice above, «Ejecutar ({n})» kept |
| A drawing above the title when nothing was found | Dropped | It added no fact |
