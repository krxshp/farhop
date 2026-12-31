# Farhop package manager manifests

These files are ready-to-review drafts for Homebrew, Winget, and Scoop.
Do not publish the tap, submit a Winget pull request, or add a Scoop
bucket entry until Krish approves and publishes the `v0.1.0` GitHub
Release.

Until that approval, keep every manifest in this repository only.

## What lives here

| Path                                     | Purpose                                       |
| ---------------------------------------- | --------------------------------------------- |
| `homebrew/Casks/farhop.rb`               | Homebrew Cask for `krxshp/homebrew-tap`       |
| `winget/krxshp.Farhop.yaml`              | Winget 1.6 version manifest                   |
| `winget/krxshp.Farhop.installer.yaml`    | Winget x64 NSIS and MSI installer metadata    |
| `winget/krxshp.Farhop.locale.en-US.yaml` | Winget English locale metadata                |
| `scoop/farhop.json`                      | Scoop manifest for the Windows NSIS installer |
| `update-checksums.mjs`                   | Fill SHA-256 hashes from `SHA256SUMS.txt`     |

The committed SHA-256 values are placeholders: 64 zeros in the Homebrew
Cask, Scoop manifest, and Winget NSIS entry, and 64 `F` characters in the
Winget MSI entry. They are not real checksums.

## After v0.1.0 is approved and published

1. Confirm the GitHub Release `v0.1.0` is public and includes:
   - `Farhop_0.1.0_universal.dmg`
   - `Farhop_0.1.0_x64-setup.exe`
   - `Farhop_0.1.0_x64_en-US.msi`
   - `SHA256SUMS.txt`
2. Download the checksum file:

```bash
gh release download v0.1.0 --repo krxshp/farhop --pattern SHA256SUMS.txt
```

3. Dry-run the checksum helper, then write the hashes:

```bash
node packaging/update-checksums.mjs --sums SHA256SUMS.txt --version 0.1.0 --check
node packaging/update-checksums.mjs --sums SHA256SUMS.txt --version 0.1.0
```

`--check` exits 1 when any manifest still needs an update. Re-run the
write command, then run `--check` again until it passes.

4. Commit the filled hashes in this repository if you want the drafts to
   match the published artifacts.

## Homebrew tap

Publish only after the steps above.

1. Create `krxshp/homebrew-tap` if it does not exist yet. The default
   branch should contain a `Casks/` directory.
2. Copy `packaging/homebrew/Casks/farhop.rb` to
   `Casks/farhop.rb` in that tap.
3. Confirm the cask `sha256` is the real DMG hash, not 64 zeros.
4. On a Mac, audit and install from the tap:

```bash
brew tap krxshp/tap
brew audit --cask --strict krxshp/tap/farhop
brew install --cask krxshp/tap/farhop
```

Users can then run `brew install --cask farhop` after tapping
`krxshp/tap`.

Official Homebrew Cask comes later, after the adoption thresholds in
PLAN.md section 8.3 are met.

`brew uninstall --zap --cask farhop` removes:

- `~/Library/Application Support/app.farhop.desktop`
- `~/Library/Caches/app.farhop.desktop`
- `~/Library/Preferences/app.farhop.desktop.plist`
- `~/Library/Saved Application State/app.farhop.desktop.savedState`

## Winget

Publish only after the steps above.

1. Install the Windows Package Manager tools if needed:
   `winget install Microsoft.WingetCreate`
2. Copy the three files in `packaging/winget/` into a fork of
   [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs)
   using this path:

```text
manifests/k/krxshp/Farhop/0.1.0/
  krxshp.Farhop.yaml
  krxshp.Farhop.installer.yaml
  krxshp.Farhop.locale.en-US.yaml
```

3. After the MSI exists, fill `ProductCode` for the WiX installer from
   the published package. The NSIS `ProductCode` is `Farhop`, matching
   the current-user uninstall entry.
4. Validate locally:

```powershell
winget validate --manifest .\manifests\k\krxshp\Farhop\0.1.0
```

5. Open a pull request against `microsoft/winget-pkgs`. The package id
   is `krxshp.Farhop`. After it is accepted, users can run:

```powershell
winget install krxshp.Farhop
```

The NSIS installer uses current-user scope, matching
`src-tauri/tauri.conf.json`. Silent install uses `/S`. Silent install
with progress uses `/P`. The MSI is included for Winget and enterprise
installs.

## Scoop

Publish only after the steps above.

1. Confirm `packaging/scoop/farhop.json` has the real NSIS SHA-256, not
   64 zeros.
2. Prefer a personal bucket first, for example `krxshp/scoop-bucket`,
   until the manifest has been installed on a clean Windows machine.
3. Copy `farhop.json` into that bucket and test:

```powershell
scoop bucket add krxshp https://github.com/krxshp/scoop-bucket
scoop install krxshp/farhop
```

4. After the personal bucket install works, submit the same manifest to
   [ScoopInstaller/Extras](https://github.com/ScoopInstaller/Extras) if
   you want `scoop install farhop` from the default extras bucket.

`checkver` follows GitHub Releases. `autoupdate` rewrites the NSIS URL
when the version changes. Refresh the hash after every new release.

## Later versions

For `v0.1.1` or any later tag:

1. Download that release `SHA256SUMS.txt`.
2. Run `update-checksums.mjs` with the new version string.
3. Update the published Homebrew, Winget, and Scoop copies.

The helper also rewrites version fields and download URLs. It does not
publish anything.
