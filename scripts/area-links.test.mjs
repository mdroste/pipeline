// Areas of the Rust code that use each other can't be read, changed or compiled
// apart. This counts the pairs, so the number only goes down.
import assert from "node:assert/strict";
import test from "node:test";
import { appCode, expand, isTest, modules, sourceFiles } from "./rust-modules.mjs";

/** Pairs that use each other today. Lower it when you remove one. */
const PAIRS = 79;

const LAYERED = ["workbench", "pipeline", "orchestration"];
const area = (names) =>
  names.slice(0, LAYERED.includes(names[0]) ? 2 : 1).join("::");

function pairs() {
  const files = sourceFiles();
  const paths = modules(files);
  const known = new Set([...paths.values()].map((names) => names.join("::")));
  const uses = new Map();
  for (const [file, text] of files) {
    const own = paths.get(file);
    if (isTest(file) || !own.length || ["bin", "main"].includes(own[0])) continue;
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

test("no more areas of the Rust code use each other", () => {
  const found = pairs();
  if (process.env.LIST_AREA_LINKS) console.log(found.join("\n"));
  assert.equal(
    found.length,
    PAIRS,
    `${found.length} pairs of areas use each other, not ${PAIRS}. Move what both need to one of them, or lower the number. LIST_AREA_LINKS=1 lists them.`,
  );
});
