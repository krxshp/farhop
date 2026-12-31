# Signing and releases

Farhop release builds can stay unsigned while credentials are missing. Once
the secrets below exist, the tag workflow signs macOS and Windows artifacts,
notarizes the Mac app, and publishes signed updater metadata to a **draft**
GitHub Release. Publishing that draft still requires Krish's approval.

This document lists secret **names** only. Never commit certificates, private
keys, passwords, or API tokens.

## Updater signing key

Tauri verifies updates with an Ed25519 minisign key pair.

1. Generate a production key on a trusted machine:

```bash
pnpm tauri signer generate -w ~/.tauri/farhop.key
```

2. Store the private key only in GitHub Actions secrets:
   - `TAURI_SIGNING_PRIVATE_KEY`: private key contents or the path used by CI
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: password for that key, if any
3. Put the matching **public** key in `src-tauri/tauri.conf.json` under
   `plugins.updater.pubkey`.
4. Keep the private key offline as well. Losing it means installed copies
   cannot accept later updates.

`src-tauri/tauri.conf.json` currently contains a **placeholder** public key so
`cargo check`, Clippy, and tests compile on every OS before the production key
exists. Farhop treats that placeholder as unconfigured and does not fetch
GitHub Releases until the production public key replaces it. The matching
placeholder private key was discarded and is not in this repository.

The updater endpoint is:

`https://github.com/krxshp/farhop/releases/latest/download/latest.json`

GitHub's `latest` URL ignores drafts. Update checks fail closed with a clear
message when no published release exists.

When `TAURI_SIGNING_PRIVATE_KEY` is present, the release workflow asks Tauri
to create updater artifacts, `.sig` files, and `latest.json`, then uploads
them to the draft release. When the secret is absent, the workflow logs a
skip note and builds installers without updater signatures.

## macOS Developer ID signing and notarization

Required GitHub Actions secrets for signed and notarized Mac builds:

- `APPLE_CERTIFICATE`: base64-encoded Developer ID Application `.p12`
- `APPLE_CERTIFICATE_PASSWORD`: password for that `.p12`
- `APPLE_SIGNING_IDENTITY`: identity string, for example
  `Developer ID Application: Example Org (TEAMID)`
- `APPLE_ID`: Apple ID email used with `notarytool`
- `APPLE_PASSWORD`: app-specific password for that Apple ID
- `APPLE_TEAM_ID`: Apple Developer Team ID

If `APPLE_CERTIFICATE` is missing, the workflow logs that signing was skipped
and keeps ad-hoc signing (`APPLE_SIGNING_IDENTITY=-`) so unsigned
pre-release and dry-run builds still work. If the notarization secrets are
missing, the workflow logs that `notarytool` was skipped.

## Windows Authenticode signing

Use one of these paths. If none of the related secrets are set, the workflow
logs that Authenticode signing was skipped and still produces unsigned
installers.

### PFX certificate

- `WINDOWS_SIGN_CERTIFICATE` or `WINDOWS_CERTIFICATE`: base64-encoded `.pfx`
- `WINDOWS_SIGN_CERTIFICATE_PASSWORD` or `WINDOWS_CERTIFICATE_PASSWORD`

The workflow imports the PFX on the Windows runner and passes the thumbprint
to Tauri.

### Azure Trusted Signing

- `AZURE_SIGNING_CLIENT_ID`
- `AZURE_SIGNING_TENANT_ID`
- `AZURE_SIGNING_CLIENT_SECRET`
- `AZURE_SIGNING_ENDPOINT`
- `AZURE_SIGNING_ACCOUNT`
- `AZURE_SIGNING_CERT_PROFILE`

When these are set and no PFX is present, CI installs `artifact-signing-cli`
and configures Tauri's Windows `signCommand`.

### SignPath.io

SignPath is the preferred free option for MIT projects. Store:

- `SIGNPATH_API_TOKEN`
- `SIGNPATH_ORGANIZATION_ID`
- `SIGNPATH_PROJECT_SLUG`
- `SIGNPATH_SIGNING_POLICY_SLUG`

The release workflow detects those secrets and logs the SignPath submission
path. Submit the Windows `.exe` and `.msi` with
`signpath/github-action-submit-signing-request` after the unsigned build.
Because Authenticode signing changes the binaries, regenerate updater `.sig`
files and `latest.json` after SignPath returns the signed installers, then
attach them to the same draft release.

## Draft releases

The release workflow always sets `releaseDraft: true`. Tag builds create a
draft GitHub Release. Dry-run `workflow_dispatch` builds skip the release.
Do not publish a draft until Krish approves it.

Every draft also gets `SHA256SUMS.txt`.

## App behavior

Settings includes **Check for Updates**. Automatic checks run after launch
only when **Auto-Update checks** is enabled. Farhop never installs an update
or restarts in the middle of a session on its own. On Windows, choosing
Install Update still lets the platform installer close the app.
