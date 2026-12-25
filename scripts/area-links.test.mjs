// Areas of the Rust code that use each other can't be read, changed or compiled
// apart. This counts the pairs, and the imports that point from a lower layer
// into a higher one, so both numbers only go down.
import assert from "node:assert/strict";
import test from "node:test";
import { appCode, expand, isTest, modules, sourceFiles } from "./rust-modules.mjs";

/** Pairs that use each other today. Lower it when you remove one. */
const PAIRS = 48;

/** Imports from a lower layer into a higher one today. Lower it when you remove one. */
const UPWARD = 28;

/** The top-level modules, lowest layer first. One may use its own layer and those below. */
const LAYERS = [
  ["disk_space", "emit", "external_path", "home", "regex_cache", "sha256", "text"],
  ["cancellation", "device_key", "env", "http_client", "model_calls", "process", "process_tree", "run_scope", "safety", "single_instance", "stata", "storage", "usage_allowance"],
  ["settings"],
  ["engines", "local_models", "public_web", "scholarly"],
  ["connections"],
  ["agent_runtime"],
  ["model_catalog"],
  [
    "auto_review", "commands", "dashboard", "deps", "document_bundle", "file_stream", "file_viewer", "findings", "latex_text",
    "models", "orientation_contract", "output", "pangram", "pipeline", "pipeline_config", "projects", "prompts", "replication",
    "researcher", "review_run", "runs", "workbench",
  ],
  ["orchestration"],
  ["app_close", "app_menu", "cli", "cli_tools", "main_window", "updates"],
];
/** Upward imports that are meant, by file and the module each may use. */
const ALLOWED_UPWARD = {
  // The saved default follows the ChatGPT sign-in.
  "settings/persistence.rs": "agent_runtime::codex::chatgpt",
  // Workspace carries out the steps that Automations defines.
  "workbench/tasks.rs": "orchestration",
  "workbench/missions.rs": "orchestration",
  "workbench/discovery.rs": "orchestration",
  "workbench/commands/tasks.rs": "orchestration",
  // Work that goes on after the window closes brings it back when chosen.
  "orchestration/background.rs": "app_close",
  // Dictation belongs to the main window.
  "workbench/voice.rs": "main_window",
};

const LAYERED = ["workbench", "pipeline", "orchestration"];
const area = (names) =>
  names.slice(0, LAYERED.includes(names[0]) ? 2 : 1).join("::");

/** Every use of one module by another: the file, its module, and the one it names. */
function* links() {
  const files = sourceFiles();
  const paths = modules(files);
  const known = new Set([...paths.values()].map((names) => names.join("::")));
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
      if (full.length) yield { file, own, full };
    }
  }
}

function pairs(all) {
  const uses = new Map();
  for (const { own, full } of all) {
    const [from, to] = [area(own), area(full)];
    if (from === to) continue;
    if (!uses.has(from)) uses.set(from, new Set());
    uses.get(from).add(to);
  }
  return [...uses]
    .flatMap(([from, targets]) =>
      [...targets]
        .filter((to) => from < to && uses.get(to)?.has(from))
        .map((to) => `${from} and ${to}`),
    )
    .sort();
}

const layer = (names) => LAYERS.findIndex((modules) => modules.includes(names[0]));

function upward(all) {
  const found = all
    .filter(({ own, full }) => layer(own) < layer(full))
    .map(({ file, full }) => [file, full.join("::")])
    .filter(([file, to]) => !`${to}::`.startsWith(`${ALLOWED_UPWARD[file]}::`))
    .map(([file, to]) => `${file} uses ${to}`);
  return [...new Set(found)].sort();
}

const all = [...links()];

test("every top-level module has a layer", () => {
  const names = new Set(all.flatMap(({ own, full }) => [own[0], full[0]]));
  names.delete("test_home");
  assert.deepEqual([...names].filter((name) => layer([name]) < 0), []);
});

test("no more imports point from a lower layer into a higher one", () => {
  const found = upward(all);
  if (process.env.LIST_AREA_LINKS) console.log(found.join("\n"));
  assert.equal(
    found.length,
    UPWARD,
    `${found.length} imports point upward, not ${UPWARD}. Move what the lower module needs down, or lower the number. LIST_AREA_LINKS=1 lists them.`,
  );
});

test("no more areas of the Rust code use each other", () => {
  const found = pairs(all);
  if (process.env.LIST_AREA_LINKS) console.log(found.join("\n"));
  assert.equal(
    found.length,
    PAIRS,
    `${found.length} pairs of areas use each other, not ${PAIRS}. Move what both need to one of them, or lower the number. LIST_AREA_LINKS=1 lists them.`,
  );
});
