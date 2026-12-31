export type PingResponse = {
  appVersion: string;
  coreVersion: string;
};

export const MOCK_PING: PingResponse = {
  appVersion: "0.1.0",
  coreVersion: "0.1.0",
};

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function ping(): Promise<PingResponse> {
  if (!isTauriRuntime()) {
    return MOCK_PING;
  }

  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<PingResponse>("ping");
}
