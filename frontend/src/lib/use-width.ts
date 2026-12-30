import { useEffect, useRef, useState } from 'react';

/** The width of an element, kept up to date. Zero until it is measured. */
export function useWidth() {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    setWidth(el.clientWidth);
    const observer = new ResizeObserver(([entry]) => setWidth(entry.contentRect.width));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  return [ref, width] as const;
}

/** Whether there is more page than window. */
export function usePageScrolls() {
  const [scrolls, setScrolls] = useState(false);
  useEffect(() => {
    const root = document.documentElement;
    const check = () => setScrolls(root.scrollHeight > window.innerHeight + 1);
    check();
    const observer = new ResizeObserver(check);
    observer.observe(document.body);
    window.addEventListener('resize', check);
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', check);
    };
  }, []);
  return scrolls;
}
