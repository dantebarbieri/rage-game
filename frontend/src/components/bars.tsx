import { useLayoutEffect, useRef, type ReactNode } from 'react';

/**
 * Messages that follow the player from page to page. They stay at the bottom of the
 * window but come after the page, so its end is never underneath them. A game, which
 * fills the window, reads `--bars` and makes itself that much shorter.
 */
export function Bars({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = ref.current!;
    const root = document.documentElement;
    const measure = () => {
      const height = el.childElementCount ? el.offsetHeight : 0;
      if (root.style.getPropertyValue('--bars') === `${height}px`) return;
      // Not from inside the observer: this changes sizes that others observe.
      requestAnimationFrame(() => {
        root.style.setProperty('--bars', `${height}px`);
        window.dispatchEvent(new Event('resize'));
      });
    };
    const observer = new ResizeObserver(measure);
    // Turning the phone can change the padding alone.
    observer.observe(el, { box: 'border-box' });
    return () => observer.disconnect();
  }, []);
  return (
    <div
      ref={ref}
      className="pointer-events-none sticky bottom-0 z-40 flex flex-col items-end gap-2 pt-2 pr-[max(0.75rem,var(--inset-right))] pb-[max(0.75rem,var(--inset-bottom))] pl-[max(0.75rem,var(--inset-left))] empty:hidden *:pointer-events-auto"
    >
      {children}
    </div>
  );
}

/** The button that moves a game on. It stays in sight on a band of its own, so nothing shows through behind it. */
export function NextBand({ children }: { children: ReactNode }) {
  return (
    <div className="sticky bottom-(--bars) -mx-2 flex flex-wrap items-center gap-3 border-t border-black/20 bg-band px-2 pt-2 pb-[max(0.5rem,calc(var(--inset-bottom)-var(--bars)))] text-table-foreground">
      {children}
    </div>
  );
}
