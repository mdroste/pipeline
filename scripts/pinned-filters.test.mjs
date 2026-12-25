// Cargo passes when a filter matches no test, so a renamed or moved test could
// leave a CI step, or a command in the guides, running nothing.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { inventory } from "./dev/test-inventory.mjs";

const REPOSITORY = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const workflows = fs.readdirSync(path.join(REPOSITORY, ".github/workflows")).map((name) => `.github/workflows/${name}`);
const FILES = [...workflows, ".github/CONTRIBUTING.md", "docs/architecture.md", "docs/releasing.md"];

/** The names a `cargo test` command chooses or skips. */
export function filters(command) {
  const words = command.split(/\s+/).slice(2);
  const names = [];
  while (words.length) {
    const word = words.shift();
    if (["--test", "--bin", "--example", "--features", "--target", "--profile"].includes(word)) words.shift();
    else if (/^[a-z_][\w:]*$/.test(word)) names.push(word);
  }
  return names;
}

/** Every `cargo test` command in a file, with the lines YAML folds into it. */
export function commands(text) {
  const joined = text.replace(/\\\n\s*/g, " ").replace(/(cargo test[^\n`]* --ignored)((?:\n +[a-z_][\w:]*(?=\n|$))+)/g, (_, first, rest) => first + rest.replace(/\s+/g, " "));
  return [...joined.matchAll(/cargo test\b[^\n`)#]*/g)].map(([command]) => command.trim());
}

test("filters are read from a command, folded lines included", () => {
  const text = "run: >-\n  cargo test --locked --lib -- --ignored\n  one_name\n  a::two\n\n- name: Next";
  assert.deepEqual(commands(text).flatMap(filters), ["one_name", "a::two"]);
  assert.deepEqual(filters("cargo test --locked --lib a:: -- --skip b --test-threads=1"), ["a::", "b"]);
});

test("every test filter in CI and the guides matches a test", () => {
  const names = inventory();
  const missing = FILES.flatMap((file) =>
    commands(fs.readFileSync(path.join(REPOSITORY, file), "utf8"))
      .flatMap(filters)
      .filter((filter) => !names.some((name) => name.includes(filter)))
      .map((filter) => `${file}: ${filter}`),
  );
  assert.deepEqual(missing, []);
});

test("every opt-in test the architecture page lists exists", () => {
  const names = inventory();
  const text = fs.readFileSync(path.join(REPOSITORY, "docs/architecture.md"), "utf8");
  const table = text.slice(text.indexOf("**Opt-in tests**"), text.indexOf("Search for `#[ignore`"));
  const listed = [...table.matchAll(/^\| `(\w+)` \|/gm)].map(([, name]) => name);
  assert.ok(listed.length > 3);
  assert.deepEqual(listed.filter((name) => !names.some((test) => test.endsWith(`::${name}`))), []);
});
