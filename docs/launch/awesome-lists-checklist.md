# Awesome-list checklist for Farhop

Drafts only. Do not open issues or pull requests on any awesome list
until `v0.1.x` has real-world stability and Krish approves that
specific submission.

Re-read each contributing file on the day of submission. Inclusion
rules change. This checklist was prepared from the live list pages
and contribution docs, and it is not a submission.

Farhop is MIT licensed, free, and open source:
https://github.com/krxshp/farhop

Use synthetic examples only if a list asks for screenshots.

## Global rules before any list PR

1. Wait until after the 10 to 14 day community launch and at least
   one stable `v0.1.x` release.
2. Confirm the GitHub Release, README install steps, and license are
   public.
3. Search the target list for Farhop and for close duplicates.
4. Submit one project per pull request or issue.
5. Ask Krish for approval for that list.
6. If the list bans machine-generated submissions, Krish writes the
   entry and opens the PR himself. Do not paste these drafts into
   those pull requests as if a person had authored them.
7. Do not mention personal machines, IPs, or hostnames.

## awesome-mac

Repository: https://github.com/jaywcjlove/awesome-mac

PLAN.md named Open Source, Remote Desktop, and Developer Tools. The
live README uses these nearby sections instead:

- `Remote Login Software`: best primary section. Existing entries
  include Royal TSX, RustDesk, Windows App, and Hop, a menu bar
  launcher with Tailscale discovery.
- `Utilities` / `Menu Bar Tools`: secondary option, because Farhop
  is a resident menu bar launcher.
- `Developer Tools` / `Developer Utilities`: weaker fit. Use only if
  a maintainer asks to move the entry.

There is no section titled exactly `Remote Desktop` or
`Open Source Apps`. Open source is marked with the `[OSS]` badge,
freeware with `[FREE]`. Farhop is a Tauri app with a web UI, so do
not add the native-app `[NAT]` badge unless a maintainer says the
macOS bundle qualifies.

### Inclusion and PR rules

- Search previous suggestions first.
- One suggestion per pull request.
- Title-case the app name in the form `[Farhop](link)`.
- Add the entry in alphabetical order in the chosen section.
- Keep the description to one useful sentence.
- Update `README.md`, and also `README-zh.md`, `README-ja.md`, and
  `README-ko.md` if the contributing guide still requires the
  multilingual sync.
- AI-assisted edits are allowed if the PR follows category, order,
  wording, and multilingual rules. Prefer the list's maintainer
  skill when using an agent.
- Farhop should already be a usable Mac app with a public release.

### Draft single-line entry

For `Remote Login Software`, alphabetical placement is near other
`F` names. Check the live section on the day of the PR.

```text
* [Farhop](https://github.com/krxshp/farhop) - Menu bar launcher that finds Tailscale and LAN machines and opens Screen Sharing, Windows App, or SSH. [![][OSS]](https://github.com/krxshp/farhop) ![][FREE]
```

If Krish prefers `Menu Bar Tools` instead:

```text
* [Farhop](https://github.com/krxshp/farhop) - Menu bar launcher for Tailscale and LAN machines, with a Quick Switcher that hands off to Screen Sharing, Windows App, or SSH. [![][OSS]](https://github.com/krxshp/farhop) ![][FREE]
```

Submit only one of these, in one section, after approval.

## awesome-selfhosted

Repository: https://github.com/awesome-selfhosted/awesome-selfhosted

Data repository for submissions:
https://github.com/awesome-selfhosted/awesome-selfhosted-data

### Server-side inclusion rules

This list is Free Software network services and web applications
that can be hosted on your own servers. The `Remote Access` section
currently lists servers and web gateways such as Guacamole,
MeshCentral, and ShellHub. Farhop is a desktop client. It is not a
self-hosted server.

The contributing guide also says software does not qualify when it
is a desktop, mobile, or command-line application that relies on a
separate file synchronization or server program. Farhop is a desktop
launcher for machines and services the user already runs.

Other rules that still matter if a maintainer ever disagrees with
that reading:

- First tagged release must be more than 4 months old.
- The project must be actively maintained.
- Installation instructions must work.
- The software must not already be listed on awesome-sysadmin.
- Machine or LLM-generated contributions are not allowed and can
  result in a ban.
- The pull request template includes a checkbox that the submission
  was done by a human.

Recommendation: do not submit Farhop to awesome-selfhosted. Record
the decision in the launch issue after Krish agrees. If a future
Farhop server or web UI exists, re-evaluate then.

### Draft single-line entry

Do not submit this. It is only here so the inclusion check is
visible. If Krish later decides a human-written client exception is
worth asking about, he should rewrite the wording himself.

```md
- [Farhop](https://github.com/krxshp/farhop) - Desktop launcher for Tailscale and LAN machines. `MIT` `Rust`
```

The `Remote Access` section is the only nearby category, and it is
still a poor fit for a desktop client.

## Sibling lists

PLAN.md named these as better homes if awesome-selfhosted rejects a
desktop launcher.

### awesome-sysadmin

Repository: https://github.com/awesome-foss/awesome-sysadmin

Data repository:
https://github.com/awesome-foss/awesome-sysadmin-data

Target section: `Remote Desktop Clients`. Current entries include
Remmina, TigerVNC, and X2Go. The section describes remote desktop
client software and points at awesome-selfhosted `Remote Access` for
servers.

Rules that affect Farhop:

- The project should be intended for professional setup, not only
  personal use. Homelab and small-fleet use may or may not count.
  Ask Krish before treating this as a yes.
- First release age, maintenance, and working install docs still
  apply in the same family of lists.
- Descriptions should avoid redundant words such as free or
  open-source.
- Machine or LLM-generated contributions are not allowed.
- Agents must not open the issue or pull request.

Draft single-line entry, for Krish to rewrite before any human
submission:

```md
- [Farhop](https://github.com/krxshp/farhop) - Desktop launcher that discovers Tailscale and LAN machines and opens native remote clients. ([Source Code](https://github.com/krxshp/farhop)) `MIT` `Rust`
```

### awesome-tailscale

Repository: https://github.com/Valien/awesome-tailscale

This is a short community list of Tailscale-related GitHub projects.
The README asks for a pull request and does not publish a long
inclusion policy. Keep the entry factual and alphabetize if the live
list is still alphabetical.

Draft single-line entry:

```md
- [Farhop](https://github.com/krxshp/farhop) - Desktop launcher that reads `tailscale status --json` and opens Tailscale machines in native remote clients
```

### awesome-windows

There is no single official `awesome-windows` repository. Two active
lists are the practical targets. Re-check stars and rules before
any submission.

#### 0PandaDEV/awesome-windows

https://github.com/0PandaDEV/awesome-windows

- Target sections: `Application Launchers` first, `Remote Access`
  second.
- Submission criteria on the README: at least 100 GitHub stars and
  at least 30 days since the first commit.
- The list rejects low-effort or off-category apps.
- Contributions can go through the Add Application issue template
  or a pull request.

Draft single-line entry for `Application Launchers`:

```text
* Farhop - Keyboard launcher that finds Tailscale and LAN machines and opens RDP, SSH, or VNC in native Windows clients. ![Open-Source Software][oss]
```

If a maintainer prefers `Remote Access`:

```text
* Farhop - Finds Tailscale and LAN machines and opens them with Remote Desktop, SSH, or a VNC viewer. ![Open-Source Software][oss]
```

Do not submit until the star and age thresholds are actually met,
unless Krish wants to wait longer.

#### thechampagne/awesome-windows

https://github.com/thechampagne/awesome-windows

- Follow the contribution guide: one suggestion per pull request,
  short description ending with a period, alphabetical order, OSS
  mark for open source.
- Choose the closest existing category on the live README, likely
  a utilities or remote-access grouping if one is present that day.

Draft single-line entry:

```text
* [Farhop](https://github.com/krxshp/farhop) - Keyboard launcher for Tailscale and LAN machines that opens native remote clients. ![Open-Source Software][oss]
```

Use the icon markup the live README uses on the day of the PR.

## Submission order after approval

1. Confirm `v0.1.x` stability and Krish's per-list approval.
2. Submit `awesome-mac` under `Remote Login Software` if the Mac
   build is the strongest public artifact.
3. Submit `awesome-tailscale`.
4. Consider `awesome-sysadmin` only if Krish agrees Farhop fits a
   professional client list, and only with a human-written entry.
5. Consider an `awesome-windows` list only after its star and age
   rules are met.
6. Skip `awesome-selfhosted` unless Farhop later ships a
   self-hosted server component.

Stop after any rejection. Do not resubmit the same week with a
rewritten pitch unless Krish asks.
