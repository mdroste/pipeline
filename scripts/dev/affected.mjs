#!/usr/bin/env node
// Prints the checks that a change needs, and no more.
//
//   node scripts/dev/affected.mjs             everything uncommitted
//   node scripts/dev/affected.mjs <file...>   these files, from the repository's root
//
// Rust filters are module paths. A module's path often differs from its file's.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { modules, sourceFiles } from "../rust-modules.mjs";
import { inventory } from "./test-inventory.mjs";

const REPOSITORY = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const RUST = "gui/src-tauri/src/";
/** More tests than this take minutes, and belong at the end of a phase. */
const FEW = 300;

const RELEASE =
  /^(gui\/src-tauri\/(Cargo\.(toml|lock)|tauri[^/]*\.conf\.json|src\/(engines|updates\/github|engines\/paddle_install|cli\/launcher)\.rs)|\.github\/workflows\/|scripts\/release\/|gui\/package(-lock)?\.json)/;
const COMMAND_LINE = /^gui\/src-tauri\/src\/(cli|cli_io|bin\/cli)(\.rs|\/)/;

/** Filters that select a module's tests without selecting hundreds of others. */
export function filtersFor(module, names) {
  const under = (prefix) => names.filter((name) => name.startsWith(prefix)).length;
  const parts = module.split("::").filter(Boolean);
  while (parts.length && !under(`${parts.join("::")}::`)) parts.pop();
  if (parts.length && under(`${parts.join("::")}::`) <= FEW) return [`${parts.join("::")}::`];
  // Too many: only the test modules that carry the module's own name.
  const word = module.split("::").at(-1);
  const named = names
    .map((name) => name.split("::").slice(0, -1))
    .filter((at) => at.some((part) => part === word || part.startsWith(`${word}_`) || part.endsWith(`_${word}`)))
    .map((at) => `${at.join("::")}::`);
  const found = [...new Set(named)];
  return names.filter((name) => found.some((filter) => name.startsWith(filter))).length <= FEW ? found : [];
}

/** Drops a filter that another one covers. */
const shortest = (filters) =>
  [...new Set(filters)].filter((filter, _, all) => !all.some((other) => other !== filter && filter.startsWith(other))).sort();

/** The Rust and interface files that name a data file they read. */
function readers(file, sources, frontend) {
  const name = path.posix.basename(file);
  const folder = `${path.posix.basename(path.posix.dirname(file))}/${name}`;
  const naming = (files) => {
    const exact = [...files].filter(([, text]) => text.includes(folder));
    return (exact.length ? exact : [...files].filter(([, text]) => text.includes(`"${name}`) || text.includes(`/${name}`))).map(([at]) => at);
  };
  return { rust: naming(sources), frontend: naming(frontend) };
}

function frontendFiles() {
  const root = path.join(REPOSITORY, "gui/src");
  return new Map(
    fs
      .readdirSync(root, { recursive: true })
      .map((file) => file.split(path.sep).join("/"))
      .filter((file) => /\.tsx?$/.test(file))
      .map((file) => [`src/${file}`, fs.readFileSync(path.join(root, file), "utf8")]),
  );
}

export function plan(files, { sources = sourceFiles(), frontend = frontendFiles() } = {}) {
  const paths = modules(sources);
  const names = inventory(sources);
  const rust = [];
  const related = [];
  const tests = [];
  const notes = [];
  const also = new Set();
  const addRust = (file) => {
    const at = paths.get(file);
    if (!at) return;
    const filters = filtersFor(at.join("::"), names);
    if (filters.length) rust.push(...filters);
    else notes.push(`${file}: no focused tests; type check now, full tests at the end of the phase`);
  };
  const addFrontend = (file) => (/\.test\.tsx?$/.test(file) ? tests : related).push(file);

  for (const file of files) {
    const text = fs.existsSync(path.join(REPOSITORY, file)) ? fs.readFileSync(path.join(REPOSITORY, file), "utf8") : "";
    if (RELEASE.test(file)) also.add("cd gui && npm run test:release");
    if (COMMAND_LINE.test(file)) also.add("scripts/dev/turn.py cargo test --locked --test cli_transcripts --test cli_exit_codes --test cli_stdout");
    if (file.startsWith(RUST) && file.endsWith(".rs")) {
      const own = file.slice(RUST.length);
      also.add("scripts/dev/turn.py cargo check --locked --lib --tests");
      if (paths.has(own)) addRust(own);
      else if (text) notes.push(`${file}: no \`mod\` line names this file, so it is not compiled`);
      if (/cfg\((?:[^)]*\b)?windows\b/.test(text)) notes.push(`${file}: has Windows code; lint for Windows at the end of the phase`);
      if (/target_os = "linux"/.test(text)) notes.push(`${file}: has Linux code; only CI compiles it`);
    } else if (/^gui\/src-tauri\/src\/workbench\/migrations\/.*\.sql$/.test(file)) rust.push("workbench::store::", "workbench::release::archive::");
    else if (/^gui\/src\/.*\.(tsx?|css)$/.test(file)) {
      also.add("cd gui && npm run typecheck");
      addFrontend(file.slice("gui/".length));
      for (const reader of readers(file, sources, new Map()).rust) addRust(reader);
    } else if (file.endsWith(".md") && !file.includes("/prompts/")) also.add("node scripts/check-doc-style.mjs && node scripts/check-markdown-links.mjs");
    else if (/^scripts\/[^/]+\.mjs$/.test(file)) {
      const test = file.replace(/(\.test)?\.mjs$/, ".test.mjs");
      also.add(fs.existsSync(path.join(REPOSITORY, test)) ? `node --test ${test}` : "cd gui && npm run check");
    } else if (file.startsWith("scripts/dev/")) also.add(file.endsWith(".py") ? "cd gui && npm run test:turn" : "cd gui && npm run check");
    else if (file.startsWith("gui/")) {
      const found = readers(file, sources, frontend);
      found.rust.forEach(addRust);
      found.frontend.forEach(addFrontend);
      if (!found.rust.length && !found.frontend.length && !RELEASE.test(file)) notes.push(`${file}: nothing names this file; look for code that reads its folder`);
    }
  }
  const commands = [...also].filter((command) => command.includes("cargo check") || command.includes("typecheck"));
  if (rust.length) commands.push(`scripts/dev/turn.py cargo test --locked --lib -- ${shortest(rust).join(" ")}`);
  const files_ = [...new Set(related)];
  if (files_.length) commands.push(`cd gui && ../scripts/dev/turn.py npx vitest related --run ${files_.join(" ")}`);
  if (tests.length) commands.push(`cd gui && ../scripts/dev/turn.py npx vitest run ${[...new Set(tests)].join(" ")}`);
  commands.push(...[...also].filter((command) => !commands.includes(command)));
  return { commands, notes: [...new Set(notes)] };
}

function changed() {
  const git = (...args) => execFileSync("git", args, { cwd: REPOSITORY, encoding: "utf8" }).split("\0").filter(Boolean);
  return [...new Set([...git("diff", "--name-only", "-z", "HEAD"), ...git("ls-files", "--others", "--exclude-standard", "-z")])];
}

if (import.meta.url === pathToFileURL(path.resolve(process.argv[1] ?? "")).href) {
  const chosen = process.argv.slice(2).map((file) => path.relative(REPOSITORY, path.resolve(file)).split(path.sep).join("/"));
  const { commands, notes } = plan(chosen.length ? chosen : changed());
  console.log(commands.join("\n") || "Nothing to check.");
  for (const note of notes) console.log(`# ${note}`);
}
