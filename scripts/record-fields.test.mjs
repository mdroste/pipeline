// A record crosses from Rust to the interface as JSON, and nothing else checks
// that both sides name its fields alike. This compares each interface type with
// the Rust struct of the same name.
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

function files(directory, wanted) {
  return fs.readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const file = path.join(directory, entry.name);
    if (entry.isDirectory()) return files(file, wanted);
    return wanted(entry.name) ? [file] : [];
  });
}

const camel = (name) =>
  name.replace(/_+([a-z0-9])/g, (_, letter) => letter.toUpperCase());

/** Interface types the comparison can't settle, and why. */
const UNRELATED = {
  Application: "the project home adds who made the edit",
  ClaimRecord: "an automation's assessment, not a saved research claim",
  HistoryCommit: "the history page's commit, which Rust calls Commit",
  LineageStep: "made in the interface",
  OrientationMap: "written by a model; Rust reads part of it",
  Reference: "made in the interface",
  ReviewPlan: "written by a model; Rust reads part of it",
};

/** Splits on commas that aren't inside brackets. */
function parts(text) {
  const found = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < text.length; i += 1) {
    if ("<([{".includes(text[i])) depth += 1;
    else if (")]}".includes(text[i])) depth -= 1;
    else if (text[i] === ">" && text[i - 1] !== "-") depth -= 1;
    else if (text[i] === "," && depth === 0) {
      found.push(text.slice(start, i));
      start = i + 1;
    }
  }
  return [...found, text.slice(start)].map((part) => part.trim());
}

/** Every struct that crosses, with the JSON names of its fields. */
export function rustRecords(code) {
  const plain = code
    .replace(/\/\/[^\n]*/g, "")
    .replace(/\/\*[\s\S]*?\*\//g, "");
  const records = [];
  const struct =
    /((?:#\[(?:[^\[\]]|\[[^\]]*\])*\]\s*)*)(?:pub(?:\([^)]*\))?\s+)?struct\s+(\w+)(?:<[^>{]*>)?\s*\{([^{}]*)\}/g;
  for (const [, attributes, name, body] of plain.matchAll(struct)) {
    if (!/derive\([^)]*\b(?:Des|S)erialize\b/.test(attributes)) continue;
    const renameAll = attributes.match(/rename_all\s*=\s*"(\w+)"/)?.[1];
    const fields = new Set();
    const flattened = [];
    for (const part of parts(body)) {
      const field = part.match(
        /^((?:#\[(?:[^\[\]]|\[[^\]]*\])*\]\s*)*)(?:pub(?:\([^)]*\))?\s+)?(\w+)\s*:/,
      );
      if (!field) continue;
      const [, serde, rust] = field;
      if (/\bflatten\b/.test(serde)) {
        flattened.push(part.slice(field[0].length).match(/(\w+)\W*$/)[1]);
        continue;
      }
      if (/\bskip\b/.test(serde)) continue;
      const renamed =
        serde.match(/\brename\s*=\s*"([^"]+)"/)?.[1] ??
        serde.match(/rename\([^)]*\bserialize\s*=\s*"([^"]+)"/)?.[1];
      fields.add(renamed ?? (renameAll === "camelCase" ? camel(rust) : rust));
    }
    records.push({ name, fields, flattened });
  }
  return records;
}

/** Every exported object type of the interface, with its own fields. */
function interfaceRecords(file) {
  const { program } = parseSync(file, fs.readFileSync(file, "utf8"));
  const records = [];
  for (const node of program.body) {
    const type =
      node.type === "ExportNamedDeclaration" ? node.declaration : null;
    const members =
      type?.type === "TSInterfaceDeclaration"
        ? type.body.body
        : type?.type === "TSTypeAliasDeclaration" &&
            type.typeAnnotation.type === "TSTypeLiteral"
          ? type.typeAnnotation.members
          : null;
    if (members)
      records.push({
        name: type.id.name,
        fields: members
          .filter((member) => member.type === "TSPropertySignature")
          .map((member) => member.key.name ?? member.key.value),
      });
  }
  return records;
}

test("struct fields are read as serde writes them", () => {
  const [record] = rustRecords(`
    #[derive(Debug, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Sample {
        /// A comment, with a comma.
        pub first_name: String,
        #[serde(rename = "kind", skip_serializing_if = "Option::is_none")]
        pub sort: Option<HashMap<String, u8>>,
        #[serde(skip)]
        hidden: u8,
    }`);
  assert.deepEqual([...record.fields], ["firstName", "kind"]);
});

test("the interface names record fields as Rust sends them", () => {
  const records = files(
    path.join(ROOT, "gui/src-tauri/src"),
    (name) => name.endsWith(".rs") && !/tests?\.rs$/.test(name),
  ).flatMap((file) => rustRecords(fs.readFileSync(file, "utf8")));
  const named = Map.groupBy(records, (record) => record.name);
  const whole = (record) =>
    new Set([
      ...record.fields,
      ...record.flattened.flatMap((name) =>
        (named.get(name) ?? []).flatMap((inner) => [...whole(inner)]),
      ),
    ]);
  // `ScheduleView` flattens a `Schedule` and adds to it. The interface calls
  // the result `Schedule`, so a record also answers for what it flattens.
  const sent = new Map();
  for (const record of records)
    for (const name of [record.name, ...record.flattened])
      sent.set(name, [...(sent.get(name) ?? []), whole(record)]);
  let compared = 0;
  const wrong = [];
  for (const file of files(
    path.join(ROOT, "gui/src/lib"),
    (name) => /\.ts$/.test(name) && !/\.test\./.test(name),
  ))
    for (const { name, fields } of interfaceRecords(file)) {
      const candidates = sent.get(name);
      if (!candidates || name in UNRELATED) continue;
      compared += 1;
      const missing = candidates
        .map((record) => fields.filter((field) => !record.has(field)))
        .sort((a, b) => a.length - b.length)[0];
      if (missing.length)
        wrong.push(
          `${path.relative(ROOT, file)} ${name}: ${missing.join(", ")}`,
        );
    }
  assert.ok(
    compared > 150,
    `only ${compared} types share a name with a struct`,
  );
  assert.deepEqual(wrong, [], "fields that Rust never sends");
});
