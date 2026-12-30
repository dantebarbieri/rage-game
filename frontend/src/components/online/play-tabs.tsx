import { NavLink } from 'react-router-dom';
import { cn } from '@/lib/utils';

/** Switches between playing on this device and playing online. */
export function PlayTabs() {
  return (
    <nav aria-label="Ways to play" className="flex max-w-sm gap-1 rounded-lg bg-muted p-1">
      {[
        { to: '/play', label: 'On this device' },
        { to: '/online', label: 'Online' },
      ].map(({ to, label }) => (
        <NavLink
          key={to}
          to={to}
          className={({ isActive }) =>
            cn(
              'flex flex-1 items-center justify-center rounded-md px-3 py-1.5 text-center touch:min-h-11 text-sm font-medium',
              isActive ? 'bg-primary text-primary-foreground' : 'hover:bg-accent',
            )
          }
        >
          {label}
        </NavLink>
      ))}
    </nav>
  );
}
