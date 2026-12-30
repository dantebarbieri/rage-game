import { useSyncExternalStore } from 'react';
import { Button } from '@/components/ui/button';
import { useAccount } from '@/lib/accounts';
import { flush, settle, subscribe, unclaimed } from '@/lib/local-history';

/** Asks before giving an account games that somebody else may have played here. */
export function HistoryPrompt() {
  const { account, status, getToken } = useAccount();
  const count = useSyncExternalStore(subscribe, unclaimed);
  if (!count || status !== 'ready' || account?.kind !== 'full') return null;
  return (
    <div
      role="status"
      className="flex w-full flex-wrap items-center gap-2 rounded-lg border bg-card px-3 py-2 shadow-lg sm:w-auto"
    >
      <span className="min-w-24 flex-1 text-sm">
        {count === 1 ? 'Add the game finished here to your history?' : `Add ${count} games finished here to your history?`}
      </span>
      <Button
        size="sm"
        onClick={() => {
          settle(account.id);
          void flush(account.id, getToken, true);
        }}
      >
        Add
      </Button>
      <Button size="sm" variant="ghost" onClick={() => settle(null)}>
        Don’t add
      </Button>
    </div>
  );
}
