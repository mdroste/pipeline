// Things that make the Rust code hard to work in, counted so they only become
// fewer. When a change removes one, lower the number or drop the name here.
import assert from "node:assert/strict";
import test from "node:test";
import { blank, isTest, sourceFiles } from "./rust-modules.mjs";

/** App files that open with `use super::*;`, which hides where names come from. */
const GLOBS = 179;
/** App files that don't start by saying, in a `//!` line, what they own. */
const NO_HEADER = 100;
/** Functions of 300 lines or more. */
const LONG_FUNCTIONS = [
  "commands/rerun.rs rerun_review",
  "commands/run.rs run_new_review",
  "deps/checks.rs check_all_for",
  "engines/paddle_install.rs install_paddle_full_parser",
  "lib.rs run",
  "orchestration/adapters/execute.rs execute_inner",
  "orchestration/coordinator/scheduler.rs tick_run",
  "orchestration/discovery/engine.rs consume",
  "pipeline/api_common/loops.rs openai_tool_loop",
  "pipeline/codex.rs call_codex_inner",
  "pipeline/codex_server/invocation.rs run_turn",
  "pipeline/executor/artifact_context.rs resolve_artifact_context",
  "pipeline/executor/parallel.rs run_parallel_wave",
  "pipeline/extract/paddle_full.rs parse",
  "pipeline/merge.rs merge_step_outputs",
  "pipeline/providers.rs call_llm",
  "pipeline_config/migrations/catalog.rs migrate_builtin_catalog",
  "workbench/codex/probe.rs run_qualification_probe",
  "workbench/project/map/checks.rs from_map",
  "workbench/release/archive/export.rs export_archive_without",
  "workbench/release/archive/restore.rs import_archive",
  "workbench/release/exchange/import_apply.rs apply",
  "workbench/research/tools.rs handle_dynamic_tool_call",
  "workbench/runtime/submission.rs submit_turn",
  "workbench/sync/engine.rs pass",
];
/** App files of more than 1,000 lines. */
const LONG_FILES = [
  "agent_runtime/api/wire.rs",
  "commands/rerun.rs",
  "commands/run_queue.rs",
  "engines/installer_io.rs",
  "pipeline/api_common/loops.rs",
  "pipeline/call.rs",
  "pipeline/extract/latex.rs",
  "pipeline/merge.rs",
  "pipeline/structured.rs",
  "projects/ledger.rs",
  "workbench/commands/project.rs",
  "workbench/project/conversation_copy.rs",
  "workbench/project/map/inspect.rs",
  "workbench/project/map/markdown.rs",
  "workbench/project/map/paper.rs",
  "workbench/project/map/word.rs",
  "workbench/project/version_control/actions.rs",
  "workbench/research/jobs.rs",
  "workbench/research/papers.rs",
  "workbench/runtime/admission.rs",
];

const app = [...sourceFiles()].filter(([file]) => !isTest(file));

/** The functions of a file and their lengths in lines, tests at its end left out. */
export function functions(text) {
  const tests = text.search(/^#\[cfg\(test\)\]\n(?:#\[[^\n]*\n|\/\/[^\n]*\n)*mod \w+ \{/m);
  const code = blank(tests < 0 ? text : text.slice(0, tests));
  return [...code.matchAll(/\bfn\s+(\w+)/g)].flatMap(({ 1: name, index }) => {
    let depth = 0;
    for (let at = index; at < code.length; at += 1) {
      const character = code[at];
      // A declaration without a body, as in a trait. `[u8; 4]` is not its end.
      if (character === ";" && depth === 0) return [];
      if ("([".includes(character)) depth += 1;
      if (")]".includes(character)) depth -= 1;
      if (character !== "{") continue;
      let open = 0;
      let end = at;
      do {
        if (code[end] === "{") open += 1;
        if (code[end] === "}") open -= 1;
        end += 1;
      } while (open > 0 && end < code.length);
      return [{ name, lines: code.slice(index, end).split("\n").length }];
    }
    return [];
  });
}

const count = (matches) => app.filter(([, text]) => matches(text)).length;

test("function lengths are read past strings, arrays and declarations", () => {
  const text = 'trait T { fn none(&self) -> [u8; 4]; }\nfn two(a: [u8; 4]) {\n  let b = "}"; }\nfn one() {}\n';
  assert.deepEqual(functions(text), [{ name: "two", lines: 2 }, { name: "one", lines: 1 }]);
});

test("no more files import everything from their parent", () => {
  assert.equal(count((text) => /^use super::\*;/m.test(text)), GLOBS);
});

test("no more files lack a line that says what they own", () => {
  assert.equal(count((text) => !/^(?:\s*#!\[[^\n]*\n|\s*\n)*\s*\/\/!/.test(text)), NO_HEADER);
});

test("no more functions reach 300 lines", () => {
  const long = app.flatMap(([file, text]) => functions(text).filter(({ lines }) => lines >= 300).map(({ name }) => `${file} ${name}`));
  assert.deepEqual(long.sort(), [...LONG_FUNCTIONS].sort());
});

test("no more files pass 1,000 lines", () => {
  const long = app.filter(([, text]) => text.trimEnd().split("\n").length > 1000).map(([file]) => file);
  assert.deepEqual(long.sort(), [...LONG_FILES].sort());
});
