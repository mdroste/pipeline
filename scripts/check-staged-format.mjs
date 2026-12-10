#!/usr/bin/env node
// Pre-commit check: staged TypeScript, CSS and Rust files must already be
// formatted. It reads the staged text from the index, not the working tree, so
// unstaged edits elsewhere in a shared checkout don't affect it, and a commit
// built in a temporary index (GIT_INDEX_FILE) is checked as committed.
// Enable the hook once per checkout: git config core.hooksPath .githooks
import { execFileSync, spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repository = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const maxBuffer = 256 * 1024 * 1024;
const git = (...args) => execFileSync("git", args, { cwd: repository, encoding: "utf8", maxBuffer });

const staged = git("diff", "--cached", "--name-only", "--diff-filter=ACMR", "-z")
  .split("\0")
  .filter(Boolean);
// The same files `npm run format:check` and `cargo fmt --all -- --check` cover.
const frontend = staged.filter((file) => /^gui\/src\/.*\.(?:ts|tsx|css)$/.test(file));
const rust = staged.filter((file) =>
  /^gui\/src-tauri\/(?:(?:src|tests|examples)\/.*\.rs|build\.rs)$/.test(file),
);
const unformatted = [];

if (frontend.length) {
  const prettier = createRequire(resolve(repository, "gui/package.json"))("prettier");
  const ignorePath = resolve(repository, "gui/.prettierignore");
  for (const file of frontend) {
    const filepath = resolve(repository, file);
    if ((await prettier.getFileInfo(filepath, { ignorePath })).ignored) continue;
    const options = (await prettier.resolveConfig(filepath, { editorconfig: true })) ?? {};
    if (!(await prettier.check(git("show", `:${file}`), { ...options, filepath }))) {
      unformatted.push(file);
    }
  }
}

if (rust.length) {
  const manifest = readFileSync(resolve(repository, "gui/src-tauri/Cargo.toml"), "utf8");
  const edition = manifest.match(/^edition\s*=\s*"(\d+)"/m)?.[1] ?? "2021";
  for (const file of rust) {
    const source = git("show", `:${file}`);
    // `rustfmt --check` exits 0 on standard input, so compare the formatted text.
    const formatted = spawnSync("rustfmt", ["--edition", edition], {
      cwd: resolve(repository, "gui/src-tauri"),
      input: source,
      encoding: "utf8",
      maxBuffer,
    });
    if (formatted.error) throw formatted.error;
    if (formatted.status !== 0 || formatted.stdout !== source) unformatted.push(file);
  }
}

if (unformatted.length) {
  console.error("These staged files aren't formatted:");
  for (const file of unformatted) console.error(`  ${file}`);
  console.error(
    "Run `npm run format` in gui/ or `cargo fmt --all` in gui/src-tauri, then stage them again.",
  );
  process.exit(1);
}
