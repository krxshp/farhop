# Farhop v0.1.0 launch assets

Drafts only. Nothing in this folder is approved for publication.

Farhop is Krish Patel's local-first launcher for Tailscale and LAN
machines. These files prepare the `v0.1.0` visual storyboard, community
post drafts, and awesome-list notes for Krish's review. Do not post,
announce, open awesome-list pull requests, tag a release, or publish a
GitHub Release from this work.

Every screenshot, GIF, video, post, and list entry must use made-up
device names and RFC example addresses. Never capture a real Tailscale
inventory, SSH config, `.rdp` folder, hostname, or IP address.

Related drafts:

- [post-drafts.md](post-drafts.md): community copy for Krish to edit
- [awesome-lists-checklist.md](awesome-lists-checklist.md): inclusion
  rules and draft list entries, to use only after stability and approval
- [../releases/v0.1.0.md](../releases/v0.1.0.md): draft release notes

## Approval rule

Krish must explicitly approve each external action before it happens.
Approval for one post is not approval for the next post, a list PR, a
package-manager submission, or a release.

Before any public step, confirm:

1. Krish has approved that specific post, list submission, or release.
2. The `v0.1.0` GitHub Release is published, signed as planned, and
   downloadable.
3. Every visual uses only the synthetic inventory in this document.
4. The copy in the matching draft is the copy Krish approved, after any
   edits he requested.
5. The poster will stay available for replies on that community.

If any item is missing, stop. Keep the drafts in this folder.

## Launch readiness checklist

Use this list before Day 1 of the community schedule. Unchecked items
block posting.

### Product and release

- [ ] `v0.1.0` tag and GitHub Release published after Krish's approval
- [ ] macOS universal `.dmg` and Windows NSIS `.exe` / `.msi` attached
- [ ] `SHA256SUMS.txt` attached
- [ ] Draft [v0.1.0 notes](../releases/v0.1.0.md) approved and published
- [ ] README install section points at the real release artifacts
- [ ] Homebrew Cask and Winget are described honestly: planned after
      `v0.1.0`, not advertised as available until the manifests exist
- [ ] Signing and notarization status matches what the posts will claim

### Visuals (synthetic data only)

- [ ] 20-second hero GIF or MP4 recorded from the storyboard below
- [ ] Light and dark screenshots of the Quick Switcher
- [ ] Light and dark screenshots of the main window
- [ ] Menu bar or tray still, if the recording host can show it safely
- [ ] Every frame checked for real hostnames, IPs, usernames, and paths
- [ ] Demo files stored locally for review; not uploaded to public posts
      until Krish approves

### Copy

- [ ] [post-drafts.md](post-drafts.md) reviewed and edited by Krish
- [ ] Each community post still uses only synthetic examples
- [ ] No em dashes or en dashes in the approved copy
- [ ] Claims match the shipping build: discovery sources, protocols,
      password policy, installer size, and platform support

### After `v0.1.x` is stable

- [ ] Early bug reports triaged and `v0.1.1` considered if needed
- [ ] [awesome-lists-checklist.md](awesome-lists-checklist.md) re-read
      against the live contributing files
- [ ] Krish approves each list submission separately
- [ ] Krish writes and submits any list that bans machine-generated PRs

## 10 to 14 day rollout

Spread posts over about 10 to 14 days. The pause is for early feedback
and `v0.1.x` fixes, not for extra promotion. Day numbers start only
after the release is public and Krish approves that day's post.

| Day      | Channel       | Focus                                                                                                | Approval                                             |
| -------- | ------------- | ---------------------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| 1        | r/Tailscale   | Zero-config `tailscale status --json`, MagicDNS, OS defaults, no API key                             | Required before posting                              |
| 2        | r/homelab     | Mixed Mac, Windows, and Linux labs, mDNS, SSH config, `.rdp` import, Wake-on-LAN, native clients     | Required before posting                              |
| 3        | r/selfhosted  | Local-first, MIT, no accounts, no telemetry, no stored passwords, Proxmox and Guacamole custom URLs  | Required before posting                              |
| 4        | Show HN       | Tauri v2 size, delegating vs embedding, Windows SSH and macOS `.rdp` handoff, no shell interpolation | Required before posting                              |
| 5        | Feedback      | Reply on HN and earlier threads; fix `v0.1.x` bugs                                                   | No new post unless Krish asks                        |
| 6        | r/macapps     | Menu bar, Screen Sharing, Windows App `.rdp`, Ghostty / iTerm2 / Terminal, universal DMG             | Required before posting                              |
| 7        | Feedback      | Reply on r/macapps; hold Product Hunt if the release is rough                                        | No new post unless Krish asks                        |
| 8        | Product Hunt  | Demo video, light and dark stills, maker story, GitHub downloads                                     | Required before posting                              |
| 1 to 10  | X (Twitter)   | Pin the 20-second clip, short technical thread, later `v0.1.1` notes                                 | Required before the first post and before the thread |
| 11 to 14 | Follow-up     | Answer remaining questions; do not open new channels                                                 | Required for any extra post                          |
| Week 2+  | Awesome lists | Submit only after `v0.1.x` stability and a separate approval                                         | Required per list                                    |

X posts may run across the same window as Reddit and HN. Do not pin or
publish the first X post until Krish approves it.

## Synthetic demo inventory

Use only this inventory when recording. The names and addresses are
intentionally fake.

| Name          | OS          | Source    | Address       | Default protocol     | Status            |
| ------------- | ----------- | --------- | ------------- | -------------------- | ----------------- |
| `workstation` | Windows     | Tailscale | `100.64.0.10` | RDP                  | Online, green dot |
| `mac-studio`  | macOS       | Tailscale | `100.64.0.11` | VNC / Screen Sharing | Online, green dot |
| `homelab-vm`  | Linux       | Tailscale | `100.64.0.12` | SSH                  | Online, green dot |
| `nas`         | other / NAS | LAN mDNS  | `192.0.2.25`  | custom URL or SSH    | Online, green dot |

Optional subtitle examples, still synthetic:

- `workstation.example.ts.net`
- `nas.local`
- username `alex` only when a form needs a user, never a real account

Do not show mobile Tailscale peers. Do not paste a real
`tailscale status` dump into the recording environment.

## 20-second demo storyboard

Record one take. Target length is 20 seconds. Prefer a quiet desktop,
the system light or dark theme already in use, and no notifications.

Default hotkeys to show:

- macOS: `Option+Space`
- Windows: `Alt+Space`

The shipping demo should match the OS it was recorded on. If both
platforms are recorded, keep the same synthetic inventory.

| Time           | Picture                                                        | Action and on-screen text                                                                                                                                                                       |
| -------------- | -------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0.0s to 2.0s   | Desktop with the Farhop menu bar or tray icon visible          | Press the Quick Switcher hotkey                                                                                                                                                                 |
| 2.0s to 6.0s   | Quick Switcher opens, about 640 px, upper third of the display | Show `workstation`, `mac-studio`, `homelab-vm`, and `nas` with green online dots. Source badges: Tailscale on the first three, LAN on `nas`. Protocol pills: RDP, VNC, SSH, and the NAS default |
| 6.0s to 10.0s  | Same list, still unfiltered                                    | Hold long enough to read Tailscale plus LAN in one list                                                                                                                                         |
| 10.0s to 14.0s | Search field                                                   | Type `workstation`. The list filters to that Windows machine                                                                                                                                    |
| 14.0s to 16.0s | Filtered list                                                  | Press Enter. The switcher hides                                                                                                                                                                 |
| 16.0s to 20.0s | Native RDP client                                              | Show the RDP handoff: Windows App on macOS, or `mstsc.exe` on Windows. The client may prompt for credentials. Farhop itself must not show a password field                                      |

Optional captions, if Krish wants burned-in text:

1. `Option+Space` or `Alt+Space`
2. Tailscale and LAN, one list
3. `workstation` then Enter
4. Native RDP client

End on the RDP window, not on a Farhop settings page.

### Recording rules

1. Use a dedicated `FARHOP_DATA_DIR` with only the four synthetic
   machines saved or mocked. Do not record against a live personal
   Tailscale account.
2. Record on KRISH-NODE or KRISH-PC. Do not automate Krish's Mac
   screen.
3. Hide bookmarks, other tray apps with personal names, and the real
   computer name if it appears in a title bar.
4. If the RDP client cannot connect to `100.64.0.10`, still show the
   client launching against that example address. Do not swap in a real
   host to make the connection succeed.
5. Export a GIF for README and Reddit, and an MP4 for Product Hunt and
   X. Keep both files out of public posts until Krish approves.

### Still screenshots

Capture at least these frames, each in light and dark if the UI
supports both:

1. Quick Switcher showing the four synthetic machines
2. Quick Switcher filtered to `workstation`
3. Main window list with the same inventory
4. Inspector for `workstation` showing `100.64.0.10` and RDP
5. Inspector for `nas` showing `192.0.2.25`

Product Hunt also needs a clean gallery. Reuse the approved stills.
Do not add real lab photos.

## What not to claim yet

Until the matching work is actually shipped and Krish approves the
wording, drafts should not say:

- Homebrew or Winget install commands are live
- Linux packages are a supported first-class release
- The installer is a measured size, unless the approved `v0.1.0`
  artifact has been checked. The r/macapps draft says about 10 MB as
  the Tauri v2 target. Replace that number with the real DMG size
  before posting
- Code signing or notarization is done, unless those artifacts exist

## After approval

When Krish says a specific item may go out:

1. Use the approved copy, not an unreviewed rewrite.
2. Link the GitHub repository and the published release.
3. Stay for comments on that channel.
4. Log what was posted, and when, in the issue for this work.
5. Leave every other draft unpublished.
