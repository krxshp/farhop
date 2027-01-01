# Farhop

Every machine you own, one hop away.

Farhop is a lightweight, local-first desktop launcher for macOS and Windows.
It discovers your computers over Tailscale and the local network, then opens
them in the remote clients you already use.
No account, no cloud vault, and no stored remote passwords.

Status: pre-release toward `v0.1.0`. The current tree is meant to be built
from source. GitHub Release installers appear after that tag is published.

## Features

- Tailscale CLI discovery with zero API token required, plus optional
  Tailscale API inventory
- LAN mDNS / Bonjour discovery for SSH, VNC, RDP, SMB, and workstation hosts
- OS-to-protocol defaults: Windows to RDP, macOS to VNC / Screen Sharing,
  Linux to SSH
- Quick Switcher and menu bar / system tray for keyboard-first launching
- Wake-on-LAN from a saved MAC address
- Read-only `~/.ssh/config` and `.rdp` / `.rdpw` folder importers
- Zero remote passwords stored in Farhop

## How discovery works

On startup and about every 30 seconds, Farhop refreshes:

1. **Tailscale Local CLI** (on by default). Farhop runs
   `tailscale status --json` and never needs a Tailscale API token for this
   path. MagicDNS names such as `workstation.example.ts.net` and Tailscale
   IPv4 addresses such as `100.64.0.10` both appear.
2. **Optional Tailscale API** (off by default). If you enable it, the token
   is stored only in the OS credential store.
3. **Local Network mDNS / Bonjour** (on by default). Farhop browses
   `_ssh._tcp`, `_sftp-ssh._tcp`, `_rfb._tcp`, `_rdp._tcp`, `_smb._tcp`,
   `_workstation._tcp`, and `_device-info._tcp` on the LAN.
4. **Read-only `~/.ssh/config`** (on by default). Host aliases stay intact so
   `IdentityFile` and `ProxyJump` still apply.
5. **`.rdp` / `.rdpw` folders**. Add one or more folders in Settings. Farhop
   never writes those files.

When the same machine appears in more than one source, Farhop merges the
records. You can prefer Tailscale, prefer LAN, or leave the route on Auto.

Mobile Tailscale peers stay hidden unless you turn on **Show mobile
Tailscale peers**.

## Quick Switcher and tray

Default Quick Switcher shortcut:

- Windows: `Alt+Space`
- macOS: `Option+Space`

Type to filter by nickname, hostname, IP, protocol, tag, or a direct target
such as `alex@nas.local` or `192.0.2.50`. Press `Enter` to connect with the
device default protocol.

Useful keys:

- `Up` / `Down`, or `Ctrl+N` / `Ctrl+P`: move the selection
- `Cmd+K` / `Ctrl+K` or `Tab`: open the Action Palette
- `Cmd+1` through `Cmd+9` / `Ctrl+1` through `Ctrl+9`: launch a visible row
- `Esc`: clear the query, then hide the switcher

The Action Palette can connect with another protocol, switch addresses, send
Wake-on-LAN when a MAC is saved, copy an address or SSH command, pin a
device, or open the main window.

The tray or menu bar menu shows pinned machines, recent launches, Refresh
Discovery, Open Farhop, Settings, and Quit Farhop. Closing the main window
hides it to the tray by default so the hotkey stays available.

## Comparison

| App                  | Platforms                     | Pricing / License        | Auto-Discovery                                             | Approach                                            | Trade-off vs. Farhop                                                  |
| -------------------- | ----------------------------- | ------------------------ | ---------------------------------------------------------- | --------------------------------------------------- | --------------------------------------------------------------------- |
| Royal TSX / Royal TS | macOS, Windows                | Paid (closed source)     | Manual / plugins                                           | Heavy enterprise manager + embedded viewers         | Expensive, large UI, manual setup, no native Tailscale discovery      |
| Devolutions RDM      | macOS, Windows, Linux         | Freemium / Paid (closed) | Enterprise sources                                         | All-in-one IT suite + vault                         | Very heavy footprint and steep setup for personal/homelab fleets      |
| mRemoteNG            | Windows only                  | Free (GPL)               | Manual                                                     | Tabbed Windows-only wrapper                         | No macOS support, aging UI, no Tailscale or mDNS discovery            |
| Remmina              | Linux only                    | Free (GPL)               | Manual                                                     | Embedded Linux viewers                              | No macOS or Windows desktop app, no Tailscale discovery               |
| Termius              | macOS, Windows, Linux, mobile | Subscription (closed)    | Cloud sync                                                 | Embedded SSH/SFTP client                            | SSH-only (no RDP, VNC, RustDesk, AnyDesk), account/subscription focus |
| Farhop               | macOS, Windows (Linux bonus)  | Free, MIT open source    | Tailscale CLI/API + LAN mDNS + SSH config + `.rdp` folders | Fast tray launcher that delegates to native clients | Zero passwords stored, tiny footprint, instant keyboard switcher      |

Farhop does not embed protocol viewers. It hands each connection to the
client already installed on your machine.

## Protocol setup

Farhop launches native apps. Install the client you want, then optionally
set a preferred app in Settings.

### macOS

**RDP.** Install [Windows App](https://apps.apple.com/app/windows-app/id1295203466)
from the Mac App Store. Farhop opens `.rdp` files with Windows App by
default. If a generated or imported `.rdp` file opens in another app,
set the `.rdp` association to Windows App in Finder (Get Info, Open with,
Change All).

**SSH.** Terminal is always available. Farhop can also open iTerm2 or Warp
through `ssh://`, or start Ghostty, WezTerm, Alacritty, or Kitty with
`ssh` as the command. Pick the terminal in Settings under SSH.

**VNC / Screen Sharing.** macOS Screen Sharing is the default. Farhop opens
`vnc://` URLs such as `vnc://nas.local`. You can point VNC at another
viewer if you prefer.

**RustDesk.** Install RustDesk, launch it once so `rustdesk://` is
registered, then connect by ID or direct host such as `192.0.2.50`.

**AnyDesk.** Install AnyDesk, launch it once so `anydesk:` is registered,
then connect by ID or `name@namespace` alias.

**Custom URLs.** Any safe URI that macOS already handles, such as
`https://nas.local` or `smb://nas.local`. Farhop blocks `javascript:`,
`data:`, `vbscript:`, and `file:`.

### Windows

**RDP.** Remote Desktop Connection (`mstsc.exe`) is built in. Farhop writes
a temporary `.rdp` file that always includes `prompt for credentials:i:1`,
then launches `mstsc.exe` with that file. Windows App is also detected if
you prefer it.

**SSH.** Install the Windows OpenSSH Client optional feature so `ssh.exe`
exists. If Windows Terminal is installed, Farhop opens a new tab with
`wt.exe new-tab -- ssh ...`. Otherwise it opens a new console window for
OpenSSH `ssh.exe`. Windows does not treat `ssh://` as a built-in handler
the way some Mac terminals do.

**VNC.** Windows has no built-in VNC viewer. Install RealVNC, TigerVNC,
TightVNC, or UltraVNC, then set the preferred VNC app in Settings if
`vnc://` is not already associated.

**RustDesk and AnyDesk.** Same as macOS: install the app, launch it once,
then connect by ID or host.

**Custom URLs.** Farhop uses the OS default handler and still blocks
`javascript:`, `data:`, `vbscript:`, and `file:`.

## Install

Until `v0.1.0` is published, build from source. See [Development](#development).

When the first GitHub Release is published, download the matching artifact
from [GitHub Releases](https://github.com/krxshp/farhop/releases):

- macOS: universal `.dmg`
- Windows: NSIS `.exe` (per-user installer, primary download) and `.msi`
- Linux (nice-to-have): `.AppImage` and `.deb`

Each release is planned to include `SHA256SUMS.txt`.

Homebrew Cask and Winget packages are not available yet. After `v0.1.0` is
published, Farhop is expected to add:

- Homebrew: a `krxshp/homebrew-tap` cask, then official Homebrew Cask later
- Winget: `winget install krxshp.Farhop`

Do not use placeholder package-manager commands until those manifests exist.

## Privacy and security

Farhop stays on your computer.

- No remote passwords, passphrases, or SSH private keys are stored.
- Generated `.rdp` cache files always use `prompt for credentials:i:1`.
- An optional Tailscale API token lives only in macOS Keychain, Windows
  Credential Manager, or Linux Secret Service.
- External commands run as argv arrays, never through a shell.
- Custom URLs cannot use `javascript:`, `data:`, `vbscript:`, or `file:`.
- No telemetry, no analytics, and no Farhop account.

Read [SECURITY.md](SECURITY.md) for disclosure instructions and the full
boundary list. Setup problems are covered in
[docs/troubleshooting.md](docs/troubleshooting.md). Contributor rules are
in [CONTRIBUTING.md](CONTRIBUTING.md).

Local app data lives under the Farhop identifier `app.farhop.desktop`:

- macOS: `~/Library/Application Support/app.farhop.desktop/`
- Windows: `%APPDATA%\app.farhop.desktop\`
- Linux: `~/.local/share/app.farhop.desktop/`

That folder holds `farhop.db` and `rdp-cache/`. You can override the path
with `FARHOP_DATA_DIR`. JSON backups never include keychain tokens or
cached `.rdp` files.

### Manage inventory and connections from the command line

Build the companion CLI with `cargo build --release -p farhop-cli`.
The binary is `target/release/farhop-cli` (`farhop-cli.exe` on Windows).

Read commands write JSON to stdout and do not create the database:

- `ping` returns the CLI and core versions and the supported integration capabilities.
- `list-devices` returns a JSON array of saved and cached discovered devices, including hidden entries.
- `list-recents` returns a JSON array of up to 50 recent launches, excluding launches linked to hidden devices.

- `list-ssh-hosts` lists concrete hosts from the current user's OpenSSH config.
- `list-rdp-profiles` reads `{"folder":"..."}` from stdin and scans that folder
  for `.rdp` and `.rdpw` profiles without modifying them.

`connect` and `plan-connection` accept a tagged JSON selection:

- `{"source":"query","query":"workstation","protocol":"rdp"}`
- `{"source":"device","device_id":"..."}`
- `{"source":"recent","recent_id":"..."}`
- `{"source":"target","target":{"label":"lab","protocol":"ssh","host":"lab.example"}}`

Each selection accepts optional `protocol`, `include_ssh_config`, `rdp_folder`,
`preferred_apps`, and `rustdesk_uri_style` overrides. Queries check saved devices,
the configured RDP folder, SSH aliases, cached network devices, and direct targets.
The reply includes the launch `plan` and an optional `history_warning`. `connect`
hands the plan to the OS and records a recent after a successful handoff.
`plan-connection` does not open any client or record history. It can create a
temporary database or generate a cached RDP profile in the Farhop data folder.
`ssh-command` accepts `{"host":"lab.example","username":"alex","port":2222}` and
returns a copyable command as a JSON string. It does not open a connection.

Write commands read one JSON document from stdin and write JSON to stdout.
They use the same validation and storage rules as the desktop app, including
nickname uniqueness, endpoint host and protocol checks, generated IDs, and
recents retention of the latest 50 launches:

- `upsert-device` accepts a device object. Empty `id` values become UUIDs. The saved device is returned, with nicknames and tags normalized.
- `delete-device` accepts `{"device_id":"..."}` and returns `{"deleted":true}` or `{"deleted":false}`.
- `set-pinned` accepts `{"device_id":"...","pinned":true}` and returns `{"updated":true,"device_id":"...","pinned":true}`. Pinning a discovered device saves it first.
- `record-recent` accepts a recent launch object and returns the normalized record. A launch with the same protocol and `target_key` replaces the older row. Optional `payload_json` is a JSON string with launch fields such as `host`, `port`, `username`, and `query`.
- `remove-recent` accepts `{"recent_id":"..."}` and returns `{"removed":true}` or `{"removed":false}`.
- `clear-recents` accepts an empty body or `{}` and returns `{"ok":true}`.
- `import-raycast` merges Remote Devices LocalStorage JSON and returns a summary.
- `import-raycast-tolerant` accepts the same input. It removes credential-bearing alternate URLs, skips incompatible records, and returns their counts. It preserves distinct launch destinations such as the same host on different ports.

`import-raycast` reads one JSON object from stdin. Keys and values match a
Remote Devices `LocalStorage.allItems()` dump. Saved devices use keys
`device:<nickname>` and JSON string values with `protocol`, `pinned`, and the
protocol target fields `host`, `port`, `username`, `rdpFile`, `rustdeskId`,
`anydeskId`, `customUrl`, and `tag`. Recents use keys that start with `recent:`
and JSON string values with `label`, `protocol`, `target`, `openedAt`, and the
same optional launch fields. Parsed objects are also accepted in place of the
JSON strings. Supported protocols are `rdp`, `ssh`, `vnc`, `rustdesk`,
`anydesk`, and `url`. Other keys, including live SSH config and `.rdp` folder
entries, are ignored. The command never opens or deletes Raycast storage.

When a Farhop device already has the same normalized nickname, host, and
protocol, the Farhop row is kept. Otherwise a nickname clash is saved as a
unique `nickname-raycast` value, truncated to 40 characters when needed.
Repeated imports keep the earlier Farhop or imported row. Recents use the
Farhop payload format. An older imported launch does not replace a newer Farhop
launch with the same protocol and target. The merge runs in one SQLite
transaction. Invalid dumps fail with no inventory change. Stdout is:

```json
{
  "ok": true,
  "devices_imported": 1,
  "devices_kept": 0,
  "devices_renamed": 0,
  "recents_imported": 1,
  "recents_kept": 0,
  "ignored_keys": 0
}
```

The CLI uses the same `FARHOP_DATA_DIR` override as the desktop app. Read
commands need an existing database. Write commands create or open the database
the same way the desktop app does. The CLI rejects URLs with embedded credentials.
Errors go to stderr with a nonzero exit code. Import errors omit LocalStorage
values and recent keys, which can contain connection targets.

## Development

Requirements: Rust stable, Node.js 24, and pnpm.

```bash
pnpm install
pnpm tauri dev
```

`main` holds product code without the test suite. The tests live on `dev`.

Headless checks on `main`:

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
pnpm typecheck
pnpm lint
pnpm build
pnpm format:check
```

Run the test suite from the `dev` branch.

On Windows, use `pnpm.cmd` if `pnpm` is not on `PATH`.

Release signing, notarization, and updater secrets are documented in
[docs/signing-and-releases.md](docs/signing-and-releases.md).

## License

[MIT](LICENSE)
