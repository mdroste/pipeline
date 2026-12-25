// A migration that has run on a researcher's computer never runs again, so
// changing one would leave old and new databases different. Add the next number.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const FOLDER = path.join(HERE, "../gui/src-tauri/src/workbench/migrations");
const PINNED = path.join(HERE, "migrations.sha256");

const files = fs.readdirSync(FOLDER).filter((name) => name.endsWith(".sql")).sort();
const digest = (name) =>
  createHash("sha256").update(fs.readFileSync(path.join(FOLDER, name), "utf8").replaceAll("\r\n", "\n")).digest("hex");

test("applied migrations never change", () => {
  const now = files.map((name) => `${digest(name)}  ${name}`);
  const pinned = fs.readFileSync(PINNED, "utf8").trim().split(/\r?\n/);
  assert.deepEqual(now, pinned, "A new migration adds its line to scripts/migrations.sha256; an old one keeps its bytes.");
});

test("migration numbers follow each other", () => {
  const numbers = files.map((name) => Number.parseInt(name, 10));
  assert.deepEqual(numbers, numbers.map((_, index) => numbers[0] + index));
});
