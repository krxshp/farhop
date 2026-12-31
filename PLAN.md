# Farhop Plan

**Tagline:** Every machine you own, one hop away.

Farhop is a lightweight, local-first, keyboard-first desktop launcher for macOS and Windows (with Linux as a nice-to-have) that automatically discovers your machines over Tailscale and your local network and opens them in the remote clients you already use: RDP, SSH, VNC / Screen Sharing, RustDesk, AnyDesk, and custom remote URLs.

Extensions for Raycast, Alfred, PowerToys, and Stream Deck come later after the full desktop app ships.

---

## Positioning and Competitors

Farhop's core thesis is simple: **discover and launch, do not embed or lock in.** Most remote connection managers try to bundle every protocol viewer and a cloud-synced password vault into a heavy enterprise suite. Farhop stays tiny, stores zero passwords, discovers machines automatically, and hands off to the native apps people already have configured.

| App | Platforms | Pricing / License | Auto-Discovery | Approach | Trade-off vs. Farhop |
| --- | --- | --- | --- | --- | --- |
| **Royal TSX / Royal TS** | macOS, Windows | Paid (closed source) | Manual / plugins | Heavy enterprise manager + embedded viewers | Expensive, large UI, manual setup, no native Tailscale discovery |
| **Devolutions RDM** | macOS, Windows, Linux | Freemium / Paid (closed) | Enterprise sources | All-in-one IT suite + vault | Very heavy footprint and steep setup for personal/homelab fleets |
| **mRemoteNG** | Windows only | Free (GPL) | Manual | Tabbed Windows-only wrapper | No macOS support, aging UI, no Tailscale or mDNS discovery |
| **Remmina** | Linux only | Free (GPL) | Manual | Embedded Linux viewers | No macOS or Windows desktop app, no Tailscale discovery |
| **Termius** | macOS, Windows, Linux, mobile | Subscription (closed) | Cloud sync | Embedded SSH/SFTP client | SSH-only (no RDP, VNC, RustDesk, AnyDesk), account/subscription focus |
| **Farhop** | **macOS, Windows (Linux bonus)** | **Free, MIT open source** | **Tailscale CLI/API + LAN mDNS + SSH config + `.rdp` folders** | **Fast tray launcher that delegates to native clients** | **Zero passwords stored, tiny footprint, instant keyboard switcher** |

---

## 1. Tech Stack Choice and Reasoning

**Choice: Tauri v2 (Rust backend + React 19 / TypeScript / Vite / Tailwind CSS frontend).**

### Why Tauri v2 wins for Farhop

1. **Small and resident-friendly:** A tray/menu-bar launcher stays running all day. Tauri v2 produces ~8-15 MB installers and idles around ~30-60 MB RAM by using the OS WebView (WebKit on macOS, WebView2 on Windows, WebKitGTK on Linux), versus Electron's 120-180 MB installers and 150-300+ MB idle memory.
2. **Instant Quick Switcher latency:** Rust handles the global hotkey (`tauri-plugin-global-shortcut`), tray menu (`tauri::tray`), background discovery loops, and OS launches directly without Node IPC overhead. Keeping the Quick Switcher window pre-warmed (hidden) delivers sub-50 ms hotkey-to-typing latency.
3. **First-class Rust crates for every backend need:**
   - Local mDNS/Bonjour: `mdns-sd` (pure Rust, zero Apple Bonjour SDK dependency on Windows).
   - Async networking (optional port probing, reachability, Wake-on-LAN): `tokio`.
   - Local database: `rusqlite` (bundled SQLite with WAL mode, zero external runtime).
   - OS credential store (for optional Tailscale API tokens): `keyring` (macOS Keychain, Windows Credential Manager, Linux Secret Service).
   - Signed auto-updates: `tauri-plugin-updater` with Ed25519 signature verification over GitHub Releases.
4. **Shared core for future extensions:** Putting all discovery, parsing, validation, and launching logic into a UI-free Rust crate (`crates/farhop-core`) lets future Raycast, Alfred, PowerToys, and Stream Deck extensions talk to a tiny local CLI or IPC bridge without duplicating logic.
5. **Fast UI iteration and contributor access:** React + TypeScript + Tailwind CSS gives macOS/Windows/Linux visual parity, strong keyboard accessibility, and headless testing with Vitest and Playwright.

### Rejected Alternatives

- **Electron:** Too heavy in disk and idle RAM for an always-on launcher; undermines Farhop's lightweight positioning.
- **Dual native (SwiftUI + WinUI 3 / C#):** Doubles UI code and maintenance, delays cross-platform parity, and drops Linux.
- **Flutter / Rust-only GUI (Iced, Slint, GPUI):** Flutter bundles a heavier runtime with weaker desktop tray/accessibility ergonomics; Rust-only GUI toolkits have smaller ecosystems and slower UI/accessibility iteration than React + Tailwind in Tauri v2.

---

## 2. Architecture

Farhop uses a strict three-layer workspace so all business logic runs and tests headlessly without a WebView or OS desktop session.

```text
farhop/
  crates/
    farhop-core/          # Pure Rust library (zero Tauri/UI dependencies)
      src/
        model/            # Device, Endpoint, Protocol, Tag, RecentLaunch, Settings
        protocols/        # Validators, URI builders, .rdp generator/parser, direct-query parser
        importers/        # Read-only ~/.ssh/config parser & .rdp/.rdpw folder scanner
        discovery/        # Tailscale CLI, optional Tailscale API, mDNS, opt-in port prober
        reconciler/       # Cross-source deduplication and OS-to-protocol default mapping
        launcher/         # OS-agnostic LaunchPlan builder + OsLauncher trait & OS adapters
        wol/              # Wake-on-LAN UDP magic packet sender
        storage/          # SQLite repository (rusqlite), migrations, rdp-cache, JSON backup
        secrets/          # SecretStore trait + OS keyring implementation
  src-tauri/              # Thin Tauri v2 desktop shell
    src/
      commands/           # #[tauri::command] handlers delegating to farhop-core
      tray.rs             # Menu bar / system tray icon and dynamic menu
      windows.rs          # Quick Switcher (pre-warmed) and Main Window lifecycle
      hotkey.rs           # Global shortcut registration and conflict reporting
      events.rs           # Backend -> Frontend event stream (devices, status, errors)
  src/                    # React + TypeScript + Vite + Tailwind frontend
    windows/
      quick-switcher/     # Frameless Spotlight-style launcher surface
      main/               # Full device library, inspector, importers, settings
    components/           # Shared device rows, protocol badges, action palette, forms
    lib/                  # Typed Tauri IPC bindings, fuzzy search/ranking, keyboard hooks
```

### Key Architectural Decisions

- **Backend owns truth; frontend owns instant filtering:** `farhop-core` maintains the canonical device inventory and runs background discovery timers. When anything changes, `src-tauri` emits compact snapshots (`devices:updated`, `status:updated`) to the frontend, where client-side fuzzy matching keeps keystroke filtering instantaneous.
- **Testable `LaunchPlan` boundary:** The launcher builds a structured `LaunchPlan` (executable path, argv list, target URL, or cached `.rdp` file path) before handing it to an `OsLauncher` trait. Headless unit tests verify every platform's exact launch behavior without spawning external apps.
- **Reuse from `krxshp/raycast-remote-devices`:** All hardened validation rules, `.rdp` generation/parsing, `~/.ssh/config` `Include` flattening, direct-query parsing, and RustDesk/AnyDesk/SSH/VNC URI formatting are carried forward directly into `farhop-core` and extended for desktop capabilities.

---

## 3. Discovery Design

Auto-discovery is Farhop's headline feature. Discovery providers implement a shared `DiscoveryProvider` trait and run asynchronously in the background without blocking app startup.

### 3.1 Tailscale Local CLI (Zero-Config Default)

- **Mechanism:** Runs `tailscale status --json` directly via `tokio::process::Command` (never through a shell, 5-second timeout).
- **Binary lookup order:**
  - macOS: `tailscale` on `PATH`, `/Applications/Tailscale.app/Contents/MacOS/Tailscale`, `/opt/homebrew/bin/tailscale`, `/usr/local/bin/tailscale`.
  - Windows: `tailscale.exe` on `PATH`, `%ProgramFiles%\Tailscale\tailscale.exe`, `%ProgramFiles(x86)%\Tailscale\tailscale.exe`.
  - Linux: `tailscale` on `PATH`, `/usr/bin/tailscale`.
- **Extracted fields:** `ID` (stable node key), `HostName`, `DNSName` (MagicDNS short name and FQDN), `OS`, `TailscaleIPs` (IPv4 `100.x` primary, IPv6 fallback), `Online`, `Active`, `LastSeen`, `Tags`, and `SSHHostKeys` (indicates Tailscale SSH support).
- **Refresh cadence:** On startup, every 30 seconds while active, on manual refresh (`Cmd/Ctrl+R`), and on system wake / network change.
- **Failure handling:** If Tailscale is not installed, stopped, or signed out, Farhop records a clean status message in Discovery settings and continues showing all other sources with zero error popups.

### 3.2 Tailscale API (Optional)

- **When useful:** Users who want tailnet inventory from a machine without the local CLI active or want API-level metadata.
- **Auth:** Optional Tailscale OAuth client credentials or API access token stored strictly in the OS credential store (`keyring`), never in SQLite or config files.
- **Endpoint:** `GET https://api.tailscale.com/api/v2/tailnet/-/devices` (or user-specified tailnet). Off by default.

### 3.3 Local Network mDNS / Bonjour

- **Mechanism:** Pure-Rust `mdns-sd` daemon browsing standard remote service types on LAN interfaces:
  - `_ssh._tcp.local.` and `_sftp-ssh._tcp.local.` (SSH)
  - `_rfb._tcp.local.` (VNC / macOS Screen Sharing)
  - `_rdp._tcp.local.` (RDP where advertised)
  - `_smb._tcp.local.` (Windows, macOS, and NAS discovery + OS hints)
  - `_workstation._tcp.local.` (Linux Avahi hosts)
  - `_device-info._tcp.local.` (Apple hardware model hints via TXT records)
- **Lifecycle:** Tracks service discovery, IP/port updates, and TTL removal so offline LAN machines smoothly transition to offline rather than flickering.

### 3.4 Online Status and Optional Port Probing

- **Tailscale devices:** Online state comes directly from `tailscale status --json` with zero extra network packets.
- **LAN / Saved / SSH devices (configurable):** Lightweight async TCP connect check to the device's primary protocol port (1.5-second timeout, bounded concurrency max 16, 60-second cache TTL) drives the green/gray status dot.
- **Protocol port probing (strictly opt-in, off by default):** When enabled by the user, probes common remote ports (`3389` RDP, `22` SSH, `5900` VNC, `21118` RustDesk direct IP) only on already-discovered hosts (such as an `_smb._tcp` host that does not advertise `_rdp._tcp`) or via an explicit "Detect Ports" action on a single device. Farhop never runs unsolicited subnet-wide port scans automatically.

### 3.5 OS-to-Default-Protocol Mapping

When a discovered machine has no user-saved protocol override, Farhop chooses its default protocol deterministically:

1. **User override** (always wins once saved).
2. **Single explicitly advertised protocol** (for example, an mDNS host advertising only `_rfb._tcp` defaults to VNC).
3. **OS hint mapping:**
   - `windows` -> **RDP** (port 3389)
   - `macos` / `darwin` -> **VNC / Screen Sharing** (port 5900), with SSH attached as a secondary endpoint when `_ssh._tcp` or port 22 is present
   - `linux` / `freebsd` / `openbsd` / `unix` -> **SSH** (port 22)
4. **Fallback:** SSH if an SSH config entry or port 22 exists; otherwise prompt to choose a protocol on first launch.

Mobile Tailscale peers (`ios`, `android`) are hidden by default with a settings toggle ("Show mobile peers") to keep the launcher focused on computers.

### 3.6 Deduplication and Reconciliation

A single computer often appears in Tailscale, mDNS, `~/.ssh/config`, and Saved Devices at once. The reconciler merges them into one unified machine record without overwriting user-defined nicknames, tags, or pins:

1. Match by explicit stored `source_key` (`tailscale_node_id`, `ssh_alias`, or `.rdp` file path).
2. Match by overlapping IP address (Tailscale IP or LAN IP).
3. Match by normalized short hostname (for example, `workstation` from `workstation.example.ts.net` and `workstation.local`), with an "Unlink / Split Device" action if two unrelated machines share a hostname.

Merged devices keep all known addresses (LAN IP and Tailscale IP) and protocols, displaying source pills and choosing the preferred reachable route (configurable: prefer Tailscale or prefer LAN).

---

## 4. Protocol Handlers per OS

Farhop delegates every connection to the native client installed on the user's machine. All launching rules from `krxshp/raycast-remote-devices` are preserved and expanded for desktop ergonomics.

| Protocol | Target Format & Validation | macOS Handler | Windows Handler | Linux Handler (Nice-to-have) |
| --- | --- | --- | --- | --- |
| **RDP** | Existing `.rdp`/`.rdpw` file, or host/IP + optional port & username | Opens `.rdp` file with configured RDP app (auto-detects **Windows App**, fallback Microsoft Remote Desktop or system default via `open [-a <app>]`) | Launches `mstsc.exe <file.rdp>` by default, or user-configured RDP app | Auto-detects Remmina (`remmina -c`), FreeRDP (`xfreerdp` / `wlfreerdp`), or `xdg-open` |
| **SSH** | `~/.ssh/config` `Host` alias (preferred so `IdentityFile` & `ProxyJump` apply) or `[user@]host[:port]` | `open [-a <terminal>] ssh://...` for `Terminal`, `iTerm2`, `Warp`, or direct `<terminal> -e ssh ...` for terminals without `ssh://` registration (`Ghostty`, `WezTerm`, `Alacritty`, `Kitty`) | Auto-detects **Windows Terminal** (`wt.exe new-tab -- ssh ...`), falls back to PowerShell/`cmd` running built-in OpenSSH `ssh.exe`, or custom terminal / PuTTY / `ssh://` handler | `$TERMINAL` or auto-detected `ghostty`, `kitty`, `wezterm`, `alacritty`, `gnome-terminal`, `konsole` spawning `ssh` |
| **VNC / Screen Sharing** | `vnc://[user@]host[:port]` | Built-in **Screen Sharing.app** (`open vnc://...`) or user-selected VNC viewer (RealVNC, TigerVNC, Screens, Jump Desktop) | User-selected VNC viewer (RealVNC, TigerVNC, TightVNC, UltraVNC) via `vnc://` or direct binary invocation; clear guidance if none installed | `xdg-open vnc://...` or configured VNC viewer |
| **RustDesk** | 6-12 digit ID (spaces stripped) or direct IP/host[:port]; style `rustdesk://connection/new/<target>` (default) or `rustdesk://<target>` | OS URL handler (`open <uri>`) or custom binary override | OS URL handler (`ShellExecuteW`) or custom binary override | `xdg-open <uri>` or `rustdesk --connect <target>` |
| **AnyDesk** | 6-12 digit ID (spaces stripped) or `name@namespace` alias; `anydesk:<target>` | OS URL handler (`open anydesk:<target>`) | OS URL handler (`ShellExecuteW`) | `xdg-open anydesk:<target>` |
| **Custom URL** | Any valid URI (`parsec://`, `moonlight://`, `teamviewer10://`, `https://`, `smb://`, `sftp://`), blocking `javascript:`, `data:`, `vbscript:`, `file:` | OS default URL handler | OS default URL handler | `xdg-open` |
| **Wake-on-LAN** | MAC address (`AA:BB:CC:DD:EE:FF`) + optional broadcast IP/port (default `255.255.255.255:9`) | Built-in Rust UDP magic packet sender | Built-in Rust UDP magic packet sender | Built-in Rust UDP magic packet sender |

### Key Protocol Details Reused from `raycast-remote-devices`

- **Ad-hoc `.rdp` generation:** Written atomically (`temp file -> rename`) inside `<app_data>/rdp-cache/<slug>-<sha256-24>.rdp` with `0600` mode (user-only ACL on Windows) and CRLF line endings:
  - `full address:s:<host[:port]>` (bracketed IPv6 when needed)
  - `username:s:<user>` (when provided)
  - `prompt for credentials:i:1`
  - `audiomode:i:0`
  - `redirectclipboard:i:1`
- **SSH cross-protocol resolution:** Launching an `~/.ssh/config` host over SSH uses the `Host` alias so SSH config options continue to work; overriding the launch to RDP, VNC, or RustDesk automatically resolves to the entry's `HostName`.
- **Copy SSH Command:** Available for any device with a valid host/alias and shell-safe username (or no username).
- **Direct Query Parsing:** Typing or pasting a target into the Quick Switcher resolves in order: Saved Device -> `.rdp` Profile -> `~/.ssh/config` Host -> Discovered Tailscale/mDNS Machine -> Direct URL (`rustdesk://`, `anydesk:`, `ssh://`, `vnc://`, safe custom URL) or `user@host` or bare `host:port` with a selected protocol. Host:port pairs are parsed before generic URI schemes so `workstation.local:3390` is never mistaken for a custom scheme.

---

## 5. Data Model and Storage

### Storage Locations

- **macOS:** `~/Library/Application Support/app.farhop.desktop/`
- **Windows:** `%LOCALAPPDATA%\Farhop\`
- **Linux:** `$XDG_DATA_HOME/farhop/`

Inside the app data folder:
- `farhop.db` (SQLite database in WAL mode with sequential schema migrations)
- `rdp-cache/` (generated ad-hoc `.rdp` files, pruned when unused for 30+ days)

### Relational Schema (`farhop.db`)

1. **`devices`**
   - `id` (TEXT PK, UUID)
   - `nickname` (TEXT UNIQUE NULLABLE, normalized lowercase, max 40 chars)
   - `display_name` (TEXT NOT NULL)
   - `os_hint` (TEXT NULLABLE: `windows`, `macos`, `linux`, `other`)
   - `default_protocol` (TEXT NOT NULL: `rdp`, `ssh`, `vnc`, `rustdesk`, `anydesk`, `url`)
   - `pinned` (INTEGER NOT NULL DEFAULT 0)
   - `hidden` (INTEGER NOT NULL DEFAULT 0)
   - `mac_address` (TEXT NULLABLE, for Wake-on-LAN)
   - `wol_broadcast` (TEXT NULLABLE)
   - `notes` (TEXT NULLABLE)
   - `created_at` / `updated_at` (INTEGER epoch ms)
2. **`device_endpoints`** (supports multiple protocols and addresses per machine)
   - `id` (TEXT PK, UUID)
   - `device_id` (TEXT FK -> `devices.id` ON DELETE CASCADE)
   - `protocol` (TEXT NOT NULL)
   - `host` (TEXT NULLABLE)
   - `port` (INTEGER NULLABLE, 1..65535)
   - `username` (TEXT NULLABLE)
   - `rdp_file_path` (TEXT NULLABLE)
   - `rustdesk_id` (TEXT NULLABLE)
   - `anydesk_id` (TEXT NULLABLE)
   - `custom_url` (TEXT NULLABLE)
   - `ssh_alias` (TEXT NULLABLE)
   - `source` (TEXT NOT NULL: `manual`, `tailscale`, `mdns`, `ssh_config`, `rdp_file`)
   - `source_key` (TEXT NULLABLE)
   - `is_primary` (INTEGER NOT NULL DEFAULT 0)
3. **`tags`** and **`device_tags`**
   - Normalized many-to-many tags (max 24 chars each) for grouping (`homelab`, `work`, `nas`, `gpu`).
4. **`recent_launches`**
   - `id` (TEXT PK), `device_id` (TEXT NULLABLE FK), `label`, `protocol`, `target_key` (deduplicated per protocol+target), `payload_json`, `launched_at` (pruned to latest 50; top 10 shown in Recents).
5. **`discovery_cache`**
   - `source`, `source_key`, `device_id` (linked device), `hostname`, `dns_name`, `ips_json`, `os_hint`, `online`, `last_seen_at`, `services_json`.
   - Allows instant cold-start rendering with last-known devices before live discovery refreshes.
6. **`settings`**
   - Key-value JSON entries: preferred apps per protocol, global hotkey, RustDesk URI style, Tailscale CLI/API toggles, mDNS toggle, port probing toggle, `.rdp` folders list, `~/.ssh/config` toggle, preferred network route (Tailscale vs LAN), theme, launch-at-login, minimize-to-tray.

### Read-Only Importers and Portable Backup

- **`~/.ssh/config`:** Strictly read-only. Flattens `Include` directives with glob support, `realpath` symlink-loop protection, max include depth 16, max file size 1 MB. Skips wildcard `Host` patterns (`*`, `?`, `!`) and `Match` blocks. Applies first-match-wins for `HostName`, `User`, and `Port`.
- **`.rdp` / `.rdpw` Folders:** Strictly read-only. Supports one or more user-picked folders (non-recursive by default, optional recursive toggle). Decodes UTF-8, UTF-16LE, and UTF-16BE BOM files and parses `full address:s:`, `server port:i:`, and `username:s:`.
- **JSON Export / Import:** Exports saved devices, endpoints, tags, pins, and non-sensitive settings to a portable JSON file for backup or migration between Mac and Windows. Never exports keychain credentials or cached `.rdp` files.

---

## 6. Security and Privacy

1. **No passwords, ever:** Farhop stores zero remote passwords, passphrases, or SSH private keys. Generated `.rdp` files always enforce `prompt for credentials:i:1` and never write `password 51`.
2. **OS credential store for optional API tokens:** Optional Tailscale API credentials live exclusively in macOS Keychain, Windows Credential Manager, or Linux Secret Service via `keyring`. They are never written to `farhop.db`, logs, or JSON exports.
3. **Zero shell interpolation:** Every external command (`tailscale`, `mstsc.exe`, `wt.exe`, `ssh`, `open`) is invoked via argv arrays (`Command::new().args(...)`), never `sh -c` or `cmd /c`.
4. **Strict input validation:** Reject control characters, leading `-` on hostnames/SSH aliases (prevents CLI flag injection), out-of-range ports, malformed IPs, non-`.rdp`/`.rdpw` profile paths, and unsafe URL schemes (`javascript:`, `data:`, `vbscript:`, `file:`). Warn users if a custom URL contains embedded credentials (`user:pass@`) or obvious query tokens.
5. **Tauri v2 least-privilege hardening:** Strict Content Security Policy (CSP), no remote scripts, explicit per-window capability allowlists, and `0600` / user-scoped permissions on `rdp-cache/` files.
6. **Local-first and zero telemetry:** No analytics, no tracking, no accounts, no automatic cloud sync. Network traffic is strictly limited to local mDNS (when enabled), optional Tailscale API (when enabled), opt-in local reachability/WoL packets, and user-controlled update checks against GitHub Releases.
7. **Public repository hygiene:** No personal device names, IPs, hostnames, SSH configs, `.rdp` files, or credentials may ever be committed or posted in issues, PRs, tests, or screenshots. All fixtures use synthetic RFC 5737 / RFC 6598 / `.local` examples.

---

## 7. UX Design (Quick Switcher, Main Window, and Tray)

Farhop is designed to feel fast, quiet, and native on both macOS and Windows, respecting OS light/dark appearance and full keyboard navigation.

### 7.1 Menu Bar (macOS) and System Tray (Windows / Linux)

- Monochrome adaptive tray icon.
- Tray menu structure:
  - **Open Quick Switcher** (shows configured hotkey)
  - Separator
  - **Pinned** (top 5 pinned devices, 1-click launch)
  - **Recent** (top 5 recent connections, 1-click launch)
  - Separator
  - **Refresh Discovery** (shows last refresh status / online count)
  - **Open Farhop** (brings Main Window to front)
  - **Settings...**
  - **Quit Farhop**
- Closing the Main Window hides it to the tray by default so the Quick Switcher hotkey stays active.

### 7.2 Global Hotkey Quick Switcher

- **Default hotkey:** `Alt+Space` on Windows and `Option+Space` (or `Cmd+Shift+H` configurable) on macOS, avoiding default collisions with Spotlight (`Cmd+Space`) and Raycast. Fully customizable in Settings with conflict feedback.
- **Window behavior:** Frameless ~640 px modal centered in the upper third of the active display; pre-warmed for instant open; auto-hides on launch, `Esc`, or focus loss.
- **Row layout (high information density, low clutter):**
  - Left: online status dot (green = online, gray = offline, hollow = unknown) + OS/protocol icon.
  - Center: primary title (nickname or hostname) + compact subtitle (`user@100.64.0.10` or `workstation.local`).
  - Right: source badge (`Tailscale`, `LAN`, `SSH`, `.rdp`, `Saved`) + protocol pill (`RDP`, `SSH`, `VNC`, `RustDesk`, `AnyDesk`) + pin indicator.
- **Keyboard shortcuts:**
  - Type anywhere: instant fuzzy filter across nickname, hostname, IP, OS, protocol, tags, source, RustDesk/AnyDesk ID, or direct-connect target.
  - `Up` / `Down` (or `Ctrl+N` / `Ctrl+P`): move selection.
  - `Enter`: connect using the device's default protocol and hide window.
  - `Cmd+K` / `Ctrl+K` (or `Tab`): open inline **Action Palette** for the selected device:
    - Connect via alternate protocol (RDP, SSH, VNC, RustDesk, AnyDesk)
    - Switch address (Tailscale IP vs. LAN IP)
    - Wake-on-LAN (if MAC address is saved)
    - Copy Address / Copy SSH Command
    - Pin / Unpin
    - Save Discovered Device / Edit Device
  - `Cmd+1..9` / `Ctrl+1..9`: launch top 9 visible items immediately.
  - `Esc`: clear search query first; hide switcher if query is empty.

### 7.3 Main Window and First-Run Experience

- **Three-pane layout (responsive down to two panes on smaller screens):**
  - **Left Sidebar:** All Machines, Pinned, Recents; Sources (Tailscale, Local Network, SSH Config, `.rdp` Files, Saved); Tags; Settings.
  - **Center List:** Filterable, sortable list with quick Launch button and status indicators.
  - **Right Inspector Drawer:** All endpoints/protocols on the machine, Tailscale + LAN addresses, Wake-on-LAN trigger (with optional "Wait and Connect" poll), tags, notes, and Edit/Delete/Hide controls.
- **First-run onboarding (zero-friction):** On first launch, Farhop immediately scans Tailscale CLI, mDNS, and `~/.ssh/config`, detects installed local clients (Windows App / `mstsc`, Terminal / Windows Terminal, Screen Sharing, RustDesk, AnyDesk), and presents a clean summary card showing discovered machines and confirming the Quick Switcher hotkey. No account signup, no wizard walls.

---

## 8. Packaging, Signing, and Auto-Update

### 8.1 Build Targets and Installers

GitHub Actions release workflow builds from tagged releases (`vX.Y.Z`):

- **macOS (`macos-latest`):** Universal binary (`aarch64-apple-darwin` + `x86_64-apple-darwin`) packaged as `.dmg` plus `.app.tar.gz` updater archive.
- **Windows (`windows-latest`):** `x86_64-pc-windows-msvc` (plus `aarch64-pc-windows-msvc` as optional target) packaged as **NSIS `.exe`** (per-user install without admin UAC friction, primary download) and **`.msi`** (for Winget/enterprise). Uses WebView2 system runtime (pre-installed on Windows 10/11) with lightweight bootstrapper fallback.
- **Linux (`ubuntu-22.04`, nice-to-have):** `.AppImage` and `.deb`.

### 8.2 Code Signing and Notarization

- **macOS:** Sign with Apple Developer ID Application certificate (`APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`) and notarize via `notarytool` (`APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` or App Store Connect API key) so Gatekeeper passes cleanly. Pre-release unsigned builds remain supported for local testing before credentials are added.
- **Windows:** Authenticode code signing to eliminate SmartScreen warnings. Primary candidates: **SignPath.io** (free tier for MIT open-source projects) or **Azure Trusted Signing**. Every release also publishes `SHA256SUMS.txt`.

### 8.3 Auto-Update and Package Managers

- **Auto-update:** `tauri-plugin-updater` fetching signed `latest.json` from GitHub Releases. Update bundles are signed with an Ed25519 key (`TAURI_SIGNING_PRIVATE_KEY` in GitHub Actions secrets; public key baked into `tauri.conf.json`). Update checks are non-intrusive (notify and let user install on next restart, with a toggle to disable automatic checks).
- **Package managers (post-v0.1.0 stable):**
  - macOS: Homebrew Cask (start with `krxshp/homebrew-tap`, then submit to official `homebrew-cask` once adoption thresholds are met).
  - Windows: Winget (`winget install krxshp.Farhop`) and Scoop manifest.

---

## 9. Testing Strategy

**Default rule: headless everywhere.** Never automate or touch the macOS desktop screen. Run GUI integration tests only on dedicated Windows/Linux test machines (`KRISH-NODE` or `KRISH-PC`) or headless CI runners.

### 9.1 Layer 1: Rust Core Unit and Integration Tests (`cargo test`)

Runs headless in seconds on every commit and PR:
- Protocol normalization, validation, blocked URL schemes, IPv4/IPv6 formatting, direct-query resolution order.
- `.rdp` content builder and UTF-8 / UTF-16LE / UTF-16BE parser, plus atomic `rdp-cache/` write and permission checks.
- `~/.ssh/config` parser with synthetic temp directories testing `Include`, globs, symlink loops, depth/size limits, wildcards, `Match`, and first-match-wins.
- Tailscale CLI JSON parser tested against synthetic fixture snapshots (Windows, macOS, Linux, offline, Tailscale SSH, mobile peers, logged-out state).
- mDNS record parser and Reconciler deduplication tests (multi-source merging, split/unlink, OS-to-protocol fallback).
- Launcher `LaunchPlan` tests per OS (macOS, Windows, Linux) via mocked `OsLauncher`.
- Wake-on-LAN 102-byte magic packet verification via local UDP loopback socket.
- SQLite migrations, CRUD, recents deduplication/pruning, and JSON export/import round-trip tests.

### 9.2 Layer 2: Frontend Unit and Component Tests (`vitest`)

Runs headless in jsdom/happy-dom:
- Fuzzy search and ranking order (pinned > exact nickname > prefix > fuzzy match).
- Quick Switcher keyboard navigation (`Up/Down`, `Enter`, `Cmd/Ctrl+K`, `Cmd/Ctrl+1..9`, `Esc`).
- Device form validation, multi-endpoint editing, and settings persistence against mocked Tauri IPC.

### 9.3 Layer 3: Headless Browser UI E2E (`Playwright`)

Runs headless Chromium against the Vite frontend with a deterministic mocked IPC bridge:
- Verifies Quick Switcher flow, Action Palette, Main Window filtering/tagging, onboarding state, dark/light themes, and ARIA keyboard accessibility on CI across OSes without opening any visible window.

### 9.4 Layer 4: Desktop GUI Smoke Tests (Windows / Linux Test Host Only)

Run strictly on `KRISH-NODE` or `KRISH-PC` (never on Krish's Mac screen):
- Launches the real compiled Tauri binary with an isolated temp `FARHOP_DATA_DIR` and `tauri-driver` WebDriver harness.
- Verifies app startup, SQLite creation, tray initialization, Quick Switcher render, and dry-run launch command dispatch.

### 9.5 PR Quality Gates (GitHub Actions)

Every PR must pass:
- `cargo fmt --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- `pnpm typecheck && pnpm lint && pnpm test && pnpm build`
- Multi-OS compile check (`ubuntu-latest`, `macos-latest`, `windows-latest`)

---

## 10. Milestones

Work is divided into small, reviewable GitHub issues (one issue, one branch, one PR).

### Milestone 0: Planning and Architecture
- [#1](https://github.com/krxshp/farhop/issues/1): Write `PLAN.md` and break Farhop into milestone issues.

### Milestone 1: M1 - Foundation and Core Engine
- [#2](https://github.com/krxshp/farhop/issues/2): Scaffold Tauri v2, Rust workspace (`farhop-core`), and React/Vite/Tailwind frontend.
- [#3](https://github.com/krxshp/farhop/issues/3): Set up GitHub Actions headless CI for Rust, frontend, and multi-OS builds.
- [#4](https://github.com/krxshp/farhop/issues/4): Implement protocol validators, URI builders, `.rdp` codec, and direct-query parser in `farhop-core`.
- [#5](https://github.com/krxshp/farhop/issues/5): Implement SQLite schema, migrations, device/endpoint/tag/recents storage, and JSON backup.
- [#6](https://github.com/krxshp/farhop/issues/6): Implement OS protocol launchers (macOS, Windows, Linux) and atomic `rdp-cache`.
- [#7](https://github.com/krxshp/farhop/issues/7): Implement read-only `~/.ssh/config` parser and `.rdp`/`.rdpw` folder scanner.

### Milestone 2: M2 - Auto-Discovery and Status
- [#8](https://github.com/krxshp/farhop/issues/8): Implement Tailscale local CLI discovery (`tailscale status --json`) and OS-to-protocol mapping.
- [#9](https://github.com/krxshp/farhop/issues/9): Implement optional Tailscale API discovery with OS credential store (`keyring`).
- [#10](https://github.com/krxshp/farhop/issues/10): Implement local network mDNS/Bonjour discovery for SSH, VNC, RDP, SMB, and Avahi.
- [#11](https://github.com/krxshp/farhop/issues/11): Implement cross-source device reconciler for deduplication and multi-address merging.
- [#12](https://github.com/krxshp/farhop/issues/12): Implement online status checks, opt-in LAN port probing, and Wake-on-LAN.

### Milestone 3: M3 - Desktop UI, Quick Switcher, and Tray
- [#13](https://github.com/krxshp/farhop/issues/13): Implement system tray / menu bar presence, dynamic tray menu, and global hotkey Quick Switcher window.
- [#14](https://github.com/krxshp/farhop/issues/14): Build Quick Switcher search, fuzzy ranking, keyboard navigation, direct-connect bar, and Action Palette.
- [#15](https://github.com/krxshp/farhop/issues/15): Build Main Window layout (sidebar sources/tags, device list, inspector drawer, multi-protocol actions).
- [#16](https://github.com/krxshp/farhop/issues/16): Build Add/Edit Device form, protocol overrides, Wake-on-LAN, and Copy SSH Command UI.
- [#17](https://github.com/krxshp/farhop/issues/17): Build Settings view (preferred apps, discovery, `.rdp` folders, hotkey, theme, Tailscale API) and first-run onboarding.

### Milestone 4: M4 - Packaging, Signing, Updates, and Verification
- [#18](https://github.com/krxshp/farhop/issues/18): Add headless Playwright UI E2E tests and Windows desktop GUI smoke test suite.
- [#19](https://github.com/krxshp/farhop/issues/19): Configure macOS DMG, Windows NSIS/MSI, and Linux AppImage/deb bundling, icons, and release workflow.
- [#20](https://github.com/krxshp/farhop/issues/20): Configure macOS signing/notarization, Windows Authenticode signing, and signed auto-updates.
- [#21](https://github.com/krxshp/farhop/issues/21): Write user documentation, troubleshooting guide, `SECURITY.md`, `CONTRIBUTING.md`, and `v0.1.0` release notes.

### Milestone 5: M5 - Public Launch and Distribution (Approval Required)
- [#22](https://github.com/krxshp/farhop/issues/22): Prepare Homebrew Cask tap and Winget / Scoop manifests for `v0.1.0`.
- [#23](https://github.com/krxshp/farhop/issues/23): Prepare `v0.1.0` launch assets (synthetic demo GIF/screenshots and community post drafts) for approval.

### Future Scope (Post-v1, Do Not Build Yet)
- Extensions integrating with Farhop's local inventory/launcher: Raycast, Alfred, PowerToys Run, and Stream Deck.

---

## 11. Marketing and Launch Plan (Plan Only - Do Not Publish Yet)

All releases, screenshots, and posts require Krish's explicit approval before publishing. Every screenshot, video, and copy example must use made-up device names and RFC example IPs (never personal machines).

### 11.1 Launch Assets to Prepare Before Posting

1. **20-second hero demo GIF / MP4:** Press hotkey -> Quick Switcher opens instantly showing Tailscale + LAN devices with green online dots -> type `win` + Enter -> native RDP client launches.
2. **Polished `README.md`:** Tagline, hero GIF, 3-line pitch, competitor comparison table, zero-password privacy promise, and 1-line install instructions (DMG, Windows installer, Homebrew, Winget).
3. **Comparison & story angle:** "Built as the evolution of my Raycast Remote Devices extension because I wanted a fast, free, native-feeling Mac + Windows launcher that auto-discovers Tailscale and LAN machines and opens the clients I already use."

### 11.2 Sequenced Community Launch Schedule

Spread posts over ~10-14 days to gather early feedback, fix any v0.1.x rough edges quickly, and tailor each post to what that community actually cares about:

1. **Day 1 - r/Tailscale:** Focus on zero-config `tailscale status --json` discovery, MagicDNS/IPv4 handling, online status, OS-to-protocol defaults (Windows -> RDP, Mac -> Screen Sharing, Linux -> SSH), and no API key required.
2. **Day 2 - r/homelab:** Focus on mixed Mac + Windows + Linux homelabs, mDNS + SSH config + `.rdp` folder imports, Wake-on-LAN, and delegating to native clients instead of another heavy management console.
3. **Day 3 - r/selfhosted:** Focus on local-first design, MIT open source, zero accounts, zero telemetry, zero stored passwords, and self-hosted web console custom URLs (Proxmox, Guacamole, NAS).
4. **Day 4 - Show HN (`Show HN: Farhop - Lightweight launcher for Tailscale and LAN machines`):** Concise technical write-up covering Tauri v2 (~10 MB vs Electron), delegating vs embedding viewers, solving Windows `ssh://` and macOS `.rdp` handoff cleanly, and strict no-shell-injection launcher design. Stay available to answer technical comments.
5. **Day 6 - r/macapps:** Highlight clean macOS menu bar presence, native Apple Screen Sharing + Windows App `.rdp` support, Ghostty/iTerm2/Terminal launch, universal binary, and free MIT license.
6. **Day 8 - Product Hunt:** Launch with demo video, clean light/dark screenshots, maker story from Raycast extension to full cross-platform app, and direct GitHub Release downloads.
7. **Day 1-10 ongoing - X (Twitter):** Pin the 20-second demo clip ("Every machine you own, one hop away"), share a short technical thread on Rust mDNS + Tailscale discovery in Tauri v2, and share v0.1.1 polish updates based on community feedback.

### 11.3 Curated Awesome Lists (Week 2+, After v0.1.x Stability)

Submit clean, guideline-compliant PRs once the first release has real-world stability and initial community traction:
- **`awesome-mac`:** Submit under Remote Desktop / Developer Tools (open-source badge).
- **`awesome-selfhosted` (check inclusion rules first):** `awesome-selfhosted` primarily lists server-side self-hosted software; verify whether client/remote-access tools qualify or target sibling curated lists (`awesome-sysadmin`, `awesome-tailscale`, `awesome-windows`) where desktop remote launchers fit directly.
