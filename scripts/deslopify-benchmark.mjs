// Scores a model as Deslopify's reader on paragraphs of known origin. Run it
// before changing the reading prompt, the line, or the test passages, and when
// a new kind of model appears. It reads the prompt and the line the app ships,
// so it can't drift from them.
//
//   node scripts/deslopify-benchmark.mjs --set <folder> [--with codex|claude]
//        [--model <name>] [--only <document,...>] [--answers <folder>] [--save <folder>]
//
// <folder>/documents.json is a list of {name, paragraphs: [{text, origin,
// source}]}, where origin is "human", "ai", or "copyedited" and source is the
// paper. Text that isn't yours to publish stays outside the repository. The
// passages of the reader test are always one more document. Each document is one
// call on your own account; --answers scores saved answers and makes none.
import { spawn } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const APP = fileURLToPath(new URL("../gui/src-tauri/", import.meta.url));
const read = (path) => readFileSync(join(APP, path), "utf8");
const PROMPT = read("prompts/declaude/read.md");
const LINE = Number(
  read("src/pipeline/editorial/v3/verdicts.rs").match(
    /const LINE: f64 = ([\d.]+);/,
  )[1],
);
/** What a reader has to manage before its verdicts are worth showing. */
const PASS = { human: 0.02, perPaper: 1, ai: 0.75 };
const AT_ONCE = 3;

const text = { type: "string" };
const SCHEMA = {
  type: "object",
  additionalProperties: false,
  required: ["paragraphs"],
  properties: {
    paragraphs: {
      type: "array",
      items: {
        type: "object",
        additionalProperties: false,
        required: ["paragraph", "score", "label", "evidence", "why"],
        properties: {
          paragraph: text,
          score: { type: "number" },
          label: { type: "string", enum: ["authors", "revised", "model"] },
          evidence: text,
          why: text,
        },
      },
    },
  },
};

export function promptFor(document) {
  const rows = document.paragraphs.map(
    (paragraph, index) => `[P${index + 1}] ${paragraph.text}`,
  );
  return PROMPT.replace("{item}", () => rows.join("\n\n"));
}

export function testPassages() {
  const { passages } = JSON.parse(read("prompts/declaude/test_passages.json"));
  return {
    name: "reader-test",
    paragraphs: passages.map((passage) => ({
      text: passage.text,
      origin: passage.ai ? "ai" : "human",
      source: passage.source,
    })),
  };
}

/** Scores by paragraph number. One answered twice has no answer, as in the app. */
function scores(answer) {
  const found = new Map();
  for (const row of answer.paragraphs) {
    const number = Number(row.paragraph.replace(/\D/g, ""));
    found.set(number, found.has(number) ? null : row.score);
  }
  return found;
}

/** What `answers`, by document name, say about the reader. */
export function score(documents, answers, line = LINE) {
  const seen = new Set();
  const rows = { human: [], ai: [], copyedited: [] };
  let unanswered = 0;
  for (const document of documents) {
    const given = scores(answers.get(document.name));
    document.paragraphs.forEach((paragraph, index) => {
      const value = given.get(index + 1);
      if (value === undefined || value === null) unanswered += 1;
      else if (!seen.has(paragraph.text))
        rows[paragraph.origin].push({ value, source: paragraph.source });
      // A paragraph in two documents counts once.
      seen.add(paragraph.text);
    });
  }
  const flagged = (list) => list.filter((row) => row.value >= line);
  const byPaper = new Map();
  for (const { source } of flagged(rows.human))
    byPaper.set(source, (byPaper.get(source) ?? 0) + 1);
  const share = (list) =>
    list.length ? flagged(list).length / list.length : 0;
  const mostInOnePaper = Math.max(0, ...byPaper.values());
  return {
    line,
    unanswered,
    mostInOnePaper,
    kinds: Object.fromEntries(
      Object.entries(rows).map(([origin, list]) => [
        origin,
        {
          total: list.length,
          flagged: flagged(list).length,
          lowest: Math.min(...list.map((row) => row.value)),
          highest: Math.max(...list.map((row) => row.value)),
        },
      ]),
    ),
    passed:
      unanswered === 0 &&
      share(rows.human) <= PASS.human &&
      mostInOnePaper <= PASS.perPaper &&
      share(rows.ai) >= PASS.ai,
  };
}

function run(command, args, input, env) {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, {
      env: { ...process.env, ...env },
      cwd: env.WORK,
      stdio: ["pipe", "pipe", "inherit"],
    });
    let output = "";
    child.stdout.on("data", (chunk) => (output += chunk));
    child.on("error", reject);
    child.on("close", (code) =>
      code === 0
        ? resolve(output)
        : reject(new Error(`${command} stopped with code ${code}`)),
    );
    child.stdin.end(input);
  });
}

/** One call with none of your own instructions or skills in view, which would
 *  tell the reader what to look for. The app's runtimes have none either. */
async function ask(service, model, prompt) {
  const work = mkdtempSync(join(tmpdir(), "deslopify-"));
  try {
    if (service === "claude") {
      const schema = JSON.stringify(SCHEMA);
      const output = await run(
        "claude",
        [
          "-p",
          "--output-format",
          "json",
          "--json-schema",
          schema,
          "--setting-sources",
          "",
          "--tools",
          "",
          ...(model ? ["--model", model] : []),
        ],
        prompt,
        { WORK: work },
      );
      const answer = JSON.parse(output);
      return answer.structured_output ?? JSON.parse(answer.result);
    }
    const home = join(work, "home");
    mkdirSync(home);
    // A link, so that a refreshed sign-in still lands in your own file.
    const signIn = join(home, "auth.json");
    symlinkSync(
      join(process.env.CODEX_HOME ?? join(homedir(), ".codex"), "auth.json"),
      signIn,
    );
    writeFileSync(join(work, "schema.json"), JSON.stringify(SCHEMA));
    const off = ["shell_tool", "apps", "plugins"].flatMap((name) => [
      "--disable",
      name,
    ]);
    try {
      await run(
        "codex",
        [
          "exec",
          "--ephemeral",
          "--ignore-user-config",
          "--skip-git-repo-check",
          "--sandbox",
          "read-only",
          ...off,
          "-c",
          'web_search="disabled"',
          "-c",
          "skills.include_instructions=false",
          "-c",
          "skills.bundled.enabled=false",
          "-c",
          "model_reasoning_effort=xhigh",
          ...(model ? ["-m", model] : []),
          "--output-schema",
          join(work, "schema.json"),
          "-o",
          join(work, "answer.json"),
          "-",
        ],
        prompt,
        { WORK: work, CODEX_HOME: home },
      );
    } finally {
      unlinkSync(signIn);
    }
    return JSON.parse(readFileSync(join(work, "answer.json"), "utf8"));
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

async function main() {
  const { values } = parseArgs({
    options: {
      set: { type: "string" },
      with: { type: "string", default: "codex" },
      model: { type: "string" },
      only: { type: "string" },
      answers: { type: "string" },
      save: { type: "string" },
    },
  });
  if (!["codex", "claude"].includes(values.with))
    throw new Error("--with is codex or claude");
  const documents = [testPassages()];
  if (values.set)
    documents.unshift(
      ...JSON.parse(readFileSync(join(values.set, "documents.json"), "utf8")),
    );
  const only = values.only?.split(",");
  const chosen = documents.filter(({ name }) => !only || only.includes(name));
  const answers = new Map();
  const waiting = [...chosen];
  if (values.save) mkdirSync(values.save, { recursive: true });
  if (!values.answers)
    console.log(`${chosen.length} calls with ${values.model ?? values.with}.`);
  await Promise.all(
    Array.from({ length: values.answers ? 1 : AT_ONCE }, async () => {
      for (let next = waiting.shift(); next; next = waiting.shift()) {
        const answer = values.answers
          ? JSON.parse(
              readFileSync(join(values.answers, `${next.name}.json`), "utf8"),
            )
          : await ask(values.with, values.model, promptFor(next));
        answers.set(next.name, answer);
        if (values.save)
          writeFileSync(
            join(values.save, `${next.name}.json`),
            JSON.stringify(answer),
          );
      }
    }),
  );
  const result = score(chosen, answers);
  console.log(`\nReads as AI at ${result.line} and above:`);
  for (const [origin, kind] of Object.entries(result.kinds))
    if (kind.total)
      console.log(
        `  ${origin.padEnd(11)} ${String(kind.flagged).padStart(4)} of ${String(kind.total).padEnd(5)} scores ${kind.lowest} to ${kind.highest}`,
      );
  console.log(`  no answer   ${String(result.unanswered).padStart(4)}`);
  if (result.mostInOnePaper > PASS.perPaper)
    console.log(`  ${result.mostInOnePaper} human paragraphs of one paper`);
  console.log(result.passed ? "\nPassed." : "\nFailed.");
  process.exitCode = result.passed ? 0 : 1;
}

if (process.argv[1] === fileURLToPath(import.meta.url))
  main().catch((error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
