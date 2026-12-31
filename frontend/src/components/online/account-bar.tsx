import { useEffect, useRef } from 'react';
import type { AccountHeaderElement } from '@danteb/accounts-client/header';
import { useOnline } from '@/lib/accounts';

const TOUCH = `@media (pointer: coarse) {
  a, button, .primary { display: inline-flex; align-items: center; box-sizing: border-box; min-height: 44px; }
}
/* The first button is "Continue as guest". Signing out is on the settings page too, and here it would take a line of its own. */
@media (max-width: 639px) {
  nav > button:nth-of-type(2) { display: none; }
}`;

/** The account widget shared by every game on this site. Nothing without accounts. */
export function AccountBar() {
  const { client } = useOnline();
  const host = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!client) return;
    let el: AccountHeaderElement | null = null;
    let current = true;
    void import('@danteb/accounts-client/header').then(({ registerAccountHeader }) => {
      if (!current) return;
      registerAccountHeader();
      el = document.createElement('accounts-header') as AccountHeaderElement;
      el.client = client;
      // The widget is made for a mouse, and its styles are its own.
      const fingers = document.createElement('style');
      fingers.textContent = TOUCH;
      el.shadowRoot?.append(fingers);
      host.current?.append(el);
    });
    return () => {
      current = false;
      if (el) el.client = null;
      el?.remove();
    };
  }, [client]);
  if (!client) return null;
  return <div ref={host} className="gutter mx-auto min-h-14 max-w-6xl pt-2" />;
}
