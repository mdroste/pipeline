// Areas of the Rust code that use each other can't be read, changed or compiled
// apart. This counts the pairs, so the number only goes down.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const SOURCE = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../gui/src-tauri/src",
);
/** Pairs that use each other today. Lower it when you remove one. */
const PAIRS = 89;

/** Whole paths of a `use` tree, with its groups written out. */
export function expand(tree, prefix = []) {
  const parts = [];
  let depth = 0;
  let part = "";
  for (const character of tree) {
    if (character === "{") depth += 1;
    if (character === "}") depth -= 1;
    if (character === "," && depth === 0) {
      parts.push(part);
      part = "";
    } else part += character;
  }
  parts.push(part);
  const names = (text) =>
    text
      .split("::")
      .map((name) => name.split(" as ")[0].trim())
      .filter(Boolean);
  return parts
    .filter((text) => text.trim())
    .flatMap((text) => {
      const open = text.indexOf("{");
      return open < 0
        ? [[...prefix, ...names(text)]]
        : expand(text.slice(open + 1, text.lastIndexOf("}")), [
            ...prefix,
            ...names(text.slice(0, open)),
          ]);
    });
}

const isTest = (file) =>
  /(^|[/_])tests?([/_.]|$)/.test(file) || /_tests?\.rs$/.test(file);

/** The code of a file the app runs: no comments and no tests at its end. */
function appCode(text) {
  const code = text.replace(/\/\/[^\n]*/g, "");
  const tests = code.search(/#\[cfg\(test\)\]\s*(?:#\[[^\]]*\]\s*)*mod \w+ \{/);
  return tests < 0 ? code : code.slice(0, tests);
}

/** Every module by its path in the crate, honoring `#[path]`. */
function modules(files) {
  const paths = new Map();
  for (const file of files.keys()) {
    const names = file.slice(0, -3).split("/");
    if (["mod", "lib", "main"].includes(names.at(-1))) names.pop();
    paths.set(file, names);
  }
  for (const [file, text] of files) {
    const moved =
      /#\[path\s*=\s*"([^"]+)"\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;/g;
    for (const [, target, name] of text.matchAll(moved)) {
      const child = path.posix.normalize(
        path.posix.join(path.posix.dirname(file), target),
      );
      if (paths.has(child)) paths.set(child, [...paths.get(file), name]);
    }
  }
  return paths;
}

const LAYERED = ["workbench", "pipeline", "orchestration"];
const area = (names) =>
  names.slice(0, LAYERED.includes(names[0]) ? 2 : 1).join("::");

function pairs() {
  const files = new Map(
    fs
      .readdirSync(SOURCE, { recursive: true })
      .map((file) => file.split(path.sep).join("/"))
      .filter((file) => file.endsWith(".rs") && !file.startsWith("bin/"))
      .map((file) => [file, fs.readFileSync(path.join(SOURCE, file), "utf8")]),
  );
  const paths = modules(files);
  const known = new Set([...paths.values()].map((names) => names.join("::")));
  const uses = new Map();
  for (const [file, text] of files) {
    if (isTest(file) || file === "lib.rs" || file === "main.rs") continue;
    const own = paths.get(file);
    const code = appCode(text);
    const imports = /\buse\s+((?:crate|super|self)\b[^;]*);/g;
    const found = [...code.matchAll(imports)].flatMap((use) => expand(use[1]));
    const body = code.replace(/\buse\s+[^;]*;/g, "");
    for (const [name] of body.matchAll(/\b(?:crate|super|self)(?:::\w+)+/g))
      found.push(name.split("::"));
    // A module names its own children, and re-exports them, without a prefix.
    const children =
      /\bpub(?:\([^)]*\))?\s+use\s+(\w+)|(?<![:\w])(\w+)(?=::\w)/g;
    for (const [, exported, named] of code.matchAll(children))
      if (known.has([...own, exported ?? named].join("::")))
        found.push(["self", exported ?? named]);
    for (const names of found) {
      const base = names[0] === "crate" ? [] : [...own];
      const rest = [...names];
      while (["crate", "self", "super"].includes(rest[0]))
        if (rest.shift() === "super") base.pop();
      const full = [...base, ...rest];
      while (full.length && !known.has(full.join("::"))) full.pop();
      const [from, to] = [area(own), area(full)];
      if (!from || !to || from === to) continue;
      if (!uses.has(from)) uses.set(from, new Set());
      uses.get(from).add(to);
    }
  }
  return [...uses]
    .flatMap(([from, targets]) =>
      [...targets]
        .filter((to) => from < to && uses.get(to)?.has(from))
        .map((to) => `${from} and ${to}`),
    )
    .sort();
}

test("import groups are read in full", () => {
  assert.deepEqual(expand("crate::{a::{b, c as d}, e}"), [
    ["crate", "a", "b"],
    ["crate", "a", "c"],
    ["crate", "e"],
  ]);
});

test("no more areas of the Rust code use each other", () => {
  const found = pairs();
  if (process.env.LIST_AREA_LINKS) console.log(found.join("\n"));
  assert.equal(
    found.length,
    PAIRS,
    `${found.length} pairs of areas use each other, not ${PAIRS}. Move what both need to one of them, or lower the number. LIST_AREA_LINKS=1 lists them.`,
  );
});
