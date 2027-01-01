import { useEffect, useState, type ReactNode } from 'react';
import { Link, useLocation, useParams } from 'react-router-dom';
import { Share2 } from 'lucide-react';
import { accountErrorMessage, type HistoryDetail } from '@danteb/accounts-client';
import { hideFromSearch } from '@danteb/accounts-client/replay-share';
import { sharedScorecard } from '@danteb/accounts-client/scorecard-share';
import { ScoreSheet } from '@/components/game/results';
import { HISTORY } from '@/components/site-header';
import { Button } from '@/components/ui/button';
import { useAccount, useOnline } from '@/lib/accounts';
import { ruleInfo } from '@/lib/engine';
import { rulesName } from '@/lib/rules-text';
import { listScorecards, sheetView } from '@/lib/scorecard';
import { shareScorecard } from '@/lib/share-scorecard';

type SavedSheet = NonNullable<HistoryDetail['manual']>;

interface Card {
  sheet: SavedSheet;
  endedAt: string;
  /** Who kept score, where that is known. */
  by: string | null;
}
type State =
  | { kind: 'loading' }
  | { kind: 'ready'; card: Card }
  | { kind: 'gone' }
  | { kind: 'problem'; text: string };

/** The settings in words, or null if the sheet has none that this page knows. */
function rulesOf(details: SavedSheet['details']): string | null {
  if (!details) return null;
  try {
    return rulesName(ruleInfo(details).rules);
  } catch {
    return null;
  }
}

/** Loads a scorecard, again when `key` changes. Without a key it waits. */
function useCard(key: string | null, load: () => Promise<Card | null>, goneCode: string): [State, () => void] {
  const [state, setState] = useState<State>({ kind: 'loading' });
  const [tries, setTries] = useState(0);
  useEffect(() => {
    setState({ kind: 'loading' });
    if (key === null) return;
    let current = true;
    load().then(
      (card) => current && setState(card ? { kind: 'ready', card } : { kind: 'gone' }),
      (error: unknown) => {
        if (!current) return;
        const gone = (error as { code?: string } | null)?.code === goneCode;
        setState(gone ? { kind: 'gone' } : { kind: 'problem', text: accountErrorMessage(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [key, tries]);
  return [state, () => setTries((n) => n + 1)];
}

function SheetPage({
  title,
  state,
  gone,
  onRetry,
  children,
}: {
  title: string;
  state: State;
  gone: string;
  onRetry: () => void;
  children?: ReactNode;
}) {
  const card = state.kind === 'ready' ? state.card : null;
  const rules = card && rulesOf(card.sheet.details);
  return (
    <main className="mx-auto max-w-3xl space-y-5 gutter py-6">
      <div className="space-y-1">
        <h1 className="title text-4xl wrap-anywhere">{title}</h1>
        {card && (
          <p className="text-sm text-muted-foreground">
            Played with real cards on {new Date(card.endedAt).toLocaleDateString(undefined, { dateStyle: 'medium' })}
            {card.by && `, scored by ${card.by}`}.{rules && ` Rules: ${rules}.`}
          </p>
        )}
      </div>
      {state.kind === 'loading' && <p role="status">Loading…</p>}
      {state.kind === 'gone' && <p role="alert">{gone}</p>}
      {state.kind === 'problem' && <p role="alert">{state.text}</p>}
      {card && (
        <div className="rounded-xl border bg-card p-4 max-[374px]:p-1.5">
          <ScoreSheet view={sheetView(card.sheet.players, card.sheet.rounds)} />
          {sheetView(card.sheet.players, card.sheet.rounds).results.map((round, i) =>
            round.some((r) => r.bid !== null) ? (
              <details key={i}>
                <summary>Round {i + 1} details</summary>
                {round.map((r, j) => (
                  <p key={j}>
                    {card.sheet.players[j].name}: {r.points} points
                    {r.bid !== null && ` (bid ${r.bid}, won ${r.tricks}, Bonus ${r.bonus}, Mad ${r.mad}, challenge points ${r.challenge_points})`}
                  </p>
                ))}
              </details>
            ) : null,
          )}
        </div>
      )}
      <div className="flex flex-wrap gap-2">
        {state.kind === 'problem' && <Button onClick={onRetry}>Try again</Button>}
        {children}
      </div>
    </main>
  );
}

/** A table game in the signed-in player's history. */
export function SavedScorecardRoute() {
  const { id = '' } = useParams();
  const { client, account, status } = useAccount();
  const { meta, unreachable, retry } = useOnline();
  const load = async () => {
    const entry = await client!.getHistoryEntry(id);
    return entry.manual && { sheet: entry.manual, endedAt: entry.ended_at, by: entry.recorded_by?.name ?? null };
  };
  const [loaded, reload] = useCard(client && account ? `${account.id} ${id}` : null, load, 'not_found');
  const signedOut = status === 'ready' && !account;
  const down = unreachable || status === 'unavailable' || (!!meta && !meta.accounts);
  const state: State = account
    ? loaded
    : signedOut
      ? { kind: 'problem', text: 'Sign in to see this game.' }
      : down
        ? { kind: 'problem', text: 'Accounts cannot be reached right now.' }
        : { kind: 'loading' };
  // The sheet it was saved from, if that is on this device.
  const sheet = listScorecards().find((g) => g.account?.historyId === id && g.account.accountId === account?.id);
  return (
    <SheetPage
      title="Scorecard"
      state={state}
      gone="This game is not in your history. It may have been deleted, or added to another account."
      onRetry={account ? reload : () => (client ? void client.start() : retry())}
    >
      {signedOut && client && (
        <Button asChild>
          <a href={client.loginUrl('login')}>Sign in</a>
        </Button>
      )}
      {client && state.kind === 'ready' && (
        <Button onClick={(e) => void shareScorecard(client, id, e.currentTarget)}>
          <Share2 /> Share
        </Button>
      )}
      {sheet && (
        <Button asChild variant="outline">
          <Link to={`/scorecard/${sheet.id}`}>Change the scores</Link>
        </Button>
      )}
      <Button asChild variant="outline">
        <a href={HISTORY}>Your game history</a>
      </Button>
    </SheetPage>
  );
}

/** A table game someone made public. Needs no account and asks for none. */
export function SharedScorecardRoute() {
  // After the #, so that it reaches no server on the way here.
  const token = useLocation().hash.slice(1);
  const [by, setBy] = useState('');
  useEffect(hideFromSearch, []);
  const load = async () => {
    if (!token) return null;
    const shared = await sharedScorecard(token);
    setBy(shared.shared_by.name);
    return shared.game === 'rage' ? { sheet: shared.manual, endedAt: shared.ended_at, by: null } : null;
  };
  const [state, retry] = useCard(token, load, 'share_link_invalid');
  const title =
    state.kind === 'gone'
      ? 'This link does not work any more'
      : state.kind === 'ready'
        ? `A game shared by ${by}`
        : 'Shared scorecard';
  return (
    <SheetPage
      title={title}
      state={state}
      gone="The person who shared this scorecard may have stopped sharing it, or part of the link is missing. Ask them for a new link."
      onRetry={retry}
    >
      {state.kind === 'ready' && (
        <p className="w-full text-sm text-muted-foreground">Names of other people are hidden.</p>
      )}
      <Button asChild variant="outline">
        <Link to="/">See the game</Link>
      </Button>
    </SheetPage>
  );
}
