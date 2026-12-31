import { useEffect, useRef, useState } from 'react';
import { Share2 } from 'lucide-react';
import { replayLink, ReplayShareError, type ReplayLink } from '@danteb/accounts-client/replay-share';
import { Button } from '@/components/ui/button';
import { useAccount } from '@/lib/accounts';
import { AccountBusy, ServerError, SignedOut } from '@/lib/server';

type OpenDialog = typeof import('@danteb/accounts-client/share-dialog').openShareDialog;

/** How long to wait before asking again whether a game can be shared. */
const RETRY_MS = 10_000;

/** Reads the player's link. Without an account there is none. */
const linkTo = (localRef: string) => async (token: string | null) => {
  if (!token) throw new SignedOut();
  try {
    return await replayLink({ game: 'rage', localRef, token });
  } catch (error) {
    if (!(error instanceof ReplayShareError)) throw error;
    throw error.status === 503 ? new AccountBusy() : new ServerError(error.status, error.message);
  }
};

/** Turns a finished game into a link anyone can open. Nothing for people who cannot share it. */
export function ShareReplay({ id, ...button }: { id: string } & Pick<React.ComponentProps<typeof Button>, 'size' | 'variant'>) {
  const { account, client, ask } = useAccount();
  const accountId = account?.id;
  /** The link, and the account it is for. */
  const [mine, setMine] = useState<{ account: string; link: ReplayLink } | null>(null);
  const [openDialog, setOpenDialog] = useState<{ open: OpenDialog } | null>(null);
  const [tries, setTries] = useState(0);
  const opener = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    setMine(null);
    if (!accountId) return;
    let current = true;
    let timer = 0;
    void (async () => {
      try {
        const found = await ask(linkTo(id));
        if (found === undefined) return;
        // Before the button shows, so that a tap opens the dialog at once.
        const { openShareDialog } = await import('@danteb/accounts-client/share-dialog');
        if (!current) return;
        setOpenDialog({ open: openShareDialog });
        setMine({ account: accountId, link: found });
      } catch {
        // Without an answer there is no telling whether the button would work.
        if (current) timer = window.setTimeout(() => setTries((n) => n + 1), RETRY_MS);
      }
    })();
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [id, accountId, ask, tries]);

  if (!mine || mine.account !== accountId || !openDialog || !client) return null;

  const share = async () => {
    let now: ReplayLink | undefined = mine.link;
    await openDialog.open({
      game: 'rage',
      localRef: id,
      title: 'Rage replay',
      getToken: (force) => client.getToken('game', force),
      link: mine.link,
      guest: account?.kind === 'guest',
      opener: opener.current,
      onChange: (next) => {
        now = next;
      },
    });
    // Not before it closes, since the focus goes back to the button.
    const next = now === undefined ? null : { ...mine, link: now };
    setMine((held) => (held === mine ? next : held));
  };
  return (
    <Button ref={opener} aria-haspopup="dialog" {...button} onClick={() => void share()}>
      <Share2 aria-hidden /> Share replay
    </Button>
  );
}
