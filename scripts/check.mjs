#!/usr/bin/env node
// The fast checks CI runs before any build. `npm run check` in gui/ runs this
// same list, so a local pass means this part of CI passes. Every check runs,
// even after a failure, and the failed ones are listed at the end.
import { spawnSync } from "node:child_process";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repository = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const checks = [
  ["Frontend formatting", "gui", "npm run --silent format:check"],
  ["Rust formatting", "gui/src-tauri", "cargo fmt --all -- --check"],
  ["Source size budget", ".", "node scripts/source-size-report.mjs --check"],
  ["Frontend ownership", ".", "node --test gui/frontend-ownership.test.mjs"],
  // Native ownership and the scripts' own tests. Node expands the pattern, so a
  // new test in this folder is included on every system.
  ["Script tests", ".", 'node --test "scripts/*.test.mjs"'],
  ["Interface lint", ".", "node scripts/check-lint.mjs"],
  ["UI design-system contracts", ".", "node scripts/check-ui-contracts.mjs"],
  ["Documentation links", ".", "node scripts/check-markdown-links.mjs"],
  ["Documentation style", ".", "node scripts/check-doc-style.mjs"],
];

const grouped = process.env.GITHUB_ACTIONS === "true";
const failed = [];
for (const [name, folder, command] of checks) {
  console.log(grouped ? `::group::${name}` : `\n== ${name}`);
  const { status, error } = spawnSync(command, {
    cwd: resolve(repository, folder),
    shell: true,
    stdio: "inherit",
  });
  if (grouped) console.log("::endgroup::");
  if (error || status !== 0) {
    failed.push(name);
    if (grouped) console.log(`::error::${name} failed: ${command}`);
  }
}

if (failed.length) {
  console.error(`\nFailed: ${failed.join(", ")}`);
  process.exit(1);
}
console.log("\nAll fast checks passed.");
