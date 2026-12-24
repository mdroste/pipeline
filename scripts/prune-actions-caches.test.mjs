import assert from "node:assert/strict";
import test from "node:test";

import { cacheFamily, outdatedCaches, pruneCaches } from "./prune-actions-caches.mjs";

const MAIN = "refs/heads/main";
const hash = (digit) => String(digit).repeat(64);
const cache = (id, key, created_at, ref = MAIN) => ({ id, key, ref, created_at, size_in_bytes: 2_000_000 });
const caches = [
  cache(1, "v0-rust-tests-macos-15-Darwin-arm64-7f029f6c-5cf9ddb4", "2026-12-19T06:47:09.87005Z"),
  cache(2, "v0-rust-tests-macos-15-Darwin-arm64-7f029f6c-665b3966", "2026-12-24T11:13:28.874173Z"),
  // A new compiler changes the first hash, and the lockfile the second.
  cache(3, "v0-rust-release-macos-arm64-Darwin-arm64-694d9ecf-5cf9ddb4", "2026-12-20T08:44:46Z"),
  cache(4, "v0-rust-release-macos-arm64-Darwin-arm64-aaaaaaaa-665b3966", "2026-12-24T08:44:46Z"),
  cache(5, "v0-rust-release-macos-x64-Darwin-x64-570e26a1-5cf9ddb4", "2026-12-18T08:44:46Z"),
  cache(6, `node-cache-macOS-arm64-npm-${hash(1)}`, "2026-12-23T08:44:46Z"),
  cache(7, `node-cache-macOS-arm64-npm-${hash(2)}`, "2026-12-24T08:44:46Z"),
  cache(8, `node-cache-macOS-arm64-npm-${hash(1)}`, "2026-12-22T08:44:46Z", "refs/heads/development"),
  cache(9, `poppler-inventory-v3-macos-x64-${hash(3)}`, "2026-12-01T08:44:46Z"),
  cache(10, `poppler-inventory-v3-macos-x64-${hash(4)}`, "2026-12-24T08:44:46Z"),
];

test("caches that replace each other share a family", () => {
  assert.equal(cacheFamily(caches[0].key), "v0-rust-tests-macos-15-Darwin-arm64");
  assert.equal(cacheFamily(caches[5].key), "node-cache-macOS-arm64-npm");
  for (const key of [caches[8].key, "v0-rust-tests", "something-else"]) assert.equal(cacheFamily(key), null);
});

test("only caches replaced on the same branch are outdated", () => {
  assert.deepEqual(outdatedCaches(caches).map(({ id }) => id).sort(), [1, 3, 6]);
});

test("nothing is deleted without --apply, and a cache already gone is not an error", () => {
  const calls = [];
  const gh = (args) => {
    calls.push(args);
    if (args.includes("--slurp"))
      return JSON.stringify([{ actions_caches: caches.slice(0, 5) }, { actions_caches: caches.slice(5) }]);
    if (args.at(-1).endsWith("/3")) throw Object.assign(new Error("failed"), { stderr: "gh: Not Found (HTTP 404)" });
    return "";
  };
  pruneCaches({ gh, log: () => {} });
  assert.equal(calls.length, 1);
  pruneCaches({ apply: true, gh, log: () => {} });
  assert.deepEqual(
    calls.slice(2).map((args) => [args[2], args.at(-1)]),
    [6, 3, 1].map((id) => ["DELETE", `repos/{owner}/{repo}/actions/caches/${id}`]),
  );
  const refused = (args) => {
    if (args.includes("--slurp")) return JSON.stringify([{ actions_caches: caches }]);
    throw Object.assign(new Error("failed"), { stderr: "gh: Resource not accessible (HTTP 403)" });
  };
  assert.throws(() => pruneCaches({ apply: true, gh: refused, log: () => {} }));
});
