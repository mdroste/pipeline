import assert from "node:assert/strict";
import test from "node:test";
import { filtersFor, plan } from "./dev/affected.mjs";

const many = (prefix, count) => Array.from({ length: count }, (_, index) => `${prefix}::test_${index}`);
const command = (files, word) => plan(files).commands.find((line) => line.includes(word));

test("a module's own tests are chosen, or those of the nearest parent that has some", () => {
  const names = ["a::b::tests::one", "a::tests::two", "c::three"];
  assert.deepEqual(filtersFor("a::b", names), ["a::b::"]);
  assert.deepEqual(filtersFor("a::d::e", names), ["a::"]);
  assert.deepEqual(filtersFor("z", names), []);
});

test("a filter never selects hundreds of tests", () => {
  const names = [...many("a::other::tests", 400), "a::tests::merge::one", "a::merge_tests::two"];
  assert.deepEqual(filtersFor("a::merge", names), ["a::tests::merge::", "a::merge_tests::"]);
  assert.deepEqual(filtersFor("a::nothing", names), []);
});

test("Rust files give module paths, not file paths", () => {
  assert.match(command(["gui/src-tauri/src/workbench/project/map/inspect.rs"], "cargo test"), / workbench::project::map::/);
  assert.match(command(["gui/src-tauri/src/runs/tests/known.rs"], "cargo test"), / runs::history::known_tests::$/);
});

test("interface files get the type check and their related tests, and no cargo command", () => {
  const { commands } = plan(["gui/src/lib/format.ts", "gui/src/lib/issues.test.ts"]);
  assert.ok(commands.some((line) => line.endsWith("vitest related --run src/lib/format.ts")));
  assert.ok(commands.some((line) => line.endsWith("vitest run src/lib/issues.test.ts")));
  assert.ok(!commands.some((line) => line.includes("cargo")));
});

test("a file both sides read runs both sides' tests", () => {
  const { commands } = plan(["gui/connections.json"]);
  assert.ok(commands.some((line) => line.includes("connections::")));
  assert.ok(commands.some((line) => line.includes("src/lib/connections.ts")));
});

test("release inputs, the command line and Markdown get their own checks", () => {
  assert.ok(command(["gui/src-tauri/Cargo.toml"], "test:release"));
  assert.ok(command(["gui/src-tauri/src/cli.rs"], "cli_transcripts"));
  assert.ok(command(["docs/cli.md"], "check-doc-style"));
});
