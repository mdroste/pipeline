import assert from "node:assert/strict";
import test from "node:test";
import { blank, expand, fileOf, items, moduleOf, modules, sourceFiles } from "./rust-modules.mjs";

test("import groups are read in full", () => {
  assert.deepEqual(expand("crate::{a::{b, c as d}, e}"), [
    ["crate", "a", "b"],
    ["crate", "a", "c"],
    ["crate", "e"],
  ]);
});

test("every Rust file belongs to a module", () => {
  // A file no `mod` line names is not compiled, so its tests stop running
  // while every other check still passes.
  const files = sourceFiles();
  const found = modules(files);
  assert.deepEqual([...files.keys()].filter((file) => !found.has(file)), []);
});

test("a module is named by its `mod` line, not by its file", () => {
  assert.equal(moduleOf("runs/tests/known.rs"), "runs::history::known_tests");
  assert.equal(moduleOf("lib.rs"), "");
  assert.equal(fileOf("workbench::store"), "workbench/store.rs");
  assert.equal(fileOf("workbench::store::Store"), "workbench/store.rs");
});

test("comments, strings and characters hide nothing and add nothing", () => {
  const text = `// { "\nlet a = "{ \\" //"; let b = '{'; let c: &'static str = r#"" }"#; /* { /* } */ */ fn f() {}`;
  const code = blank(text);
  assert.equal(code.length, text.length);
  assert.equal(code.replace(/\s+/g, " ").trim(), "let a = ; let b = ; let c: &'static str = ; fn f() {}");
});

test("tests and modules are found with the inline modules around them", () => {
  const found = items(`
    #[cfg(test)]
    // A note between the attribute and its line.
    #[path = "part_tests.rs"]
    mod tests;
    mod outer {
        fn helper() { let braces = "}"; }
        mod inner { #[test] fn first() {} }
        #[tokio::test(flavor = "multi_thread")]
        async fn second() {}
    }
    #[test]
    #[ignore = "slow"]
    fn third() {}
  `);
  const named = found.map((item) => [item.kind, ...item.inside, item.name].join(" "));
  assert.deepEqual(named, [
    "mod tests",
    "block outer",
    "block outer inner",
    "test outer inner first",
    "test outer second",
    "test third",
  ]);
  assert.equal(found[0].target, "part_tests.rs");
});
