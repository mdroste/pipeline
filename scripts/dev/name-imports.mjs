#!/usr/bin/env node
// Replaces `use super::*;` in Rust app files by the names each file uses.
//
//   node scripts/dev/name-imports.mjs <folder or file, under src/>...
//   ... --target x86_64-pc-windows-gnu     then look for what only Windows uses
//
// It guesses the names from the source, then lets the compiler correct the
// guess: what is unused goes, what is missing comes. Files that hold only tests
// keep the glob. It changes imports and nothing else.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { blank, expand, isTest, items, modules, sourceFiles, SOURCE } from "../rust-modules.mjs";

const CRATE = path.join(SOURCE, "..");
const QUEUE = path.join(CRATE, "../../scripts/dev/turn.py");
const ROUNDS = 12;
const GLOB = /^use super::\*;\n/m;

const args = process.argv.slice(2);
const at = args.indexOf("--target");
const target = at < 0 ? [] : args.splice(at, 2);
const chosen = args.map((name) => name.replace(/^(?:gui\/src-tauri\/)?src\//, "").replace(/\/$/, ""));

const before = sourceFiles();
const paths = modules(before);
const fileAt = new Map([...paths].map(([file, names]) => [names.join("::"), file]));
const read = (file) => fs.readFileSync(path.join(SOURCE, file), "utf8");
const write = (file, text) => fs.writeFileSync(path.join(SOURCE, file), text);

/** The names a module declares or imports at its top level, and where each is from. */
const scopes = new Map();
function scope(module) {
  if (scopes.has(module)) return scopes.get(module);
  const found = new Map();
  scopes.set(module, found);
  const file = fileAt.get(module);
  if (file === undefined) return found;
  const code = blank(before.get(file));
  let depth = 0;
  let top = "";
  for (const character of code) {
    if (character === "}") depth -= 1;
    if (depth === 0 || character === "\n") top += character;
    if (character === "{") depth += 1;
  }
  const own = module.split("::").filter(Boolean);
  for (const [, name] of top.matchAll(/\b(?:fn|struct|enum|union|trait|type|const|static(?: mut)?|mod)\s+(\w+)/g)) found.set(name, { item: true });
  for (const [, open, tree] of code.matchAll(/^(pub(?:\([^)]*\))? )?use ([^;]+);/gm)) {
    for (const names of leaves(tree)) {
      const [first] = names.path;
      const inside = ["crate", "self", "super"].includes(first) || paths.has(fileAt.get([...own, first].join("::")));
      if (names.name === "*") {
        const base = first === "crate" ? [] : [...own];
        const rest = names.path.slice(0, -1);
        while (["crate", "self", "super"].includes(rest[0])) if (rest.shift() === "super") base.pop();
        const from = [...base, ...rest].join("::");
        if (inside && from !== own.slice(0, -1).join("::") && fileAt.has(from))
          for (const name of scope(from).keys()) if (!found.has(name)) found.set(name, { item: true });
        continue;
      }
      found.set(names.name, inside || open ? { item: true } : { path: names.path, alias: names.alias });
    }
  }
  found.delete("_");
  // `use wire::Reply` after `use crate::api::wire` names something imported here.
  for (const [name, { path: at }] of found)
    if (at?.length > 1 && found.get(at[0]) && !found.get(at[0]).path) found.set(name, { item: true });
  return found;
}

/** The leaves of a `use` tree with the name each has in the file. */
function leaves(tree) {
  // `expand` drops aliases and treats `self` as a name, so mark both first.
  const marked = tree.replace(/\s+as\s+(\w+)/g, "\u0001$1").replace(/\s+/g, "");
  return expand(marked).map((parts) => {
    const [last, alias] = parts.at(-1).split("\u0001");
    const full = [...parts.slice(0, -1), last];
    if (last === "self" && full.length > 1) full.pop();
    return { path: full, alias, name: alias ?? full.at(-1) };
  });
}

/** Where a name in a module came from: the nearest module above that has it. */
function origin(module, name) {
  const names = module.split("::").filter(Boolean);
  for (let up = 1; up <= names.length; up += 1) {
    const found = scope(names.slice(0, names.length - up).join("::")).get(name);
    if (found?.path) return `${found.path.join("::")}${found.alias ? ` as ${found.alias}` : ""}`;
    if (found) return `${"super::".repeat(up)}${name}`;
  }
  return undefined;
}

/** `use` lines for whole paths, with those of one module in one group. */
function lines(uses) {
  const groups = new Map();
  for (const use of [...new Set(uses)].sort()) {
    const [, prefix, name] = /^(.*)::([^:]+)$/.exec(use) ?? [null, "", use];
    if (!groups.has(prefix)) groups.set(prefix, []);
    groups.get(prefix).push(name);
  }
  return [...groups].map(([prefix, names]) => `use ${prefix ? `${prefix}::` : ""}${names.length > 1 ? `{${names.join(", ")}}` : names[0]};\n`).join("");
}

const local = (use) => / as (\w+)$/.exec(use)?.[1] ?? use.split("::").at(-1);

/** What each rewritten file imports in place of its glob. */
const state = new Map();
const moduleNames = new Set([...paths.values()].map((names) => names.at(-1)));
const PRIMITIVES = /^(?:str|bool|char|[iu](?:8|16|32|64|128|size)|f32|f64)$/;
const words = (text) => new Set(blank(text).match(/\b[A-Za-z_]\w*\b/g));

if (!target.length)
  for (const [file, text] of before) {
    if (isTest(file) || !GLOB.test(text)) continue;
    if (!chosen.some((name) => file === name || file === `${name}.rs` || file.startsWith(`${name}/`))) continue;
    const module = paths.get(file).join("::");
    const own = scope(module);
    // A module's name is often a variable's too, and then nothing follows it.
    // `Result` comes with Rust unless the parent itself has another one.
    const parent = scope(module.split("::").slice(0, -1).join("::"));
    const wanted = (name) => !own.has(name) && !PRIMITIVES.test(name) && (name !== "Result" || parent.has(name)) && (!moduleNames.has(name) || new RegExp(`\\b${name}::`).test(text));
    const uses = [...words(text)].filter(wanted).map((name) => origin(module, name)).filter(Boolean);
    state.set(file, new Set(uses));
    write(file, text.replace(GLOB, () => lines(uses)));
    state.get(file).text = lines(uses);
  }

function rewrite(file) {
  const uses = state.get(file);
  const now = lines([...uses]);
  write(file, read(file).replace(uses.text || /^(?!\/\/!)/m, () => now));
  uses.text = now;
}

const added = new Set();
/** Adds one import to a file that keeps its glob, or to the test module in it. */
function addTo(file, line, use) {
  added.add(file);
  const text = read(file).split("\n");
  let start = -1;
  // The module that holds the line: the last `mod x {` above it that is still open.
  const code = blank(read(file)).split("\n");
  for (let index = line - 1, depth = 0; index >= 0; index -= 1) {
    depth += (code[index].match(/\}/g) ?? []).length - (code[index].match(/\{/g) ?? []).length;
    if (depth < 0 && /\bmod \w+ \{/.test(code[index])) {
      start = index;
      break;
    }
  }
  const glob = text.findIndex((row, index) => index > start && /^\s*use super::\*;/.test(row));
  const place = glob >= 0 ? glob + 1 : start >= 0 ? start + 1 : text.findIndex((row) => !/^\/\/!|^#!\[|^$/.test(row));
  if (!text.includes(`${start >= 0 ? "    " : ""}use ${use};`)) text.splice(place, 0, `${start >= 0 ? "    " : ""}use ${use};`);
  write(file, text.join("\n"));
}

function check() {
  const command = ["cargo", "check", "--locked", "--lib", "--tests", "--keep-going", "--message-format=json", ...target];
  const { stdout } = spawnSync(QUEUE, command, { cwd: CRATE, encoding: "utf8", maxBuffer: 1 << 30 });
  const found = stdout.split("\n").filter((line) => line.startsWith('{"reason":"compiler-message"')).map((line) => JSON.parse(line).message);
  return [...new Map(found.filter(({ level, spans }) => (level === "error" || level === "warning") && spans.length).map((message) => [message.rendered, message])).values()];
}

let left = [];
const rounds = new Set();
for (let round = 1; round <= ROUNDS; round += 1) {
  const found = check();
  // While something does not resolve, a used import can look unused.
  const broken = found.some(({ level }) => level === "error");
  left = [];
  const changed = new Set();
  const cuts = [];
  for (const message of found) {
    // A message can point into a library first; the file to change is ours.
    const ours = message.spans.filter((one) => one.file_name.startsWith("src/"));
    const span = ours.find((one) => one.is_primary) ?? ours[0];
    if (!span) {
      left.push(message.rendered);
      continue;
    }
    const file = span.file_name.replace(/^src\//, "");
    const line = span.line_start;
    const uses = state.get(file);
    const generated = uses?.text ? read(file).split(uses.text)[0].split("\n").length : 0;
    const inBlock = generated && line >= generated && line < generated + uses.text.split("\n").length - 1;
    // A name that only tests have goes to the test module that asks for it next.
    if (inBlock && message.code?.code === "E0432") {
      for (const [, name] of message.message.matchAll(/`([^`]+)`/g))
        for (const use of uses) if (local(use) === local(name)) uses.delete(use);
      changed.add(file);
      continue;
    }
    if (message.code?.code === "unused_imports") {
      if (inBlock) {
        for (const [, name] of message.message.matchAll(/`([^`]+)`/g))
          for (const use of uses) if (local(use) === local(name)) uses.delete(use);
        changed.add(file);
      } else if (!broken)
        for (const child of message.children)
          for (const part of child.spans) if (part.suggested_replacement === "") cuts.push({ file, from: part.byte_start, to: part.byte_end });
      continue;
    }
    // A name the guess missed, or a trait whose methods the file calls.
    const module = paths.get(file)?.join("::") ?? "";
    const missing = /^(?:cannot find|use of (?:undeclared|unresolved)|failed to resolve|unresolved import)/.test(message.message) ? [...message.message.matchAll(/`(\w+)!?`/g)].map(([, name]) => name)[0] : undefined;
    const offered = message.children.flatMap((child) => child.spans).map((part) => /^\s*use ([^;]+);/.exec(part.suggested_replacement ?? "")?.[1]).filter(Boolean);
    const inTests = /\bmod \w+ \{/.test(blank(read(file)).split("\n").slice(0, line).reverse().find((row) => /^\S/.test(row)) ?? "");
    let use = missing && (origin(inTests ? `${module}::tests` : module, missing) ?? undefined);
    if (use && inTests && use === `super::${missing}`) use = undefined;
    if (!use && offered.length) use = offered.map((one) => origin(module, local(one))).find(Boolean) ?? offered[0];
    if (!use || inBlock) {
      left.push(message.rendered);
      continue;
    }
    if (uses && !inTests) {
      uses.add(use);
      changed.add(file);
    } else {
      addTo(file, line, use);
      changed.add(file);
    }
  }
  for (const file of changed) if (state.has(file)) rewrite(file);
  // Bytes from this round's messages hold only in files nothing else changed.
  // The app and its tests report the same import, not always with the same bytes.
  const cutFrom = new Map();
  for (const { file, from, to } of cuts.sort((a, b) => b.from - a.from || b.to - a.to)) {
    if (changed.has(file) || to > (cutFrom.get(file) ?? Infinity)) continue;
    cutFrom.set(file, from);
    const bytes = fs.readFileSync(path.join(SOURCE, file));
    write(file, Buffer.concat([bytes.subarray(0, from), bytes.subarray(to)]).toString("utf8"));
  }
  const cut = cuts.filter(({ file }) => !changed.has(file)).length;
  console.log(`round ${round}: ${found.length} messages, ${changed.size} files corrected, ${cut} old imports removed`);
  // Two imports that undo each other would go on for ever.
  const seen = found.map(({ rendered }) => rendered).sort().join("\n");
  if ((!changed.size && !cut) || rounds.has(seen)) break;
  rounds.add(seen);
}
// Single imports added one by one become one line for each module.
for (const file of added) {
  const single = /^( *)use ([\w:]+)::(\w+);\n(?:\1use \2::\w+;\n)+/gm;
  write(file, read(file).replace(single, (text, space, prefix) => {
    const names = [...text.matchAll(/::(\w+);/g)].map(([, name]) => name);
    return `${space}use ${prefix}::{${names.sort().join(", ")}};\n`;
  }));
}
spawnSync("cargo", ["fmt"], { cwd: CRATE, stdio: "inherit" });
console.log(left.length ? `Left for you:\n${left.join("\n")}` : `${state.size} files name their imports now.`);
process.exitCode = left.length ? 1 : 0;
