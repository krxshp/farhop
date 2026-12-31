# Security Policy

Farhop is a local-first desktop launcher. Please report security issues
privately so they can be fixed before public discussion.

## Reporting a vulnerability

Open a private GitHub Security Advisory:

https://github.com/krxshp/farhop/security/advisories/new

Include:

- A short description of the issue
- Affected version or commit
- Steps to reproduce with synthetic data only
- Impact, if known

Do not file a public issue for an unfixed vulnerability. Do not attach
real device names, IP addresses, hostnames, SSH configs, `.rdp` files, or
credentials.

## Supported versions

`v0.1.0` is the first planned public release. Until that tag exists, only
the current `main` branch is in scope.

## Local-first and zero-password boundaries

Farhop is designed around these limits:

1. **No stored remote passwords.** Farhop never stores remote passwords,
   passphrases, or SSH private keys. Native clients prompt for credentials
   themselves.
2. **RDP cache always prompts.** Generated `.rdp` files always include
   `prompt for credentials:i:1` and never write a saved RDP password.
3. **Optional API tokens stay in the OS store.** A Tailscale API token, if
   you choose to save one, lives only in macOS Keychain, Windows Credential
   Manager, or Linux Secret Service. It is not written to `farhop.db`,
   settings JSON, logs, or portable backups.
4. **Zero shell interpolation.** Farhop starts programs with argv arrays.
   It does not build `sh -c` or `cmd /c` command strings from hostnames,
   aliases, or URLs.
5. **Blocked URI schemes.** Custom URLs reject `javascript:`, `data:`,
   `vbscript:`, and `file:`.
6. **Zero telemetry.** Farhop has no analytics, tracking, accounts, or
   automatic cloud sync. Network use is limited to enabled discovery,
   optional Tailscale API calls, opt-in local reachability checks,
   Wake-on-LAN packets you trigger, and user-controlled update checks
   against GitHub Releases.

## What Farhop does send on the network

When the matching feature is enabled, Farhop may:

- Run the local Tailscale CLI
- Call the Tailscale API if you turn that option on and save a token
- Browse mDNS on the local network
- Check whether a known host accepts a TCP connection on its primary port
- Probe common remote ports only after you opt in, and only on hosts
  already discovered
- Send a Wake-on-LAN magic packet when you request it
- Check GitHub Releases for a signed update when automatic checks are
  enabled or when you choose Check for Updates

Farhop does not run unsolicited subnet-wide port scans.

## Public repository hygiene

This repository, its issues, and its pull requests are public. Never post
personal machine data. Use synthetic examples such as
`workstation.example.ts.net`, `100.64.0.10`, `192.0.2.50`, and `nas.local`.
