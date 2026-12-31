import type { AppEventMap } from "./types";

type EventName = keyof AppEventMap;

type Handler<K extends EventName> = (payload: AppEventMap[K]) => void;

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

const mockListeners = new Map<string, Set<(payload: unknown) => void>>();

export function dispatchMockAppEvent<K extends EventName>(
  event: K,
  payload: AppEventMap[K],
): void {
  const listeners = mockListeners.get(event);
  if (!listeners) {
    return;
  }
  for (const listener of listeners) {
    listener(payload);
  }
}

export async function subscribeAppEvents(handlers: {
  [K in EventName]?: Handler<K>;
}): Promise<() => void> {
  if (!isTauriRuntime()) {
    const unsubscribers: Array<() => void> = [];
    for (const [event, handler] of Object.entries(handlers) as Array<
      [EventName, Handler<EventName> | undefined]
    >) {
      if (!handler) {
        continue;
      }
      const wrapped = (payload: unknown) => {
        handler(payload as AppEventMap[typeof event]);
      };
      const bucket = mockListeners.get(event) ?? new Set();
      bucket.add(wrapped);
      mockListeners.set(event, bucket);
      unsubscribers.push(() => {
        bucket.delete(wrapped);
      });
    }
    return () => {
      for (const unsubscribe of unsubscribers) {
        unsubscribe();
      }
    };
  }

  const { listen } = await import("@tauri-apps/api/event");
  const unlisteners = await Promise.all(
    (Object.entries(handlers) as Array<[EventName, Handler<EventName>]>).map(
      async ([event, handler]) =>
        listen(event, (message) => {
          handler(message.payload as AppEventMap[typeof event]);
        }),
    ),
  );
  return () => {
    for (const unlisten of unlisteners) {
      unlisten();
    }
  };
}
