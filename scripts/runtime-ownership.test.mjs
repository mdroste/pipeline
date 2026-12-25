import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const source = fileURLToPath(new URL("../gui/src-tauri/src/", import.meta.url));

test("migrated runtime owners name their production imports", () => {
  for (const file of [
    "admission",
    "contracts",
    "storage",
    "submission",
    "local_turns",
    "codex",
    "chat_approval",
    "session_state",
    "titles",
  ]) {
    const code = fs
      .readFileSync(
        path.join(source, "workbench/runtime", file + ".rs"),
        "utf8",
      )
      .split("#[cfg(test)]\nmod tests")[0];
    assert.ok(!/^use super::\*;/m.test(code), file);
  }
});
