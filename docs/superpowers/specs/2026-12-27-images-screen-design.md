# The Images screen and the viewer (0.6.6)

Status: design, 2026-12-27. Branch `feat/images-screen`. Roadmap item 3.4 (`TODO.md`).
Miguel approved the mockup on 2026-12-26: two views, **Mural** and **Por juego**, and a viewer.
This says how it is built. Choices taken without asking are marked **Chosen**.

Limits of the version: no change of schema (0.6.5 has schema 7), nothing from Devices, small edits
in shared files. It is built with `impeccable` and `frontend-design` on the tokens the app has.

## 1. What is known about an image

An image is one slot of one game that has art now (`present` in the folder, or `kept` by Coverly).
The list comes from the open library, so an image Coverly knows nothing about is listed too.

| Known from | Gives | When it counts |
|---|---|---|
| `art_origins` | source, author, language, format, size, date | a row of the slot has the bytes and the size in pixels of the file |
| `art_assets`, the chosen row | source (`upload` = the user's own file), date | the same, or the slot is `kept` |
| Journals `jobs/*.jsonl` of kind `fill`, not undone | date; that Coverly wrote it | the last line for that path is a write, and the file was last changed while the job ran |
| Nothing | nothing | it was already in the folder |

- **Added by you** = any of the first three. **All** = every image.
- An unknown source reads «No se sabe» and an unknown date «Sin fecha». Neither is ever guessed:
  not from the file's own date, not from the type of image.
- The list compares lengths, sizes in pixels and times, because hashing thousands of files on a
  card takes minutes. The viewer hashes the one image it shows. If the digest says otherwise, the
  viewer shows the source and the date as unknown. **Chosen.**

## 2. IPC (part b)

| Command | Answer |
|---|---|
| `library_images(generation)` | every image: entry, slot, `mine`, and what is known |
| `library_image(generation, entry, slot)` | one image with its digest checked |
| `library_image_thumb(generation, entry, slot)` | at most 640 × 480, never enlarged; small files as they are |
| `remove_library_image(generation, entry, slot)` | the new marks, and a ticket to undo |
| `undo_remove_library_image(generation, ticket)` | the new marks |
| `set_window_fullscreen(on)`, `window_fullscreen()` (part a) | the app's own window; the webview gets no window permission |

The size in pixels of a file with no row is read from its header, a few at a time, and remembered
while the app is open. An image that cannot be read is listed without a size.

`undo_last_job` undoes the newest job, whichever it is. The ticket names the job of the removal, so
«Recuperar» never undoes something else: if there is a newer job it says so and leaves it to
Trabajos. It also brings back the pin and the library's row, and the image of a slot the layout has
no folder for. It lasts while the app is open, for the last removal only.

## 3. The viewer (part a)

One viewer. `MediaViewer` splits into `ViewerFrame` (dialog, stage, zoom bar, keys, full screen,
focus) and what fills it. Extras fills it now, the images of the library in part b.

- **Fit** is the largest size that shows the whole image, at most 160 %. 100 % is one image pixel
  per screen pixel. From fit to 800 %; an image enlarged to fit also goes down to
  100 %.
- **Zooming at the pointer:** wheel, pinch, double click (fit ↔ 100 % or double). Buttons and keys
  zoom at the centre, by the stops the viewer already has.
- **Pinch** arrives as a wheel with Ctrl on Windows and as `gesturechange` in the web view of
  macOS. Both are handled; a touch screen uses two pointers.
- **Pan:** drag, Shift and the arrows, or the arrows with the focus on the image. Only where some
  of it is out of sight: otherwise `←` `→` change the file. An edge never leaves its side of the
  stage.
- **Full screen** fills the window and asks the system to make the window full screen. If the
  system says no, the window is still filled. A window that already was full screen stays so on the
  way out. The stage is dark in both themes; the panel and the title step aside.
- PDF, video and text get full screen too. PDF keeps its own scroll and zoom.

| Key | Does |
|---|---|
| `←` `→` | previous, next |
| `+` `-` `0` `1` | zoom in, out, fit, 100 % |
| `Shift` + arrows, `↑` `↓` | move over the enlarged image |
| `F` | full screen, in or out |
| `Escape` | leaves full screen; then closes. The focus returns to what opened it |

## 4. The screen (part b)

- «Imágenes» in the sidebar, under the tabs, with the number of images added by the user.
- It takes the place of the library's toolbar, as in the mockup: title and count, Mural / Por
  juego, Añadidas por ti / Todas, a search. Then the types with their number, and System, Source,
  Group and Size. The status bar shows how many images come from each source.
- Its search and filters are its own: leaving does not filter the library.
- **Mural:** rows of equal height that fill the width, each image with its real shape. By day
  (**Chosen:** the calendar day, not each fill), game, type or none.
- **Por juego:** a row per game with images, a column per type. Only the types somebody has, or
  that are on in Ajustes › Arte and the layout can store. **Chosen:** 14 columns do not fit.
- A gap is a dashed slot. Pressing it opens the game's panel on that slot, which searches as it
  already does. «Cambiar» does the same; «Ver el juego» opens the full sheet.
- Arrows move between images, Enter opens one. One tab stop.

## 5. Speed

With 5000 images: the list in under a second on the internal disk, the layout in under 16 ms, and
only the rows in sight, plus a few, in the page. Six thumbnails at a time at most, and none for a
row that is already gone. Measured, with the figures in the PR.

## 6. Left out

The fill animation. Images of updates and DLC. Choosing several images at once. Images of games
whose drive is away (their files cannot be read).
