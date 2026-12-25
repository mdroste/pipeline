import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const CRATE = "gui/src-tauri/src";

function exists(relative) {
  if (relative.includes("*")) return fs.globSync(relative, { cwd: ROOT }).length > 0;
  const found = fs.statSync(path.join(ROOT, relative), { throwIfNoEntry: false });
  return Boolean(found && (!relative.endsWith("/") || found.isDirectory()));
}

/** Paths named in the first column of a table that are not in the repository. */
function missingPaths(table) {
  return table.split("\n").filter((row) => row.startsWith("| ")).flatMap((row) => {
    const cell = row.split(" | ")[0];
    // A path after the first may leave out the folder it shares with that one.
    let folder = CRATE;
    return [...cell.matchAll(/`([^`]+)`/g)].map(([, name]) => name).filter((name) => {
      const found = (/^(gui|scripts)\//.test(name) ? [name] : [`${CRATE}/${name}`, `${folder}/${name}`]).find(exists);
      if (found && folder === CRATE) folder = path.posix.dirname(found);
      return !found;
    });
  });
}

function section(file, heading) {
  const text = fs.readFileSync(path.join(ROOT, file), "utf8").replaceAll("\r\n", "\n");
  const start = text.indexOf(`\n${heading}\n`);
  assert.ok(start >= 0, `${file} has no "${heading}"`);
  const rest = text.slice(start + heading.length + 2);
  return rest.slice(0, rest.search(/^#/m));
}

test("a path that moved is reported, and shortened paths and patterns are followed", () => {
  const row = (cell) => `| ${cell} | Owns something |`;
  assert.deepEqual(missingPaths(row("`workbench/shell.rs`, `shell/`, `shell_policy.rs`")), []);
  assert.deepEqual(missingPaths(row("`pipeline/api_*.rs`, `scripts/check.mjs`")), []);
  assert.deepEqual(missingPaths(row("`workbench/shell.rs`, `moved/`, `gui/moved.ts`, `moved_*.rs`")), ["moved/", "gui/moved.ts", "moved_*.rs"]);
  assert.deepEqual(missingPaths(row("`main.rs/`")), ["main.rs/"]);
});

for (const [file, heading] of [
  ["docs/architecture.md", "## Where code lives"],
  ["docs/releasing.md", "### If this changed, also check"],
])
  test(`every path in the table under "${heading.replace(/^#+ /, "")}" exists`, () => {
    const table = section(file, heading);
    assert.ok(table.split("\n").filter((row) => row.startsWith("| `")).length > 10);
    assert.deepEqual(missingPaths(table), []);
  });

// CLAUDE.md is a local file, so there is nothing to check without it.
const GUIDE = path.join(ROOT, "CLAUDE.md");
test("every Rust path CLAUDE.md names exists", { skip: !fs.existsSync(GUIDE) }, () => {
  const text = fs.readFileSync(GUIDE, "utf8").replaceAll("/Users/", "");
  const named = [...text.matchAll(/(?<![\w./-])(?:[\w-]+\/)*[\w*-]+(?:\.rs\b|\/(?=[\s,;:.)`]|$))/gm)].map(([name]) => name);
  const areas = fs.readdirSync(path.join(ROOT, CRATE));
  const rust = named.filter((name) => name.startsWith(`${CRATE}/`) || (name.includes("/") && areas.includes(name.split("/")[0])));
  assert.ok(rust.length > 20, `${rust.length} paths`);
  assert.deepEqual([...new Set(rust)].filter((name) => !exists(name.startsWith("gui/") ? name : `${CRATE}/${name}`)), []);
});
