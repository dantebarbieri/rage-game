import type { AccountsClient } from '@danteb/accounts-client';

/** Opens the dialog with the links to a table game in the signed-in player's history. */
export async function shareScorecard(client: AccountsClient, historyId: string, opener: HTMLElement) {
  const { openScorecardShareDialog } = await import('@danteb/accounts-client/scorecard-share');
  await openScorecardShareDialog({
    historyId,
    title: 'Rage scorecard',
    request: (path, body, method = 'GET') => client.api(path, { method, ...(body && { body: JSON.stringify(body) }) }),
    opener,
  });
}
