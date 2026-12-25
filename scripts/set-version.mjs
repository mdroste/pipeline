#!/usr/bin/env node
// Sets Pipeline's version everywhere it is written down:
//
//   node scripts/set-version.mjs 1.9.0
//
// It takes only the next patch, minor, or major version, so a typo can't skip
// one. Every file is checked before any is written. The app, Tauri, the CLI,
// and the test fixtures read their version from these files.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { validateReleaseIdentity } from "./release/validate-release-identity.mjs";

const REPOSITORY = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

export function nextVersions(current) {
  const parts = /^(\d+)\.(\d+)\.(\d+)$/.exec(current)?.slice(1).map(Number);
  if (!parts) throw new Error(`The current version, ${current}, is not X.Y.Z`);
  const [major, minor, patch] = parts;
  return [`${major}.${minor}.${patch + 1}`, `${major}.${minor + 1}.0`, `${major + 1}.0.0`];
}

// Each pattern captures what comes before the version, which must follow it
// exactly. A file that has changed shape is reported instead of half updated.
const PLACES = [
  ["gui/package.json", /^( {2}"version": ")/m],
  ["gui/package-lock.json", /^( {2}"version": ")/m],
  ["gui/package-lock.json", /^( {4}"": \{\n {6}"name": "pipeline-gui",\n {6}"version": ")/m],
  ["gui/src-tauri/Cargo.toml", /^(\[package\]\nname = "pipeline-gui"\nversion = ")/m],
  ["gui/src-tauri/Cargo.lock", /^(\[\[package\]\]\nname = "pipeline-gui"\nversion = ")/m],
  ["README.md", /^(\[!\[Version )/m],
  ["README.md", /(img\.shields\.io\/badge\/version-)/],
  [".github/ISSUE_TEMPLATE/bug_report.yml", /^( +placeholder: ")(?=\d)/m],
];
const UNRELEASED = /^## Unreleased$/m;

export function setVersion(version, { root = REPOSITORY, date = new Date().toLocaleDateString("sv") } = {}) {
  const read = (file) => fs.readFileSync(path.join(root, file), "utf8");
  const current = JSON.parse(read("gui/package.json")).version;
  const allowed = nextVersions(current);
  if (!allowed.includes(version))
    throw new Error(`The version after ${current} is ${allowed.slice(0, 2).join(", ")}, or ${allowed[2]}, not ${version}`);

  const contents = new Map();
  for (const [file, pattern] of PLACES) {
    const text = contents.get(file) ?? read(file);
    const match = pattern.exec(text);
    const start = match ? match.index + match[0].length : -1;
    const after = text.slice(start + current.length);
    if (!match || !text.startsWith(current, start) || /^[\w.]/.test(after))
      throw new Error(`${file} does not say ${current} where expected; nothing was changed`);
    contents.set(file, text.slice(0, start) + version + after);
  }
  const changelog = read("CHANGELOG.md");
  if (!UNRELEASED.test(changelog))
    throw new Error(
      `CHANGELOG.md has no "## Unreleased" section to name ${version}; nothing was changed. ` +
        `If ${current} was never published, rename its heading to Unreleased first`,
    );
  contents.set("CHANGELOG.md", changelog.replace(UNRELEASED, `## ${version} — ${date}`));

  for (const [file, text] of contents) fs.writeFileSync(path.join(root, file), text);
  validateReleaseIdentity({ rootDir: root });
  return { current, files: [...contents.keys()] };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const [version, ...rest] = process.argv.slice(2);
    if (!version || rest.length) throw new Error("Usage: node scripts/set-version.mjs X.Y.Z");
    const { current, files } = setVersion(version);
    console.log(`Pipeline ${current} is now ${version} in:\n${files.map((file) => `  ${file}`).join("\n")}`);
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
