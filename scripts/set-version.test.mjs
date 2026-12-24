import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { nextVersions, setVersion } from "./set-version.mjs";

const REPOSITORY = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const WRITTEN = [
  "gui/package.json", "gui/package-lock.json", "gui/src-tauri/Cargo.toml", "gui/src-tauri/Cargo.lock",
  "README.md", ".github/ISSUE_TEMPLATE/bug_report.yml", "CHANGELOG.md",
];
// The release identity check, which the script ends with, also reads these.
const READ = ["gui/src-tauri/tauri.conf.json", "scripts/release/poppler-lock.json"];

// A copy of the real files, so a file that changes shape fails here first.
function copy(context) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "pipeline-set-version-"));
  context.after(() => fs.rmSync(root, { recursive: true, force: true }));
  for (const file of [...WRITTEN, ...READ]) {
    fs.mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
    // Git gives Windows checkouts the same line endings; see .gitattributes.
    fs.copyFileSync(path.join(REPOSITORY, file), path.join(root, file));
  }
  const changelog = path.join(root, "CHANGELOG.md");
  const text = fs.readFileSync(changelog, "utf8");
  if (!/^## Unreleased$/m.test(text))
    fs.writeFileSync(changelog, text.replace(/^## /m, "## Unreleased\n\n- Something new.\n\n## "));
  return root;
}
const readAll = (root) => Object.fromEntries(WRITTEN.map((file) => [file, fs.readFileSync(path.join(root, file), "utf8")]));

test("the next version is one patch, minor, or major step", () => {
  assert.deepEqual(nextVersions("1.8.5"), ["1.8.6", "1.9.0", "2.0.0"]);
  assert.throws(() => nextVersions("1.8.5-beta.1"));
});

test("a new version replaces the old one in every file and nowhere else", (context) => {
  const root = copy(context);
  const before = readAll(root);
  const current = JSON.parse(before["gui/package.json"]).version;
  const [, next] = nextVersions(current);
  assert.deepEqual(setVersion(next, { root, date: "2027-01-02" }).files.sort(), [...WRITTEN].sort());

  const changed = (file) => {
    const old = before[file].split("\n");
    return fs.readFileSync(path.join(root, file), "utf8").split("\n").filter((line, index) => line !== old[index]);
  };
  assert.deepEqual(changed("gui/package.json"), [`  "version": "${next}",`]);
  assert.deepEqual(changed("gui/package-lock.json"), [`  "version": "${next}",`, `      "version": "${next}",`]);
  assert.deepEqual(changed("gui/src-tauri/Cargo.toml"), [`version = "${next}"`]);
  assert.deepEqual(changed("gui/src-tauri/Cargo.lock"), [`version = "${next}"`]);
  assert.deepEqual(changed("README.md"), [
    `[![Version ${next}](https://img.shields.io/badge/version-${next}-blue)](CHANGELOG.md)`,
  ]);
  assert.deepEqual(changed(".github/ISSUE_TEMPLATE/bug_report.yml"), [`      placeholder: "${next}"`]);
  assert.deepEqual(changed("CHANGELOG.md"), [`## ${next} — 2027-01-02`]);
});

test("anything but a plain increase changes nothing", (context) => {
  const root = copy(context);
  const before = readAll(root);
  const current = JSON.parse(before["gui/package.json"]).version;
  const [patch, minor, major] = nextVersions(current);
  for (const version of [current, "0.0.1", `${patch}0`, `v${patch}`, `${minor}-beta.1`, ` ${major}`, `${major}.0`, "next", ""])
    assert.throws(() => setVersion(version, { root }), /The version after/, version);

  for (const [file, from, to] of [
    ["README.md", `badge/version-${current}`, "badge/version-0.0.1"],
    ["CHANGELOG.md", "## Unreleased", "## Later"],
  ]) {
    const damaged = { ...before, [file]: before[file].replace(from, to) };
    fs.writeFileSync(path.join(root, file), damaged[file]);
    assert.throws(() => setVersion(patch, { root }), /nothing was changed/, file);
    assert.deepEqual(readAll(root), damaged);
    fs.writeFileSync(path.join(root, file), before[file]);
  }
});
