# Community post drafts for Farhop v0.1.0

Drafts only. Do not post any of this until Krish approves that specific
channel.

All examples are synthetic. Device names are `workstation`,
`mac-studio`, `homelab-vm`, and `nas`. Addresses are RFC examples such
as `100.64.0.10` and `192.0.2.25`.

Replace repository and release links with the published URLs after
`v0.1.0` is approved. Until then, keep `https://github.com/krxshp/farhop`
as the project link and do not invent download URLs.

Story angle, for Krish to keep or cut:

Built as the next step after my Raycast Remote Devices extension. I
wanted a small Mac and Windows launcher that finds Tailscale and LAN
machines and opens the clients I already use.

---

## 1. r/Tailscale

**Title:** Farhop: a Tailscale machine launcher that uses `tailscale status --json` and needs no API key

**Body:**

I built Farhop because I wanted a fast way to open machines on my
tailnet without pasting MagicDNS names into five different apps.

On startup, and about every 30 seconds after that, Farhop runs
`tailscale status --json` locally. That is enough to list peers, read
online state, and pick up MagicDNS names and Tailscale IPv4 addresses.
No Tailscale API key is required for this path. An optional API token
exists if you want inventory from a machine that is not running the
CLI, and that token stays in the OS credential store. It is off by
default.

When a machine has no saved protocol override, Farhop uses a simple
OS default:

- Windows: RDP
- macOS: Screen Sharing
- Linux: SSH

A synthetic example of the list I use in docs and recordings:

- `workstation` at `100.64.0.10`, Windows, RDP
- `mac-studio` at `100.64.0.11`, macOS, Screen Sharing
- `homelab-vm` at `100.64.0.12`, Linux, SSH

The Quick Switcher hotkey is `Option+Space` on macOS and `Alt+Space` on
Windows. Type `workstation`, press Enter, and Farhop hands the session
to the native client. It does not embed its own RDP or SSH viewer, and
it does not store remote passwords.

Source and downloads, once the release is public:
https://github.com/krxshp/farhop

Happy to answer questions about the CLI discovery path, MagicDNS, or
the OS defaults.

**Notes for Krish:** Post on Day 1 only after approval. Stay in the
thread for CLI and permission questions.

---

## 2. r/homelab

**Title:** Farhop: one keyboard launcher for mixed Mac, Windows, and Linux homelabs

**Body:**

My lab is a mix of a Windows box, a Mac, a Linux VM, and a NAS. I got
tired of keeping four connection managers open, so I wrote Farhop.

It builds one machine list from sources a homelab already has:

- Tailscale, through the local CLI
- LAN mDNS / Bonjour for SSH, VNC, RDP, SMB, and workstation hosts
- A read-only import of `~/.ssh/config`
- A read-only scan of folders that already contain `.rdp` files

A made-up lab list, the same one used in the demo script:

- `workstation` at `100.64.0.10` over Tailscale
- `mac-studio` at `100.64.0.11` over Tailscale
- `homelab-vm` at `100.64.0.12` over Tailscale
- `nas` at `192.0.2.25` on the LAN

If a machine is asleep and you saved its MAC address, Farhop can send
Wake-on-LAN, then you connect as usual.

The important design choice is that Farhop does not replace your
clients. RDP still opens in Windows App or `mstsc.exe`. SSH still
opens in the terminal you already configured. Screen Sharing still
uses the OS viewer. I did not want another heavy management console
sitting on top of tools that already work.

Source: https://github.com/krxshp/farhop

If you run a mixed lab, I would like to hear which discovery source
matters most: Tailscale, mDNS, SSH config, or existing `.rdp` files.

**Notes for Krish:** Post on Day 2 only after approval. Avoid listing
real lab hardware.

---

## 3. r/selfhosted

**Title:** Farhop: a local-first MIT launcher for self-hosted machines, with no accounts and no stored passwords

**Body:**

Farhop is a desktop launcher, not a hosted control plane. It runs on
macOS and Windows, keeps its inventory on the machine, and opens the
remote apps you already use.

What it does not do:

- No Farhop account
- No telemetry
- No cloud vault
- No stored remote passwords, passphrases, or SSH private keys

Generated `.rdp` files always ask the native client to prompt for
credentials.

Discovery stays local by default: Tailscale CLI, LAN mDNS, SSH config,
and `.rdp` folders. The optional Tailscale API is off unless you turn
it on.

Self-hosted web consoles fit through custom URLs. You can save a
Proxmox UI, a Guacamole gateway, or a NAS page as a normal `https://`
target and open it from the same Quick Switcher as `workstation` or
`nas`. Farhop blocks unsafe schemes such as `javascript:` and `file:`.

License is MIT. Source:
https://github.com/krxshp/farhop

This is a client for machines you already self-host. It is not a
replacement for Guacamole, Proxmox, or a NAS OS.

**Notes for Krish:** Post on Day 3 only after approval. Be ready to
explain that Farhop is a local desktop client, not a server you
install on the NAS.

---

## 4. Show HN

**Title:** Show HN: Farhop - Lightweight Mac/Windows launcher for Tailscale and LAN machines

**URL:** `https://github.com/krxshp/farhop`

**First comment:**

I wrote Farhop as a small desktop launcher for machines I already have
on Tailscale and the LAN. The app finds those machines and opens the
native client. It does not embed RDP, VNC, or SSH.

A few implementation notes:

Tauri v2 keeps the installer small compared with Electron. The target
is on the order of 10 MB, using the OS WebView. The process stays
resident in the menu bar or tray so a global hotkey can open a
pre-warmed Quick Switcher.

Discovery, validation, and launch planning live in a UI-free Rust
crate. Tailscale discovery is a local `tailscale status --json` call.
LAN discovery uses mDNS. SSH config and `.rdp` folders are imported
read-only.

Launching is a handoff problem, and the two desktop platforms are not
symmetric. On macOS, RDP means opening a generated or imported `.rdp`
file with Windows App. On Windows, there is no reliable built-in
`ssh://` handler, so Farhop starts Windows Terminal or OpenSSH
directly, and uses `ssh://` only if you pick a handler that supports
it.

Every external program is started with an argv array. Farhop never
builds a shell string, never runs `sh -c` or `cmd /c`, and never
stores remote passwords. Generated `.rdp` files always include
`prompt for credentials:i:1`.

Demo inventory used in docs is synthetic, for example `workstation` at
`100.64.0.10` and `nas` at `192.0.2.25`.

I will be here for technical questions.

**Notes for Krish:** Post on Day 4 only after approval. Use the title
above. Stay available for comments. Confirm the real installer size
before quoting a number.

---

## 5. r/macapps

**Title:** Farhop: menu bar launcher for Screen Sharing, Windows App, and SSH terminals

**Body:**

Farhop is a free MIT menu bar app for opening other machines from a
Mac.

Default shortcut: `Option+Space`. The Quick Switcher lists Tailscale
and LAN machines, then hands off to the app you already use:

- Screen Sharing for VNC, through the built-in macOS client
- Windows App for `.rdp` files
- Terminal, iTerm2, or Warp through `ssh://`
- Ghostty, WezTerm, Alacritty, or Kitty by starting `ssh` in that
  terminal

A synthetic list from the demo script:

- `mac-studio` opens Screen Sharing
- `workstation` at `100.64.0.10` opens an `.rdp` file in Windows App
- `homelab-vm` opens SSH
- `nas` at `192.0.2.25` is the LAN machine

The planned macOS download is a universal DMG of about 10 MB. Confirm
the real `v0.1.0` artifact size before this post goes out. There is no
account, and Farhop does not store remote passwords.

Source: https://github.com/krxshp/farhop

I started from a Raycast extension and wanted the same hop-to-machine
flow as a normal Mac app that also exists on Windows.

**Notes for Krish:** Post on Day 6 only after approval. Replace
"about 10 MB" with the measured universal DMG size.

---

## 6. Product Hunt

**Name:** Farhop

**Tagline:** Every machine you own, one hop away.

**Short description:** A lightweight Mac and Windows launcher that
finds Tailscale and LAN machines and opens RDP, SSH, or Screen Sharing
in the apps you already use. Local-first, MIT licensed, no stored
passwords.

**Topics:** Mac, Windows, Developer Tools, Open Source, Privacy

**Gallery notes:** Use the approved 20-second demo, plus light and
dark stills of the Quick Switcher with `workstation`, `mac-studio`,
`homelab-vm`, and `nas`. Do not upload a gallery until Krish approves.

**Maker first comment:**

I first built this as Raycast Remote Devices, a Raycast extension for
opening remote machines. That worked well on a Mac if you already
lived in Raycast. I wanted the same idea as a standalone desktop app
on Mac and Windows: one hotkey, one list of Tailscale and LAN
machines, and a handoff to the native client.

Farhop discovers peers with the local Tailscale CLI, looks at LAN
mDNS, and can import SSH config hosts and existing `.rdp` files. It
does not keep a password vault. If you type `workstation` and press
Enter, Windows App or Remote Desktop Connection opens. Farhop gets
out of the way.

The project is MIT licensed. Downloads, after the release is public,
are on GitHub. I will be in the comments.

**Notes for Krish:** Launch on Day 8 only after approval. Product Hunt
needs the published release, the demo video, and the maker comment
above, edited as you like.

---

## 7. X (Twitter)

Do not post or pin anything here until Krish approves the first X
post. The technical thread needs a second, separate approval if you
want to treat it as its own launch item.

### Hero launch post

Every machine you own, one hop away.

Farhop is a small Mac and Windows launcher for Tailscale and LAN
machines. Press a hotkey, type `workstation`, and the native RDP
client opens.

No account. No stored passwords. MIT licensed.
https://github.com/krxshp/farhop

Attach the approved 20-second demo clip.

### Technical thread (4 posts)

**1/4**

Farhop finds Tailscale peers by running `tailscale status --json` on
the local CLI. No API key is required for that path. Online state
comes from the same JSON. Example peer: `workstation` at
`100.64.0.10`.

**2/4**

LAN machines come from mDNS. A NAS can show up as `nas` at
`192.0.2.25` next to Tailscale hosts. SSH config and `.rdp` folders
are imported read-only, so existing aliases and profiles keep
working.

**3/4**

The launcher delegates. Windows machines default to RDP, Macs to
Screen Sharing, Linux to SSH. macOS RDP opens a `.rdp` file in
Windows App. Windows SSH starts Windows Terminal or OpenSSH. Farhop
does not embed those viewers.

**4/4**

External programs start from argv arrays, never from a shell string.
Generated `.rdp` files always prompt for credentials. Optional
Tailscale API tokens stay in the OS credential store.

Farhop v0.1.0: https://github.com/krxshp/farhop

**Notes for Krish:** Pin the hero post after it is approved. Share
`v0.1.1` notes later only if that release exists and you approve the
wording.
