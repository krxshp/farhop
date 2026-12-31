# Farhop

Every machine you own, one hop away.

A fast app for Mac and Windows that finds your devices over Tailscale and your local network and opens them in the remote app you already use: RDP, SSH, VNC, RustDesk or AnyDesk.

Status: planning in progress.

## Development

Requirements: Rust stable, Node.js, and pnpm.

```bash
pnpm install
pnpm tauri dev
```

Headless checks:

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm typecheck
pnpm lint
pnpm test
pnpm build
```

## License

[MIT](LICENSE)
