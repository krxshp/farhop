import { render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { persistOnboardingDismissed } from "./lib/onboarding";
import { resetMockBackend } from "./lib/ipc";
import App from "./App";

beforeEach(() => {
  resetMockBackend();
  persistOnboardingDismissed();
});

afterEach(() => {
  window.location.hash = "";
  window.localStorage.clear();
  resetMockBackend();
});

describe("App", () => {
  it("renders the Main Window machine library", async () => {
    window.location.hash = "#main";
    render(<App />);

    expect(
      await screen.findByRole("heading", { name: "Machines" }),
    ).toBeInTheDocument();
    expect(await screen.findByText("workstation")).toBeInTheDocument();
    expect(
      screen.getByRole("navigation", { name: "Machine library" }),
    ).toBeInTheDocument();
  });

  it("renders the quick switcher shell", async () => {
    window.location.hash = "#quick";
    render(<App />);

    expect(
      screen.getByRole("combobox", {
        name: "Search devices or enter a connection target",
      }),
    ).toBeInTheDocument();
    expect(await screen.findByText("workstation")).toBeInTheDocument();
  });
});
