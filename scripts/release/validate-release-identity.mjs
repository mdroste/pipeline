#!/usr/bin/env node

import fs from "node:fs";
import path from "node:path";
import process from "node:process";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const SCRIPT_PATH = fileURLToPath(import.meta.url);
const REPO_ROOT = path.resolve(path.dirname(SCRIPT_PATH), "../..");
const SEMVER = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/;
const STABLE_APP_IDENTIFIER = "com.pipeline.report";
const MIN_WINDOW_WIDTH = 1024;
const MIN_WINDOW_HEIGHT = 700;

function readJson(file) {
  return JSON.parse(fs.readFileSync(file, "utf8"));
}

function cargoPackageVersion(contents) {
  const packageBlock = contents.match(/(?:^|\n)\[package\]\s*\n([\s\S]*?)(?=\n\[|$)/);
  const version = packageBlock?.[1].match(/^version\s*=\s*"([^"]+)"\s*$/m)?.[1];
  if (!version) throw new Error("gui/src-tauri/Cargo.toml has no [package] version");
  return version;
}

function cargoLockPackageVersion(contents, name) {
  for (const block of contents.split(/(?=^\[\[package\]\]\s*$)/m)) {
    if (block.match(/^name\s*=\s*"([^"]+)"\s*$/m)?.[1] !== name) continue;
    const version = block.match(/^version\s*=\s*"([^"]+)"\s*$/m)?.[1];
    if (version) return version;
  }
  throw new Error(`gui/src-tauri/Cargo.lock has no ${name} package entry`);
}

// The places people read the version, each with the pattern that finds it.
// `scripts/set-version.mjs` writes the same ones.
const DISPLAYED_VERSIONS = [
  ["README.md version badge label", "README.md", /^\[!\[Version ([^\]]+)\]/m],
  ["README.md version badge image", "README.md", /img\.shields\.io\/badge\/version-(.+?)-[a-z]+\)/],
  [
    ".github/ISSUE_TEMPLATE/bug_report.yml version placeholder",
    ".github/ISSUE_TEMPLATE/bug_report.yml",
    /^ +placeholder: "(\d[^"]*)"$/m,
  ],
];

// Changes written after a release sit under "Unreleased", above its heading.
function checkChangelog(contents, version, released) {
  const headings = [...contents.matchAll(/^## (.+)$/gm)].map(([, heading]) => heading.trim());
  const unreleased = headings[0] === "Unreleased";
  if (released && unreleased) {
    throw new Error(`CHANGELOG.md still has changes under "Unreleased"; release ${version} must name them`);
  }
  const newest = headings[unreleased ? 1 : 0] ?? "";
  if (!/^\S+ — \d{4}-\d{2}-\d{2}$/.test(newest) || newest.split(" ")[0] !== version) {
    throw new Error(
      `CHANGELOG.md newest release heading is ${JSON.stringify(newest)}; it must be "${version} — YYYY-MM-DD"`,
    );
  }
}

function stableVersionParts(version) {
  const match = version.match(/^(\d+)\.(\d+)\.(\d+)$/);
  return match?.slice(1).map(Number);
}

function compareVersionParts(left, right) {
  for (let i = 0; i < left.length; i += 1) {
    if (left[i] !== right[i]) return left[i] - right[i];
  }
  return 0;
}

function repositoryReleaseTags(rootDir) {
  try {
    return execFileSync("git", ["tag", "--list", "v*"], {
      cwd: rootDir,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
    })
      .split(/\r?\n/)
      .filter(Boolean);
  } catch (error) {
    const detail = error.stderr?.toString().trim() || error.message;
    throw new Error(`could not inspect existing release tags: ${detail}`);
  }
}

export function validateReleaseIdentity({ rootDir = REPO_ROOT, tag, existingTags } = {}) {
  const guiDir = path.join(rootDir, "gui");
  const packageJson = readJson(path.join(guiDir, "package.json"));
  const packageLock = readJson(path.join(guiDir, "package-lock.json"));
  const tauriConfig = readJson(path.join(guiDir, "src-tauri", "tauri.conf.json"));
  const popplerLock = readJson(path.join(rootDir, "scripts", "release", "poppler-lock.json"));
  const cargoToml = fs.readFileSync(path.join(guiDir, "src-tauri", "Cargo.toml"), "utf8");
  const cargoLock = fs.readFileSync(path.join(guiDir, "src-tauri", "Cargo.lock"), "utf8");

  const version = packageJson.version;
  if (typeof version !== "string" || !SEMVER.test(version)) {
    throw new Error(`gui/package.json version is not valid SemVer: ${JSON.stringify(version)}`);
  }

  const checks = [
    ["gui/package-lock.json top-level version", packageLock.version],
    ["gui/package-lock.json root package version", packageLock.packages?.[""]?.version],
    ["gui/src-tauri/Cargo.toml package version", cargoPackageVersion(cargoToml)],
    ["gui/src-tauri/Cargo.lock pipeline-gui version", cargoLockPackageVersion(cargoLock, "pipeline-gui")],
  ];
  for (const [label, actual] of checks) {
    if (actual !== version) {
      throw new Error(`${label} is ${JSON.stringify(actual)}; canonical gui/package.json is ${version}`);
    }
  }

  for (const [label, file, pattern] of DISPLAYED_VERSIONS) {
    const actual = fs.readFileSync(path.join(rootDir, file), "utf8").match(pattern)?.[1];
    if (actual !== version) {
      throw new Error(`${label} is ${JSON.stringify(actual)}; canonical gui/package.json is ${version}`);
    }
  }
  checkChangelog(fs.readFileSync(path.join(rootDir, "CHANGELOG.md"), "utf8"), version, tag !== undefined);

  // Tauri accepts a path to a package.json as its version source. Keeping this
  // as a path (rather than another literal) removes one release identity copy.
  if (tauriConfig.version !== "../package.json") {
    throw new Error(
      `gui/src-tauri/tauri.conf.json version must be "../package.json", got ${JSON.stringify(tauriConfig.version)}`,
    );
  }
  if (tauriConfig.$schema !== "https://schema.tauri.app/config/2") {
    throw new Error(
      `Tauri config schema must use the stable v2 endpoint, got ${JSON.stringify(tauriConfig.$schema)}`,
    );
  }
  if (tauriConfig.identifier !== STABLE_APP_IDENTIFIER) {
    throw new Error(
      `Tauri identifier must remain ${JSON.stringify(STABLE_APP_IDENTIFIER)} for release continuity, got ${JSON.stringify(tauriConfig.identifier)}`,
    );
  }
  const mainWindow = tauriConfig.app?.windows?.[0];
  if (
    !mainWindow
    || !Number.isFinite(mainWindow.minWidth)
    || !Number.isFinite(mainWindow.minHeight)
    || mainWindow.minWidth < MIN_WINDOW_WIDTH
    || mainWindow.minHeight < MIN_WINDOW_HEIGHT
  ) {
    throw new Error(
      `Tauri main window must declare minimum dimensions of at least ${MIN_WINDOW_WIDTH}x${MIN_WINDOW_HEIGHT}`,
    );
  }
  if (tauriConfig.bundle?.macOS?.minimumSystemVersion !== popplerLock.macos?.deploymentTarget) {
    throw new Error(
      `Tauri macOS minimum ${JSON.stringify(tauriConfig.bundle?.macOS?.minimumSystemVersion)} must equal the Poppler closure target ${JSON.stringify(popplerLock.macos?.deploymentTarget)}`,
    );
  }
  if (tauriConfig.bundle?.windows?.allowDowngrades !== false) {
    throw new Error("Tauri release config must set bundle.windows.allowDowngrades to false");
  }
  if (
    tauriConfig.bundle?.windows?.webviewInstallMode?.type !== "embedBootstrapper"
    || tauriConfig.bundle?.windows?.webviewInstallMode?.silent !== true
  ) {
    throw new Error(
      "Tauri release config must embed the silent Windows WebView2 bootstrapper",
    );
  }
  for (const resource of [
    "resources/poppler/**/*",
    "resources/notices/NOTICE.txt",
    "resources/notices/PIPELINE_LICENSE.txt",
    "resources/notices/THIRD_PARTY_LICENSES.md",
  ]) {
    if (!tauriConfig.bundle?.resources?.includes(resource)) {
      throw new Error(`Tauri release resources must include ${resource}`);
    }
  }

  if (tag !== undefined && tag !== `v${version}`) {
    throw new Error(`release tag ${JSON.stringify(tag)} must exactly equal v${version}`);
  }
  if (tag !== undefined && !stableVersionParts(version)) {
    throw new Error(
      `release tag ${JSON.stringify(tag)} uses prerelease or build metadata; this workflow publishes stable releases only`,
    );
  }

  // Tag-history checks belong to the explicit release validation step. The
  // generic quality suite also runs after checkout of an existing release tag,
  // where finding the current version in git history is expected.
  if (tag !== undefined && existingTags !== undefined) {
    const versionParts = stableVersionParts(version);
    if (versionParts) {
      const priorStableTags = existingTags
        .filter((existingTag) => existingTag !== tag)
        .map((existingTag) => {
          const parts = stableVersionParts(existingTag.replace(/^v/, ""));
          return parts ? { tag: existingTag, parts } : undefined;
        })
        .filter(Boolean);
      const latest = priorStableTags.sort((a, b) => compareVersionParts(b.parts, a.parts))[0];
      if (latest && compareVersionParts(versionParts, latest.parts) <= 0) {
        throw new Error(
          `release version ${version} must be newer than existing stable tag ${latest.tag}`,
        );
      }
    }
  }

  return version;
}

function parseArgs(argv) {
  const parsed = {};
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === "--tag") parsed.tag = argv[++i];
    else if (argv[i] === "--github-output") parsed.githubOutput = argv[++i];
    else throw new Error(`unknown argument: ${argv[i]}`);
  }
  return parsed;
}

if (process.argv[1] && path.resolve(process.argv[1]) === SCRIPT_PATH) {
  try {
    const options = parseArgs(process.argv.slice(2));
    const version = validateReleaseIdentity({
      tag: options.tag,
      existingTags: options.tag === undefined ? undefined : repositoryReleaseTags(REPO_ROOT),
    });
    if (options.githubOutput) fs.appendFileSync(options.githubOutput, `num=${version}\n`);
    console.log(`Release identity validated: Pipeline ${version}`);
  } catch (error) {
    console.error(`Release identity validation failed: ${error.message}`);
    process.exitCode = 1;
  }
}
