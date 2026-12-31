# Contributing to Farhop

Thanks for helping with Farhop. This repository is public. Keep changes
small, test them headlessly, and never publish real machine data.

## Prerequisites

- Rust stable, including `rustfmt` and `clippy`
- Node.js 24
- pnpm
- Platform packages required by Tauri v2 on your OS

On Windows, prefer `pnpm.cmd` if `pnpm` is not on `PATH`.

## Local development

```bash
pnpm install
pnpm tauri dev
```

`pnpm tauri dev` starts the Vite frontend and the Tauri desktop shell.
Headless unit tests do not need a visible window.

## Headless checks

Run these before opening a pull request:

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
pnpm typecheck
pnpm lint
pnpm test
pnpm build
pnpm format:check
```

CI also runs a multi-OS compile check. Keep `farhop-core` free of Tauri
and UI dependencies so discovery, parsing, and launch planning stay
testable without a WebView.

## Public-repo privacy rules

Never commit or post:

- Personal device names
- IP addresses or hostnames from a real network
- SSH configs
- `.rdp` or `.rdpw` files from a real environment
- Credentials, tokens, or private keys

Use synthetic examples only, such as:

- Hostnames: `workstation.example.ts.net`, `nas.local`
- Addresses: `100.64.0.10` (RFC 6598), `192.0.2.50` (RFC 5737)
- Usernames: `alex`
- Folder placeholders: `C:\Users\demo\Documents\RDP`

The same rule applies to issues, pull requests, tests, fixtures, logs, and
screenshots.

## Pull request conventions

1. One focused change per pull request.
2. Link the issue with `Closes #N` in the pull request body.
3. Keep `crates/farhop-core` UI-free. Desktop shell code belongs in
   `src-tauri`. React UI belongs in `src`.
4. Add or update headless tests for behavior you change.
5. Do not add telemetry, remote password storage, or shell-built command
   strings.
6. Do not use em dashes or en dashes in docs, commits, or pull requests.

Commit as the repository owner identity used for this project. Do not add
AI co-author trailers.

## Architecture reminder

- `crates/farhop-core`: protocol validation, importers, discovery,
  storage, launching plans, Wake-on-LAN, and the secret-store trait
- `src-tauri`: tray, windows, hotkey, and Tauri commands
- `src`: React UI

If a change can be tested in `farhop-core`, put the logic there.

## Security reports

Do not open a public issue for a vulnerability. Use the private advisory
link in [SECURITY.md](SECURITY.md).
