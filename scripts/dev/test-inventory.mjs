#!/usr/bin/env node
// Lists the Rust tests from the source files, in seconds and without a build.
//
//   node scripts/dev/test-inventory.mjs [prefix...]     names, or those under a prefix
//   node scripts/dev/test-inventory.mjs --diff HEAD     tests lost and gained since a commit
//   ... --diff HEAD --rename old::path=new::path        with a move that is meant
//
// Tests for another system are listed too; the compiler leaves those out.
import { execFileSync } from "node:child_process";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { items, modules, sourceFiles, SOURCE } from "../rust-modules.mjs";

/** Every test in these files as `module::path::function`. */
export function inventory(files = sourceFiles()) {
  const names = [];
  for (const [file, at] of modules(files))
    for (const item of items(files.get(file)))
      if (item.kind === "test") names.push([...at, ...item.inside, item.name].join("::"));
  return names.sort();
}

/** The Rust files as they were at a commit. */
export function filesAt(commit) {
  const git = (...args) =>
    execFileSync("git", args, { cwd: SOURCE, maxBuffer: 1 << 30 });
  const listed = git("ls-tree", "-r", "-z", commit, ".")
    .toString()
    .split("\0")
    .filter((line) => line.endsWith(".rs"))
    .map((line) => [line.split("\t")[1], line.split(/\s/)[2]]);
  const blobs = execFileSync("git", ["cat-file", "--batch"], {
    cwd: SOURCE,
    input: listed.map(([, blob]) => blob).join("\n"),
    maxBuffer: 1 << 30,
  });
  const files = new Map();
  let at = 0;
  for (const [file] of listed) {
    const end = blobs.indexOf(10, at);
    const size = Number(blobs.subarray(at, end).toString().split(" ")[2]);
    files.set(file, blobs.subarray(end + 1, end + 1 + size).toString("utf8"));
    at = end + size + 2;
  }
  return files;
}

/** Tests that are only in one of two lists, after the moves that are meant. */
export function compare(before, after, renames = []) {
  const moved = before.map((name) => {
    const rename = renames.find(([from]) => name === from || name.startsWith(`${from}::`));
    return rename ? rename[1] + name.slice(rename[0].length) : name;
  });
  const [old, now] = [new Set(moved), new Set(after)];
  return {
    lost: moved.filter((name) => !now.has(name)),
    gained: after.filter((name) => !old.has(name)),
  };
}

function main(args) {
  const renames = [];
  const prefixes = [];
  let commit;
  while (args.length) {
    const argument = args.shift();
    if (argument === "--diff") commit = args.shift() ?? "HEAD";
    else if (argument === "--rename") renames.push(args.shift().split("="));
    else prefixes.push(argument);
  }
  const names = inventory();
  if (!commit) {
    const chosen = names.filter((name) => !prefixes.length || prefixes.some((prefix) => name.startsWith(prefix)));
    if (chosen.length) console.log(chosen.join("\n"));
    console.error(`${chosen.length} tests`);
    return 0;
  }
  const { lost, gained } = compare(inventory(filesAt(commit)), names, renames);
  for (const name of lost) console.log(`lost    ${name}`);
  for (const name of gained) console.log(`gained  ${name}`);
  console.log(`${names.length} tests, ${lost.length} lost and ${gained.length} gained since ${commit}`);
  return lost.length ? 1 : 0;
}

if (import.meta.url === pathToFileURL(path.resolve(process.argv[1] ?? "")).href)
  process.exitCode = main(process.argv.slice(2));
