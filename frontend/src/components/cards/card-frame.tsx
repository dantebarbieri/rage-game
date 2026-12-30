import type { CSSProperties, ReactNode } from 'react';
import { INK, PAPER } from './suits';

/** Paper, border and rounded corners. The width comes from the parent or from CSS. */
export function CardFrame({
  ground,
  label,
  className,
  style,
  children,
}: {
  ground: string;
  /** Leave out when something around the card already names it. */
  label?: string;
  className?: string;
  style?: CSSProperties;
  children: ReactNode;
}) {
  return (
    <svg
      viewBox="0 0 100 140"
      // An attribute, so any CSS width wins. Without it WebKit draws cards in a grid far too large.
      width="100%"
      className={className}
      style={{ display: 'block', borderRadius: '9% / 6.43%', overflow: 'hidden', userSelect: 'none', ...style }}
      {...(label ? { role: 'img', 'aria-label': label } : { 'aria-hidden': true })}
    >
      <rect width={100} height={140} fill={ground} />
      {children}
      <rect x={2} y={2} width={96} height={136} rx={7.5} fill="none" stroke={PAPER} strokeWidth={2.6} />
      <rect x={-0.5} y={-0.5} width={101} height={141} rx={9.5} fill="none" stroke={INK} strokeWidth={3} />
    </svg>
  );
}
