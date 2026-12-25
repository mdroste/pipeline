import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const GUI = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../gui");
const lock = JSON.parse(fs.readFileSync(path.join(GUI, "package-lock.json"), "utf8"));
const versions = (name) => Object.entries(lock.packages)
  .filter(([location]) => location.endsWith(`node_modules/${name}`))
  .map(([, entry]) => entry.version);
const numbers = (version) => version.split(/[.-]/).slice(0, 3).map(Number);
function atLeast(version, minimum) {
  const [actual, needed] = [numbers(version), numbers(minimum)];
  const differs = actual.findIndex((part, index) => part !== needed[index]);
  return differs < 0 || actual[differs] > needed[differs];
}

// The first version of each with its published security fixes. Raise one when
// an advisory names a later version; an ordinary update needs no change here.
test("dependencies stay at or above their patched versions", () => {
  assert.ok(atLeast("10.0.0", "9.32.1") && !atLeast("8.3.5", "8.3.7"));
  for (const [name, minimum] of Object.entries({
    vite: "8.3.7",
    vitest: "4.1.12",
    "@vitest/mocker": "4.1.12",
    katex: "0.18.2",
    "js-yaml": "4.3.2",
    nanoid: "3.3.18",
    undici: "8.12.3",
    "postcss-selector-parser": "6.1.6",
  })) {
    assert.ok(versions(name).length > 0, `${name} must be installed`);
    for (const version of versions(name))
      assert.ok(atLeast(version, minimum), `${name} ${version} is older than the patched ${minimum}`);
  }
});

test("one KaTeX draws the app and the printed report", () => {
  assert.equal(versions("katex").length, 1);
});

// `tauri build` stops when these differ, and nothing else notices: the tests
// and the interface build pass with any version.
test("each Tauri package matches its Rust crate's minor version", () => {
  const cargo = fs.readFileSync(path.join(GUI, "src-tauri/Cargo.lock"), "utf8");
  const minor = (version) => version.split(".").slice(0, 2).join(".");
  for (const name of ["api", "plugin-dialog", "plugin-notification", "plugin-shell"]) {
    const crate = name === "api" ? "tauri" : `tauri-${name}`;
    const [, version] = cargo.match(new RegExp(`name = "${crate}"\nversion = "([^"]+)"`)) ?? [];
    assert.ok(version, `${crate} must be in Cargo.lock`);
    const installed = lock.packages[`node_modules/@tauri-apps/${name}`].version;
    assert.equal(minor(installed), minor(version), `@tauri-apps/${name} ${installed} and ${crate} ${version}`);
  }
});
