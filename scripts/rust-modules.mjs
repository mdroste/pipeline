// Reads the Rust module tree from the source files, without a compiler. A
// module's path often differs from its file's path, because of `#[path]`, so the
// checks and tools that need one ask here.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const SOURCE = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../gui/src-tauri/src",
);
/** The files the compiler starts from. A binary's modules start at `bin`. */
const ROOTS = { "lib.rs": [], "main.rs": ["main"], "bin/cli.rs": ["bin", "cli"] };

/** Every Rust file under `src/`, by its path there. */
export function sourceFiles() {
  return new Map(
    fs
      .readdirSync(SOURCE, { recursive: true })
      .map((file) => file.split(path.sep).join("/"))
      .filter((file) => file.endsWith(".rs"))
      .sort()
      .map((file) => [file, fs.readFileSync(path.join(SOURCE, file), "utf8")]),
  );
}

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

export const isTest = (file) =>
  /(^|[/_])tests?([/_.]|$)/.test(file) || /_tests?\.rs$/.test(file);

/** The code of a file the app runs: no comments and no tests at its end. */
export function appCode(text) {
  const code = text.replace(/\/\/[^\n]*/g, "");
  const tests = code.search(/#\[cfg\(test\)\]\s*(?:#\[[^\]]*\]\s*)*mod \w+ \{/);
  return tests < 0 ? code : code.slice(0, tests);
}

/**
 * The text with comments, strings and characters blanked out, so that braces and
 * words in it are code. Every position and line stays where it was.
 */
export function blank(text) {
  const token =
    /\/\/[^\n]*|\/\*|\b(?:b|c)?r(#*)"|(?:\bb|\bc)?"(?:\\[^]|[^"\\])*"|\bb?'(?:\\(?:x..|u\{[^}]*\}|.)|[^\\'\n])'|'(?:\\(?:x..|u\{[^}]*\}|.)|[^\\'\n])'/g;
  let out = "";
  let from = 0;
  const hide = (end) => {
    out += text.slice(from, end).replace(/[^\n]/g, " ");
    from = end;
  };
  for (let match; (match = token.exec(text)); ) {
    out += text.slice(from, match.index);
    from = match.index;
    let end = token.lastIndex;
    if (match[0] === "/*") {
      const edge = /\/\*|\*\//g;
      edge.lastIndex = end;
      for (let depth = 1; depth > 0; ) {
        const next = edge.exec(text);
        if (!next) {
          end = text.length;
          break;
        }
        depth += next[0] === "/*" ? 1 : -1;
        end = edge.lastIndex;
      }
    } else if (match[1] !== undefined) {
      const close = text.indexOf(`"${match[1]}`, end);
      end = close < 0 ? text.length : close + 1 + match[1].length;
    }
    hide(end);
    token.lastIndex = end;
  }
  return out + text.slice(from);
}

/**
 * The items of a file that the tools need, in order, each with the inline
 * modules around it: `mod` lines, `#[path]` included, and test functions.
 */
export function items(text) {
  const code = blank(text);
  const token =
    /#!?\[|\bmod\s+(\w+)\s*([;{])|\bfn\s+(\w+)|[{}]|;/g;
  const found = [];
  const inside = [];
  let depth = 0;
  let attributes = [];
  for (let match; (match = token.exec(code)); ) {
    const [all, module, opens, name] = match;
    if (all === "#[" || all === "#![") {
      let open = 1;
      let end = token.lastIndex;
      for (; open > 0 && end < code.length; end += 1) {
        if (code[end] === "[") open += 1;
        if (code[end] === "]") open -= 1;
      }
      if (all === "#[") attributes.push(text.slice(match.index + 2, end - 1).trim());
      token.lastIndex = end;
      continue;
    }
    const around = inside.map((entry) => entry.name);
    if (module) {
      const target = attributes
        .map((text) => /^path\s*=\s*"([^"]+)"/.exec(text)?.[1])
        .find(Boolean);
      if (opens === ";") found.push({ kind: "mod", name: module, inside: around, target, attributes });
      else {
        found.push({ kind: "block", name: module, inside: around, attributes });
        depth += 1;
        inside.push({ name: module, depth });
      }
    } else if (name) {
      if (attributes.some((text) => /^(?:tokio::)?test\b/.test(text)))
        found.push({ kind: "test", name, inside: around, attributes });
    } else if (all === "{") depth += 1;
    else if (all === "}") {
      if (inside.at(-1)?.depth === depth) inside.pop();
      depth -= 1;
    }
    attributes = [];
  }
  return found;
}

/**
 * Every module by its path in the crate, following `mod` lines from the roots.
 * A file that no `mod` line names is missing from the answer.
 */
export function modules(files) {
  const paths = new Map();
  const visit = (file, names, ownsFolder) => {
    if (paths.has(file)) return;
    paths.set(file, names);
    const folder = path.posix.dirname(file);
    const stem = path.posix.basename(file, ".rs");
    for (const item of items(files.get(file))) {
      if (item.kind !== "mod") continue;
      const beside = ownsFolder || item.target ? folder : path.posix.join(folder, stem);
      const start =
        item.target && item.inside.length && !ownsFolder
          ? path.posix.join(folder, stem)
          : beside;
      const at = path.posix.join(start, ...item.inside);
      const children = item.target
        ? [[path.posix.join(at, item.target), true]]
        : [
            [path.posix.join(at, `${item.name}.rs`), false],
            [path.posix.join(at, item.name, "mod.rs"), true],
          ];
      for (const [child, owns] of children)
        if (files.has(child)) visit(child, [...names, ...item.inside, item.name], owns);
    }
  };
  for (const [root, names] of Object.entries(ROOTS))
    if (files.has(root)) visit(root, names, true);
  return paths;
}

let read;
const all = () => (read ??= modules(sourceFiles()));

/** The module a file holds, such as `orchestration::scheduler`. */
export function moduleOf(file) {
  return all().get(file)?.join("::");
}

/** The file that holds a module, or the nearest module around it. */
export function fileOf(module) {
  const names = module.split("::");
  const files = new Map([...all()].map(([file, at]) => [at.join("::"), file]));
  while (names.length && !files.has(names.join("::"))) names.pop();
  return files.get(names.join("::"));
}

/**
 * Every path app code names: the file, its module, the whole path as `names`, and
 * the module of the app that path is in as `full`.
 */
export function* uses() {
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
      const named = [...base, ...rest];
      const full = [...named];
      while (full.length && !known.has(full.join("::"))) full.pop();
      yield { file, own, names: named, full };
    }
  }
}
