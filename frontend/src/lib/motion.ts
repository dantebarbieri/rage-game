const EASE = 'cubic-bezier(0.25, 0.75, 0.3, 1)';

export function prefersReducedMotion(): boolean {
  return window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;
}

/**
 * Slide an element from where another one is to its own place. The element is
 * already in its final position, so nothing breaks if the animation is skipped.
 */
export function flyFrom(el: HTMLElement, from: DOMRect, { delay = 0, duration = 340, turn = 0 } = {}) {
  if (duration <= 0 || prefersReducedMotion() || !el.animate) return;
  const to = el.getBoundingClientRect();
  if (to.width === 0) return;
  const dx = from.left + from.width / 2 - (to.left + to.width / 2);
  const dy = from.top + from.height / 2 - (to.top + to.height / 2);
  // A seat is much wider than the card that leaves it.
  const scale = Math.min(from.width / to.width, 1.2);
  el.animate(
    [
      { transform: `translate(${dx}px, ${dy}px) scale(${scale}) rotate(${turn}deg)`, zIndex: 40 },
      { transform: `translate(${dx * 0.35}px, ${dy * 0.35 - 14}px) scale(1.06)`, zIndex: 40, offset: 0.65 },
      { transform: 'none', zIndex: 40 },
    ],
    { duration, delay, easing: EASE, fill: 'backwards' },
  );
}
