# Contributing to Pipeline

Bug reports, documentation fixes, and focused code changes are welcome. For a
large feature, open an issue first so we can agree on the problem and scope.

## Issues and pull requests

Search existing issues before you open one. Describe the research task or bug
concretely, with a small example you can share. Remove private research and
credentials from attachments. Report security problems privately, as
described in [Security](SECURITY.md).

Keep each pull request to one change. Explain what users will notice, why it's
needed, and how you checked it. For changes users will notice, update the
guides and add an entry to the newest section of the
[changelog](../CHANGELOG.md).

## Set up a development build

Use Node.js 24.18.0 (from [`gui/.nvmrc`](../gui/.nvmrc)) and Rust 1.101.0 (from
[`rust-toolchain.toml`](../rust-toolchain.toml)). Then, from a checkout:

```bash
cd gui
npm ci
npm run tauri dev
```

`npm run tauri dev` prepares the bundled notices before it compiles. Before you
run `cargo` directly, run `npm ci` and `npm run prepare:release-resources` in
`gui/`. The Rust build needs those notices and the KaTeX files in `node_modules`.

Install your platform's native build tools. Linux also needs the WebKitGTK,
application indicator, and SVG development libraries listed in
[the CI workflow](workflows/build.yml). `npm run tauri build` puts
installers in `gui/src-tauri/target/release/bundle/`.

Release tests need Python 3.11 or later. The test launcher tries `python3`,
then `py -3` on Windows, then `python`. Set `PYTHON` to an interpreter path to
choose one. The app itself doesn't need Python.

A build from source doesn't include Poppler. It uses the `pdftotext` and
`pdftoppm` on your `PATH`, unless you first fill
`gui/src-tauri/resources/poppler/` with
[bundle-poppler.sh](../scripts/release/bundle-poppler.sh).

On Windows, install graphics card support from **Settings → Reviews → PDF reading**
after installing the Full Parser. Debug builds download the upstream Vulkan
runtime pinned in `scripts/release/llama-vulkan-lock.json`; they do not need
GPU assets from an unpublished Pipeline release. The archive, license, and
complete installed file inventory must match the compiled checksums. Release
builds accept only Pipeline's signed runtime and replace a development runtime
through Install or Repair. Windows application control can block upstream
binaries; use a signed Pipeline release when testing Smart App Control.

To keep test projects and conversations away from your own, set
`PIPELINE_WORKBENCH_DEV_ROOT` to the absolute path of a scratch folder before
`npm run tauri dev`. It works in debug builds only. Reviews still use your
research data folder, so choose a scratch folder for them in Settings. The
browser fixtures in `gui/e2e/` load sample projects with `?project=rich`,
`?project=thin`, or `?project=bare`.

## Find your way around the code

Rust handles native services and saved data, and React with TypeScript
handles the interface. Pipeline has three parts that keep separate state:
projects and conversations, reviews, and automations. They share the ChatGPT
sign-in and some presentation code. Read [Architecture](../docs/architecture.md)
before you change a feature, and the header comment of each module you touch.
Each Rust file starts with a `//!` line that says what it owns, and
`npm run check` asks for one in a new file. To list those lines for a folder, or to
find the file that owns something, run `node scripts/dev/where.mjs <folder or word>`
from the repository root.

Saved settings, workflows, and reports must stay readable after an upgrade.
Give new saved fields defaults, and test them against older records. Add a new
numbered database migration instead of editing an applied one. Keep dependency
manifests and lockfiles in step.

## Check your changes

For documentation changes, run from the repository root:

```bash
node scripts/check-markdown-links.mjs
node scripts/check-doc-style.mjs --warnings
```

Before you commit, run the fast checks from `gui/`:

```bash
npm run check
```

This is the same list as the first CI job. It covers formatting, the source size
budget, source ownership, the tests of the scripts in `scripts/`, the interface
lint and design-system contracts, and both documentation checks. It runs every
check even after one fails, then lists the failures.

The interface lint (`npm run check:lint`) runs Oxlint for mistakes with React
hooks and for unused variables. The reports from before the lint was added are
counted, and the count may only fall. Add `-- --list` to see each one.

The design-system contracts (`npm run check:ui`) count code that bypasses the
shared interface pieces in `gui/src/ui/`, such as native selects, palette
colors instead of semantic ones, and `title` tooltips on buttons. Each count
may only fall. `gui/src/ui/README.md` says which piece to use instead.

To have Git refuse a commit with unformatted staged TypeScript, CSS, or Rust
files, turn on the repository's hook once per checkout:

```bash
git config core.hooksPath .githooks
```

The hook checks the staged text, not your working files, so unstaged edits
don't affect it.

For code changes, also run the tests for what you touched.
`node scripts/dev/affected.mjs`, from the repository root, prints the commands
for your uncommitted files. Before you ask for review of a release-related
change, run everything:

```bash
cd gui
npm run check
npm run test:release
npm test
npm run test:rust
npm run build
cd src-tauri
cargo clippy --locked --all-targets --all-features -- -D warnings
```

`npm run test:rust` runs the same tests as `cargo test --locked --all-targets`.
It spreads them over several processes, so tests that share a lock inside the app
don't hold each other up, and it finishes much sooner. To run part of the library
the same way, give module paths: `npm run test:rust -- workbench::project::`.

On Windows, set `PIPELINE_LINK_TEST_MANIFEST=1` before either command so the
library test program can start.

GitHub runs the **Tests** workflow on Linux, macOS, and Windows for every pull
request and every push to `development` or `main`. To repeat one system, start
**Tests** by hand on your branch and choose it.

`npm run check:source-size` fails when a large source file grows. Split the
file, or reduce it, rather than refreshing the baseline in
`scripts/source-size-baseline.json` to hide the growth. It also fails when a
baseline entry names a file that's deleted or back within the limit, so remove
that entry. Size limits per file
type are in `scripts/source-size-policy.json`. To see the full report, run
`node scripts/source-size-report.mjs` from the repository root.

Rust tests can't reach your own Pipeline data: `src/test_home.rs` gives each test
process an empty home folder before its first test. Don't work around it. Start
the app itself, or its command line, with a scratch folder as described above.

Add a regression test for each bug fix. Use made-up documents and test
credentials. Changes to installers, signing, native dependencies, or release
workflows also need the checks in [Releasing](../docs/releasing.md). If a check
fails, find out why before you change it.

## Share the computer between builds

Compiling Pipeline and running its Rust tests keep a computer busy. When you
work in several worktrees at once, or let coding agents build, put
`scripts/dev/turn.py` before each build, lint, or test command on macOS or
Linux:

```bash
scripts/dev/turn.py cargo check --lib --tests
scripts/dev/turn.py cargo test --locked --lib -- workbench::project::map::
scripts/dev/turn.py npx vitest run src/lib/motion.test.ts
cd gui && ../scripts/dev/turn.py npm run test:rust
```

All worktrees share one queue, first come, first served. Two builds run at once,
and beside them one full test suite or two filtered runs. The command's output
and exit code are its own. Give any other command a place with
`--as build`, `--as test`, or `--as full`.

To take timings, ask for a quiet computer for up to 15 minutes. The queue
finishes what is running, then starts nothing else until your command ends:

```bash
scripts/dev/turn.py quiet 15 "Timing a large paper" -- ./time-it.sh
```

`scripts/dev/turn.py status` lists what is running and waiting. The queue only
covers commands started through it. On a Mac it also runs tests with Git itself
instead of Apple's slower launcher, so Git tests finish sooner. Run
`npm run test:turn` from `gui/` after you change the script.

## Writing documentation

The guides in `docs/` are for researchers using the app.
[Architecture](../docs/architecture.md) is for contributors, and
[Releasing](../docs/releasing.md) is for the maintainer. Put details about one module
in that module's header comment, not in a guide.

- **Describe what the reader does and what happens.** Name controls in bold,
  exactly as the app shows them, and check the label in `gui/src`.
- **Say what something does, not what it doesn't.** Mention a limit when a
  reader would expect otherwise and it affects their money, privacy, or data.
  Say it once, where they meet it.
- **Keep sentences short.** Aim for 25 words or fewer and one idea each. Use a
  list or table instead of a chain of semicolons.
- **Use the product's words.** Write project, conversation, review,
  automation, and assistant instructions, in lowercase unless they're a
  label. Keep implementation terms out of user guides. These include
  workbench, harness, mission, adapter, owner, boundary, explicit, bounded,
  durable, immutable, and provenance.
- **Describe the current app.** Leave out dates, test counts, validation
  results, and internal codes such as milestone or audit numbers. Leave out
  history ("now", "no longer", "previously") except in the changelog. Test
  records belong in your own notes, not in tracked files.
- **Give limits a reader can hit**, in MB or GB, with what to do about them.
- **Write code comments that explain why.** A good comment explains a reason
  or a rule the code can't show. Don't repeat a constant whose name already
  says it.

## Clean up build output

Cargo keeps every build it has superseded, so each version bump,
`Cargo.lock` update, or toolchain change adds another copy of the app to
`gui/src-tauri/target/`, about 2 to 5 GB each. `npm run tauri dev` prunes
those copies before it builds. To prune by hand from `gui/`:

```bash
npm run prune
npm run prune -- --apply
```

Pruning keeps the newest build of each configuration (tests, the dev app,
Clippy), anything built in the last 3 days, and everything those builds
link against, so the next build doesn't start over. It also removes stale
incremental caches and compiler leftovers. A configuration nobody has built
for 14 days is removed, except the latest build of each test, binary, and
example. Expect the folder to settle at about 10 to 15 GB. If a build of an
older configuration is running while you prune, it can lose files it still
needs; run it again. Pass `--target-dir <folder>` to prune another Cargo
target folder, such as a worktree's.

To remove all build output instead, preview what can be removed, then stop
builds, tests, and development servers and apply it:

```bash
npm run clean
npm run clean -- --apply
```

This removes the Rust `target/` folder, the frontend `dist/` folder, Vite
caches, TypeScript build-info files, and generated Tauri schemas. It keeps dependencies, source,
lockfiles, local PDFs, bundled tools, credentials, and app data. The next
build takes longer because Rust rebuilds everything. A custom
`CARGO_TARGET_DIR` isn't cleaned. Add `--worktrees` to clean the same
folders in checkouts under `.claude/worktrees/`.

Avoid `git clean -fdx`. Ignored files can include research inputs and local
settings.

## Files to keep out of commits

Don't commit `node_modules`, Rust `target` output, release bundles, generated
notices, bundled Poppler binaries, `.env` files, machine-specific agent
settings, confidential documents, or real credentials.

Contributions are licensed under the repository's [MIT License](../LICENSE).
