import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { parseFingerprint, planPrune, pruneCargoTarget } from "./prune-cargo-target.mjs";

const DAY = 24 * 60 * 60 * 1000;
const SCRIPT = fileURLToPath(new URL("./prune-cargo-target.mjs", import.meta.url));
const quiet = { log: () => {} };

function setTime(file, time) {
  fs.utimesSync(file, time / 1000, time / 1000);
}

// Builds a Cargo target folder with fingerprints shaped like Cargo's own.
function fixture(t) {
  const target = fs.mkdtempSync(path.join(os.tmpdir(), "pipeline-prune-"));
  t.after(() => fs.rmSync(target, { recursive: true, force: true }));
  fs.writeFileSync(path.join(target, "CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55\n# This file is a cache directory tag created by cargo.\n");
  const profile = path.join(target, "debug");
  const now = Date.now();
  // Above 2^53, so a lossy JSON.parse would break the links between units.
  let nextFingerprint = 18_000_000_000_000_000_000n;
  let nextHash = 0x1000;

  const file = (relative, daysAgo, contents = "output") => {
    const full = path.join(profile, relative);
    fs.mkdirSync(path.dirname(full), { recursive: true });
    fs.writeFileSync(full, contents);
    setTime(full, now - daysAgo * DAY);
    return full;
  };

  const unit = ({ pkg, kind = `lib-${pkg.replaceAll("-", "_")}`, daysAgo, deps = [], features = "[]", profileHash = "12345678901234567890", outputs }) => {
    const fingerprint = nextFingerprint++;
    const hash = (nextHash++).toString(16).padStart(16, "0");
    const dir = path.join(profile, ".fingerprint", `${pkg}-${hash}`);
    const depList = deps.map((dep) => `[777,"${dep.pkg}",false,${dep.fingerprint}]`).join(",");
    const json = `{"rustc":1,"features":${JSON.stringify(features)},"declared_features":"[]","target":2,`
      + `"profile":${profileHash},"path":3,"deps":[${depList}],"local":[],"rustflags":[],"config":4,"compile_kind":0}`;
    const bytes = Buffer.alloc(8);
    bytes.writeBigUInt64LE(fingerprint);
    file(`.fingerprint/${pkg}-${hash}/${kind}.json`, daysAgo, json);
    file(`.fingerprint/${pkg}-${hash}/${kind}`, daysAgo, bytes.toString("hex"));
    setTime(dir, now - daysAgo * DAY);
    const files = (outputs ?? [`lib${pkg.replaceAll("-", "_")}-${hash}.rlib`]).map((name) => file(`deps/${name.replace("HASH", hash)}`, daysAgo));
    return { pkg, hash, fingerprint, dir, files };
  };

  return { target, profile, now, file, unit };
}

function present(entry) {
  return [entry.dir, ...entry.files].every((file) => fs.existsSync(file));
}

function gone(entry) {
  return [entry.dir, ...entry.files].every((file) => !fs.existsSync(file));
}

test("fingerprint numbers keep full precision", () => {
  const parsed = parseFingerprint('{"profile":18446744073709551615,"deps":[[1,"a",false,9007199254740993]]}');
  assert.equal(parsed.profile, "18446744073709551615");
  assert.equal(parsed.deps[0][3], "9007199254740993");
});

test("removes superseded builds and their dependencies, keeps the newest build and what it links against", (t) => {
  const { target, unit } = fixture(t);
  const oldDep = unit({ pkg: "serde", daysAgo: 20 });
  const sharedDep = unit({ pkg: "anyhow", daysAgo: 30 });
  const newDep = unit({ pkg: "serde", daysAgo: 6 });
  const oldTests = unit({ pkg: "pipeline-gui", kind: "test-lib-pipeline_gui_lib", daysAgo: 10, deps: [oldDep, sharedDep], outputs: ["pipeline_gui_lib-HASH.exe"] });
  const newTests = unit({ pkg: "pipeline-gui", kind: "test-lib-pipeline_gui_lib", daysAgo: 5, deps: [newDep, sharedDep], outputs: ["pipeline_gui_lib-HASH.exe"] });

  pruneCargoTarget(target, quiet);
  for (const entry of [oldDep, sharedDep, newDep, oldTests, newTests]) assert.ok(present(entry), "preview deletes nothing");

  const { removedBytes } = pruneCargoTarget(target, { ...quiet, apply: true });
  assert.ok(removedBytes > 0);
  assert.ok(gone(oldTests));
  assert.ok(gone(oldDep));
  for (const entry of [sharedDep, newDep, newTests]) assert.ok(present(entry));
  assert.deepEqual(planPrune(target).removals, []);
});

test("keeps everything built in the last few days, including dependencies nothing references yet", (t) => {
  const { target, unit } = fixture(t);
  const dep = unit({ pkg: "tokio", daysAgo: 9 });
  const earlier = unit({ pkg: "pipeline-gui", kind: "test-lib-pipeline_gui_lib", daysAgo: 2, deps: [dep], outputs: ["pipeline_gui_lib-HASH.exe"] });
  const latest = unit({ pkg: "pipeline-gui", kind: "test-lib-pipeline_gui_lib", daysAgo: 1, outputs: ["pipeline_gui_lib-HASH.exe"] });
  // Dependencies compiled by builds whose last step failed.
  const unreferenced = [unit({ pkg: "regex", daysAgo: 2 }), unit({ pkg: "regex", daysAgo: 1 })];
  pruneCargoTarget(target, { ...quiet, apply: true });
  for (const entry of [dep, earlier, latest, ...unreferenced]) assert.ok(present(entry));
});

test("keeps the latest configuration however old, and drops alternative configurations nobody has built for two weeks", (t) => {
  const { target, unit } = fixture(t);
  const idle = unit({ pkg: "pipeline-gui", kind: "bin-pipeline-cli", daysAgo: 60, outputs: ["pipeline_cli-HASH.exe"] });
  const dev = unit({ pkg: "pipeline-gui", kind: "bin-pipeline-gui", daysAgo: 4, features: '["cli-launcher"]', outputs: ["pipeline_gui-HASH.exe"] });
  const e2eRecent = unit({ pkg: "pipeline-gui", kind: "bin-pipeline-gui", daysAgo: 10, features: '["cli-launcher", "e2e"]', outputs: ["pipeline_gui-HASH.exe"] });
  const plainStale = unit({ pkg: "pipeline-gui", kind: "bin-pipeline-gui", daysAgo: 20, features: "[]", outputs: ["pipeline_gui-HASH.exe"] });
  pruneCargoTarget(target, { ...quiet, apply: true });
  for (const entry of [idle, dev, e2eRecent]) assert.ok(present(entry));
  assert.ok(gone(plainStale));
});

test("removes orphaned outputs, stale caches and compiler leftovers, but keeps binaries and recent files", (t) => {
  const { target, profile, file, unit } = fixture(t);
  const app = unit({ pkg: "pipeline-gui", kind: "bin-pipeline-gui", daysAgo: 5, outputs: ["pipeline_gui-HASH.exe"] });
  const binaries = ["pipeline_gui.exe", "pipeline_gui.pdb", "pipeline_gui.d"].map((name) => file(`deps/${name}`, 40));
  const liveBuild = file(`build/pipeline-gui-${app.hash}/out/generated.rs`, 40);
  const stale = [
    file("deps/libold-00000000deadbeef.rlib", 10),
    file("build/old-00000000deadbeef/out/generated.rs", 10),
    file("deps/pipeline_gui.2ptsncqap66not9u.rcgu.o", 10),
    file("deps/pipeline_gui_lib.lib", 40),
    file("deps/rmetaAbc123/lib.rmeta", 10),
    file("incremental/pipeline_gui_lib-0e3z5802bvvim/s-abc/query-cache.bin", 30),
  ];
  // Directories pick up a new time as their contents are written.
  setTime(path.join(profile, "build/old-00000000deadbeef/out"), Date.now() - 10 * DAY);
  setTime(path.join(profile, "build/old-00000000deadbeef"), Date.now() - 10 * DAY);
  setTime(path.join(profile, "deps/rmetaAbc123"), Date.now() - 10 * DAY);
  for (const dir of ["incremental/pipeline_gui_lib-0e3z5802bvvim/s-abc", "incremental/pipeline_gui_lib-0e3z5802bvvim"]) {
    setTime(path.join(profile, dir), Date.now() - 30 * DAY);
  }
  const recent = [file("deps/libnew-00000000cafef00d.rlib", 1), file("incremental/pipeline_gui_lib-1abc/s-new/query-cache.bin", 0)];

  const plan = planPrune(target);
  assert.deepEqual(new Set(plan.removals.map((removal) => removal.reason)), new Set(["orphaned", "leftover", "incremental"]));
  pruneCargoTarget(target, { ...quiet, apply: true });
  for (const kept of [...binaries, liveBuild, ...recent, ...app.files]) assert.ok(fs.existsSync(kept), kept);
  for (const removed of stale) assert.ok(!fs.existsSync(removed), removed);
  assert.ok(!fs.existsSync(path.join(profile, "build/old-00000000deadbeef")));
  assert.ok(!fs.existsSync(path.join(profile, "incremental/pipeline_gui_lib-0e3z5802bvvim")));
});

test("refuses folders that aren't Cargo target folders and ignores a missing one", (t) => {
  const { target, unit } = fixture(t);
  const entry = unit({ pkg: "serde", daysAgo: 30 });
  fs.rmSync(path.join(target, "CACHEDIR.TAG"));
  assert.throws(() => pruneCargoTarget(target, { ...quiet, apply: true }), /CACHEDIR\.TAG/);
  assert.ok(present(entry));

  const link = `${target}-link`;
  fs.writeFileSync(path.join(target, "CACHEDIR.TAG"), "created by cargo");
  fs.symlinkSync(target, link, "junction");
  t.after(() => {
    // Remove the link itself; a junction is a directory to the file system.
    try {
      fs.unlinkSync(link);
    } catch {
      fs.rmdirSync(link);
    }
  });
  assert.throws(() => planPrune(link), /not a real directory/);
  assert.deepEqual(planPrune(path.join(target, "missing")).removals, []);
});

test("an unreadable fingerprint stops the whole prune", (t) => {
  const { target, file, unit } = fixture(t);
  const old = unit({ pkg: "serde", daysAgo: 30 });
  const latest = unit({ pkg: "pipeline-gui", kind: "test-lib-pipeline_gui_lib", daysAgo: 5, outputs: ["pipeline_gui_lib-HASH.exe"] });
  file(`.fingerprint/pipeline-gui-${latest.hash}/lib-pipeline_gui_lib.json`, 30, '{"deps": [');
  setTime(latest.dir, Date.now() - 5 * DAY);
  assert.throws(() => pruneCargoTarget(target, { ...quiet, apply: true }), /Can't read Cargo fingerprint/);
  assert.ok(present(old));
});

test("--quiet never fails the command it runs before", (t) => {
  const { target, file, unit } = fixture(t);
  const old = unit({ pkg: "serde", daysAgo: 30 });
  unit({ pkg: "pipeline-gui", kind: "test-lib-pipeline_gui_lib", daysAgo: 5, outputs: ["pipeline_gui_lib-HASH.exe"] });
  file("deps/libbig-00000000deadbeef.rlib", 30, Buffer.alloc(2 * 1024 * 1024));
  const run = (...args) => spawnSync(process.execPath, [SCRIPT, "--target-dir", target, ...args], { encoding: "utf8" });

  const pruned = run("--apply", "--quiet");
  assert.equal(pruned.status, 0);
  assert.match(pruned.stdout, /^Pruned 2 MB of old Rust build output/);
  assert.ok(gone(old));

  fs.rmSync(path.join(target, "CACHEDIR.TAG"));
  const skipped = run("--apply", "--quiet");
  assert.equal(skipped.status, 0);
  assert.match(skipped.stderr, /Skipped pruning Rust build output/);
  assert.equal(run("--apply").status, 1);
  assert.equal(run("--unknown").status, 1);
});
