import { expect, test } from '@playwright/test';
import { main } from './helpers';

test('the quiz explains every trick', async ({ page }) => {
  await page.goto('./rules');
  await expect(page.getByText('unofficial fan project').first()).toBeVisible();
  const quiz = page.locator('[data-lesson=tricks]');
  await quiz.getByRole('listitem').nth(3).getByRole('button').click();
  await expect(quiz).toContainText('Not that one.');
  for (const winner of [1, 2, 2, 1]) {
    await quiz.getByRole('listitem').nth(winner).getByRole('button').click();
    await expect(quiz).toContainText('Right!');
    await quiz.getByRole('button', { name: /^(Next trick|Start over)$/ }).click();
  }
  await expect(quiz).toContainText('Trick 1 of 4');
});

test('the lesson is a real round with a word for every step', async ({ page }) => {
  await page.goto('./rules');
  const lesson = page.locator('[data-lesson=first_round]');
  const coach = lesson.locator('[data-part=coach]');
  await expect(coach).toContainText('A bid of 1 looks right here.');
  await lesson.getByRole('group', { name: 'Your bid' }).getByRole('button', { name: 'Bid 1' }).click();
  await main(page, 'Bid 1').click();
  const end = lesson.getByRole('button', { name: 'Try again' });
  while (!(await end.isVisible())) {
    const go = lesson.getByRole('button', { name: 'Go on' });
    const cards = lesson.locator('.hand-card[data-state=playable]');
    if (await go.isVisible()) await go.click();
    else if (await cards.count()) {
      await expect(coach).toBeVisible();
      const trump = cards.and(page.locator('[data-card="12R"]'));
      await ((await trump.count()) ? trump : cards.first()).click({ position: { x: 12, y: 24 } });
      await main(page, 'Play').click();
    } else await page.waitForTimeout(50);
  }
  await expect(lesson).toContainText(/ready for a real game|takes some practice/);
  await end.click();
  await expect(lesson.locator('.hand-card')).toHaveCount(3);
});
