import { useEffect, useId, useMemo, useState, type FormEvent } from "react";
import { readGeneratedRdpFields, upsertDevice } from "../lib/ipc";
import type { Device, OsHint, Protocol, RecentLaunch } from "../lib/types";
import {
  applyGeneratedRdpLaunchFields,
  customUrlHasEmbeddedSecretWarning,
  defaultPortForProtocol,
  deviceFormHasErrors,
  draftToDevice,
  emptyDeviceDraft,
  emptyEndpointDraft,
  generatedRdpCachePathFromRecent,
  isRecentLaunch,
  normalizeTags,
  protocolLabel,
  seedDraftFromDevice,
  seedDraftFromRecent,
  validateDeviceDraft,
  type DeviceFormDraft,
  type DeviceFormErrors,
  type EndpointDraft,
} from "../lib/validation";

const PROTOCOLS: Protocol[] = [
  "rdp",
  "ssh",
  "vnc",
  "rustdesk",
  "anydesk",
  "url",
];

const OS_HINTS: Array<{ value: OsHint | ""; label: string }> = [
  { value: "", label: "Unknown" },
  { value: "windows", label: "Windows" },
  { value: "macos", label: "macOS" },
  { value: "linux", label: "Linux" },
  { value: "other", label: "Other" },
];

export type DeviceFormSeed = Device | RecentLaunch;

export type DeviceFormModalProps = {
  mode: "add" | "edit";
  device?: Device | null;
  seed?: DeviceFormSeed | null;
  existingNicknames?: string[];
  onSaved: (device: Device) => void;
  onClose: () => void;
};

function initialDraft(
  mode: "add" | "edit",
  device?: Device | null,
  seed?: DeviceFormSeed | null,
): DeviceFormDraft {
  if (mode === "edit" && device) {
    return seedDraftFromDevice(device);
  }
  if (seed) {
    return isRecentLaunch(seed)
      ? seedDraftFromRecent(seed)
      : seedDraftFromDevice(seed);
  }
  return emptyDeviceDraft();
}

function draftSourceKey(
  mode: "add" | "edit",
  device?: Device | null,
  seed?: DeviceFormSeed | null,
): string {
  const seedId = seed?.id ?? "";
  return `${mode}:${device?.id ?? ""}:${seedId}`;
}

function fieldClass(hasError: boolean): string {
  return `mt-1 w-full rounded-md border bg-slate-950 px-3 py-2 text-sm text-slate-100 outline-none ${
    hasError ? "border-rose-400" : "border-slate-700"
  }`;
}

export default function DeviceFormModal({
  mode,
  device = null,
  seed = null,
  existingNicknames = [],
  onSaved,
  onClose,
}: DeviceFormModalProps) {
  const titleId = useId();
  const [draft, setDraft] = useState<DeviceFormDraft>(() =>
    initialDraft(mode, device, seed),
  );
  const [tagInput, setTagInput] = useState("");
  const [errors, setErrors] = useState<DeviceFormErrors>({
    endpointErrors: {},
  });
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const sourceKey = draftSourceKey(mode, device, seed);
  const [appliedSourceKey, setAppliedSourceKey] = useState(sourceKey);

  if (sourceKey !== appliedSourceKey) {
    setAppliedSourceKey(sourceKey);
    setDraft(initialDraft(mode, device, seed));
    setErrors({ endpointErrors: {} });
    setSubmitError(null);
    setTagInput("");
  }

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  useEffect(() => {
    if (mode !== "add" || !seed || !isRecentLaunch(seed)) {
      return;
    }
    const generatedPath = generatedRdpCachePathFromRecent(seed);
    if (!generatedPath) {
      return;
    }
    let cancelled = false;
    void readGeneratedRdpFields(generatedPath).then((fields) => {
      if (cancelled || !fields) {
        return;
      }
      setDraft((current) => {
        const endpoint = current.endpoints[0];
        if (!endpoint || endpoint.protocol !== "rdp") {
          return current;
        }
        const next = { ...endpoint };
        applyGeneratedRdpLaunchFields(next, {
          host: fields.host?.trim() ?? "",
          port:
            typeof fields.port === "number" && fields.port > 0
              ? String(fields.port)
              : "",
          username: fields.username?.trim() ?? "",
        });
        return { ...current, endpoints: [next, ...current.endpoints.slice(1)] };
      });
    });
    return () => {
      cancelled = true;
    };
  }, [mode, seed, sourceKey]);

  const currentNickname = mode === "edit" ? (device?.nickname ?? null) : null;

  const secretWarnings = useMemo(
    () =>
      draft.endpoints.filter(
        (endpoint) =>
          endpoint.protocol === "url" &&
          customUrlHasEmbeddedSecretWarning(endpoint.custom_url),
      ),
    [draft.endpoints],
  );

  function updateDraft(patch: Partial<DeviceFormDraft>) {
    setDraft((current) => ({ ...current, ...patch }));
  }

  function updateEndpoint(id: string, patch: Partial<EndpointDraft>) {
    setDraft((current) => ({
      ...current,
      endpoints: current.endpoints.map((endpoint) =>
        endpoint.id === id ? { ...endpoint, ...patch } : endpoint,
      ),
    }));
  }

  function addEndpoint() {
    setDraft((current) => {
      const endpoint = emptyEndpointDraft(current.default_protocol);
      endpoint.is_primary = current.endpoints.length === 0;
      return { ...current, endpoints: [...current.endpoints, endpoint] };
    });
  }

  function removeEndpoint(id: string) {
    setDraft((current) => {
      const endpoints = current.endpoints.filter(
        (endpoint) => endpoint.id !== id,
      );
      if (
        endpoints.length > 0 &&
        !endpoints.some((endpoint) => endpoint.is_primary)
      ) {
        endpoints[0] = { ...endpoints[0], is_primary: true };
      }
      return { ...current, endpoints };
    });
  }

  function markPrimary(id: string) {
    setDraft((current) => ({
      ...current,
      endpoints: current.endpoints.map((endpoint) => ({
        ...endpoint,
        is_primary: endpoint.id === id,
      })),
    }));
  }

  function addTagsFromInput(raw: string) {
    const result = normalizeTags([...draft.tags, raw]);
    if (result.ok) {
      updateDraft({ tags: result.value });
      setTagInput("");
    } else {
      setErrors((current) => ({ ...current, tags: result.error }));
    }
  }

  async function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const pendingTags = tagInput.trim()
      ? normalizeTags([...draft.tags, tagInput])
      : { ok: true as const, value: draft.tags };
    const nextDraft = pendingTags.ok
      ? { ...draft, tags: pendingTags.value }
      : draft;
    const nextErrors = validateDeviceDraft(
      nextDraft,
      existingNicknames,
      currentNickname,
    );
    if (!pendingTags.ok) {
      nextErrors.tags = pendingTags.error;
    }
    setErrors(nextErrors);
    if (deviceFormHasErrors(nextErrors)) {
      return;
    }
    const record = draftToDevice(nextDraft);
    setSaving(true);
    setSubmitError(null);
    try {
      await upsertDevice(record);
      onSaved(record);
    } catch (error) {
      setSubmitError(
        error instanceof Error ? error.message : "Could not save device.",
      );
    } finally {
      setSaving(false);
    }
  }

  const title = mode === "edit" ? "Edit Device" : "Add Device";

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/80 p-4">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        className="max-h-[90vh] w-full max-w-3xl overflow-y-auto rounded-xl border border-slate-800 bg-slate-900 p-6 text-slate-100 shadow-xl"
      >
        <div className="flex items-start justify-between gap-4">
          <div>
            <p className="text-xs uppercase tracking-[0.2em] text-teal-300">
              Farhop
            </p>
            <h2 id={titleId} className="mt-1 text-2xl font-semibold">
              {title}
            </h2>
          </div>
          <button
            type="button"
            className="rounded-md border border-slate-700 px-3 py-1 text-sm text-slate-300"
            onClick={onClose}
          >
            Close
          </button>
        </div>

        <form className="mt-6 space-y-5" onSubmit={onSubmit} noValidate>
          <div className="grid gap-4 md:grid-cols-2">
            <label className="block text-sm">
              Display Name
              <input
                className={fieldClass(Boolean(errors.display_name))}
                value={draft.display_name}
                onChange={(event) =>
                  updateDraft({ display_name: event.target.value })
                }
                required
              />
              {errors.display_name ? (
                <p className="mt-1 text-xs text-rose-300" role="alert">
                  {errors.display_name}
                </p>
              ) : null}
            </label>
            <label className="block text-sm">
              Nickname
              <input
                className={fieldClass(Boolean(errors.nickname))}
                value={draft.nickname}
                onChange={(event) =>
                  updateDraft({ nickname: event.target.value })
                }
              />
              {errors.nickname ? (
                <p className="mt-1 text-xs text-rose-300" role="alert">
                  {errors.nickname}
                </p>
              ) : null}
            </label>
            <label className="block text-sm">
              OS Hint
              <select
                className={fieldClass(false)}
                value={draft.os_hint}
                onChange={(event) =>
                  updateDraft({
                    os_hint: event.target.value as OsHint | "",
                  })
                }
              >
                {OS_HINTS.map((hint) => (
                  <option key={hint.label} value={hint.value}>
                    {hint.label}
                  </option>
                ))}
              </select>
            </label>
            <label className="block text-sm">
              Default Protocol
              <select
                className={fieldClass(false)}
                value={draft.default_protocol}
                onChange={(event) =>
                  updateDraft({
                    default_protocol: event.target.value as Protocol,
                  })
                }
              >
                {PROTOCOLS.map((protocol) => (
                  <option key={protocol} value={protocol}>
                    {protocolLabel(protocol)}
                  </option>
                ))}
              </select>
            </label>
          </div>

          <section className="space-y-3">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold">Endpoints</h3>
              <button
                type="button"
                className="rounded-md border border-slate-700 px-3 py-1 text-sm"
                onClick={addEndpoint}
              >
                Add Endpoint
              </button>
            </div>
            {errors.endpoints ? (
              <p className="text-xs text-rose-300" role="alert">
                {errors.endpoints}
              </p>
            ) : null}
            {draft.endpoints.map((endpoint, index) => {
              const endpointErrors = errors.endpointErrors[endpoint.id] ?? {};
              return (
                <fieldset
                  key={endpoint.id}
                  className="space-y-3 rounded-lg border border-slate-800 p-4"
                >
                  <legend className="px-1 text-xs uppercase tracking-wide text-slate-400">
                    Endpoint {index + 1}
                  </legend>
                  <div className="flex flex-wrap items-center gap-2">
                    <label className="text-sm">
                      Protocol
                      <select
                        className={fieldClass(false)}
                        value={endpoint.protocol}
                        onChange={(event) => {
                          const protocol = event.target.value as Protocol;
                          updateEndpoint(endpoint.id, {
                            protocol,
                            port:
                              endpoint.port ||
                              defaultPortForProtocol(protocol)?.toString() ||
                              "",
                          });
                        }}
                      >
                        {PROTOCOLS.map((protocol) => (
                          <option key={protocol} value={protocol}>
                            {protocolLabel(protocol)}
                          </option>
                        ))}
                      </select>
                    </label>
                    <button
                      type="button"
                      className={`rounded-md border px-3 py-1 text-sm ${
                        endpoint.is_primary
                          ? "border-teal-400 text-teal-200"
                          : "border-slate-700 text-slate-300"
                      }`}
                      onClick={() => markPrimary(endpoint.id)}
                    >
                      {endpoint.is_primary ? "Primary" : "Mark Primary"}
                    </button>
                    <button
                      type="button"
                      className="rounded-md border border-slate-700 px-3 py-1 text-sm"
                      onClick={() => removeEndpoint(endpoint.id)}
                    >
                      Remove Endpoint
                    </button>
                  </div>
                  <EndpointFields
                    endpoint={endpoint}
                    errors={endpointErrors}
                    onChange={(patch) => updateEndpoint(endpoint.id, patch)}
                  />
                </fieldset>
              );
            })}
          </section>

          {secretWarnings.length > 0 ? (
            <p
              className="rounded-md border border-amber-500/60 bg-amber-950/40 px-3 py-2 text-sm text-amber-100"
              role="status"
            >
              This custom URL looks like it contains a password or token. Farhop
              never stores remote passwords. Remove embedded secrets before
              saving if you can.
            </p>
          ) : null}

          <div>
            <label className="block text-sm">
              Tags
              <input
                className={fieldClass(Boolean(errors.tags))}
                value={tagInput}
                placeholder="homelab, gpu"
                onChange={(event) => setTagInput(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter" || event.key === ",") {
                    event.preventDefault();
                    addTagsFromInput(tagInput);
                  }
                }}
                onBlur={() => {
                  if (tagInput.trim()) {
                    addTagsFromInput(tagInput);
                  }
                }}
              />
            </label>
            {errors.tags ? (
              <p className="mt-1 text-xs text-rose-300" role="alert">
                {errors.tags}
              </p>
            ) : null}
            <div className="mt-2 flex flex-wrap gap-2">
              {draft.tags.map((tag) => (
                <button
                  key={tag}
                  type="button"
                  className="rounded-full border border-slate-700 px-2 py-1 text-xs"
                  onClick={() =>
                    updateDraft({
                      tags: draft.tags.filter((item) => item !== tag),
                    })
                  }
                >
                  {tag} ×
                </button>
              ))}
            </div>
          </div>

          <label className="flex items-center gap-2 text-sm">
            <input
              type="checkbox"
              checked={draft.pinned}
              onChange={(event) =>
                updateDraft({ pinned: event.target.checked })
              }
            />
            Pin this device
          </label>

          <div className="grid gap-4 md:grid-cols-2">
            <label className="block text-sm">
              Wake-on-LAN MAC Address
              <input
                className={fieldClass(Boolean(errors.mac_address))}
                value={draft.mac_address}
                placeholder="AA:BB:CC:DD:EE:FF"
                onChange={(event) =>
                  updateDraft({ mac_address: event.target.value })
                }
              />
              {errors.mac_address ? (
                <p className="mt-1 text-xs text-rose-300" role="alert">
                  {errors.mac_address}
                </p>
              ) : null}
            </label>
            <label className="block text-sm">
              Wake-on-LAN Broadcast Address
              <input
                className={fieldClass(Boolean(errors.wol_broadcast))}
                value={draft.wol_broadcast}
                placeholder="255.255.255.255"
                onChange={(event) =>
                  updateDraft({ wol_broadcast: event.target.value })
                }
              />
              {errors.wol_broadcast ? (
                <p className="mt-1 text-xs text-rose-300" role="alert">
                  {errors.wol_broadcast}
                </p>
              ) : null}
            </label>
          </div>

          <label className="block text-sm">
            Notes
            <textarea
              className={fieldClass(false)}
              rows={3}
              value={draft.notes}
              onChange={(event) => updateDraft({ notes: event.target.value })}
            />
          </label>

          {submitError ? (
            <p className="text-sm text-rose-300" role="alert">
              {submitError}
            </p>
          ) : null}

          <div className="flex justify-end gap-2">
            <button
              type="button"
              className="rounded-md border border-slate-700 px-4 py-2 text-sm"
              onClick={onClose}
            >
              Cancel
            </button>
            <button
              type="submit"
              className="rounded-md bg-teal-500 px-4 py-2 text-sm font-semibold text-slate-950"
              disabled={saving}
            >
              {saving ? "Saving..." : "Save Device"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}

function EndpointFields({
  endpoint,
  errors,
  onChange,
}: {
  endpoint: EndpointDraft;
  errors: Partial<Record<keyof EndpointDraft, string>>;
  onChange: (patch: Partial<EndpointDraft>) => void;
}) {
  if (endpoint.protocol === "rdp") {
    return (
      <div className="grid gap-3 md:grid-cols-2">
        <TextField
          label="RDP Host"
          value={endpoint.host}
          error={errors.host}
          onChange={(host) => onChange({ host })}
        />
        <TextField
          label="RDP Port"
          value={endpoint.port}
          error={errors.port}
          onChange={(port) => onChange({ port })}
        />
        <TextField
          label="RDP Username"
          value={endpoint.username}
          error={errors.username}
          onChange={(username) => onChange({ username })}
        />
        <div>
          <TextField
            label="RDP File Path"
            value={endpoint.rdp_file_path}
            error={errors.rdp_file_path}
            onChange={(rdp_file_path) => onChange({ rdp_file_path })}
          />
          <label className="mt-2 block text-xs text-slate-400">
            Choose .rdp or .rdpw file
            <input
              className="mt-1 block w-full text-xs"
              type="file"
              accept=".rdp,.rdpw"
              onChange={(event) => {
                const file = event.target.files?.[0];
                if (file) {
                  onChange({ rdp_file_path: file.name });
                }
              }}
            />
          </label>
        </div>
      </div>
    );
  }

  if (endpoint.protocol === "ssh") {
    return (
      <div className="grid gap-3 md:grid-cols-2">
        <TextField
          label="SSH Host"
          value={endpoint.host}
          error={errors.host}
          onChange={(host) => onChange({ host })}
        />
        <TextField
          label="SSH Alias"
          value={endpoint.ssh_alias}
          error={errors.ssh_alias}
          onChange={(ssh_alias) => onChange({ ssh_alias })}
        />
        <TextField
          label="SSH Port"
          value={endpoint.port}
          error={errors.port}
          onChange={(port) => onChange({ port })}
        />
        <TextField
          label="SSH Username"
          value={endpoint.username}
          error={errors.username}
          onChange={(username) => onChange({ username })}
        />
      </div>
    );
  }

  if (endpoint.protocol === "vnc") {
    return (
      <div className="grid gap-3 md:grid-cols-2">
        <TextField
          label="VNC Host"
          value={endpoint.host}
          error={errors.host}
          onChange={(host) => onChange({ host })}
        />
        <TextField
          label="VNC Port"
          value={endpoint.port}
          error={errors.port}
          onChange={(port) => onChange({ port })}
        />
        <TextField
          label="VNC Username"
          value={endpoint.username}
          error={errors.username}
          onChange={(username) => onChange({ username })}
        />
      </div>
    );
  }

  if (endpoint.protocol === "rustdesk") {
    return (
      <TextField
        label="RustDesk ID or Direct IP"
        value={endpoint.rustdesk_id || endpoint.host}
        error={errors.rustdesk_id}
        onChange={(value) =>
          onChange({
            rustdesk_id: value,
            host: value,
          })
        }
      />
    );
  }

  if (endpoint.protocol === "anydesk") {
    return (
      <TextField
        label="AnyDesk ID or Alias"
        value={endpoint.anydesk_id}
        error={errors.anydesk_id}
        onChange={(anydesk_id) => onChange({ anydesk_id })}
      />
    );
  }

  return (
    <TextField
      label="Custom URL"
      value={endpoint.custom_url}
      error={errors.custom_url}
      onChange={(custom_url) => onChange({ custom_url })}
    />
  );
}

function TextField({
  label,
  value,
  error,
  onChange,
}: {
  label: string;
  value: string;
  error?: string;
  onChange: (value: string) => void;
}) {
  return (
    <label className="block text-sm">
      {label}
      <input
        className={fieldClass(Boolean(error))}
        value={value}
        onChange={(event) => onChange(event.target.value)}
      />
      {error ? (
        <p className="mt-1 text-xs text-rose-300" role="alert">
          {error}
        </p>
      ) : null}
    </label>
  );
}
