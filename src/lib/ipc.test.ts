import { describe, expect, it } from "vitest";
import { MOCK_PING, ping } from "./ipc";

describe("ping", () => {
  it("returns a deterministic mock outside Tauri", async () => {
    await expect(ping()).resolves.toEqual(MOCK_PING);
  });
});
