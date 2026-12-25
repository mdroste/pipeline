#!/usr/bin/env node
// Runs every Rust test, like `cargo test --locked --all-targets`, but spreads
// the library's tests over several processes. Inside one process they share the
// app's global locks, such as the one on the conversation database, so a slow
// test holds up unrelated ones.
//
//   node scripts/run-rust-tests.mjs             compile, then run everything
//   node scripts/run-rust-tests.mjs --no-run    only compile
//   node scripts/run-rust-tests.mjs workbench::project:: pipeline::executor::
//                                               only the library's tests under these paths
//
// It ends with the failed names and a command that reruns them. Everything the
// tests printed is in target/rust-tests.log.
// RUST_TEST_THREADS says how many tests run at once; the default is one per core.
import { spawn } from "node:child_process";
import { createWriteStream } from "node:fs";
import { availableParallelism } from "node:os";
import { delimiter, dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath, pathToFileURL } from "node:url";

const CRATE = resolve(dirname(fileURLToPath(import.meta.url)), "../gui/src-tauri");
// Windows limits a command line to 32,767 characters, program path included.
const COMMAND_CHARACTERS = 24_000;
// Small enough that the last batches end together, large enough that starting
// the test program, which is hundreds of megabytes, stays a small part.
const BATCH_TESTS = 60;

/** Runs a program and returns its exit code and output lines. */
function run(program, args, { onLine = () => {}, env = process.env } = {}) {
  return new Promise((done, fail) => {
    const child = spawn(program, args, { cwd: CRATE, env, stdio: ["ignore", "pipe", "pipe"] });
    const lines = [];
    for (const stream of [child.stdout, child.stderr])
      createInterface({ input: stream }).on("line", (line) => {
        lines.push(line);
        onLine(line);
      });
    child.on("error", fail);
    child.on("close", (code, signal) => done({ code: code ?? signal, lines }));
  });
}

// src/test_home.rs moves each process to an empty home folder. Without it, tests
// in some processes would open the researcher's own projects and settings.
const GUARD = "test_home::tests_never_see_the_real_home_folder";

/** Throws unless the tests are kept away from the real home folder. */
export function requireGuard(names) {
  if (!names.includes(GUARD)) throw new Error(`Not running the tests: ${GUARD} is missing, so they could reach your real Pipeline data.`);
}

/** The program Cargo built for the library's own tests, from its JSON messages. */
export function libraryTestProgram(messages) {
  const programs = messages.filter((message) =>
    message.reason === "compiler-artifact" && message.profile?.test && message.executable
    && message.target.kind.some((kind) => kind === "lib" || kind === "rlib"));
  if (programs.length !== 1) throw new Error(`Expected one library test program, found ${programs.length}.`);
  return programs[0].executable;
}

/** Names from `--list`, which prints one `name: test` line for each. */
export function listedTests(lines) {
  return lines.filter((line) => line.endsWith(": test")).map((line) => line.slice(0, -": test".length));
}

/**
 * Deals the tests into batches. Neighbors often use the same lock, so each batch
 * takes tests from all over the list instead of a run of them.
 */
export function batches(names, size = BATCH_TESTS, characters = COMMAND_CHARACTERS) {
  const count = Math.max(1, Math.ceil(names.length / size));
  const dealt = Array.from({ length: count }, (_, batch) => names.filter((_name, index) => index % count === batch));
  return dealt.flatMap((batch) => {
    const parts = [[]];
    let used = 0;
    for (const name of batch) {
      if (used + name.length + 3 > characters && parts.at(-1).length) {
        parts.push([]);
        used = 0;
      }
      parts.at(-1).push(name);
      used += name.length + 3;
    }
    return parts;
  }).filter((batch) => batch.length);
}

/**
 * The counts and failed names a batch reports at its end, or null if it never got
 * there. The line for a single test isn't enough: what a test prints itself can
 * land between its name and its result.
 */
export function batchReport(lines) {
  const end = lines.findLastIndex((line) => line.startsWith("test result: "));
  if (end < 0) return null;
  const count = (word) => Number(new RegExp(`(\\d+) ${word}`).exec(lines[end])?.[1] ?? 0);
  const failures = lines.slice(lines.lastIndexOf("failures:") + 1, end).map((line) => line.trim()).filter(Boolean);
  const failed = count("failed");
  return { passed: count("passed"), failed, ignored: count("ignored"), failures: failed ? failures : [] };
}

/** What to do with the arguments, or null if they make no sense. */
export function request(args) {
  const prefixes = args.filter((argument) => argument !== "--no-run" && argument !== "--");
  if (prefixes.some((prefix) => prefix.startsWith("-"))) return null;
  return { compileOnly: args.includes("--no-run"), prefixes };
}

/** The tests under any of the module paths, or all of them without a path. */
export function chosen(names, prefixes) {
  return prefixes.length ? names.filter((name) => prefixes.some((prefix) => name.startsWith(prefix))) : names;
}

/** The last lines of a run: the failed names and how to run them again. */
export function summary(total, failures) {
  const lines = failures.map((name) => `FAILED  ${name}`);
  lines.push(`library tests: ${total.passed} passed, ${total.failed} failed, ${total.ignored} ignored`);
  if (failures.length) lines.push(`Rerun them: scripts/dev/turn.py cargo test --locked --lib -- --exact ${failures.join(" ")}`);
  return lines;
}

function cargo(args, options) {
  return run("cargo", args, options);
}

async function compile(targets) {
  const messages = [];
  const { code } = await cargo(["test", "--locked", targets, "--no-run", "--message-format=json-render-diagnostics"], {
    onLine(line) {
      if (!line.startsWith("{")) return console.error(line);
      messages.push(JSON.parse(line));
    },
  });
  if (code !== 0) process.exit(typeof code === "number" ? code : 1);
  return libraryTestProgram(messages);
}

async function runLibraryTests(program, atOnce, prefixes, log) {
  const folder = dirname(program);
  const env = {
    ...process.env,
    CARGO_MANIFEST_DIR: CRATE,
    // As Cargo does, so Windows finds libraries built beside the program.
    PATH: [folder, dirname(folder), process.env.PATH].join(delimiter),
    RUST_TEST_THREADS: "1",
  };
  const listing = await run(program, ["--list"], { env });
  const names = listedTests(listing.lines);
  if (listing.code !== 0 || !names.length) throw new Error(`Could not list the tests:\n${listing.lines.join("\n")}`);

  requireGuard(names);

  const selected = chosen(names, prefixes);
  if (!selected.length) throw new Error(`No test is under ${prefixes.join(" or ")}.`);
  const waiting = batches(selected);
  const total = { passed: 0, failed: 0, ignored: 0 };
  const failures = [];
  let unfinished = 0;
  let done = 0;
  const all = waiting.length;
  console.log(`${selected.length} library tests, ${atOnce} at a time in ${all} batches`);
  await Promise.all(Array.from({ length: atOnce }, async () => {
    for (let batch = waiting.shift(); batch; batch = waiting.shift()) {
      const { code, lines } = await run(program, ["--exact", ...batch], {
        env,
        // A test that hangs is named while it can still be seen in the log.
        onLine: (line) => line.includes("has been running for over") && console.log(line),
      });
      log.write(`${lines.join("\n")}\n`);
      const report = batchReport(lines);
      if (report) for (const key of Object.keys(total)) total[key] += report[key];
      if (report) failures.push(...report.failures);
      done += 1;
      if (done % 10 === 0 || done === all) console.log(`${done} of ${all} batches done`);
      if (code === 0) continue;
      if (!report) unfinished += 1;
      console.log(lines.filter((line) => !/^test .* \.\.\. (ok|ignored)/.test(line)).join("\n"));
      if (!report) console.log(`The test program stopped (${code}) before it finished these ${batch.length} tests.`);
    }
  }));

  for (const line of summary(total, failures)) console.log(line);
  const counted = total.passed + total.failed + total.ignored;
  if (counted !== selected.length) console.log(`${selected.length - counted} tests have no result.`);
  return !total.failed && !unfinished && counted === selected.length;
}

async function main(args) {
  const asked = request(args);
  if (!asked) {
    console.error("Usage: node scripts/run-rust-tests.mjs [--no-run] [module::path::...]");
    return 2;
  }
  const { compileOnly, prefixes } = asked;
  const program = await compile(prefixes.length ? "--lib" : "--all-targets");
  if (compileOnly) return 0;
  const started = Date.now();
  const atOnce = Math.max(1, Number.parseInt(process.env.RUST_TEST_THREADS ?? "", 10) || availableParallelism());
  const file = join(dirname(program), "../../rust-tests.log");
  const log = createWriteStream(file);
  const library = await runLibraryTests(program, atOnce, prefixes, log);
  let others = 0;
  if (!prefixes.length) {
    // The other targets are few and quick, and need what Cargo sets up for them.
    const run = await cargo(["test", "--locked", "--bins", "--examples", "--test", "*", "--no-fail-fast"], { onLine: (line) => console.log(line) });
    log.write(`${run.lines.join("\n")}\n`);
    others = run.code;
  }
  await new Promise((done) => log.end(done));
  const passed = library && others === 0;
  console.log(`${passed ? "All tests passed" : "Some tests failed"} in ${Math.round((Date.now() - started) / 1000)} s. Everything they printed: ${resolve(file)}`);
  return passed ? 0 : 1;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) process.exitCode = await main(process.argv.slice(2));
