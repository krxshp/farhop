import type { ReactNode } from "react";
import type { OsHint, Protocol } from "../../lib/types";

type IconProps = {
  className?: string;
};

function Svg({ className, children }: IconProps & { children: ReactNode }) {
  return (
    <svg
      viewBox="0 0 16 16"
      fill="none"
      aria-hidden="true"
      className={className ?? "h-4 w-4"}
    >
      {children}
    </svg>
  );
}

export function OsIcon({
  os,
  className,
}: {
  os: OsHint | null;
  className?: string;
}) {
  if (os === "windows") {
    return (
      <Svg className={className}>
        <path
          d="M2 3.2 7.2 2.5v5.1H2V3.2Zm6.1-.8L14 1.6v6H8.1V2.4ZM2 8.4h5.2v5.1L2 12.8V8.4Zm6.1 0H14v6l-5.9-.8V8.4Z"
          fill="currentColor"
        />
      </Svg>
    );
  }
  if (os === "macos") {
    return (
      <Svg className={className}>
        <path
          d="M10.7 3.2c.5-.6.8-1.4.7-2.2-.8 0-1.7.5-2.2 1.1-.5.6-.9 1.4-.8 2.2.9.1 1.7-.4 2.3-1.1ZM13.4 11c-.4.9-.8 1.7-1.5 1.7-.6 0-.8-.4-1.6-.4s-1 .4-1.6.4c-.7 0-1.2-.9-1.6-1.7C6.2 9.4 6 7.2 7 5.8c.5-.7 1.3-1.1 2.1-1.1.7 0 1.3.4 1.7.4s1.1-.5 1.9-.4c.3 0 1.3.1 1.9 1.1-1.7 1-1.4 3.5.8 4.2Z"
          fill="currentColor"
        />
      </Svg>
    );
  }
  if (os === "linux") {
    return (
      <Svg className={className}>
        <path
          d="M8 1.8c1.5 0 2.5 1.4 2.5 3.1 0 .8-.2 1.4-.5 2 .9.6 1.6 1.7 1.8 2.9.6.2 1.2.7 1.2 1.4 0 .8-.8 1.4-1.8 1.4H5c-1 0-1.8-.6-1.8-1.4 0-.7.6-1.2 1.2-1.4.2-1.2.9-2.3 1.8-2.9-.3-.6-.5-1.2-.5-2C5.5 3.2 6.5 1.8 8 1.8Z"
          stroke="currentColor"
          strokeWidth="1.2"
        />
        <circle cx="6.7" cy="4.6" r="0.5" fill="currentColor" />
        <circle cx="9.3" cy="4.6" r="0.5" fill="currentColor" />
      </Svg>
    );
  }
  return (
    <Svg className={className}>
      <rect
        x="2.2"
        y="3"
        width="11.6"
        height="8"
        rx="1.2"
        stroke="currentColor"
        strokeWidth="1.2"
      />
      <path d="M5 13h6" stroke="currentColor" strokeWidth="1.2" />
    </Svg>
  );
}

export function ProtocolIcon({
  protocol,
  className,
}: {
  protocol: Protocol;
  className?: string;
}) {
  if (protocol === "ssh") {
    return (
      <Svg className={className}>
        <rect
          x="2"
          y="3"
          width="12"
          height="10"
          rx="1.4"
          stroke="currentColor"
          strokeWidth="1.2"
        />
        <path
          d="M4.4 6.4 6.3 8 4.4 9.6M7.4 10h4"
          stroke="currentColor"
          strokeWidth="1.2"
          strokeLinecap="round"
        />
      </Svg>
    );
  }
  return <OsIcon os={null} className={className} />;
}

export function PinIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <path
        d="M9.8 2.4 13.6 6.2 12 7.8l-.5-.5-2.2 2.2.4 2.7-1.1 1.1-2.5-2.5-2.6 2.6-.7-.7 2.6-2.6-2.5-2.5 1.1-1.1 2.7.4 2.2-2.2-.5-.5 1.4-1.8Z"
        fill="currentColor"
      />
    </Svg>
  );
}
