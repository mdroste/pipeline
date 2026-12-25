import assert from "node:assert/strict";
import test from "node:test";
import { compare, inventory } from "./dev/test-inventory.mjs";

test("tests are named as the test program names them", () => {
  const files = new Map([
    ["lib.rs", "mod outer;\n#[cfg(test)]\nmod tests { #[test] fn top() {} }"],
    ["outer.rs", '#[cfg(test)]\n#[path = "outer/checks.rs"]\nmod tests;'],
    ["outer/checks.rs", "mod deep;\n#[tokio::test]\nasync fn one() {}"],
    ["outer/deep.rs", "#[test]\nfn two() {}"],
    ["outer/orphan.rs", "#[test]\nfn never_compiled() {}"],
  ]);
  assert.deepEqual(inventory(files), ["outer::tests::deep::two", "outer::tests::one", "tests::top"]);
});

test("a move that is meant is not a loss", () => {
  const before = ["a::tests::one", "a::tests::two", "b::three"];
  const after = ["b::three", "c::tests::one", "c::tests::two"];
  assert.deepEqual(compare(before, after).lost, ["a::tests::one", "a::tests::two"]);
  assert.deepEqual(compare(before, after, [["a", "c"]]), { lost: [], gained: [] });
});

test("the app's own tests are found", () => {
  const names = inventory();
  assert.ok(names.includes("test_home::tests_never_see_the_real_home_folder"));
  assert.ok(names.length > 4000, `${names.length} tests`);
});
