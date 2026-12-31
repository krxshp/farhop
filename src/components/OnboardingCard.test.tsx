import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { resetMockBackend } from "../lib/ipc";
import { ONBOARDING_DISMISSED_KEY } from "../lib/onboarding";
import OnboardingCard from "./OnboardingCard";

afterEach(() => {
  resetMockBackend();
  window.localStorage.clear();
  window.location.hash = "";
});

describe("OnboardingCard", () => {
  it("renders detected clients, discovery counts, and the hotkey", async () => {
    render(<OnboardingCard onDismiss={vi.fn()} onOpenSettings={vi.fn()} />);

    expect(await screen.findByTestId("onboarding-card")).toBeInTheDocument();
    expect(screen.getByText("Remote Desktop Connection")).toBeInTheDocument();
    expect(screen.getAllByText("Installed").length).toBeGreaterThan(0);
    expect(screen.getByText("Not found")).toBeInTheDocument();
    expect(screen.getByTestId("onboarding-discovery")).toHaveTextContent(
      "Tailscale: 1",
    );
    expect(screen.getByTestId("onboarding-discovery")).toHaveTextContent(
      "LAN: 1",
    );
    expect(screen.getByTestId("onboarding-discovery")).toHaveTextContent(
      "SSH Config: 0",
    );
    expect(screen.getByTestId("onboarding-discovery")).toHaveTextContent(
      ".rdp: 0",
    );
    expect(screen.getByTestId("onboarding-hotkey")).toHaveTextContent(
      "Alt+Space",
    );
    expect(
      screen.getByRole("button", { name: "Try Quick Switcher" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Configure Settings" }),
    ).toBeInTheDocument();
  });

  it("opens settings and persists dismissal", async () => {
    const onDismiss = vi.fn();
    const onOpenSettings = vi.fn();
    const { rerender } = render(
      <OnboardingCard onDismiss={onDismiss} onOpenSettings={onOpenSettings} />,
    );

    fireEvent.click(
      await screen.findByRole("button", { name: "Configure Settings" }),
    );
    expect(onOpenSettings).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(window.localStorage.getItem(ONBOARDING_DISMISSED_KEY)).toBe("true");
    expect(screen.queryByTestId("onboarding-card")).not.toBeInTheDocument();

    rerender(
      <OnboardingCard onDismiss={onDismiss} onOpenSettings={onOpenSettings} />,
    );
    expect(screen.queryByTestId("onboarding-card")).not.toBeInTheDocument();
  });
});
