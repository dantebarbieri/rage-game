import { lazy, Suspense, useEffect, useRef, useState } from 'react';
import { BrowserRouter, Link, Outlet, Route, Routes, useLocation } from 'react-router-dom';
import { Bars } from '@/components/bars';
import { AccountBar } from '@/components/online/account-bar';
import { HistoryPrompt } from '@/components/online/history-prompt';
import { MatchBar } from '@/components/online/match';
import { ErrorBoundary } from '@/components/error-boundary';
import { PwaUpdatePrompt } from '@/components/pwa-update-prompt';
import { SiteFooter, SiteHeader } from '@/components/site-header';
import { OnlineProvider, useAccount } from '@/lib/accounts';
import { errorText, loadEngine } from '@/lib/engine';
import { keepFocus } from '@/lib/keep-focus';
import { flush, remember, waiting } from '@/lib/local-history';
import HomeRoute from '@/routes/home';
import { GameRoute, PlayRoute } from '@/routes/play';

const RulesRoute = lazy(() => import('@/routes/rules'));
const SimulatorRoute = lazy(() => import('@/routes/simulator'));
const ReplayRoute = lazy(() => import('@/routes/replay'));
const OnlineRoute = lazy(() => import('@/routes/online'));
const RoomRoute = lazy(() => import('@/routes/room'));
const PartyRoute = lazy(() => import('@/routes/party'));
const OnlineReplayRoute = lazy(() => import('@/routes/online-replay'));
const SharedReplayRoute = lazy(() => import('@/routes/shared-replay'));
const ScorecardSetupRoute = lazy(() =>
  import('@/routes/scorecard').then((m) => ({ default: m.ScorecardSetupRoute })),
);
const ScorecardGameRoute = lazy(() =>
  import('@/routes/scorecard').then((m) => ({ default: m.ScorecardGameRoute })),
);
const SavedScorecardRoute = lazy(() =>
  import('@/routes/saved-scorecard').then((m) => ({ default: m.SavedScorecardRoute })),
);
const SharedScorecardRoute = lazy(() =>
  import('@/routes/saved-scorecard').then((m) => ({ default: m.SharedScorecardRoute })),
);

const TITLES: Record<string, string> = {
  play: 'New game',
  rules: 'How to play',
  simulator: 'Simulator',
  replay: 'Replays',
  shared: 'Shared replay',
  online: 'Play online',
  party: 'Join the table',
  scorecard: 'Scorecard',
};

/** Names the tab after the page, and starts each new page at its top for everyone. */
function Navigation() {
  const { pathname } = useLocation();
  const first = useRef(true);
  useEffect(() => {
    const [section, item] = pathname.slice(1).split('/');
    const name = section === 'rooms' ? `Table ${item}` : section === 'play' && item ? 'Game' : TITLES[section];
    document.title = name ? `${name} · Rage` : 'Rage, unofficial fan version';
    if (first.current) {
      first.current = false;
      return;
    }
    // Newer browsers return a promise here, which React would take for a cleanup.
    void window.scrollTo(0, 0);
    // Without this, a screen reader or keyboard stays on a link that is gone.
    const main = document.querySelector('main');
    if (!main) return;
    main.tabIndex = -1;
    main.style.outline = 'none';
    main.focus({ preventScroll: true });
  }, [pathname]);
  return null;
}

function Page() {
  return (
    <>
      <a
        href="#content"
        className="sr-only z-50 rounded-md bg-card px-4 py-2 font-medium focus:not-sr-only focus:absolute focus:top-[max(0.5rem,var(--inset-top))] focus:left-[max(0.5rem,var(--inset-left))]"
        onClick={(e) => {
          e.preventDefault();
          const main = document.querySelector('main');
          if (!main) return;
          main.tabIndex = -1;
          main.focus();
        }}
      >
        Skip to the content
      </a>
      <SiteHeader />
      <AccountBar />
      <Suspense fallback={<p className="p-6">Loading…</p>}>
        <Outlet />
      </Suspense>
      <SiteFooter />
    </>
  );
}

/** Sends finished games to the account's history whenever that may work. */
function HistorySender() {
  const { account, status, client, getToken } = useAccount();
  const { id, kind } = account ?? {};
  const ready = status === 'ready';
  useEffect(() => {
    if (!ready) return;
    remember(id && kind ? { id, kind } : null);
    if (id && kind === 'full') void flush(id, getToken, true);
  }, [ready, id, kind, getToken]);
  useEffect(() => {
    const send = () => {
      if (kind === 'full' && id) void flush(id, getToken);
      // After an outage this tries at once. Otherwise it does nothing.
      if (waiting().length) void client?.start();
    };
    const seen = () => document.visibilityState === 'visible' && send();
    window.addEventListener('online', send);
    document.addEventListener('visibilitychange', seen);
    return () => {
      window.removeEventListener('online', send);
      document.removeEventListener('visibilitychange', seen);
    };
  }, [id, kind, client, getToken]);
  return null;
}

function NotFound() {
  return (
    <main className="gutter mx-auto max-w-lg py-6">
      <h1 className="title text-4xl">There is no page here</h1>
      <p className="mt-2">
        The address may be mistyped.{' '}
        <Link to="/" className="underline underline-offset-4">
          Go to the start page
        </Link>
      </p>
    </main>
  );
}

export function App() {
  const [ready, setReady] = useState(false);
  useEffect(keepFocus, []);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    loadEngine().then(
      () => setReady(true),
      (error) => setProblem(errorText(error)),
    );
  }, []);
  if (problem) {
    return (
      <main className="gutter mx-auto max-w-lg py-6" role="alert">
        <h1 className="title text-4xl">The game did not load</h1>
        <p className="mt-2">Reload the page to try again. {problem}</p>
      </main>
    );
  }
  if (!ready) return <p className="p-6">Loading…</p>;
  return (
    <ErrorBoundary>
      <BrowserRouter basename={import.meta.env.BASE_URL}>
        <OnlineProvider>
          <Routes>
            <Route element={<Page />}>
              <Route index element={<HomeRoute />} />
              <Route path="play" element={<PlayRoute />} />
              <Route path="rules" element={<RulesRoute />} />
              <Route path="simulator" element={<SimulatorRoute />} />
              <Route path="replay" element={<ReplayRoute />} />
              <Route path="replay/:id" element={<OnlineReplayRoute />} />
              <Route path="shared/:token" element={<SharedReplayRoute />} />
              <Route path="online" element={<OnlineRoute />} />
              <Route path="party/:id" element={<PartyRoute />} />
              <Route path="scorecard" element={<ScorecardSetupRoute />} />
              <Route path="scorecard/history/:id" element={<SavedScorecardRoute />} />
              <Route path="scorecard/shared" element={<SharedScorecardRoute />} />
              <Route path="scorecard/:id" element={<ScorecardGameRoute />} />
              <Route path="*" element={<NotFound />} />
            </Route>
            <Route path="play/:id" element={<GameRoute />} />
            <Route
              path="rooms/:code"
              element={
                <Suspense fallback={<p className="p-6">Loading…</p>}>
                  <RoomRoute />
                </Suspense>
              }
            />
          </Routes>
          <Navigation />
          <HistorySender />
          <Bars>
            <MatchBar />
            <HistoryPrompt />
            <PwaUpdatePrompt />
          </Bars>
        </OnlineProvider>
      </BrowserRouter>
    </ErrorBoundary>
  );
}
