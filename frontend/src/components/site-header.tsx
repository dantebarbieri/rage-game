import { useState } from 'react';
import { Moon, Sun } from 'lucide-react';
import { Link, NavLink, useLocation } from 'react-router-dom';
import { Button } from '@/components/ui/button';
import { BASE } from '@/lib/paths';
import { cn } from '@/lib/utils';

/** Where people choose between this game and the others, outside this app. */
export const ALL_GAMES = '/';
/** Everyone's finished games, in all games. */
export const HISTORY = '/accounts/history';

const LINKS = [
  { to: '/play', label: 'Play' },
  { to: '/rules', label: 'Rules' },
  { to: '/simulator', label: 'Simulator' },
  { to: '/replay', label: 'Replays' },
];

const LINK =
  'flex items-center justify-center rounded-md px-2 py-2 text-sm touch:min-h-11 touch:min-w-11 font-medium max-[459px]:px-1 sm:px-3';
const QUIET = 'text-muted-foreground hover:text-foreground';

function ThemeToggle() {
  const [dark, setDark] = useState(() => document.documentElement.classList.contains('dark'));
  const toggle = () => {
    document.documentElement.classList.toggle('dark', !dark);
    localStorage.setItem('theme', dark ? 'light' : 'dark');
    setDark(!dark);
  };
  return (
    <Button
      variant="ghost"
      size="icon"
      onClick={toggle}
      aria-label={dark ? 'Use the light theme' : 'Use the dark theme'}
    >
      {dark ? <Sun /> : <Moon />}
    </Button>
  );
}

export function SiteHeader() {
  const { pathname } = useLocation();
  const online = pathname === '/online' || /^\/(rooms|party)\//.test(pathname);
  return (
    <header className="border-b bg-card pt-(--inset-top)">
      <div className="mx-auto flex min-h-13 max-w-6xl flex-wrap items-center gap-x-1 pr-[max(0.5rem,var(--inset-right))] pl-[max(0.75rem,var(--inset-left))]">
        <Link
          to="/"
          className="mr-auto flex items-center gap-2 rounded-md touch:min-h-11 touch:min-w-11"
          aria-label="Rage, home"
        >
          <img src={`${BASE}/favicon.svg`} alt="" className="size-8" />
          <span className="title text-2xl max-sm:hidden">Rage</span>
        </Link>
        {/* Too narrow for everything: the links get a line of their own. */}
        <nav
          aria-label="Main"
          className="flex flex-wrap max-[459px]:order-last max-[459px]:w-full max-[459px]:justify-between"
        >
          {LINKS.map(({ to, label }) => (
            <NavLink
              key={to}
              to={to}
              className={({ isActive }) =>
                cn(
                  LINK,
                  isActive || (online && to === '/play') ? 'bg-accent text-accent-foreground' : QUIET,
                )
              }
            >
              {label}
            </NavLink>
          ))}
          <a href={ALL_GAMES} className={cn(LINK, QUIET)}>
            All games
          </a>
        </nav>
        <ThemeToggle />
      </div>
    </header>
  );
}

export function SiteFooter() {
  return (
    <footer className="gutter mx-auto max-w-6xl pt-6 pb-[max(1.5rem,var(--inset-bottom))] text-sm text-muted-foreground">
      Unofficial fan project. Rage is a trademark of its owner, who is not involved with and does not endorse
      this site. All artwork here is original.
    </footer>
  );
}
