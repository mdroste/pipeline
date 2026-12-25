import assert from "node:assert/strict";
import test from "node:test";
import { batches, batchReport, chosen, libraryTestProgram, listedTests, request, requireGuard, summary } from "./run-rust-tests.mjs";

const names = (count, length = 40) => Array.from({ length: count }, (_, index) => `area::${String(index).padStart(length - 6, "0")}`);

test("every test is in exactly one batch", () => {
  for (const count of [1, 59, 60, 61, 4671]) {
    const all = names(count);
    const dealt = batches(all);
    assert.deepEqual(dealt.flat().sort(), all, `${count} tests`);
    assert.ok(dealt.every((batch) => batch.length > 0 && batch.length <= 60));
  }
});

test("a batch stays within a Windows command line, even with long names", () => {
  const all = [...names(200, 900), ...names(5, 30_000)];
  const dealt = batches(all, 60, 24_000);
  assert.equal(dealt.flat().length, all.length);
  for (const batch of dealt) if (batch.length > 1) assert.ok(batch.join('" "').length <= 24_000);
});

test("neighbors go to different batches", () => {
  const dealt = batches(names(600));
  assert.equal(dealt.length, 10);
  assert.deepEqual(dealt[0].slice(0, 2), [names(600)[0], names(600)[10]]);
});

test("a batch is judged by its final counts, whatever its tests print", () => {
  const passed = ["running 3 tests", "test a ... noise from a child", "ok", "test b ... ignored, needs a desktop", "test c ... ok", "",
    "test result: ok. 2 passed; 0 failed; 1 ignored; 0 measured; 9 filtered out; finished in 0.01s"];
  assert.deepEqual(batchReport(passed), { passed: 2, failed: 0, ignored: 1, failures: [] });
  const failed = ["test a ... FAILED", "failures:", "", "---- a stdout ----", "left: 1", "failures:", "    a", "    b::c", "",
    "test result: FAILED. 1 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s"];
  assert.deepEqual(batchReport(failed), { passed: 1, failed: 2, ignored: 0, failures: ["a", "b::c"] });
  assert.equal(batchReport(["running 2 tests", "test a ... ok", "test b ... "]), null);
});

test("the list and the test program are read from what Cargo prints", () => {
  assert.deepEqual(listedTests(["a::b: test", "c: benchmark", "", "2 tests, 1 benchmark"]), ["a::b"]);
  const artifact = (kind, isTest, executable) => ({ reason: "compiler-artifact", target: { kind: [kind] }, profile: { test: isTest }, executable });
  const built = [artifact("lib", false, null), artifact("lib", true, "/lib-test"), artifact("bin", true, "/bin-test"), { reason: "build-finished" }];
  assert.equal(libraryTestProgram(built), "/lib-test");
  assert.throws(() => libraryTestProgram(built.slice(2)), /found 0/);
});

test("tests that could reach the real home folder are not run", () => {
  assert.throws(() => requireGuard(["workbench::a", "test_home::other"]), /real Pipeline data/);
  requireGuard(["workbench::a", "test_home::tests_never_see_the_real_home_folder"]);
});

test("module paths choose tests by how their names start", () => {
  assert.deepEqual(request([]), { compileOnly: false, prefixes: [] });
  assert.deepEqual(request(["--no-run"]), { compileOnly: true, prefixes: [] });
  assert.deepEqual(request(["a::", "b::"]).prefixes, ["a::", "b::"]);
  assert.equal(request(["--nocapture"]), null);
  const all = ["a::one", "b::a::two", "c::three"];
  assert.deepEqual(chosen(all, []), all);
  assert.deepEqual(chosen(all, ["a::", "c::"]), ["a::one", "c::three"]);
});

test("a run ends with the failed names and the command that reruns them", () => {
  assert.deepEqual(summary({ passed: 2, failed: 0, ignored: 1 }, []), ["library tests: 2 passed, 0 failed, 1 ignored"]);
  const lines = summary({ passed: 2, failed: 2, ignored: 0 }, ["a::one", "b::two"]);
  assert.deepEqual(lines.slice(0, 2), ["FAILED  a::one", "FAILED  b::two"]);
  assert.match(lines.at(-1), /-- --exact a::one b::two$/);
});
