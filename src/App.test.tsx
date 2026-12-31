import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import App from "./App";

afterEach(() => {
  window.location.hash = "";
});

describe("App", () => {
  it("renders the main shell with the Farhop title, tagline, and ping status", async () => {
    window.location.hash = "#main";
    render(<App />);

    expect(screen.getByRole("heading", { name: "Farhop" })).toBeInTheDocument();
    expect(
      screen.getByText("Every machine you own, one hop away."),
    ).toBeInTheDocument();
    expect(await screen.findByTestId("ping-status")).toHaveTextContent(
      "App 0.1.0, core 0.1.0",
    );
  });

  it("renders the quick switcher shell", async () => {
    window.location.hash = "#quick";
    render(<App />);

    expect(screen.getByText("Quick Switcher")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Farhop" })).toBeInTheDocument();
    expect(await screen.findByTestId("ping-status")).toHaveTextContent(
      "App 0.1.0, core 0.1.0",
    );
  });
});
