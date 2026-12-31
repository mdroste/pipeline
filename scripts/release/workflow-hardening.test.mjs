import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { runInNewContext } from "node:vm";
import yaml from "../../gui/node_modules/js-yaml/index.js";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const readText = (...segments) =>
  fs.readFileSync(path.join(ROOT, ...segments), "utf8").replaceAll("\r\n", "\n");

test("every GitHub Actions workflow parses as YAML", () => {
  for (const workflow of fs.readdirSync(path.join(ROOT, ".github", "workflows"))) {
    if (!/\.ya?ml$/.test(workflow)) continue;
    const parsed = yaml.load(readText(".github", "workflows", workflow));
    assert.ok(parsed?.jobs, `${workflow} must define jobs`);
    for (const job of Object.values(parsed.jobs)) {
      for (const step of job.steps ?? []) {
        if ("run" in step) assert.equal(typeof step.run, "string", `${workflow}: run must be a string`);
      }
    }
  }
});

test("all third-party GitHub Actions are pinned to immutable commit SHAs", () => {
  for (const workflow of fs.readdirSync(path.join(ROOT, ".github", "workflows"))) {
    const contents = readText(".github", "workflows", workflow);
    const actions = [...contents.matchAll(/\buses:\s+([^@\s]+)@([^\s#]+)/g)];
    assert.ok(actions.length > 0, `${workflow} must use at least one Action`);
    for (const [, action, reference] of actions) {
      assert.match(
        reference,
        /^[0-9a-f]{40}$/,
        `${workflow}: ${action}@${reference} is not an immutable commit SHA`,
      );
    }
  }
});

test("each Mac's Poppler comes from a published release pinned by checksum", () => {
  const { archives } = JSON.parse(readText("scripts", "release", "poppler-lock.json")).macos;
  const builds = { "macos-arm64": "AppleSilicon", "macos-x64": "Intel" };
  assert.ok(Object.keys(archives).every((platform) => platform in builds));
  for (const [platform, { version, url, sha256, source }] of Object.entries(archives)) {
    const release = /^https:\/\/github\.com\/mdroste\/pipeline\/releases\/download\/v([\d.]+)\/Pipeline-([\d.]+)-macOS-(\w+)\.app\.tar\.gz$/.exec(url);
    assert.ok(release, url);
    assert.equal(release[1], release[2]);
    assert.equal(release[3], builds[platform]);
    assert.equal(source.url, `https://poppler.freedesktop.org/poppler-${version}.tar.xz`);
    for (const checksum of [sha256, source.sha256]) assert.match(checksum, /^[0-9a-f]{64}$/);
  }
  // A cached copy would hide a change to the lock, the script, or apt.
  assert.doesNotMatch(readText(".github", "workflows", "release.yml"), /actions\/cache/);
});

test("CI and release use the repository's exact toolchains", () => {
  const nodeVersion = readText("gui", ".nvmrc").trim();
  const rustVersion = readText("rust-toolchain.toml")
    .match(/^channel\s*=\s*"([^"]+)"$/m)?.[1];
  // Tests reads both versions from those files rather than repeating them.
  const tests = readText(".github", "workflows", "build.yml");
  assert.ok(tests.includes("node-version-file: gui/.nvmrc"));
  assert.ok(tests.includes("rustup toolchain install --no-self-update"));
  assert.doesNotMatch(tests, /node-version:|toolchain:|NODE_VERSION|RUST_VERSION/);
  for (const workflow of ["release.yml", "release-cache.yml", "advisories.yml"]) {
    const contents = readText(".github", "workflows", workflow);
    assert.ok(contents.includes(`NODE_VERSION: ${nodeVersion}`));
    assert.ok(contents.includes(`RUST_VERSION: ${rustVersion}`));
    assert.ok(!contents.includes("toolchain: stable"));
  }
});

test("package.json admits only the pinned Node major, where the frontend tests pass", () => {
  const pinned = readText("gui", ".nvmrc").trim();
  const { engines } = JSON.parse(readText("gui", "package.json"));
  const major = pinned.split(".")[0];
  assert.equal(engines.node, `>=${pinned} <${Number(major) + 1}`);
  const lock = JSON.parse(readText("gui", "package-lock.json"));
  assert.equal(lock.packages[""].engines.node, engines.node);
});

test("release checkouts leave no token in .git/config for install scripts to read", () => {
  const release = readText(".github", "workflows", "release.yml");
  const checkouts = release.split(/\n(?=\s*- (?:uses|name): )/).filter((step) => step.includes("uses: actions/checkout@"));
  assert.ok(checkouts.length >= 3);
  for (const step of checkouts) assert.match(step, /^\s+persist-credentials: false$/m);
});

test("automatic CI gates production builds and all native targets", () => {
  const contents = readText(".github", "workflows", "build.yml");
  for (const required of ["push:", "pull_request:", "workflow_call:", "npm run build", "npm run test:release",
    "cargo clippy --locked --all-targets --all-features -- -D warnings", "cargo test --locked --all-targets --no-run",
    "node ../../scripts/run-rust-tests.mjs", "cargo test --locked --lib engines::download -- --ignored", "macos-15", "windows-2022"])
    assert.ok(contents.includes(required), required);
});

test("every push, pull request, and release tests all systems", () => {
  const { on, concurrency, jobs } = yaml.load(readText(".github", "workflows", "build.yml"));
  assert.deepEqual(on.push, { branches: ["main", "development"] });
  assert.equal(on.pull_request, null);
  // Release's own `platform` choice must never reach these checks.
  assert.equal(on.workflow_call, null);
  assert.deepEqual(Object.keys(on.workflow_dispatch.inputs), ["system"]);
  assert.ok(!("system" in yaml.load(readText(".github", "workflows", "release.yml")).on.workflow_dispatch.inputs));
  const { system } = on.workflow_dispatch.inputs;
  assert.equal(system.default, "all");

  const evaluate = (expression, scope) =>
    runInNewContext(expression.trim().slice(3, -2), { fromJSON: JSON.parse, ...scope });
  const everything = ["ubuntu-22.04", "macos-15", "windows-2022"];
  const expected = { all: everything, macos: ["macos-15"], windows: ["windows-2022"], linux: ["ubuntu-22.04"] };
  assert.deepEqual(system.options, Object.keys(expected));
  for (const [choice, systems] of [[undefined, everything], ...Object.entries(expected)]) {
    const scope = { inputs: { system: choice } };
    assert.deepEqual([...evaluate(jobs.rust.strategy.matrix.os, scope)], systems, choice);
    assert.equal(evaluate(jobs.checks.if, scope), systems.includes("ubuntu-22.04"), choice);
  }
  assert.ok(!("if" in jobs.rust));

  // A newer run replaces an older one of the same branch, but not a release's.
  assert.match(concurrency.group, /github\.workflow.*github\.ref.*inputs\.system \|\| 'all'/);
  assert.equal(evaluate(concurrency["cancel-in-progress"], { github: { ref_type: "branch" } }), true);
  assert.equal(evaluate(concurrency["cancel-in-progress"], { github: { ref_type: "tag" } }), false);
});

test("weekly tests are opt-in tests that need no secret, account, or model", () => {
  const contents = readText(".github", "workflows", "weekly-tests.yml");
  const { on, permissions, jobs } = yaml.load(contents);
  assert.deepEqual(Object.keys(on), ["schedule", "workflow_dispatch"]);
  assert.deepEqual(permissions, { contents: "read" });
  assert.doesNotMatch(contents, /secrets\.|github\.token|save-if: true/);

  const crate = path.join(ROOT, "gui", "src-tauri", "src");
  const reasons = new Map();
  for (const file of fs.readdirSync(crate, { recursive: true }).filter((name) => name.endsWith(".rs"))) {
    const source = fs.readFileSync(path.join(crate, file), "utf8");
    for (const [, reason, name] of source.matchAll(/#\[ignore(?: = "([^"]*)")?\](?:\s*#\[[^\n]*\])*\s*(?:async )?fn (\w+)/g)) {
      assert.ok(!reasons.has(name), `two opt-in tests are named ${name}`);
      reasons.set(name, reason ?? "");
    }
  }
  const commands = Object.values(jobs).flatMap((job) => job.steps)
    .map((step) => step.run ?? "").filter((run) => run.includes("-- --ignored"));
  const names = commands.flatMap((run) => run.split("-- --ignored")[1].trim().split(/\s+/));
  assert.ok(names.length > 10);
  for (const name of names) {
    assert.ok(reasons.has(name), `${name} is not an opt-in test`);
    // A test without a reason, such as one that loads a model, does not say what it needs.
    assert.match(reasons.get(name), /\w/, `${name} gives no reason`);
    assert.doesNotMatch(reasons.get(name), /quota|subscription|API_KEY|sign-in|signed|stata|claude|codex|model server/i, name);
  }
});

test("native tests start the app compiled with them", () => {
  const { steps } = yaml.load(readText(".github", "workflows", "build.yml")).jobs.rust;
  const at = (name) => {
    const index = steps.findIndex((step) => step.name === name);
    assert.ok(index >= 0, name);
    return index;
  };
  const compiled = at("Compile the tests and the app");
  const helper = at("Set the Linux native test helper");
  assert.equal(steps[compiled].id, "compiled");
  assert.ok(steps[helper].run.includes('echo "PIPELINE_NATIVE_TEST_HELPER=$PWD/target/debug/pipeline-gui" >> "$GITHUB_ENV"'));
  assert.ok(at("Compile the library tests on their own") < compiled);
  assert.ok(at("Lint the library on its own") < at("Strict Rust lint"));
  // Only a test target checks the library as the full lint does; see the workflow.
  assert.match(steps[at("Lint the library on its own")].run, /clippy --locked --test \w+ --all-features/);
  assert.ok(compiled < helper && helper < at("Rust all-target tests"));
  // Without the tests' features, building the app alone compiles it all again.
  for (const step of steps) assert.doesNotMatch(step.run ?? "", /cargo build/);
  // Cargo builds the app for the tests in tests/, so there has to be one.
  assert.ok(fs.readdirSync(path.join(ROOT, "gui", "src-tauri", "tests")).some((name) => name.endsWith(".rs")));
});

test("clean checkouts retain a Poppler resource for native test builds", () => {
  const directory = path.join(ROOT, "gui", "src-tauri", "resources", "poppler");
  assert.ok(
    [".gitkeep", "pdftotext", "pdftotext.exe", "Library/bin/pdftotext.exe"].some((name) =>
      fs.existsSync(path.join(directory, name))),
    "Tauri's Poppler resource glob must match a file before native tests can compile",
  );
});

test("a clean checkout prepares the bundled notices before Tauri compiles", () => {
  const { build, bundle } = JSON.parse(readText("gui", "src-tauri", "tauri.conf.json"));
  const prepare = /^npm run prepare:release-resources && /;
  assert.match(build.beforeDevCommand, prepare);
  assert.match(build.beforeBuildCommand, prepare);
  // Exact paths fail tauri-build when missing, so the prepare step writes each.
  const writers = readText("scripts", "release", "prepare-package-notices.mjs")
    + readText("scripts", "release", "library-licenses.mjs");
  for (const item of bundle.resources.filter((name) => name.startsWith("resources/notices/")))
    assert.ok(writers.includes(path.basename(item)), item);
});

test("Windows PDF tests use the pinned Poppler tools before system executables", () => {
  const contents = readText(".github", "workflows", "build.yml");
  const setup = contents.split("- name: Install pinned Poppler for Windows PDF tests")[1]?.split("- name:")[0];
  assert.ok(setup, "Windows CI must install Poppler instead of using the runner's Xpdf");
  assert.match(setup, /if: runner\.os == 'Windows'/);
  assert.match(setup, /bash scripts\/release\/bundle-poppler\.sh windows/);
  assert.match(setup, /cygpath -w "\$PWD\/gui\/src-tauri\/resources\/poppler\/Library\/bin" >> "\$GITHUB_PATH"/);
  const pdfTest = contents.split("- name: Native PDF export").at(-1);
  assert.match(pdfTest, /export PATH="\$PWD\/resources\/poppler\/Library\/bin:\$PATH"/);
});

test("release has one draft coordinator behind quality gates and no publication or overwrite", () => {
  const contents = readText(".github", "workflows", "release.yml");
  for (const required of ["workflow_dispatch:", "needs: prepare", "needs: [quality, package]", "fetch-depth: 0",
    "draft-release.mjs prepare", "draft-release.mjs upload", "draft-release.mjs verify", "bundle-poppler.sh",
    "Build unsigned package", "Import Apple signing certificate"])
    assert.ok(contents.includes(required), required);
  assert.doesNotMatch(contents, /--clobber|--draft=false|gh release edit/);
});

test("a release started on a branch fails instead of passing with every job skipped", () => {
  const { jobs } = yaml.load(readText(".github", "workflows", "release.yml"));
  const { "require-tag": guard, ...others } = jobs;
  assert.equal(guard.if, "github.ref_type != 'tag'");
  const [step] = guard.steps;
  assert.match(step.run, /::error::.*release tag/);
  assert.match(step.run, /^exit 1$/m);
  // A job runs only if the ones it needs did, so checking where each starts is enough.
  for (const [name, job] of Object.entries(others))
    assert.ok(job.if === "github.ref_type == 'tag'" || job.needs, name);
});

test("macOS release selections always build both architectures, including by default", () => {
  const workflow = yaml.load(readText(".github", "workflows", "release.yml"));
  const platform = workflow.on.workflow_dispatch.inputs.platform;
  assert.equal(platform.default, "macos");
  const expected = {
    macos: ["macos-arm64", "macos-x64"],
    windows: ["windows"],
    linux: ["linux"],
    all: ["macos-arm64", "macos-x64", "windows", "linux"],
  };
  assert.deepEqual(platform.options, Object.keys(expected));
  // This matrix uses the expression subset shared by GitHub Actions and JS.
  const expression = workflow.jobs.package.strategy.matrix.include.trim().slice(3, -2);
  for (const selection of platform.options) {
    const matrix = runInNewContext(expression, {
      inputs: { platform: selection }, fromJSON: JSON.parse,
    });
    assert.deepEqual(matrix.map(({ id }) => id), expected[selection], selection);
    for (const entry of matrix.filter(({ id }) => id.startsWith("macos-"))) {
      assert.equal(entry.rust_target, entry.id === "macos-arm64"
        ? "aarch64-apple-darwin" : "x86_64-apple-darwin");
      assert.equal(entry.bundle, "app,dmg");
    }
  }
});

test("new release tags reuse dependencies compiled on main under the same cache key", () => {
  const release = readText(".github", "workflows", "release.yml");
  const warm = readText(".github", "workflows", "release-cache.yml");
  const cacheStep = (contents) => contents.split("name: Restore Rust build cache")[1]?.split("- name:")[0] ?? "";

  // rust-cache puts RUSTFLAGS in the key.
  const [flags, warmFlags] = [release, warm].map((contents) =>
    Object.values(yaml.load(contents).jobs).map(({ env }) => env?.RUSTFLAGS).filter(Boolean));
  assert.equal(flags.length, 1);
  assert.deepEqual(warmFlags, flags);
  for (const id of ["macos-arm64", "macos-x64", "windows", "linux"])
    assert.equal(runInNewContext(flags[0].slice(3, -2), { matrix: { id } }),
      id === "macos-x64" ? "" : "-C llvm-args=-inline-threshold=20", id);
  assert.match(cacheStep(release), /save-if: false/);
  assert.doesNotMatch(cacheStep(warm), /save-if/);
  for (const contents of [release, warm]) {
    // Both keep only the pinned toolchain, so an image update can't change one key alone.
    for (const shared of ["rustup toolchain uninstall stable", "workspaces: gui/src-tauri -> target",
      "shared-key: release-${{ matrix.id }}"])
      assert.ok(contents.includes(shared), shared);
    assert.ok(!contents.includes("CARGO_INCREMENTAL"), "rust-cache sets CARGO_INCREMENTAL=0 itself");
    for (const runner of ["macos-15", "macos-15-intel", "windows-2022", "ubuntu-22.04"])
      assert.ok(contents.includes(runner), runner);
    for (const target of ["aarch64-apple-darwin", "x86_64-apple-darwin"])
      assert.ok(contents.includes(`--target ${target}`), target);
  }
  assert.ok(release.includes('MACOSX_DEPLOYMENT_TARGET: "15.0"'));
  assert.ok(warm.includes("&& '15.0' ||"), "dependencies must target the release's macOS version");
  assert.ok(warm.includes("npm run tauri -- build ${{ matrix.tauri_args }} --no-bundle -- --locked"));
  assert.ok(warm.includes("if: github.ref == 'refs/heads/main'"));
  assert.ok(warm.includes("contents: read"));
  assert.doesNotMatch(warm, /secrets\.|^\s*environment:|contents: write|id-token|actions\/cache@|bundle-poppler|pull_request/m);
});

test("only one job may delete caches, and never for a pull request", () => {
  for (const workflow of fs.readdirSync(path.join(ROOT, ".github", "workflows"))) {
    if (workflow === "cache-cleanup.yml") continue;
    assert.doesNotMatch(readText(".github", "workflows", workflow), /actions: write|write-all|workflow_run:|pull_request_target/, workflow);
  }
  const { on, permissions, jobs } = yaml.load(readText(".github", "workflows", "cache-cleanup.yml"));
  // The names must match, or the cleanup never starts.
  assert.deepEqual(on, { workflow_run: {
    workflows: ["build.yml", "release-cache.yml"].map((file) => yaml.load(readText(".github", "workflows", file)).name),
    types: ["completed"],
    branches: ["main"],
  } });
  assert.deepEqual(permissions, {});
  assert.deepEqual(Object.keys(jobs), ["prune"]);
  assert.deepEqual(jobs.prune.permissions, { actions: "write", contents: "read" });
  const allowed = JSON.parse(/fromJSON\('([^']+)'\), github\.event\.workflow_run\.event\)$/.exec(jobs.prune.if)[1]);
  assert.deepEqual(allowed, ["push", "schedule", "workflow_dispatch"]);
  // Nothing from the run that finished may be checked out or run here.
  const [checkout, prune] = jobs.prune.steps;
  assert.equal(jobs.prune.steps.length, 2);
  assert.deepEqual(checkout.with, { "persist-credentials": false });
  assert.equal(prune.run, "node scripts/prune-actions-caches.mjs --apply");
});

test("every release build signs the in-app update package", () => {
  const release = readText(".github", "workflows", "release.yml");
  const matrix = [...release.matchAll(/"id":"(macos-[a-z0-9]+)"[^}]*"bundle":"([^"]+)"/g)];
  assert.ok(matrix.length >= 2);
  // Without the app target, Tauri builds no macOS update archive.
  for (const [, , bundle] of matrix) assert.equal(bundle, "app,dmg");
  for (const step of ["Build signed and notarized macOS package", "Build unsigned package", "Build signed Windows package"]) {
    const build = release.split(`name: ${step}`)[1]?.split("- name:")[0] ?? "";
    assert.ok(build.includes("TAURI_SIGNING_PRIVATE_KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}"), step);
    assert.ok(build.includes("TAURI_SIGNING_PRIVATE_KEY_PASSWORD: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}"), step);
  }
  for (const step of ["Build signed and notarized macOS package", "Build unsigned package"]) {
    const build = release.split(`name: ${step}`)[1]?.split("- name:")[0] ?? "";
    assert.ok(build.includes(`--config '{"bundle":{"createUpdaterArtifacts":true}}'`), step);
  }
  assert.ok(release.indexOf("draft-release.mjs manifest") < release.indexOf('draft-release.mjs verify'));
});

test("the Windows window differs from the others only by its native title bar", () => {
  const config = JSON.parse(readText("gui", "src-tauri", "tauri.conf.json"));
  const windows = JSON.parse(
    readText("gui", "src-tauri", "tauri.windows.conf.json"),
  );
  // Tauri replaces arrays when it merges platform config, so these can drift.
  assert.deepEqual(windows.app.windows, [
    { ...config.app.windows[0], decorations: false },
  ]);
  assert.deepEqual(Object.keys(windows), ["app"]);
  assert.deepEqual(Object.keys(windows.app), ["windows"]);
});

test("the window controls drawn by the app are allowed to act", () => {
  const capability = JSON.parse(
    readText("gui", "src-tauri", "capabilities", "default.json"),
  );
  for (const permission of ["close", "minimize", "toggle-maximize"]) {
    assert.ok(capability.permissions.includes(`core:window:allow-${permission}`));
  }
});

test("Tauri packages only the GUI and avoids persistent incremental caches", () => {
  const cargo = readText("gui", "src-tauri", "Cargo.toml");
  const config = JSON.parse(readText("gui", "src-tauri", "tauri.conf.json"));
  const capability = JSON.parse(
    readText("gui", "src-tauri", "capabilities", "default.json"),
  );
  assert.match(cargo, /\[\[bin\]\]\nname = "pipeline-gui"/);
  for (const profile of ["dev", "release"]) {
    const body = cargo.split(`[profile.${profile}]`)[1]?.split("\n[")[0];
    assert.match(body ?? "", /incremental = false/);
  }
  assert.doesNotMatch(cargo, /lto\s*=\s*true|codegen-units\s*=\s*1/);
  assert.deepEqual(config.bundle.targets, ["app", "dmg", "appimage", "nsis"]);
  assert.equal(config.build.beforeBundleCommand, "node ../scripts/release/sign-macos-cli.mjs");
  assert.ok(
    capability.permissions.includes("core:window:allow-destroy"),
    "close-requested listener must be allowed to destroy the native window",
  );
  assert.deepEqual(config.bundle.resources.filter((item) => item.includes("notices/")), [
    "resources/notices/NOTICE.txt",
    "resources/notices/PIPELINE_LICENSE.txt",
    "resources/notices/THIRD_PARTY_LIBRARIES.txt",
    "resources/notices/THIRD_PARTY_LICENSES.md",
  ]);
});

test("packaged apps are checked and launched before any upload", () => {
  const release = readText(".github", "workflows", "release.yml");
  const upload = release.indexOf("name: Upload immutable installer to draft");
  const macos = release.split("name: Check the macOS app's binaries, Poppler, and launch")[1]?.split("- name:")[0] ?? "";
  const linux = release.split("name: Check Poppler and launch the AppImage")[1]?.split("- name:")[0] ?? "";
  for (const step of ["Check the macOS app's binaries, Poppler, and launch", "Check Poppler and launch the AppImage"])
    assert.ok(release.indexOf(`name: ${step}`) < upload, step);
  for (const required of ["validate-macos-machos.sh", "--poppler-layout", "--require-developer-id", "--max-minos 15.0",
    "smoke-poppler.mjs", "smoke-packaged-app.mjs"])
    assert.ok(macos.includes(required), required);
  assert.ok(linux.includes("smoke-poppler.mjs"));
  assert.ok(linux.includes("xvfb-run -a node scripts/release/smoke-packaged-app.mjs --process-stability-only"));
  assert.match(release, /libfuse2 patchelf poppler-utils xvfb/);
  assert.ok(readText("scripts", "release", "verify-windows-package.ps1").includes("smoke-poppler.mjs"));

  const config = JSON.parse(readText("gui", "src-tauri", "tauri.conf.json"));
  assert.equal(config.bundle.macOS.minimumSystemVersion, "15.0", "keep --max-minos in step");
});

test("the final job checks the asset list and the tag after verifying the draft", () => {
  const release = readText(".github", "workflows", "release.yml");
  const verify = release.split("verify-draft:")[1];
  const order = ["draft-release.mjs verify", "validate-release-assets.mjs --version", "validate-signed-tag-binding.sh"];
  const positions = order.map((item) => verify.indexOf(item));
  assert.ok(positions.every((position) => position >= 0), order.join());
  assert.deepEqual(positions, [...positions].sort((left, right) => left - right));
});

test("every release script runs somewhere", () => {
  const folder = path.join(ROOT, "scripts", "release");
  const scripts = fs.readdirSync(folder).filter((name) => /\.(mjs|sh|ps1|py)$/.test(name));
  const workflows = fs.readdirSync(path.join(ROOT, ".github", "workflows"))
    .map((name) => readText(".github", "workflows", name));
  const callers = [...workflows, readText("gui", "package.json"), readText("gui", "src-tauri", "tauri.conf.json")];
  const within = (name) => scripts.filter((other) => other !== name).map((other) => readText("scripts", "release", other));
  // Run by hand: the runbook gives the command, and art changes are rare.
  const manual = { "qualify-release.mjs": "docs/releasing.md", "render-installer-art.py": "docs/releasing.md", "make-poppler-fixtures.py": "docs/releasing.md" };
  for (const name of scripts) {
    if (name === "release.test.mjs") continue;
    if (manual[name]) {
      assert.ok(readText(manual[name]).includes(name), name);
      continue;
    }
    assert.ok([...callers, ...within(name)].some((text) => text.includes(name)), `${name} has no caller`);
  }
});

test("dependency advisories are checked on a schedule with a pinned tool", () => {
  const advisories = readText(".github", "workflows", "advisories.yml");
  for (const required of ["schedule:", "workflow_dispatch:", "cargo install cargo-audit --version ${{ env.CARGO_AUDIT_VERSION }} --locked",
    "cargo audit", "npm audit --omit=dev"])
    assert.ok(advisories.includes(required), required);
  assert.match(advisories, /CARGO_AUDIT_VERSION: \d+\.\d+\.\d+\n/);
  assert.doesNotMatch(advisories, /continue-on-error|pull_request|workflow_call/);
  assert.ok(readText("gui", "src-tauri", ".cargo", "audit.toml").includes("advisories.yml"));
  // A new advisory must not stop a release; the runbook has it reviewed instead.
  for (const workflow of ["build.yml", "release.yml"])
    assert.ok(!readText(".github", "workflows", workflow).includes("advisories.yml"));
});

test("real parser qualification and Dependabot remain manual and infrequent", () => {
  const parser = readText(".github", "workflows", "paddle-parser-qualification.yml");
  assert.ok(parser.includes("workflow_dispatch:"));
  assert.ok(parser.includes("runs-on: ubuntu-22.04"));
  assert.doesNotMatch(parser, /^\s*schedule:\s*$/m);

  const { updates } = yaml.load(readText(".github", "dependabot.yml"));
  assert.deepEqual(updates.map((update) => update["package-ecosystem"]), ["github-actions", "npm", "cargo"]);
  for (const update of updates) {
    assert.equal(update.schedule.interval, "monthly");
    assert.equal(update["target-branch"], "development");
    // A major update that needs work must not hold up the small ones.
    for (const group of Object.values(update.groups)) assert.deepEqual(group["update-types"], ["minor", "patch"]);
  }
});

test("current public version references match the application metadata", () => {
  const { version } = JSON.parse(readText("gui", "package.json"));
  assert.ok(readText("README.md").includes(`version-${version}-blue`));
  assert.ok(readText(".github", "ISSUE_TEMPLATE", "bug_report.yml").includes(`placeholder: "${version}"`));
  // New entries belong under the version being prepared, never under a
  // release that is already tagged: the newest version heading is this one.
  const newest = readText("CHANGELOG.md")
    .split(/\r?\n/)
    .find((line) => /^## (?!Unreleased\b)/.test(line));
  assert.ok(newest?.startsWith(`## ${version} —`), `newest changelog version is "${newest}", not ${version}`);
});
