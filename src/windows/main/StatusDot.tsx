import { statusDotTone } from "../../lib/search";
import type { OnlineStatus } from "../../lib/types";

export function StatusDot({ status }: { status: OnlineStatus }) {
  const tone = statusDotTone(status);
  const className =
    tone === "online"
      ? "bg-emerald-500"
      : tone === "offline"
        ? "bg-slate-400"
        : "border border-slate-400 bg-transparent";
  return (
    <span
      className={`inline-block h-2 w-2 shrink-0 rounded-full ${className}`}
      title={tone}
      aria-label={tone}
    />
  );
}
