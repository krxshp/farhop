#!/usr/bin/env node
/**
 * Update Farhop package-manager SHA-256 hashes from a release SHA256SUMS.txt.
 *
 * Usage:
 *   node packaging/update-checksums.mjs --sums SHA256SUMS.txt --version 0.1.0
 *   node packaging/update-checksums.mjs --sums SHA256SUMS.txt --version 0.1.0 --check
 *
 * Positional form is also accepted:
 *   node packaging/update-checksums.mjs SHA256SUMS.txt 0.1.0
 *
 * --check is a dry run. It prints the planned edits and exits 1 when any
 * manifest is out of date. It never writes files.
 */

import { readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const HASH_RE = /^[a-fA-F0-9]{64}$/;
const SUMS_LINE_RE = /^([a-fA-F0-9]{64})\s+\*?(.+)$/;

const scriptDir = dirname(fileURLToPath(import.meta.url));
const defaultRoot = resolve(scriptDir, "..");

function usage(exitCode = 1) {
  const text = `Usage:
  node packaging/update-checksums.mjs --sums SHA256SUMS.txt --version 0.1.0
  node packaging/update-checksums.mjs --sums SHA256SUMS.txt --version 0.1.0 --check
  node packaging/update-checksums.mjs SHA256SUMS.txt 0.1.0 [--check]
`;
  if (exitCode === 0) {
    process.stdout.write(text);
  } else {
    process.stderr.write(text);
  }
  process.exit(exitCode);
}

function parseArgs(argv) {
  const options = {
    check: false,
    sums: null,
    version: null,
    root: defaultRoot,
    help: false,
  };
  const positional = [];

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--help" || arg === "-h") {
      options.help = true;
    } else if (arg === "--check") {
      options.check = true;
    } else if (arg === "--sums") {
      options.sums = argv[++i];
    } else if (arg === "--version") {
      options.version = argv[++i];
    } else if (arg === "--root") {
      options.root = resolve(argv[++i]);
    } else if (arg.startsWith("-")) {
      throw new Error(`Unknown option: ${arg}`);
    } else {
      positional.push(arg);
    }
  }

  if (!options.sums && positional[0]) {
    options.sums = positional[0];
  }
  if (!options.version && positional[1]) {
    options.version = positional[1];
  }

  return options;
}

function normalizeVersion(version) {
  if (!version) {
    throw new Error("A version string is required, for example 0.1.0");
  }
  const trimmed = version.trim().replace(/^v/i, "");
  if (!/^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(trimmed)) {
    throw new Error(`Unsupported version string: ${version}`);
  }
  return trimmed;
}

function parseSha256Sums(contents) {
  const hashes = new Map();

  for (const rawLine of contents.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) {
      continue;
    }
    const match = SUMS_LINE_RE.exec(line);
    if (!match) {
      throw new Error(`Unrecognized SHA256SUMS line: ${rawLine}`);
    }
    const hash = match[1].toLowerCase();
    const filePath = match[2].trim().replaceAll("\\", "/");
    const name = basename(filePath);
    if (hashes.has(name) && hashes.get(name) !== hash) {
      throw new Error(`Conflicting SHA-256 values for ${name}`);
    }
    hashes.set(name, hash);
  }

  if (hashes.size === 0) {
    throw new Error("SHA256SUMS.txt did not contain any hashes");
  }
  return hashes;
}

function requireHash(hashes, fileName) {
  const hash = hashes.get(fileName);
  if (!hash) {
    throw new Error(`SHA256SUMS.txt is missing ${fileName}`);
  }
  if (!HASH_RE.test(hash)) {
    throw new Error(`Invalid SHA-256 for ${fileName}: ${hash}`);
  }
  return hash;
}

function artifactNames(version) {
  return {
    dmg: `Farhop_${version}_universal.dmg`,
    nsis: `Farhop_${version}_x64-setup.exe`,
    msi: `Farhop_${version}_x64_en-US.msi`,
  };
}

function replaceOnce(content, pattern, replacement, label) {
  if (!pattern.test(content)) {
    throw new Error(`Could not find ${label}`);
  }
  pattern.lastIndex = 0;
  return content.replace(pattern, replacement);
}

function updateHomebrew(content, version, dmgHash) {
  let next = replaceOnce(
    content,
    /^(\s*version\s+")[^"]+(")/m,
    `$1${version}$2`,
    "Homebrew version stanza",
  );
  next = replaceOnce(
    next,
    /^(\s*sha256\s+)(?::no_check|"[^"]*")/m,
    `$1"${dmgHash}"`,
    "Homebrew sha256 stanza",
  );
  return next;
}

function updateWingetVersionFields(content, version) {
  return replaceOnce(
    content,
    /^(PackageVersion:\s*)\S+/m,
    `$1${version}`,
    "Winget PackageVersion",
  );
}

function rewriteReleaseUrl(url, version) {
  return url
    .replace(/\/download\/v[^/]+\//, `/download/v${version}/`)
    .replace(/Farhop_[^_/]+/, `Farhop_${version}`);
}

function updateWingetInstaller(content, version, hashes, names) {
  let next = updateWingetVersionFields(content, version);
  const newline = next.includes("\r\n") ? "\r\n" : "\n";
  const lines = next.split(/\r?\n/);
  let currentFile = null;
  let replacements = 0;

  const updated = lines.map((line) => {
    const urlMatch = line.match(/InstallerUrl:\s+(\S+)/);
    if (urlMatch) {
      const url = rewriteReleaseUrl(urlMatch[1], version);
      currentFile = basename(url.split("?")[0]);
      return line.replace(/InstallerUrl:\s+\S+/, `InstallerUrl: ${url}`);
    }

    const hashMatch = line.match(/^(\s*InstallerSha256:\s*)(\S+)\s*$/);
    if (hashMatch) {
      if (!currentFile) {
        throw new Error("InstallerSha256 appeared before InstallerUrl");
      }
      const hash = requireHash(hashes, currentFile).toUpperCase();
      replacements += 1;
      currentFile = null;
      return `${hashMatch[1]}${hash}`;
    }

    return line.replace(/DisplayVersion:\s*\S+/g, `DisplayVersion: ${version}`);
  });

  if (replacements < 2) {
    throw new Error(
      "Expected InstallerSha256 entries for the NSIS and MSI installers",
    );
  }

  next = updated.join(newline);
  if (!next.includes(names.nsis) || !next.includes(names.msi)) {
    throw new Error(
      "Winget installer URLs do not match the expected NSIS and MSI names",
    );
  }
  return next;
}

function updateWingetLocale(content, version) {
  let next = updateWingetVersionFields(content, version);
  next = replaceOnce(
    next,
    /^(ReleaseNotesUrl:\s*)\S+/m,
    `$1https://github.com/krxshp/farhop/releases/tag/v${version}`,
    "Winget ReleaseNotesUrl",
  );
  return next;
}

function updateScoop(content, version, nsisHash, names) {
  const manifest = JSON.parse(content);
  if (!manifest.architecture?.["64bit"]) {
    throw new Error("Scoop manifest is missing architecture.64bit");
  }

  let next = replaceOnce(
    content,
    /("version"\s*:\s*")[^"]+(")/,
    `$1${version}$2`,
    "Scoop version",
  );
  next = replaceOnce(
    next,
    /("architecture"\s*:\s*\{[\s\S]*?"64bit"\s*:\s*\{[\s\S]*?"url"\s*:\s*")[^"]+(")/,
    `$1https://github.com/krxshp/farhop/releases/download/v${version}/${names.nsis}$2`,
    "Scoop architecture.64bit.url",
  );
  next = replaceOnce(
    next,
    /("architecture"\s*:\s*\{[\s\S]*?"64bit"\s*:\s*\{[\s\S]*?"hash"\s*:\s*")[^"]+(")/,
    `$1${nsisHash}$2`,
    "Scoop architecture.64bit.hash",
  );
  JSON.parse(next);
  return next;
}

function readRequired(path) {
  try {
    return readFileSync(path, "utf8");
  } catch (error) {
    throw new Error(`Could not read ${path}: ${error.message}`, {
      cause: error,
    });
  }
}

function planUpdates(root, version, hashes) {
  const names = artifactNames(version);
  const dmgHash = requireHash(hashes, names.dmg);
  const nsisHash = requireHash(hashes, names.nsis);
  const msiHash = requireHash(hashes, names.msi);

  const files = [
    {
      path: join(root, "packaging", "homebrew", "Casks", "farhop.rb"),
      update: (content) => updateHomebrew(content, version, dmgHash),
    },
    {
      path: join(root, "packaging", "winget", "krxshp.Farhop.yaml"),
      update: (content) => updateWingetVersionFields(content, version),
    },
    {
      path: join(root, "packaging", "winget", "krxshp.Farhop.installer.yaml"),
      update: (content) =>
        updateWingetInstaller(content, version, hashes, names),
    },
    {
      path: join(
        root,
        "packaging",
        "winget",
        "krxshp.Farhop.locale.en-US.yaml",
      ),
      update: (content) => updateWingetLocale(content, version),
    },
    {
      path: join(root, "packaging", "scoop", "farhop.json"),
      update: (content) => updateScoop(content, version, nsisHash, names),
    },
  ];

  return {
    names,
    hashes: { dmg: dmgHash, nsis: nsisHash, msi: msiHash },
    files: files.map((file) => {
      const before = readRequired(file.path);
      const after = file.update(before);
      return {
        path: file.path,
        before,
        after,
        changed: before !== after,
      };
    }),
  };
}

function printPlan(plan, check) {
  const mode = check ? "check" : "update";
  process.stdout.write(`Farhop checksum ${mode} for planned artifacts:\n`);
  process.stdout.write(`  ${plan.names.dmg}  ${plan.hashes.dmg}\n`);
  process.stdout.write(`  ${plan.names.nsis}  ${plan.hashes.nsis}\n`);
  process.stdout.write(`  ${plan.names.msi}  ${plan.hashes.msi}\n`);

  for (const file of plan.files) {
    const status = file.changed ? "would update" : "already current";
    process.stdout.write(`  ${status}: ${file.path}\n`);
  }
}

function main() {
  let options;
  try {
    options = parseArgs(process.argv.slice(2));
  } catch (error) {
    process.stderr.write(`${error.message}\n`);
    usage(1);
  }

  if (options.help) {
    usage(0);
  }

  try {
    const version = normalizeVersion(options.version);
    if (!options.sums) {
      throw new Error("A SHA256SUMS.txt path is required");
    }
    const sumsPath = resolve(options.sums);
    const hashes = parseSha256Sums(readRequired(sumsPath));
    const plan = planUpdates(options.root, version, hashes);
    printPlan(plan, options.check);

    const dirty = plan.files.filter((file) => file.changed);
    if (options.check) {
      if (dirty.length > 0) {
        process.stderr.write(
          "Checksum check failed: manifests are not up to date.\n",
        );
        process.exit(1);
      }
      process.stdout.write("Checksum check passed.\n");
      return;
    }

    for (const file of dirty) {
      writeFileSync(file.path, file.after);
    }
    process.stdout.write(
      dirty.length === 0
        ? "No manifest changes were needed.\n"
        : `Updated ${dirty.length} manifest file(s).\n`,
    );
  } catch (error) {
    process.stderr.write(`${error.message}\n`);
    process.exit(1);
  }
}

main();
