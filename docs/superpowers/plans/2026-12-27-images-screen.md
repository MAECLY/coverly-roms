# Images screen: plan

Spec: [`2026-12-27-images-screen-design.md`](../specs/2026-12-27-images-screen-design.md).
Test first in every task. Each part is a PR that can be merged alone.

## Part a: the viewer (`feat/images-screen`)

- [x] `src/lib/zoom.ts`: fit, clamp, zoom at a point, pan. Pure, with tests.
- [x] `ImageView`: transform instead of scroll; wheel, Ctrl + wheel, `gesturechange`, two pointers,
      drag, double click, resize.
- [x] Rust `set_window_fullscreen` and `window_fullscreen`; the backends; no new capability.
- [x] `useFullscreen`: in, out, leaving by the system's own control, closing while in it.
- [x] `ViewerFrame` out of `MediaViewer`; Extras fills it; full screen for every type it shows.
- [x] Texts es/en, styles, screenshots at 900 and 1440 px, `CHANGELOG`, `TODO`.

## Part b: the screen (`feat/images-mural`, from part a)

- [x] Core: what the fill journals wrote (`write::filled_files`), origins and choices of every game
      in one query.
- [x] `src-tauri/src/library/images.rs`: list, one image, thumbnail, remove, undo. Contract sample.
- [x] Mock with a library of images, and `?mockImages=5000`.
- [x] `src/lib/images.ts`: filter, group, rows of the mural, columns of Por juego. Pure, with tests.
- [x] `imagesStore`, the entry in the sidebar, the header, Mural, Por juego, the viewer's panel.
- [x] Remove and «Recuperar»; Cambiar; Ver el juego; the gaps.
- [x] Figures with 5000 images, screenshots, `CHANGELOG`, `TODO`.
- [ ] The patch for `release/v0.6.5`, applied and tested on a throwaway worktree.
