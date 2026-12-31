import DeviceActionsBar from "../../components/DeviceActionsBar";
import {
  deviceAddresses,
  deviceTitle,
  protocolLabel,
  sourceLabel,
} from "../../lib/search";
import type { Device } from "../../lib/types";
import { addressKind, isSavedDevice, uniqueDeviceSources } from "./filters";
import { StatusDot } from "./StatusDot";

export type DeviceInspectorProps = {
  device: Device;
  onClose: () => void;
  onEdit: (device: Device) => void;
  onSave: (device: Device) => void;
  onDeviceChange: (device: Device) => void;
  onLaunchAddress: (device: Device, host: string) => void;
  onLaunchEndpoint: (
    device: Device,
    protocol: Device["default_protocol"],
    host: string | null,
  ) => void;
  onCopyAddress: (address: string) => void;
  onSplit: (
    device: Device,
    source: Device["endpoints"][number]["source"],
    sourceKey: string,
  ) => void;
  onToggleHidden: (device: Device) => void;
  onDelete: (device: Device) => void;
};

function endpointTarget(endpoint: Device["endpoints"][number]): string {
  return (
    endpoint.ssh_alias ||
    endpoint.host ||
    endpoint.rdp_file_path ||
    endpoint.rustdesk_id ||
    endpoint.anydesk_id ||
    endpoint.custom_url ||
    ""
  );
}

function endpointLaunchHost(
  endpoint: Device["endpoints"][number],
): string | null {
  // SSH Config endpoints keep the Host alias unless the user picks another address.
  if (endpoint.protocol === "ssh" && endpoint.ssh_alias) {
    return null;
  }
  return endpoint.host ?? endpoint.ssh_alias;
}

export default function DeviceInspector({
  device,
  onClose,
  onEdit,
  onSave,
  onDeviceChange,
  onLaunchAddress,
  onLaunchEndpoint,
  onCopyAddress,
  onSplit,
  onToggleHidden,
  onDelete,
}: DeviceInspectorProps) {
  const saved = isSavedDevice(device);
  const addresses = deviceAddresses(device);
  const sources = uniqueDeviceSources(device);
  const merged = sources.length > 1;

  return (
    <aside
      aria-label="Device inspector"
      className="flex h-full w-full flex-col overflow-y-auto border-l border-slate-200 bg-slate-50 p-4 text-slate-900 dark:border-white/10 dark:bg-slate-950 dark:text-slate-100 lg:w-80 lg:shrink-0"
    >
      <div className="flex items-start justify-between gap-2">
        <div>
          <div className="flex items-center gap-2">
            <StatusDot status={device.online_status} />
            <h2 className="text-lg font-semibold">{deviceTitle(device)}</h2>
          </div>
          {device.nickname ? (
            <p className="mt-1 text-sm text-slate-500">
              Nickname: {device.nickname}
            </p>
          ) : null}
          <p className="mt-1 text-xs text-slate-500">{device.display_name}</p>
        </div>
        <button
          type="button"
          className="rounded-md border border-slate-300 px-2 py-1 text-xs dark:border-slate-600 lg:hidden"
          onClick={onClose}
        >
          Close
        </button>
      </div>

      <div className="mt-3 flex flex-wrap gap-2 text-xs">
        <span className="rounded-full bg-slate-200 px-2 py-0.5 capitalize dark:bg-white/10">
          {device.online_status}
        </span>
        {device.os_hint ? (
          <span className="rounded-full bg-slate-200 px-2 py-0.5 capitalize dark:bg-white/10">
            {device.os_hint}
          </span>
        ) : null}
        {device.tags.map((tag) => (
          <span
            key={tag}
            className="rounded-full bg-teal-50 px-2 py-0.5 text-teal-800 dark:bg-teal-500/15 dark:text-teal-200"
          >
            {tag}
          </span>
        ))}
      </div>

      {device.notes ? (
        <p className="mt-3 text-sm text-slate-600 dark:text-slate-300">
          {device.notes}
        </p>
      ) : null}

      <div className="mt-4">
        <DeviceActionsBar
          device={device}
          onEdit={saved ? onEdit : undefined}
          onSave={saved ? undefined : onSave}
          onDeviceChange={onDeviceChange}
        />
      </div>

      <section className="mt-5" aria-labelledby="inspector-addresses">
        <h3 id="inspector-addresses" className="text-sm font-semibold">
          Addresses
        </h3>
        {addresses.length === 0 ? (
          <p className="mt-2 text-sm text-slate-500">No addresses yet.</p>
        ) : (
          <ul className="mt-2 space-y-2">
            {addresses.map((address) => (
              <li
                key={address}
                className="rounded-lg border border-slate-200 px-3 py-2 text-sm dark:border-white/10"
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="truncate">{address}</span>
                  <span className="text-[11px] uppercase text-slate-500">
                    {addressKind(address)}
                  </span>
                </div>
                <div className="mt-2 flex flex-wrap gap-2">
                  <button
                    type="button"
                    className="rounded-md border border-slate-300 px-2 py-1 text-xs dark:border-slate-600"
                    onClick={() => onCopyAddress(address)}
                  >
                    Copy
                  </button>
                  <button
                    type="button"
                    className="rounded-md bg-teal-500 px-2 py-1 text-xs font-semibold text-slate-950"
                    onClick={() => onLaunchAddress(device, address)}
                  >
                    Connect via this IP
                  </button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="mt-5" aria-labelledby="inspector-endpoints">
        <h3 id="inspector-endpoints" className="text-sm font-semibold">
          Endpoints
        </h3>
        <ul className="mt-2 space-y-2">
          {device.endpoints.map((endpoint) => (
            <li
              key={endpoint.id}
              className="rounded-lg border border-slate-200 px-3 py-2 text-sm dark:border-white/10"
            >
              <div className="flex items-center justify-between gap-2">
                <span className="font-medium">
                  {protocolLabel(endpoint.protocol)}
                </span>
                <span className="rounded-full bg-slate-200 px-2 py-0.5 text-[10px] dark:bg-white/10">
                  {sourceLabel(endpoint.source)}
                </span>
              </div>
              <p className="mt-1 truncate text-xs text-slate-500">
                {endpointTarget(endpoint) || "No target"}
              </p>
              <button
                type="button"
                className="mt-2 rounded-md bg-teal-500 px-2 py-1 text-xs font-semibold text-slate-950"
                onClick={() =>
                  onLaunchEndpoint(
                    device,
                    endpoint.protocol,
                    endpointLaunchHost(endpoint),
                  )
                }
              >
                Launch
              </button>
            </li>
          ))}
        </ul>
      </section>

      <section className="mt-5" aria-labelledby="inspector-manage">
        <h3 id="inspector-manage" className="text-sm font-semibold">
          Manage
        </h3>
        <div className="mt-2 flex flex-wrap gap-2">
          {saved ? (
            <button
              type="button"
              className="rounded-md border border-slate-300 px-3 py-1 text-sm dark:border-slate-600"
              onClick={() => onEdit(device)}
            >
              Edit Device
            </button>
          ) : (
            <button
              type="button"
              className="rounded-md border border-slate-300 px-3 py-1 text-sm dark:border-slate-600"
              onClick={() => onSave(device)}
            >
              Save as Device
            </button>
          )}
          {merged
            ? sources
                .filter((item) => item.source_key)
                .map((item) => (
                  <button
                    key={`${item.source}:${item.source_key}`}
                    type="button"
                    className="rounded-md border border-slate-300 px-3 py-1 text-sm dark:border-slate-600"
                    onClick={() =>
                      onSplit(device, item.source, item.source_key as string)
                    }
                  >
                    Unlink / Split {sourceLabel(item.source)}
                  </button>
                ))
            : null}
          <button
            type="button"
            className="rounded-md border border-slate-300 px-3 py-1 text-sm dark:border-slate-600"
            onClick={() => onToggleHidden(device)}
          >
            {device.hidden ? "Unhide" : "Hide"}
          </button>
          {saved ? (
            <button
              type="button"
              className="rounded-md border border-rose-300 px-3 py-1 text-sm text-rose-700 dark:border-rose-500/40 dark:text-rose-300"
              onClick={() => onDelete(device)}
            >
              Delete
            </button>
          ) : null}
        </div>
      </section>
    </aside>
  );
}
