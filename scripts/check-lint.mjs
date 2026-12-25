#!/usr/bin/env node
// Runs Oxlint on the interface with the rules in gui/.oxlintrc.json and holds
// each rule to the number of reports it had when it was added.
import { spawnSync } from "node:child_process";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const gui = resolve(dirname(fileURLToPath(import.meta.url)), "../gui");

// Each count may only fall: lower the number when a fix lands, and never raise
// it to make new code pass. A rule that isn't listed allows none.
const RATCHET = {
  // An effect, memo or callback that leaves out a value it reads. Adding the
  // value can make an effect run at the wrong time, so decide each by hand.
  // Where leaving it out is right, say why in an oxlint-disable-next-line
  // comment.
  "react-hooks(exhaustive-deps)": 144,
};

const { stdout, stderr, error } = spawnSync(
  process.execPath,
  [
    join(gui, "node_modules/oxlint/bin/oxlint"),
    "--format=json",
    "--report-unused-disable-directives",
    "src",
  ],
  { cwd: gui, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 },
);
let diagnostics;
try {
  ({ diagnostics } = JSON.parse(stdout));
} catch {
  console.error(
    `Oxlint did not run. Run npm ci in gui/, then try again.\n${error ?? stderr}`,
  );
  process.exit(1);
}

const reports = new Map(Object.keys(RATCHET).map((rule) => [rule, []]));
for (const { code, filename, labels, message } of diagnostics) {
  // A comment that turns a rule off where it reports nothing has no code.
  const rule = code ?? "unused oxlint-disable comment";
  const line = labels[0]?.span.line ?? 1;
  if (!reports.has(rule)) reports.set(rule, []);
  reports.get(rule).push(`${filename}:${line}: ${message}`);
}

const list = process.argv.includes("--list");
const failures = [];
for (const [rule, found] of reports) {
  const limit = RATCHET[rule] ?? 0;
  if (list || (found.length > limit && limit === 0))
    console.log(`${rule}\n  ${found.sort().join("\n  ")}`);
  if (found.length > limit)
    failures.push(
      `${rule}: ${found.length} (ratchet ${limit})${limit ? "; run with --list to see them all" : ""}`,
    );
}
if (failures.length) {
  console.error(failures.join("\n"));
  process.exitCode = 1;
} else {
  console.log(
    `Interface lint passed: ${[...reports].map(([rule, found]) => `${rule} ${found.length}`).join(", ")} (within the ratchets).`,
  );
  for (const [rule, limit] of Object.entries(RATCHET))
    if (reports.get(rule).length < limit)
      console.log(`Lower RATCHET["${rule}"] to ${reports.get(rule).length}.`);
}
