import { useLayoutEffect, useState } from 'react';

/** What opened a dialog, and what opened the dialog that was in. */
interface Opener {
  el: Element | null;
  /** The button of the menu it was in: an item is gone by the end. */
  menu: string | null;
  before: Opener | null;
}

let last: Opener | null = null;

/** The last thing that had the focus: a menu may be gone, and its button
 * not focused again yet, when what it chose opens. */
let recent: Pick<Opener, 'el' | 'menu'> | null = null;

const menuOf = (el: Element) =>
  el.closest('[role="menu"]')?.getAttribute('aria-labelledby') ?? null;

document.addEventListener('focusin', (e) => {
  if (e.target instanceof Element)
    recent = { el: e.target, menu: menuOf(e.target) };
});

function opener(): Opener {
  const el = document.activeElement;
  if (!el || el === document.body)
    return { el: recent?.el ?? null, menu: recent?.menu ?? null, before: last };
  const inDialog = el.closest('[role="dialog"], [role="alertdialog"]');
  return { el, menu: menuOf(el), before: inDialog ? last : null };
}

function focused(el: Element | null | undefined): boolean {
  if (!(el instanceof HTMLElement) || !el.isConnected) return false;
  el.focus({ preventScroll: true });
  return document.activeElement === el;
}

function goBack(from: Opener): void {
  for (let o: Opener | null = from; o; o = o.before) {
    if (o.menu && focused(document.getElementById(o.menu))) return;
    if (focused(o.el)) return;
  }
  // It went with what it did (the bar of a selection that moved).
  focusList();
}

/** The list that something was about, or the title of the screen. */
export function focusList(): void {
  if (focused(document.querySelector('main [role="grid"]'))) return;
  const title = document.querySelector<HTMLElement>('main h1, h1');
  if (title && !title.hasAttribute('tabindex')) title.tabIndex = -1;
  focused(title);
}

/**
 * For a dialog rendered only while it is open, which has no trigger of its
 * own: `onCloseAutoFocus` gives the focus back to what opened it. A dialog
 * that follows another one goes back to what opened the first.
 */
export function useReturnFocus(): (e: Event) => void {
  const [from] = useState(opener);
  useLayoutEffect(() => {
    last = from;
  }, [from]);
  return (e) => {
    e.preventDefault();
    // Another one opened in its place and has the focus.
    if (
      document.querySelector(
        '[role="dialog"][data-state="open"], [role="alertdialog"][data-state="open"]',
      )
    )
      return;
    goBack(from);
  };
}
