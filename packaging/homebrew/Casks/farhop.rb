# typed: false
# frozen_string_literal: true

# Draft Homebrew Cask for krxshp/homebrew-tap.
# Do not publish this file until Krish approves the v0.1.0 GitHub Release.
#
# The sha256 value is a placeholder (64 zeros). After v0.1.0 artifacts exist:
#   node packaging/update-checksums.mjs --sums SHA256SUMS.txt --version 0.1.0
# Or dry-run first:
#   node packaging/update-checksums.mjs --sums SHA256SUMS.txt --version 0.1.0 --check

cask "farhop" do
  version "0.1.0"
  sha256 "0000000000000000000000000000000000000000000000000000000000000000"

  url "https://github.com/krxshp/farhop/releases/download/v#{version}/Farhop_#{version}_universal.dmg"
  name "Farhop"
  desc "Find and open remote machines"
  homepage "https://github.com/krxshp/farhop"

  livecheck do
    url :homepage
    strategy :github_latest
  end

  auto_updates true
  depends_on macos: :monterey

  app "Farhop.app"

  uninstall quit: "app.farhop.desktop"

  zap trash: [
    "~/Library/Application Support/app.farhop.desktop",
    "~/Library/Caches/app.farhop.desktop",
    "~/Library/Preferences/app.farhop.desktop.plist",
    "~/Library/Saved Application State/app.farhop.desktop.savedState",
  ]
end
