import { expect, test } from "@playwright/test";
import { openQuickSwitcher, SEARCH_NAME } from "./helpers";

test.describe("Quick Switcher", () => {
  test.beforeEach(async ({ page }) => {
    await openQuickSwitcher(page);
  });

  test("renders the #quick route, auto-focuses search, and lists synthetic machines", async ({
    page,
  }) => {
    const search = page.getByRole("combobox", { name: SEARCH_NAME });
    await expect(search).toBeFocused();
    await expect(
      page.getByRole("listbox", { name: "Matching devices" }),
    ).toBeVisible();
    await expect(
      page.getByRole("option", { name: /workstation/i }),
    ).toBeVisible();
    await expect(
      page.getByRole("option", { name: /mac-studio/i }),
    ).toBeVisible();
    await expect(
      page.getByRole("option", { name: /homelab-vm/i }),
    ).toBeVisible();
    await expect(page.getByText("100.64.0.10")).toBeVisible();
    await expect(page.getByText("192.0.2.25")).toBeVisible();
  });

  test("fuzzy filters synthetic machines as the query changes", async ({
    page,
  }) => {
    const search = page.getByRole("combobox", { name: SEARCH_NAME });
    await search.fill("mac");
    await expect(
      page.getByRole("option", { name: /mac-studio/i }),
    ).toBeVisible();
    await expect(
      page.getByRole("option", { name: /workstation/i }),
    ).toHaveCount(0);
    await expect(page.getByRole("option", { name: /homelab-vm/i })).toHaveCount(
      0,
    );
  });

  test("moves selection with ArrowDown and ArrowUp, then launches with Enter", async ({
    page,
  }) => {
    const search = page.getByRole("combobox", { name: SEARCH_NAME });
    const options = page.getByRole("option");
    await expect(options.first()).toHaveAttribute("aria-selected", "true");

    await search.press("ArrowDown");
    await expect(options.nth(1)).toHaveAttribute("aria-selected", "true");

    await search.press("ArrowUp");
    await expect(options.first()).toHaveAttribute("aria-selected", "true");

    await search.press("Enter");
    await expect(page.locator("html")).toHaveAttribute(
      "data-quick-switcher-hidden",
      "true",
    );
  });

  test("opens the Action Palette with Control+k", async ({ page }) => {
    const search = page.getByRole("combobox", { name: SEARCH_NAME });
    await search.press("Control+k");
    await expect(page.getByTestId("action-palette")).toBeVisible();
    await expect(
      page.getByRole("listbox", { name: "Device actions" }),
    ).toBeVisible();
    await expect(
      page.getByRole("option", { name: /Copy Address/i }),
    ).toBeVisible();
  });

  test("shows a direct-connect row for ssh://alex@192.0.2.50", async ({
    page,
  }) => {
    const search = page.getByRole("combobox", { name: SEARCH_NAME });
    await search.fill("ssh://alex@192.0.2.50");
    await expect(
      page.getByRole("option", { name: /Connect to alex@192.0.2.50/i }),
    ).toBeVisible();
    await search.press("Enter");
    await expect(page.locator("html")).toHaveAttribute(
      "data-quick-switcher-hidden",
      "true",
    );
  });

  test("Escape closes the palette, then clears the query, then triggers hide", async ({
    page,
  }) => {
    const search = page.getByRole("combobox", { name: SEARCH_NAME });
    await search.fill("mac");
    await search.press("Control+k");
    await expect(page.getByTestId("action-palette")).toBeVisible();

    await search.press("Escape");
    await expect(page.getByTestId("action-palette")).toHaveCount(0);
    await expect(search).toHaveValue("mac");

    await search.press("Escape");
    await expect(search).toHaveValue("");
    await expect(page.locator("html")).not.toHaveAttribute(
      "data-quick-switcher-hidden",
      "true",
    );

    await search.press("Escape");
    await expect(page.locator("html")).toHaveAttribute(
      "data-quick-switcher-hidden",
      "true",
    );
  });

  test("exposes combobox, listbox, and option ARIA roles", async ({ page }) => {
    const search = page.getByRole("combobox", { name: SEARCH_NAME });
    await expect(search).toHaveAttribute(
      "aria-controls",
      "quick-switcher-list",
    );
    await expect(search).toHaveAttribute("aria-expanded", "true");
    await expect(
      page.getByRole("listbox", { name: "Matching devices" }),
    ).toHaveAttribute("id", "quick-switcher-list");
    expect(await page.getByRole("option").count()).toBeGreaterThan(0);
    await expect(
      page.getByRole("region", { name: "Quick Switcher" }),
    ).toBeVisible();
  });
});
