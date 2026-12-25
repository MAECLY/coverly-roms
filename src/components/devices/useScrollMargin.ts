import { useLayoutEffect, useState, type RefObject } from 'react';

/** Where a list starts inside the page that scrolls; a notice above it may
 * come or go. */
export function useScrollMargin(
  list: RefObject<HTMLElement | null>,
  scroller: HTMLElement | null,
): number {
  const [margin, setMargin] = useState(0);
  useLayoutEffect(() => {
    const box = scroller;
    if (!box) return;
    const read = () => {
      const el = list.current;
      if (!el) return;
      setMargin(
        Math.round(
          el.getBoundingClientRect().top -
            box.getBoundingClientRect().top +
            box.scrollTop,
        ),
      );
    };
    read();
    const observer = new ResizeObserver(read);
    observer.observe(box);
    if (box.firstElementChild) observer.observe(box.firstElementChild);
    return () => observer.disconnect();
  }, [list, scroller]);
  return margin;
}
