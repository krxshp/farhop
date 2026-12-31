import { expect, test } from "@playwright/test";
import { openMainWindow } from "./helpers";

test.describe("Main Window", () => {
  test.beforeEach(async ({ page }) => {
    await openMainWindow(page);
  });

  test("renders the #main route as a three-pane layout", async ({ page }) => {
    await expect(
      page.getByRole("navigation", { name: "Machine library" }),
    ).toBeVisible();
    await expect(page.getByRole("main")).toBeVisible();
    await expect(page.getByRole("listbox", { name: "Devices" })).toBeVisible();
    await page.getByRole("option", { name: /workstation/i }).click();
    await expect(
      page.getByRole("complementary", { name: "Device inspector" }),
    ).toBeVisible();
  });

  test("filters by sidebar All, Pinned, Recents, Tailscale, and Tags", async ({
    page,
  }) => {
    await page.getByRole("button", { name: "Pinned" }).click();
    await expect(
      page.getByRole("option", { name: /workstation/i }),
    ).toBeVisible();
    await expect(
      page.getByRole("option", { name: /mac-studio/i }),
    ).toBeVisible();
    await expect(page.getByRole("option", { name: /homelab-vm/i })).toHaveCount(
      0,
    );

    await page.getByRole("button", { name: "All Machines" }).click();
    await expect(
      page.getByRole("option", { name: /homelab-vm/i }),
    ).toBeVisible();

    await page.getByRole("button", { name: "Recents" }).click();
    await expect(page.getByTestId("recents-list")).toBeVisible();
    await expect(page.getByTestId("sidebar-recents")).toBeVisible();
    await expect(page.getByText("workstation").first()).toBeVisible();

    await page.getByRole("button", { name: "All Machines" }).click();
    await page.getByRole("button", { name: "Tailscale" }).click();
    await expect(
      page.getByRole("option", { name: /workstation/i }),
    ).toBeVisible();
    await expect(page.getByRole("option", { name: /mac-studio/i })).toHaveCount(
      0,
    );
    await expect(page.getByRole("option", { name: /homelab-vm/i })).toHaveCount(
      0,
    );

    await page.getByRole("button", { name: "gpu" }).click();
    await expect(
      page.getByRole("option", { name: /mac-studio/i }),
    ).toBeVisible();
    await expect(
      page.getByRole("option", { name: /workstation/i }),
    ).toHaveCount(0);
  });

  test("inspects selected device endpoints and addresses", async ({ page }) => {
    await page.getByRole("option", { name: /workstation/i }).click();
    const inspector = page.getByRole("complementary", {
      name: "Device inspector",
    });
    await expect(inspector).toBeVisible();
    await expect(
      inspector.getByRole("heading", { name: "Addresses" }),
    ).toBeVisible();
    await expect(inspector.getByText("100.64.0.10").first()).toBeVisible();
    await expect(
      inspector.getByRole("heading", { name: "Endpoints" }),
    ).toBeVisible();
    await expect(inspector.getByText("RDP").first()).toBeVisible();
    await expect(inspector.getByText("Tailscale").first()).toBeVisible();
  });

  test("opens the Add Device modal and creates a synthetic device", async ({
    page,
  }) => {
    await page.getByRole("button", { name: "Add Device", exact: true }).click();
    const dialog = page.getByRole("dialog", { name: "Add Device" });
    await expect(dialog).toBeVisible();
    await dialog.getByLabel("Display Name").fill("lab-nas");
    await dialog.getByLabel("Nickname").fill("lab-nas");
    await dialog.getByLabel("RDP Host").fill("192.0.2.80");
    await dialog.getByRole("button", { name: "Save Device" }).click();
    await expect(dialog).toHaveCount(0);
    await expect(page.getByRole("option", { name: /lab-nas/i })).toBeVisible();
    await expect(page.getByText("192.0.2.80")).toBeVisible();
  });

  test("toggles light and dark themes in Settings", async ({ page }) => {
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    await expect(page.getByTestId("settings-view")).toBeVisible();
    const theme = page.getByLabel("Theme");

    await theme.selectOption("light");
    await expect(page.locator("html")).toHaveClass(/light/);
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");

    await theme.selectOption("dark");
    await expect(page.locator("html")).toHaveClass(/dark/);
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  });

  test("shows the onboarding card and dismisses it", async ({ page }) => {
    const card = page.getByTestId("onboarding-card");
    await expect(card).toBeVisible();
    await expect(
      page.getByRole("heading", { name: "Your machines are ready to hop" }),
    ).toBeVisible();
    await expect(page.getByTestId("onboarding-hotkey")).toContainText(
      "Alt+Space",
    );
    await card.getByRole("button", { name: "Dismiss" }).click();
    await expect(card).toHaveCount(0);
    await page.reload();
    await expect(page.getByTestId("main-window")).toBeVisible();
    await expect(page.getByTestId("onboarding-card")).toHaveCount(0);
  });

  test("supports keyboard navigation and ARIA landmarks", async ({ page }) => {
    await expect(
      page.getByRole("navigation", { name: "Machine library" }),
    ).toBeVisible();
    await expect(page.getByRole("main")).toBeVisible();
    await expect(page.getByRole("listbox", { name: "Devices" })).toBeVisible();
    await expect(
      page.getByRole("searchbox", { name: "Search machines" }),
    ).toBeVisible();

    await page.getByRole("listbox", { name: "Devices" }).focus();
    await page.keyboard.press("/");
    await expect(
      page.getByRole("searchbox", { name: "Search machines" }),
    ).toBeFocused();

    await page.getByRole("listbox", { name: "Devices" }).focus();
    await page.keyboard.press("ArrowDown");
    await expect(
      page
        .getByRole("option", { name: /workstation|homelab-vm|mac-studio/i })
        .first(),
    ).toBeVisible();

    await page.keyboard.press("Control+n");
    await expect(
      page.getByRole("dialog", { name: "Add Device" }),
    ).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog", { name: "Add Device" })).toHaveCount(
      0,
    );
  });
});
