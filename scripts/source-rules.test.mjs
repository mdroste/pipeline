// Rules about what the Rust source may contain, with the few places that are
// allowed to break one. A file that moves takes its line here with it.
import assert from "node:assert/strict";
import test from "node:test";
import { sourceFiles } from "./rust-modules.mjs";

/** Files that hold only tests: any `tests` folder, and names ending in `tests.rs`. */
const onlyTests = (file) => file.endsWith("tests.rs") || file.split("/").slice(0, -1).includes("tests");

/** Lines of app code with one of the texts, by file. Comments don't count. */
export function sites(files, texts, folders = [""]) {
  const found = {};
  for (const [file, text] of files) {
    if (onlyTests(file) || !folders.some((folder) => file.startsWith(folder))) continue;
    // Test modules sit at the end of each file.
    const app = text.replaceAll("\r\n", "\n").split(/#\[cfg\((?:test|all\(test, unix\))\)\]\nmod /)[0];
    const lines = app.split("\n").filter((line) => !line.trimStart().startsWith("//") && texts.some((part) => line.includes(part))).length;
    if (lines) found[file] = lines;
  }
  return found;
}

const files = sourceFiles();

/** Every way the app can hand something to the system's default opener. */
const OPENERS = [
  ".shell()",
  "::shell(",
  'Command::new("open")',
  'Command::new("/usr/bin/open")',
  'Command::new("xdg-open")',
  'Command::new("explorer")',
  'Command::new("explorer.exe")',
  "file_viewer::open_trusted_path(",
];

test("the scan finds app code and skips tests and comments", () => {
  const made = new Map([
    ["feature/new.rs", "fn a() {\n    app.shell()\n        .open(path, None);\n}\n"],
    ["feature/spawned.rs", 'fn b() { Command::new("xdg-open").spawn(); }\n'],
    ["feature/noted.rs", "// app.shell().open(path, None);\n"],
    ["feature/checked_tests.rs", "fn c() { app.shell(); }\n"],
    ["tests/helper.rs", "fn d() { app.shell(); }\n"],
    ["feature/tested.rs", "fn e() {}\n#[cfg(test)]\nmod tests {\n    fn f() { app.shell(); }\n}\n"],
  ]);
  assert.deepEqual(sites(made, OPENERS), { "feature/new.rs": 1, "feature/spawned.rs": 1 });
});

// A new way to reach the system's opener has to be listed here. A file passed
// to the default application has to pass `check_openable` first.
test("every route to the system opener is accounted for", () => {
  assert.deepEqual(sites(files, OPENERS), {
    // A sign-in address made here. It leads to a page that `is_safe_auth_url`
    // passed, which admits https addresses only.
    "agent_runtime/codex/chatgpt/commands.rs": 1,
    // `check_artifact`.
    "commands/artifacts.rs": 1,
    // Opens an HTML report this function just wrote. Package reveal delegates
    // to the shared `reveal` path below.
    "commands/export/desktop.rs": 1,
    // The data folder, resolved here and never passed in.
    "commands/maintenance.rs": 1,
    // `reveal` shows a file in its folder. `launch_with` passes a copy to the
    // application chosen in a native picker, never the default.
    "file_viewer.rs": 7,
    // Ollama in one of the two Applications folders, never passed in.
    "local_models/apps.rs": 1,
    // The About you folder, resolved here and never passed in.
    "researcher/commands.rs": 1,
    // `external_target`, `snapshot_conversation_file`, and
    // `editor_external_path`.
    "workbench/commands/conversation_files.rs": 1,
    "workbench/commands/project_files.rs": 1,
    "workbench/commands/studio.rs": 1,
  });
});

test("each file route to the opener still makes the check", () => {
  assert.deepEqual(sites(files, ["file_viewer::check_openable("]), {
    "commands/artifacts.rs": 1,
    "workbench/project/file_browser.rs": 1,
    "workbench/project/file_workspace.rs": 1,
    "workbench/project/studio/manuscript.rs": 1,
  });
});

// A task started without the run's scope reads another run's settings.
test("Review runtime spawns keep the run scope", () => {
  const spawns = [
    "tokio::spawn(",
    "tokio::task::spawn(",
    "tokio::task::spawn_blocking(",
    "tauri::async_runtime::spawn(",
    "tauri::async_runtime::spawn_blocking(",
    "tasks.spawn(",
    "tasks.spawn_blocking(",
    ".spawn(async",
  ];
  // Each entry is one Review-reachable site outside any single run.
  assert.deepEqual(sites(files, spawns, ["pipeline/", "commands/run/", "runs/", "document_bundle/"]), {
    // The launch preview runs before a run exists.
    "pipeline/executor/estimate.rs": 1,
    // The shared ChatGPT connection outlives every run that uses it: its
    // launch, its startup thread cleanup and that cleanup's journal write, the
    // watch that stops it when unused, the Settings status read, a recovery
    // action's journal write, and showing a saved receipt in its folder all run
    // outside any Review and read no run state.
    "pipeline/codex_server/connection.rs": 7,
    // Interrupting a dropped turn, or deleting the thread of a settled call
    // that was cut short or left open for a correction that never came,
    // outlives its run; none of them reads a scope.
    "pipeline/codex_server/attempt.rs": 3,
    // Shared History scans outlive callers and read no per-run state.
    "runs/history_reads.rs": 2,
  });
});

// `sync_all` is refused on shares where a plain flush works, so an export or a
// saved snapshot must not stop on it. `safety::sync_file` makes the plain flush.
test("files flush in a way any volume accepts", () => {
  assert.deepEqual(sites(files, ["sync_all()"]), {
    // The process record beside the engine, on the system drive.
    "local_models/engine/record.rs": 1,
    // `sync_file` itself, which falls back to the plain flush.
    "safety.rs": 1,
    // The shared Dropbox folder. A sync that can't be sure stops and says so.
    "workbench/sync/blobs.rs": 1,
    "workbench/sync/transport.rs": 2,
  });
});

// Internal content-addressed writes must work without exclusive renames, which
// some exFAT implementations don't have. A submission export that the
// researcher named must instead refuse an existing destination.
test("Workspace storage never needs an exclusive rename", () => {
  const found = [...files].filter(([file, text]) => file.startsWith("workbench/") && text.includes(".persist_noclobber(")).map(([file]) => file);
  assert.deepEqual(found, ["workbench/project/submissions.rs"]);
});

// A Claude conversation's commands can read the system temporary folder, so
// what the app stages for itself comes from `private_temp`. App code handles a
// folder that can't be made, so a line that unwraps one is a test's.
test("app code stages nothing in the system temporary folder", () => {
  const app = [...files].map(([file, text]) => [
    file,
    text.replaceAll(/^.*tempdir\(\)\.unwrap\(\).*$/gm, ""),
  ]);
  const bare = [".tempdir()", "tempfile::tempdir()", ".tempfile()", "NamedTempFile::new()"];
  assert.deepEqual(sites(app, bare), {
    // The probes, which developers run by hand with made-up content.
    "pipeline/codex_server/probe.rs": 1,
    "workbench/codex/probe.rs": 1,
    "workbench/codex/probe/discovery.rs": 1,
    // `scratch`.
    "private_temp.rs": 1,
    // The stand-in home folder of the tests.
    "test_home.rs": 1,
  });
});
