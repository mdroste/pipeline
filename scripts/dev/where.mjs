#!/usr/bin/env node
// Says what each Rust file owns, from the first line of its header.
//
//   node scripts/dev/where.mjs workbench/project    the files of a folder
//   node scripts/dev/where.mjs citation             files whose path or header has a word
//
// Prints the file, its lines, the tests inside it, and what it owns.
import { isTest, items, sourceFiles } from "../rust-modules.mjs";

const word = (process.argv[2] ?? "").replace(/^(gui\/src-tauri\/)?src\//, "").replace(/\/$/, "");
if (!word) {
  console.error("Usage: node scripts/dev/where.mjs <folder or word>");
  process.exit(2);
}

/** The first sentence of a file's `//!` header. */
const header = (text) => {
  const lines = (/^(?:\s*#!\[[^\n]*\n|\s*\n)*((?:\s*\/\/![^\n]*\n)+)/.exec(text)?.[1] ?? "").split("\n").map((line) => line.replace(/^\s*\/\/! ?/, ""));
  const end = lines.findIndex((line) => !line.trim());
  return lines.slice(0, end < 0 ? undefined : end).join(" ").replace(/([.!?]) .*$/, "$1").trim();
};

const files = [...sourceFiles()];
const inFolder = files.filter(([file]) => file === `${word}.rs` || file.startsWith(`${word}/`));
const found = inFolder.length ? inFolder : files.filter(([file, text]) => `${file} ${header(text)}`.toLowerCase().includes(word.toLowerCase()));
for (const [file, text] of found) {
  if (isTest(file)) continue;
  const tests = items(text).filter((item) => item.kind === "test").length;
  console.log(`${file}  ${text.trimEnd().split("\n").length} lines${tests ? `, ${tests} tests` : ""}  ${header(text) || "(no header)"}`);
}
