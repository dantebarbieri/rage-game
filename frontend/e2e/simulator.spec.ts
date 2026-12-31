import { expect, test } from '@playwright/test';
import { axe } from './axe';

test('a batch runs, with numbers for every bot and any game to watch', async ({ page }) => {
  await page.goto('./simulator');
  await page.getByText('Challenges', { exact: true }).click();
  await page.getByLabel(/^Games/).fill('20');
  for (const i of [0, 1]) await page.getByRole('combobox', { name: new RegExp(`${i + 1}`) }).first().selectOption('Steady');
  await page.getByRole('button', { name: 'Run' }).click();
  await expect(page.getByText(/^20 of 20 games/)).toBeVisible({ timeout: 90_000 });
  const table = page.getByRole('region', { name: 'Results per bot' });
  await expect(table.getByRole('row')).toHaveCount(5);
  await expect(table.getByRole('columnheader', { name: 'Rules broken' })).toBeVisible();
  await axe(page, 'results');
  await page.getByRole('button', { name: /^3 / }).click();
  await expect(page.getByRole('heading', { name: 'Replay' })).toBeVisible();
  await expect(page.getByRole('region', { name: /hand$/ })).toHaveCount(4);
});
