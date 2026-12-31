# Contributing to Farhop

Thanks for helping with Farhop. This repository is public. Keep changes
small, and never publish real machine data.

## Branches

Long-lived branches are `main`, `beta`, and `dev`.

- `main` is the stable product branch. It does not include the test suite.
- `beta` is the pre-release branch. It includes the test suite.
- `dev` is the development branch. It includes the test suite.

Feature branches start from `dev` and open pull requests into `dev`.
`dev` is promoted to `beta` by pull request, and `beta` is
promoted to `main` by pull request. `main`, `beta`, and `dev` are
protected, so changes land through pull requests.

Put new or updated tests in a pull request against `dev`. Do not merge `main` into `dev` after
this split, because that would delete the tests. Cherry-pick product
commits onto `dev` instead.

Delete a pull-request branch after it merges. GitHub is set to do that
automatically.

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

## Checks on `main`

Run these before opening a product pull request:

```bash
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
pnpm typecheck
pnpm lint
pnpm build
pnpm format:check
```

## Tests on `dev`

Check out `dev` to add or run tests:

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

Headless unit tests do not need a visible window. Keep `farhop-core` free
of Tauri and UI dependencies so discovery, parsing, and launch planning
stay testable without a WebView.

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
4. Changes go to `dev` first, then move to `beta` and `main`.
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
