import { useCallback, useEffect, useRef, useState } from 'react';

import { getBackend } from '@/ipc/backend';

/** The window animates in and out of full screen; its size settles by then. */
export const SETTLE_MS = 400;

/**
 * Full screen for the viewer: it fills the window at once and asks the
 * system to make the window full screen. When the system refuses, the
 * window is still filled. A window that was already full screen is left so
 * on the way out. Leaving by the system's own control (the green button, a
 * gesture) leaves the viewer's too, and so does closing the viewer.
 */
export function useFullscreen(): {
  full: boolean;
  setFull(on: boolean): void;
} {
  const [full, setShown] = useState(false);
  const want = useRef(false);
  /** The window is full screen because of us. */
  const ours = useRef(false);
  const chain = useRef<Promise<void>>(Promise.resolve());

  const sync = useCallback(() => {
    // One request at a time, and each reads what is wanted by then.
    chain.current = chain.current.then(async () => {
      try {
        const b = await getBackend();
        if (want.current && !ours.current) {
          if (await b.windowFullscreen()) return;
          await b.setWindowFullscreen(true);
          ours.current = true;
        } else if (!want.current && ours.current) {
          ours.current = false;
          await b.setWindowFullscreen(false);
        }
      } catch {
        // Not allowed here: the viewer fills the window all the same.
      }
    });
  }, []);

  const setFull = useCallback(
    (on: boolean) => {
      want.current = on;
      setShown(on);
      sync();
    },
    [sync],
  );

  useEffect(() => {
    if (!full) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const onResize = () => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        if (!ours.current) return;
        getBackend()
          .then((b) => b.windowFullscreen())
          .then(
            (on) => {
              if (on || !ours.current) return;
              ours.current = false;
              want.current = false;
              setShown(false);
            },
            () => undefined,
          );
      }, SETTLE_MS);
    };
    window.addEventListener('resize', onResize);
    // A browser (the mock) may leave without a new size.
    document.addEventListener('fullscreenchange', onResize);
    return () => {
      clearTimeout(timer);
      window.removeEventListener('resize', onResize);
      document.removeEventListener('fullscreenchange', onResize);
    };
  }, [full]);

  useEffect(
    () => () => {
      want.current = false;
      sync();
    },
    [sync],
  );

  return { full, setFull };
}
