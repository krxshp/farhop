import { expect, type Page } from "@playwright/test";

export const SEARCH_NAME = "Search devices or enter a connection target";

export async function openQuickSwitcher(page: Page): Promise<void> {
  await page.goto("/#quick");
  const search = page.getByRole("combobox", { name: SEARCH_NAME });
  await expect(search).toBeVisible();
  await expect(
    page.getByRole("option", { name: /workstation/i }),
  ).toBeVisible();
}

export async function openMainWindow(page: Page): Promise<void> {
  await page.goto("/#main");
  await page.evaluate(() => {
    window.localStorage.clear();
  });
  await page.reload();
  await expect(page.getByTestId("main-window")).toBeVisible();
  await expect(
    page.getByRole("option", { name: /workstation/i }),
  ).toBeVisible();
}
