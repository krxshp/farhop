# Troubleshooting

This guide covers the setup problems Farhop users hit most often. Examples
use synthetic names such as `workstation.example.ts.net`, `100.64.0.10`,
`192.0.2.50`, and `nas.local`.

## URL schemes for RustDesk, AnyDesk, and VNC

Farhop opens `rustdesk://`, `anydesk:`, and `vnc://` through the operating
system URL handler. Those schemes exist only after the matching app has
been installed and launched at least once.

If a launch does nothing:

1. Install RustDesk, AnyDesk, or a VNC viewer.
2. Open that app once so it can register its URL scheme.
3. Try the Farhop launch again.
4. On Windows, confirm the scheme in Settings, Apps, Default apps.
5. On macOS, confirm the handler with the app itself. Screen Sharing
   already owns `vnc://` on a stock Mac.

You can also set a preferred binary in Farhop Settings. For RustDesk that
path uses `rustdesk --connect <target>` instead of the URL scheme.

RustDesk URI style is configurable:

- `rustdesk://connection/new/<target>` (default)
- `rustdesk://<target>`

## macOS `.rdp` files and Windows App

On macOS, Farhop opens RDP profiles with Windows App by default. Install
Windows App from the Mac App Store, then launch a device over RDP.

If Finder or another app opens the `.rdp` file:

1. Select any `.rdp` file in Finder.
2. Choose Get Info.
3. Under Open with, pick Windows App.
4. Click Change All.

You can also set a preferred RDP app name in Farhop Settings. Generated
cache files live in the Farhop app data `rdp-cache/` folder and always
include `prompt for credentials:i:1`.

## Windows SSH, Windows Terminal, and OpenSSH

Windows SSH needs the OpenSSH Client. Install it from Settings, System,
Optional features, then confirm `ssh.exe` runs in a terminal.

Farhop chooses the SSH launcher in this order:

1. Your preferred SSH app, if set
2. Windows Terminal, if `wt.exe` is available on `PATH` or at
   `%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe`
3. OpenSSH `ssh.exe` in a new console window

Windows Terminal starts a tab with `wt.exe new-tab -- ssh ...`. That keeps
the session in a modern terminal. Direct `ssh.exe` opens a visible console
window so the SSH session is not hidden.

Notes:

- `ssh://` is not a reliable built-in Windows handler. Prefer Windows
  Terminal or `ssh.exe`.
- If a saved `~/.ssh/config` alias exists, Farhop launches that alias so
  `IdentityFile` and `ProxyJump` still apply.
- Example alias target: `ssh alex@nas.local`

## Tailscale CLI path, logout, and stopped state

Tailscale Local CLI discovery is on by default and does not need an API
token. Farhop looks for the CLI in this order:

- `PATH`
- macOS: `/Applications/Tailscale.app/Contents/MacOS/Tailscale`,
  `/opt/homebrew/bin/tailscale`, `/usr/local/bin/tailscale`
- Windows: `%ProgramFiles%\Tailscale\tailscale.exe`,
  `%ProgramFiles(x86)%\Tailscale\tailscale.exe`
- Linux: `/usr/bin/tailscale`

Settings shows a Tailscale status pill. Common messages:

- Tailscale CLI was not found on this machine.
- Tailscale is installed but needs login.
- Tailscale is installed but needs machine authorization.
- Tailscale is installed but stopped.
- Tailscale is installed but is not running.
- Tailscale CLI timed out after 5 seconds.

Fix:

1. Install Tailscale and sign in.
2. Start Tailscale if it is stopped.
3. Run `tailscale status` yourself. If that command fails, Farhop cannot
   read the tailnet either.
4. Confirm a peer such as `workstation.example.ts.net` appears in that
   output.
5. Keep **Tailscale Local CLI** enabled in Farhop Settings, then use
   Refresh Discovery.

LAN, SSH config, and saved devices still appear when Tailscale is
unavailable.

Optional Tailscale API discovery is a separate toggle. It stays off unless
you enable it and save a token in the OS credential store.

## LAN mDNS discovery and firewalls

Local Network mDNS / Bonjour is on by default. Farhop browses DNS-SD
services on UDP port 5353.

If LAN machines such as `nas.local` never appear:

1. Confirm **Local Network mDNS / Bonjour** is enabled.
2. Put the computer on the same local network as the target. Guest Wi-Fi
   and client isolation often block mDNS.
3. On Windows, allow Farhop on Private networks in Windows Defender
   Firewall. UDP 5353 must be allowed for local discovery.
4. On macOS, grant Local Network permission if the system prompt appears.
   You can review it later under System Settings, Privacy & Security,
   Local Network.
5. Some VPNs and endpoint tools filter multicast. Test with the VPN
   paused if LAN discovery is empty.
6. Use Refresh Discovery after changing the network.

mDNS does not replace Tailscale. A machine can still appear through
Tailscale when LAN multicast is blocked.

## Global hotkey conflicts

Default shortcuts:

- Windows: `Alt+Space`
- macOS: `Option+Space`

If another launcher already owns that shortcut, Farhop shows a hotkey
conflict message and the Quick Switcher will not open from the keyboard.

To change it:

1. Open Farhop from the tray or menu bar.
2. Open Settings.
3. Under General & Shortcuts, set Global Hotkey.
4. Use Record Hotkey, or type a combo such as `Ctrl+Shift+Space`.
5. Reset to default if you want the original shortcut back.

The tray menu label includes the current shortcut. After a conflict, pick
a combo that Spotlight, Raycast, PowerToys Run, and other launchers do
not already use.

## Opt-in LAN port probing

**Opt-in LAN Port Probing** is off by default. Leave it off unless you
need Farhop to guess protocols on hosts that were already discovered.

When enabled, Farhop may probe these ports on those known hosts only:

- `3389` for RDP
- `22` for SSH
- `5900` for VNC
- `21118` for RustDesk direct IP

Farhop never runs an unsolicited subnet-wide scan. A single-device Detect
Ports action uses the same port list.

If probing looks noisy on your network, turn the toggle off. Online
status checks are separate and only test a device's primary protocol port.

## Wake-on-LAN

Wake-on-LAN needs a saved MAC address on the device, for example
`AA:BB:CC:DD:EE:FF`. Farhop then sends a UDP magic packet. The default
target is broadcast `255.255.255.255` on port `9`.

If the machine does not wake:

1. Enable Wake-on-LAN in the target BIOS or UEFI, and on the NIC.
2. Use a wired Ethernet link when possible. Many Wi-Fi adapters ignore
   magic packets while asleep.
3. Confirm the saved MAC belongs to the sleeping machine.
4. If limited broadcast is filtered, set the device Wake-on-LAN broadcast
   to the subnet broadcast address for that LAN.
5. Remember that many routers do not forward Wake-on-LAN across subnets
   or over Tailscale. Wake the machine on the local network first, then
   connect.
6. After the host is up, launch RDP, SSH, or VNC as usual. Farhop can
   wait and poll when that action is available.

Wake-on-LAN does not store a remote password. The later remote session
still authenticates in the native client.
