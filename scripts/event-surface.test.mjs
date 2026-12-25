import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { createRequire } from "node:module";
import { fileURLToPath, pathToFileURL } from "node:url";

const requireGui = createRequire(
  new URL("../gui/package.json", import.meta.url),
);
const { parseSync } = await import(
  pathToFileURL(requireGui.resolve("vite")).href
);

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const LIST = path.join(ROOT, "gui/src/lib/nativeEvents.ts");

function sources(directory, accepts) {
  return fs
    .readdirSync(path.join(ROOT, directory), {
      recursive: true,
      withFileTypes: true,
    })
    .filter((entry) => entry.isFile() && accepts(entry))
    .map((entry) => path.join(entry.parentPath, entry.name))
    .map((file) => ({ file, code: fs.readFileSync(file, "utf8") }));
}

/** The names in `NativeEventMap`. */
function listedEvents() {
  const { program, errors } = parseSync(LIST, fs.readFileSync(LIST, "utf8"));
  assert.equal(errors.length, 0, LIST);
  const map = program.body
    .map((node) => node.declaration)
    .find((node) => node?.id?.name === "NativeEventMap");
  assert.ok(map, "nativeEvents.ts must declare NativeEventMap");
  return map.body.body.map((member) => member.key.value);
}

/** Event names a Rust file sends, not the ones it only mentions or reads. */
function sentEvents(code) {
  const shipped = code.split(/^#\[cfg\(test\)\]\nmod \w+ \{/m)[0];
  const sent = new Set();
  const names = (pattern) => {
    for (const [, name] of shipped.matchAll(pattern)) sent.add(name);
  };
  names(/\b(?:emit|emit_event|announce)\(\s*"([^"]+)"/g);
  // A constant passed by name.
  for (const [, constant, name] of shipped.matchAll(
    /\bconst (\w+): &str = "([^"]+)"/g,
  ))
    if (new RegExp(`\\bemit(?:_event)?\\(\\s*${constant}\\b`).test(shipped))
      sent.add(name);
  // A name a `match` picks before one call sends it.
  if (/\bemit(?:_to\("main", name|\(event),/.test(shipped))
    names(/=> (?:Some\()?"([\w-]+:[\w-]+)"/g);
  return sent;
}

test("only names that are sent count, not names in tests or other strings", () => {
  assert.deepEqual(
    [
      ...sentEvents(`
const STATUS: &str = "status";
const UNUSED: &str = "unused";
fn send() {
    app.emit("direct", ());
    bus.emit_event(
        "wrapped",
        payload,
    );
    bus.emit_event(STATUS, payload);
    let name = match id { ID => "menu:chosen", _ => return };
    app.emit_to("main", name, ());
    log("only:mentioned");
}
#[cfg(test)]
mod tests {
    fn test() { bus.emit_event("tests:only", payload); }
}
`),
    ].sort(),
    ["direct", "menu:chosen", "status", "wrapped"],
  );
  assert.deepEqual([...sentEvents('match event { A => "a:b" }')], []);
});

test("the native side sends every event the interface can listen for", () => {
  const sent = new Set(
    sources(
      "gui/src-tauri/src",
      (entry) =>
        entry.name.endsWith(".rs") &&
        !/tests?\.rs$/.test(entry.name) &&
        !entry.parentPath.split(path.sep).includes("tests"),
    ).flatMap(({ code }) => [...sentEvents(code)]),
  );
  const listed = listedEvents();
  assert.ok(listed.length > 30, "the event list must parse");
  assert.deepEqual(
    listed.filter((name) => !sent.has(name)),
    [],
  );
});

test("the interface listens for native events only through the typed list", () => {
  const files = sources(
    "gui/src",
    (entry) => /\.tsx?$/.test(entry.name) && !/\.test\./.test(entry.name),
  );
  const direct = files.filter(
    ({ file, code }) =>
      file !== LIST &&
      parseSync(file, code).program.body.some(
        (node) =>
          node.type === "ImportDeclaration" &&
          node.importKind !== "type" &&
          node.source.value === "@tauri-apps/api/event",
      ),
  );
  assert.deepEqual(
    direct.map(({ file }) => path.relative(ROOT, file)),
    [],
  );
  const unheard = listedEvents().filter(
    (name) =>
      !files.some(
        ({ file, code }) => file !== LIST && code.includes(`"${name}"`),
      ),
  );
  assert.deepEqual(unheard, []);
});
