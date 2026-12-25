#!/usr/bin/env node
// The fast checks CI runs before any build. `npm run check` in gui/ runs this
// same list, so a local pass means this part of CI passes. Every check runs,
// even after a failure, and the failed ones are listed at the end. With --quiet,
// a check that passes prints only its name.
import { spawn } from "node:child_process";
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
  // Includes the preview pages in gui/e2e/, which no build compiles.
  ["Interface types", "gui", "npx tsc -p tsconfig.e2e.json"],
  ["UI design-system contracts", ".", "node scripts/check-ui-contracts.mjs"],
  ["Documentation links", ".", "node scripts/check-markdown-links.mjs"],
  ["Documentation style", ".", "node scripts/check-doc-style.mjs"],
];

const grouped = process.env.GITHUB_ACTIONS === "true";
const quiet = process.argv.includes("--quiet");

/** Runs one check and keeps what it prints, in the order it came. */
function run([name, folder, command]) {
  return new Promise((done) => {
    const child = spawn(command, { cwd: resolve(repository, folder), shell: true });
    let output = "";
    for (const stream of [child.stdout, child.stderr]) stream.setEncoding("utf8").on("data", (text) => (output += text));
    child.on("error", (error) => done({ name, command, passed: false, output: `${output}${error}` }));
    child.on("close", (code) => done({ name, command, passed: code === 0, output }));
  });
}

const failed = [];
// They don't depend on each other, so they run together and report in order.
for (const running of checks.map(run)) {
  const { name, command, passed, output } = await running;
  console.log(grouped ? `::group::${name}` : quiet ? `${passed ? "ok    " : "FAILED"}  ${name}` : `\n== ${name}`);
  if (!quiet || !passed) console.log(output.trimEnd());
  if (grouped) console.log("::endgroup::");
  if (!passed) {
    failed.push(name);
    if (grouped) console.log(`::error::${name} failed: ${command}`);
  }
}

if (failed.length) {
  console.error(`\nFailed: ${failed.join(", ")}`);
  process.exit(1);
}
console.log("\nAll fast checks passed.");
