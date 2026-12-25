// Checks what one part of the Rust code may not use of another, from the rules
// in architecture-rules.json. Each file that breaks a rule today is listed there
// with its reason, so the list only gets shorter.
import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import { uses } from "./rust-modules.mjs";

const rules = JSON.parse(
  fs.readFileSync(new URL("architecture-rules.json", import.meta.url), "utf8"),
);
const all = [...uses()].map(({ file, own, names }) => ({
  file,
  own: own.join("::"),
  named: names.join("::"),
}));
const within = (name, places) =>
  places.some((place) => !place || name === place || name.startsWith(`${place}::`));

test("the rules can see what they are about", () => {
  assert.ok(all.some(({ named }) => named === "workbench::store::Store"));
});

for (const { rule, from, outside, mayNotUse, exceptions } of rules)
  test(rule, () => {
    const found = all.filter(
      ({ own, named }) =>
        within(own, from) && !within(own, outside) && within(named, mayNotUse),
    );
    const listed = found.map(({ file, named }) => `${file} uses ${named}`);
    assert.deepEqual(
      [...new Set(found.map(({ file }) => file))].sort(),
      Object.keys(exceptions).sort(),
      `${rule}. Found:\n${[...new Set(listed)].join("\n")}`,
    );
  });
