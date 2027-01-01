import type { AccountsClient } from '@danteb/accounts-client';
import type { Review } from '@/types';

/** Only available from a private replay or a receipt for the account's own save. */
export async function recordReview(client: AccountsClient | null, ref: string, ownerSeat: number | undefined,
  seat: number, { decisions, estimate }: Review) {
  if (!client || seat !== ownerSeat || !estimate || !decisions.length ||
      !/^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/i.test(ref)) return;
  const { rating, lower, upper } = estimate;
  try {
    await client.api(`/v1/me/reviews/rage/${ref}`, {
      method: 'PUT',
      body: JSON.stringify({ seat, version: 'rage-playout-1', decisions: decisions.length, rating, lower, upper }),
    });
  } catch { /* Trend storage is optional. */ }
}
