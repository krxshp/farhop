import { useEffect, useRef, useState } from "react";
import {
  copySshCommand,
  getSettings,
  launchDevice,
  listDevices,
  probeDevicePorts,
  refreshDiscovery,
  sendWol,
  setDevicePinned,
  waitUntilDeviceReachable,
} from "../lib/ipc";
import type { Device, PortProbeResult, Protocol } from "../lib/types";
import { deviceCanCopySsh, protocolLabel } from "../lib/validation";

const PROTOCOLS: Protocol[] = [
  "rdp",
  "ssh",
  "vnc",
  "rustdesk",
  "anydesk",
  "url",
];

export type DeviceActionsBarProps = {
  device: Device;
  onEdit?: (device: Device) => void;
  onSave?: (device: Device) => void;
  onDeviceChange?: (device: Device) => void;
  pollIntervalMs?: number;
  waitTimeoutMs?: number;
};

export default function DeviceActionsBar({
  device,
  onEdit,
  onSave,
  onDeviceChange,
  pollIntervalMs = 2000,
  waitTimeoutMs = 60000,
}: DeviceActionsBarProps) {
  const [status, setStatus] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [waiting, setWaiting] = useState(false);
  const [waitAndConnect, setWaitAndConnect] = useState(false);
  const [ports, setPorts] = useState<PortProbeResult[] | null>(null);
  const [probing, setProbing] = useState(false);
  const [portProbingEnabled, setPortProbingEnabled] = useState(false);
  const [hostOverride, setHostOverride] = useState<string | null>(null);
  const cancelWait = useRef(false);
  const copyTimer = useRef<number | null>(null);

  const showCopySsh = deviceCanCopySsh(device);
  const showWol = Boolean(device.mac_address);
  const hosts = [
    ...new Set(
      [
        ...device.ip_addresses,
        ...device.endpoints
          .map((endpoint) => endpoint.host)
          .filter((host): host is string => Boolean(host)),
      ].filter(Boolean),
    ),
  ];

  useEffect(() => {
    let cancelled = false;
    void getSettings()
      .then((settings) => {
        if (!cancelled) {
          setPortProbingEnabled(settings.port_probing_enabled);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setPortProbingEnabled(false);
        }
      });
    return () => {
      cancelled = true;
      cancelWait.current = true;
      if (copyTimer.current) {
        window.clearTimeout(copyTimer.current);
      }
    };
  }, []);

  async function onLaunch(protocol?: Protocol) {
    try {
      await launchDevice(device.id, protocol ?? null, hostOverride);
      setStatus(
        protocol ? `Launched with ${protocolLabel(protocol)}.` : "Launched.",
      );
    } catch (error) {
      setStatus(error instanceof Error ? error.message : "Launch failed.");
    }
  }

  async function onCopySsh() {
    try {
      const command = await copySshCommand(device.id, hostOverride);
      if (!command) {
        setStatus("SSH command is unavailable for this device.");
        return;
      }
      await navigator.clipboard.writeText(command);
      setCopied(true);
      setStatus("Copied!");
      if (copyTimer.current) {
        window.clearTimeout(copyTimer.current);
      }
      copyTimer.current = window.setTimeout(() => {
        setCopied(false);
      }, 1500);
    } catch (error) {
      setStatus(
        error instanceof Error ? error.message : "Could not copy SSH command.",
      );
    }
  }

  async function pollUntilReachable(): Promise<Device | null> {
    const started = Date.now();
    while (!cancelWait.current && Date.now() - started < waitTimeoutMs) {
      const remaining = waitTimeoutMs - (Date.now() - started);
      if (remaining <= 0) {
        break;
      }
      const sliceMs = Math.max(1, Math.min(pollIntervalMs, remaining));
      const sliceStarted = Date.now();
      const reachable = await waitUntilDeviceReachable(
        device.id,
        hostOverride,
        sliceMs,
        Math.min(250, sliceMs),
      );
      if (cancelWait.current) {
        return null;
      }
      if (reachable) {
        try {
          await refreshDiscovery();
        } catch {
          // Reachability already succeeded. A discovery refresh is optional.
        }
        const devices = await listDevices();
        return devices.find((item) => item.id === device.id) ?? device;
      }
      const pauseMs = sliceMs - (Date.now() - sliceStarted);
      if (pauseMs > 0) {
        await new Promise((resolve) => {
          window.setTimeout(resolve, pauseMs);
        });
      }
    }
    return null;
  }

  async function onWake() {
    cancelWait.current = false;
    try {
      await sendWol(device.id);
      setStatus("Wake-on-LAN packet sent.");
      if (!waitAndConnect) {
        return;
      }
      setWaiting(true);
      const ready = await pollUntilReachable();
      setWaiting(false);
      if (cancelWait.current) {
        setStatus("Wait and Connect cancelled.");
        return;
      }
      if (ready) {
        onDeviceChange?.(ready);
        await launchDevice(ready.id, null, hostOverride);
        setStatus("Device is reachable. Connecting.");
        return;
      }
      setStatus("Timed out waiting for the device to become reachable.");
    } catch (error) {
      setWaiting(false);
      setStatus(error instanceof Error ? error.message : "Wake-on-LAN failed.");
    }
  }

  function onCancelWait() {
    cancelWait.current = true;
    setWaiting(false);
    setStatus("Wait and Connect cancelled.");
  }

  async function onDetectPorts() {
    if (!portProbingEnabled) {
      setPorts(null);
      setStatus(
        "Port probing is off. Turn on Opt-in LAN Port Probing in Settings to detect ports.",
      );
      return;
    }
    setProbing(true);
    try {
      const found = await probeDevicePorts(device.id, hostOverride);
      setPorts(found);
      setStatus(
        found.length > 0
          ? `Found ${found.length} open port${found.length === 1 ? "" : "s"}.`
          : "No remote ports were detected.",
      );
    } catch (error) {
      setPorts(null);
      setStatus(
        error instanceof Error ? error.message : "Port detection failed.",
      );
    } finally {
      setProbing(false);
    }
  }

  async function onTogglePin() {
    const pinned = !device.pinned;
    try {
      await setDevicePinned(device.id, pinned);
      onDeviceChange?.({ ...device, pinned });
      setStatus(pinned ? "Pinned." : "Unpinned.");
    } catch (error) {
      setStatus(
        error instanceof Error ? error.message : "Could not update pin.",
      );
    }
  }

  return (
    <div className="space-y-3 rounded-lg border border-slate-800 bg-slate-900 p-4 text-slate-100">
      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          className="rounded-md bg-teal-500 px-3 py-2 text-sm font-semibold text-slate-950"
          onClick={() => void onLaunch()}
        >
          Launch
        </button>
        <div className="flex flex-wrap gap-1" aria-label="Protocol overrides">
          {PROTOCOLS.map((protocol) => (
            <button
              key={protocol}
              type="button"
              className={`rounded-full border px-2 py-1 text-xs ${
                protocol === device.default_protocol
                  ? "border-teal-400 text-teal-200"
                  : "border-slate-700 text-slate-300"
              }`}
              onClick={() => void onLaunch(protocol)}
            >
              {protocolLabel(protocol)}
            </button>
          ))}
        </div>
      </div>

      {hosts.length > 1 ? (
        <div className="flex flex-wrap gap-1" aria-label="Address overrides">
          {hosts.map((host) => (
            <button
              key={host}
              type="button"
              className={`rounded-full border px-2 py-1 text-xs ${
                hostOverride === host
                  ? "border-teal-400 text-teal-200"
                  : "border-slate-700 text-slate-300"
              }`}
              onClick={() =>
                setHostOverride((current) => (current === host ? null : host))
              }
            >
              {host}
            </button>
          ))}
        </div>
      ) : null}

      <div className="flex flex-wrap items-center gap-2">
        {showCopySsh ? (
          <button
            type="button"
            className="rounded-md border border-slate-700 px-3 py-1 text-sm"
            onClick={() => void onCopySsh()}
          >
            {copied ? "Copied!" : "Copy SSH Command"}
          </button>
        ) : null}

        {showWol ? (
          <>
            <button
              type="button"
              className="rounded-md border border-slate-700 px-3 py-1 text-sm"
              onClick={() => void onWake()}
              disabled={waiting}
            >
              Wake-on-LAN
            </button>
            <label className="flex items-center gap-2 text-sm">
              <input
                type="checkbox"
                checked={waitAndConnect}
                onChange={(event) => setWaitAndConnect(event.target.checked)}
              />
              Wait and Connect
            </label>
            {waiting ? (
              <button
                type="button"
                className="rounded-md border border-amber-400 px-3 py-1 text-sm text-amber-100"
                onClick={onCancelWait}
              >
                Cancel Wait
              </button>
            ) : null}
          </>
        ) : null}

        {portProbingEnabled ? (
          <button
            type="button"
            className="rounded-md border border-slate-700 px-3 py-1 text-sm"
            onClick={() => void onDetectPorts()}
            disabled={probing}
          >
            {probing ? "Detecting Ports..." : "Detect Ports"}
          </button>
        ) : null}

        <button
          type="button"
          className="rounded-md border border-slate-700 px-3 py-1 text-sm"
          onClick={() => void onTogglePin()}
        >
          {device.pinned ? "Unpin" : "Pin"}
        </button>

        {onSave ? (
          <button
            type="button"
            className="rounded-md border border-slate-700 px-3 py-1 text-sm"
            onClick={() => onSave(device)}
          >
            Save
          </button>
        ) : null}

        {onEdit ? (
          <button
            type="button"
            className="rounded-md border border-slate-700 px-3 py-1 text-sm"
            onClick={() => onEdit(device)}
          >
            Edit
          </button>
        ) : null}
      </div>

      {ports ? (
        <ul className="text-sm text-slate-300" aria-label="Detected ports">
          {ports.length === 0 ? (
            <li>No open remote ports found.</li>
          ) : (
            ports.map((item) => (
              <li key={`${item.protocol}-${item.port}`}>
                {protocolLabel(item.protocol)} on port {item.port}
              </li>
            ))
          )}
        </ul>
      ) : null}

      {status ? (
        <p className="text-sm text-slate-300" role="status">
          {status}
        </p>
      ) : null}
    </div>
  );
}
