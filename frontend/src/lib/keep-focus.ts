import { useState, type FocusEvent } from 'react';

/**
 * Browsers take the focus off a button that is disabled or removed and leave it
 * nowhere, so a keyboard starts over from the top of the page and a screen reader
 * loses its place. Both cases are handled here, before the next frame is drawn.
 */

/** Lets a button that is disabled while focused keep the focus, doing nothing, until the focus moves on. */
export function useSoftDisabled(disabled = false) {
  const [focused, setFocused] = useState(false);
  const inert = disabled && focused;
  return {
    inert,
    props: {
      disabled: disabled && !focused,
      'aria-disabled': inert || undefined,
      onFocus: () => setFocused(true),
      // Switching to another window also blurs, but the button gets the focus back.
      onBlur: (e: FocusEvent) => document.activeElement !== e.currentTarget && setFocused(false),
    },
  };
}

const HOME = '[data-focus-home]';

/** When the focused element is removed, focus the closest `data-focus-home` to where it was, or the page. */
export function keepFocus(): () => void {
  let last: Element | null = null;
  let around: Element[] = [];

  const restore = () => {
    if (!last || last.isConnected || document.activeElement !== document.body) return;
    const near = around.find((el) => el.isConnected && el.querySelector(HOME));
    const home = near?.querySelector<HTMLElement>(HOME) ?? document.querySelector('main');
    // A page still loading has neither. The next change tries again.
    if (!home) return;
    if (!home.hasAttribute('tabindex') && home.tabIndex < 0) home.tabIndex = -1;
    home.style.outline = home.tagName === 'MAIN' ? 'none' : home.style.outline;
    home.focus({ preventScroll: true });
  };
  const onFocus = (e: globalThis.FocusEvent) => {
    last = e.target as Element;
    around = [];
    for (let el = last.parentElement; el; el = el.parentElement) around.push(el);
  };
  const onBlur = () =>
    queueMicrotask(() => {
      // Someone clicked beside the controls. That is not a loss.
      if (last?.isConnected && document.hasFocus() && document.activeElement === document.body) last = null;
    });

  const observer = new MutationObserver(() => {
    if (!last || last.isConnected) return;
    // A dialog hands the focus back by itself, right after it is gone.
    if (last.closest('[role=dialog]')) setTimeout(restore);
    else restore();
  });
  observer.observe(document.body, { childList: true, subtree: true });
  document.addEventListener('focusin', onFocus);
  document.addEventListener('focusout', onBlur);
  return () => {
    observer.disconnect();
    document.removeEventListener('focusin', onFocus);
    document.removeEventListener('focusout', onBlur);
  };
}
