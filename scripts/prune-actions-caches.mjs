#!/usr/bin/env node
// GitHub keeps 10 GB of build caches and drops the least recently used first.
// Every Cargo.lock change saves a new Rust cache beside the one it replaces, so
// outdated test caches push out the caches releases need. This lists the caches
// a newer one has replaced on the same branch, and deletes them with --apply.
import { execFileSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

// A cache is known by its key without the hashes of its lockfile, compiler, and
// environment. Any other cache, such as Poppler's, is left alone.
const FAMILIES = [/^(v\d+-rust-.+)-[0-9a-f]{8}-[0-9a-f]{8}$/, /^(node-cache-.+)-[0-9a-f]{64}$/];

export function cacheFamily(key) {
  for (const pattern of FAMILIES) {
    const match = pattern.exec(key);
    if (match) return match[1];
  }
  return null;
}

export function outdatedCaches(caches) {
  const newest = new Map();
  const outdated = [];
  for (const cache of [...caches].sort((left, right) => Date.parse(right.created_at) - Date.parse(left.created_at))) {
    const family = cacheFamily(cache.key);
    if (!family) continue;
    const name = `${cache.ref} ${family}`;
    if (newest.has(name)) outdated.push(cache);
    else newest.set(name, cache);
  }
  return outdated;
}

const runGh = (args) => execFileSync("gh", args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });

export function pruneCaches({ apply = false, gh = runGh, log = console.log } = {}) {
  const pages = JSON.parse(gh(["api", "--paginate", "--slurp", "repos/{owner}/{repo}/actions/caches?per_page=100"]));
  const outdated = outdatedCaches(pages.flatMap((page) => page.actions_caches));
  for (const { id, key, ref, size_in_bytes: size } of outdated) {
    log(`${apply ? "Deleting" : "Would delete"} ${key} (${ref}, ${Math.round(size / 1e6)} MB)`);
    if (!apply) continue;
    try {
      gh(["api", "--method", "DELETE", `repos/{owner}/{repo}/actions/caches/${id}`]);
    } catch (error) {
      // GitHub may have dropped it since it was listed.
      if (!/HTTP 404/.test(error.stderr ?? "")) throw error;
    }
  }
  if (!outdated.length) log("No outdated caches.");
  return outdated;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url))
  pruneCaches({ apply: process.argv.includes("--apply") });
