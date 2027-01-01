import { useCallback, useEffect, useRef, useState } from 'react';
import { Check, Cloud, Copy, Link2, Link2Off, Share2 } from 'lucide-react';
import { accountErrorMessage, type AccountsClient, type ManualGame as SavedGame, type ManualClaimLink, type ManualSheet } from '@danteb/accounts-client';
import { copyLink, hasShareSheet, openShareSheet } from '@danteb/accounts-client/replay-share';
import { Button } from '@/components/ui/button';
import { Input, NativeSelect } from '@/components/ui/field';
import { useAccount, useOnline } from '@/lib/accounts';
import { shareScorecard } from '@/lib/share-scorecard';
import { accountSheet, type ManualGame } from '@/lib/scorecard';

/** Waits between tries when Accounts cannot be reached. Tests shorten it. */
export const retryDelays = { ms: [1000, 3000] };

/** Network trouble and server errors are worth another try; anything else is the answer. */
export function retryable(error: unknown): boolean {
  const { status, code } = (error ?? {}) as { status?: number; code?: string };
  if (typeof status === 'number') return status >= 500;
  return code === undefined || code === 'network' || code === 'unavailable';
}

export async function withRetry<T>(run: () => Promise<T>): Promise<T> {
  for (let tries = 0; ; tries++) {
    try {
      return await run();
    } catch (error) {
      if (!retryable(error) || tries >= retryDelays.ms.length) throw error;
      await new Promise((resolve) => setTimeout(resolve, retryDelays.ms[tries]));
    }
  }
}

function problemText(error: unknown): string {
  return retryable(error)
    ? 'Accounts could not be reached. The sheet is still on this device; try again later.'
    : accountErrorMessage(error);
}

type Store = (update: (game: ManualGame) => ManualGame) => void;

const sheetOf = (game: ManualGame) => accountSheet(game) as unknown as ManualSheet;
const keyOf = (game: ManualGame, seat: string | null) => JSON.stringify([accountSheet(game), seat]);

/** The account the sheet can be saved to, or why there is none. Null hides everything. */
function useFullAccount() {
  const { client, account, status } = useAccount();
  const { unreachable } = useOnline();
  if (!client || unreachable || status !== 'ready') return null;
  if (!account) return { state: 'signed-out' as const, client };
  if (account.kind !== 'full') return { state: 'guest' as const, client };
  return { state: 'full' as const, client, accountId: account.id };
}

/** Save a finished sheet to the signed-in account, keep it up to date, and send claim links. */
export function ScorecardAccount({ game, onStore }: { game: ManualGame; onStore: Store }) {
  const who = useFullAccount();
  const finished = !!game.finishedAt;
  const saved = game.account;
  const mine = who?.state === 'full' && saved?.accountId === who.accountId;
  const client = who?.client;
  const accountId = who?.state === 'full' ? who.accountId : null;
  const [seat, setSeat] = useState<string>('');
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState('');
  const [remote, setRemote] = useState<SavedGame | null>(null);
  const failed = useRef<string | null>(null);
  const saving = useRef(false);

  const save = useCallback(
    async (recorderSeat: string | null) => {
      if (!client || !accountId || saving.current) return;
      saving.current = true;
      setBusy(true);
      setProblem('');
      const key = keyOf(game, recorderSeat);
      try {
        const result = await withRetry(() => client.saveManualGame(sheetOf(game), { recorderSeat }));
        failed.current = null;
        setRemote(result.game);
        onStore((now) => {
          const copy = {
            accountId,
            historyId: result.game.id,
            recorderSeat,
            savedAt: new Date().toISOString(),
          };
          const same = keyOf(now, now.account?.recorderSeat ?? recorderSeat) === key;
          return { ...now, account: same ? copy : { ...copy, pending: true } };
        });
      } catch (error) {
        failed.current = key;
        setProblem(problemText(error));
      } finally {
        saving.current = false;
        setBusy(false);
      }
    },
    [client, accountId, game, onStore],
  );

  // An edited sheet goes to the account again; "unchanged" is a fine answer.
  useEffect(() => {
    if (!mine || !saved?.pending || !finished || busy) return;
    if (failed.current === keyOf(game, saved.recorderSeat)) return;
    void save(saved.recorderSeat);
  }, [mine, saved, finished, busy, game, save]);

  // Who has claimed a seat is only in the account.
  const historyId = mine ? saved?.historyId : undefined;
  const refresh = useCallback(async () => {
    if (!client || !historyId) return;
    try {
      setRemote(await withRetry(() => client.getManualGame(game.id)));
    } catch (error) {
      if ((error as { status?: number }).status === 404) {
        // Deleted from the account elsewhere: this device may save it again.
        onStore(({ account: _gone, ...rest }) => rest);
        setRemote(null);
      }
    }
  }, [client, historyId, game.id, onStore]);
  useEffect(() => {
    void refresh();
  }, [refresh]);

  if (!who) return null;
  if (!finished) {
    return saved ? (
      <p className="text-sm text-muted-foreground">Saved to your account. Finish the sheet and the account follows.</p>
    ) : null;
  }

  return (
    <section aria-labelledby="account-save" className="space-y-3 rounded-xl border bg-card p-4">
      <h2 id="account-save" className="flex items-center gap-2 title text-2xl">
        <Cloud aria-hidden className="size-5" /> Your account
      </h2>
      {who.state === 'signed-out' && (
        <p className="text-sm">
          Sign in to keep this game in your history.{' '}
          <Button asChild size="sm" variant="outline">
            <a href={who.client.loginUrl('login')}>Sign in</a>
          </Button>
        </p>
      )}
      {who.state === 'guest' && (
        <p className="text-sm">
          Guests do not keep a history.{' '}
          <Button asChild size="sm" variant="outline">
            <a href={who.client.loginUrl('upgrade')}>Save your account first</a>
          </Button>
        </p>
      )}
      {who.state === 'full' && saved && !mine && (
        <p className="text-sm text-muted-foreground">This sheet was saved to a different account.</p>
      )}
      {who.state === 'full' && !saved && (
        <div className="flex flex-wrap items-end gap-2">
          <label className="space-y-1.5">
            <span className="block text-sm font-medium">I was</span>
            <NativeSelect value={seat} onChange={(e) => setSeat(e.target.value)}>
              <option value="">Only keeping score</option>
              {game.players.map((p) => (
                <option key={p.seatId} value={p.seatId}>
                  {p.name}
                </option>
              ))}
            </NativeSelect>
          </label>
          <Button disabled={busy} onClick={() => void save(seat || null)}>
            Save to my account
          </Button>
        </div>
      )}
      {mine && saved && (
        <>
          <p role="status" className="flex items-center gap-1 text-sm">
            {saved.pending ? (
              busy ? 'Saving your changes…' : 'Changes not saved to your account yet.'
            ) : (
              <>
                <Check aria-hidden className="size-4" /> Saved to your account
                {saved.recorderSeat && `, as ${game.players.find((p) => p.seatId === saved.recorderSeat)?.name}`}.
              </>
            )}
          </p>
          {saved.pending && !busy && problem && (
            <Button size="sm" variant="outline" onClick={() => void save(saved.recorderSeat)}>
              Try again
            </Button>
          )}
          <div className="space-y-2 border-t pt-3">
            <p className="text-sm text-muted-foreground">
              Share the scorecard to look at, or send one link where every player picks their name and keeps the game.
            </p>
            <Button
              size="sm"
              variant="outline"
              onClick={(e) => void shareScorecard(who.client, saved.historyId, e.currentTarget).then(refresh)}
            >
              <Share2 /> Share
            </Button>
          </div>
          <ClaimLinks client={who.client} game={game} remote={remote} onChange={refresh} />
        </>
      )}
      {problem && (
        <p role="alert" className="text-sm text-destructive">
          {problem}
        </p>
      )}
    </section>
  );
}

const STATUS: Record<string, string> = {
  recorder: 'You',
  claimed: 'In their history',
  link_pending: 'Link sent',
  open: 'No link yet',
};

function ClaimLinks({
  client,
  game,
  remote,
  onChange,
}: {
  client: AccountsClient;
  game: ManualGame;
  remote: SavedGame | null;
  onChange: () => Promise<void>;
}) {
  const [links, setLinks] = useState<ManualClaimLink[]>([]);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState('');
  const [problem, setProblem] = useState('');
  const fields = useRef<Record<string, HTMLInputElement | null>>({});

  const act = async (run: () => Promise<void>) => {
    setBusy(true);
    setNote('');
    setProblem('');
    try {
      await run();
    } catch (error) {
      setProblem(problemText(error));
    }
    setBusy(false);
    void onChange();
  };
  const make = () =>
    act(async () => {
      const { links: made } = await withRetry(() => client.createClaimLinks(game.id));
      setLinks(made);
      if (made.length === 0) setNote('Every other seat already has its player.');
    });
  const revoke = (seatId: string) =>
    act(async () => {
      await withRetry(() => client.revokeClaimLinks(game.id, [seatId]));
      setLinks((all) => all.filter((l) => l.seat_id !== seatId));
      setNote('That link no longer works.');
    });
  const copy = async (link: ManualClaimLink) => {
    const copied = await copyLink(link.url, fields.current[link.seat_id]);
    setNote(copied ? `Link for ${link.name} copied.` : 'The link is selected, so you can copy it yourself.');
  };
  const send = async (link: ManualClaimLink) => {
    if (!(await openShareSheet(link.url, `Rage game for ${link.name}`))) await copy(link);
  };
  const sheet = hasShareSheet();
  const pending = remote?.players.filter((p) => p.status === 'link_pending' && !links.some((l) => l.seat_id === p.seat_id)) ?? [];

  return (
    <div className="space-y-3 border-t pt-3">
      {remote && (
        <ul aria-label="Players" className="space-y-1 text-sm">
          {remote.players.map((p) => (
            <li key={p.seat_id} className="flex justify-between gap-4">
              <span>{p.name}</span>
              <span className="text-muted-foreground">
                {p.status === 'claimed' && p.account?.name ? `Claimed by ${p.account.name}` : STATUS[p.status]}
              </span>
            </li>
          ))}
        </ul>
      )}
      <p className="text-sm text-muted-foreground">
        Each link lets one player add this game to their own history. Links work once, for 30 days.
      </p>
      <Button variant="outline" disabled={busy} onClick={() => void make()}>
        <Link2 aria-hidden /> Send links to the other players
      </Button>
      {links.length > 0 && (
        <ul className="space-y-3">
          {links.map((link) => (
            <li key={link.seat_id} className="space-y-1.5">
              <label className="block text-sm font-medium">
                Link for {link.name}
                <Input
                  ref={(el) => {
                    fields.current[link.seat_id] = el;
                  }}
                  className="mt-1"
                  readOnly
                  value={link.url}
                  onFocus={(e) => e.target.setSelectionRange(0, e.target.value.length)}
                />
              </label>
              <div className="flex flex-wrap gap-2">
                {sheet && (
                  <Button size="sm" onClick={() => void send(link)}>
                    <Share2 aria-hidden /> Send
                  </Button>
                )}
                <Button size="sm" variant={sheet ? 'outline' : 'default'} onClick={() => void copy(link)}>
                  <Copy aria-hidden /> Copy
                </Button>
                <Button size="sm" variant="ghost" disabled={busy} onClick={() => void revoke(link.seat_id)}>
                  <Link2Off aria-hidden /> Turn off
                </Button>
              </div>
            </li>
          ))}
        </ul>
      )}
      {pending.length > 0 && (
        <ul className="space-y-1 text-sm">
          {pending.map((p) => (
            <li key={p.seat_id} className="flex items-center justify-between gap-2">
              <span>{p.name} has a link from before.</span>
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => void revoke(p.seat_id)}>
                <Link2Off aria-hidden /> Turn off {p.name}’s link
              </Button>
            </li>
          ))}
        </ul>
      )}
      <p role="status" className="text-sm empty:hidden">
        {note}
      </p>
      {problem && (
        <p role="alert" className="text-sm text-destructive">
          {problem}
        </p>
      )}
    </div>
  );
}

/**
 * Deletes a sheet from this device, and from the account if it was saved there and the
 * player says so. Resolves false, keeping the sheet, when they cancel or the account refuses.
 */
export function useDeleteSheet() {
  const { client, account } = useAccount();
  const [problem, setProblem] = useState('');
  const remove = useCallback(
    async (game: ManualGame): Promise<boolean> => {
      setProblem('');
      if (!window.confirm('Delete this score sheet?')) return false;
      const saved = game.account;
      if (!saved) return true;
      const canReach = !!client && account?.kind === 'full' && account.id === saved.accountId;
      if (!canReach) {
        return window.confirm('It stays in the account it was saved to. Delete it from this device anyway?');
      }
      if (!window.confirm('Also delete it from your account, and from every player’s history?')) return true;
      try {
        await withRetry(() => client.deleteManualGame(game.id));
        return true;
      } catch (error) {
        setProblem(problemText(error));
        return false;
      }
    },
    [client, account],
  );
  return { remove, problem };
}
