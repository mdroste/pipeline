# Releasing

A release is built by starting [release.yml](../.github/workflows/release.yml) by
hand on a signed, annotated version tag. Pushing a tag doesn't start the
build. The workflow creates a draft release, which you review and publish
yourself.

Build progress and history are available in **Actions**, and installers are
listed in **Releases**. Windows packaging uses the `windows-signing` environment;
other release jobs use `release`. Build jobs don't create deployment records.

## Repository setup

- The `release` GitHub environment has no required reviewer and no tag limit.
  Its jobs start without approval.
- These macOS signing secrets are repository secrets: `APPLE_CERTIFICATE`,
  `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`,
  `APPLE_PASSWORD`, and `APPLE_TEAM_ID`. A workflow on any branch can read them,
  so review every workflow change before it runs here.
- No ruleset protects tags or `main`. GitHub would let a tag move or be deleted.
  The workflow checks the signed tag when it starts and again in its final job,
  but keeping published tags in place is up to you.
- Register your tag signing key with GitHub.
- Add repository secrets `TAURI_SIGNING_PRIVATE_KEY` and
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Every platform build signs its update
  package with them, so they can't be limited to one environment. See
  [In-app updates](#in-app-updates).
- Create a `windows-signing` environment limited to `v*` tags. Add environment
  secrets `AZURE_CLIENT_ID`, `AZURE_TENANT_ID`, and `AZURE_SUBSCRIPTION_ID`,
  and variables `AZURE_SIGNING_ACCOUNT`, `AZURE_SIGNING_PROFILE`, and
  `AZURE_SIGNING_ENDPOINT`.
- In Azure, give the Windows signing app a federated credential matching
  GitHub's exact subject for this repository and the `windows-signing`
  environment. Use issuer `https://token.actions.githubusercontent.com` and
  audience `api://AzureADTokenExchange`. Grant the app **Artifact Signing
  Certificate Profile Signer** access to the signing account or profile.
  The workflow uses OpenID Connect; it doesn't require a client secret.

Windows releases use Azure Artifact Signing with publisher **Michael Droste**.
They include the WebView2 bootstrapper, which downloads WebView2 during installation if it's
missing. Tauri blocks installing an older version over a newer one. macOS
builds require macOS 15 or later. Linux builds run on Ubuntu 22.04 and
produce an AppImage.

## Prepare and build

1. Choose a reviewed commit and set the next version:

   ```bash
   node scripts/set-version.mjs X.Y.Z
   ```

   It updates the package manifests, lockfiles, README badge, and bug report
   form, and names the changelog's **Unreleased** section. It accepts only the
   next patch, minor, or major version. The app, the CLI, and the test fixtures
   read their version from those files. Verify that About, Settings, the built
   app, and the CLI show it.

   Keep Tauri's version sourced from `gui/package.json` and the app
   identifier `com.pipeline.report`. Resumed reviews reuse steps that an earlier
   version finished. If this version builds prompts or reads responses so
   differently that those results can't be used, raise `REVISION` in
   `commands/run_contract.rs`.
2. Finish the [changelog](../CHANGELOG.md), the guides, and the notices. Run
   every check in [Contributing](../.github/CONTRIBUTING.md). Run **Dependency
   advisories** on the release commit and review what it reports. A new advisory
   fails that workflow, but it doesn't stop a release.
3. Create and push a signed, annotated tag for that commit:

   ```bash
   git tag -s vX.Y.Z -m "Pipeline vX.Y.Z"
   git push origin vX.Y.Z
   ```

4. Start **Release** on that tag. Choose `all` for a full release, or one
   platform to rebuild missing installers. The default, `macos`, builds both
   Apple Silicon and Intel installers. Both macOS architectures always build
   together. Only one run works on a tag at a time, and GitHub cancels a waiting
   run when you start another, so let each run finish before starting the next.
   A run started on a branch fails without building anything.

The workflow first checks that the version matches, that GitHub verifies the
tag signature, and that the tag points at the workflow's commit. It creates a
draft, or reuses one, and stops if that release is already published. The
draft's notes record the commit it was built from, and every later step stops if
the workflow's commit differs. To rebuild a version from a different commit,
delete the draft first.

The same quality checks as every pull request run alongside the platform jobs:
frontend tests, formatting, size and link checks, a production build,
release tests, Clippy, and native tests on Linux, macOS, and Windows. A failed
check doesn't stop the platform jobs, but the final job won't run. Leave that
draft unpublished.

Each platform job bundles Poppler and builds the installer. macOS builds are
signed and notarized. Finder arranges the disk image window during the macOS
build, and the job fails if the layout wasn't saved. If Finder times out, run
the job again. Windows builds sign the bundled tools, application,
CLI, uninstaller, and installer. Before upload, the Windows job installs the
package and verifies its signatures, timestamps, publisher, and Poppler
inventory, then reads a test PDF with the installed Poppler. Before upload, the
macOS jobs check the architecture, minimum macOS version, Developer ID signature,
and library paths of every binary in the app. They read a test PDF with its
Poppler and open the app until its window finishes loading. The Linux job reads a test
PDF and checks that the AppImage stays running. Nothing reaches the draft if one
of these fails, so you can run the job again.

Each installer is uploaded with a SHA-256 checksum file. An asset that's
already uploaded is never replaced. A retry with identical bytes passes, and
different bytes need a new version. Once the quality checks and platform jobs
pass, a final job downloads all four installers and checks their checksums and
[update signatures](#in-app-updates), so a single-platform run fails this step
until every platform is built. It then checks that the draft holds exactly the
expected files, and that the signed tag still points at this build.

Platform jobs reuse Rust dependencies compiled by
[release-cache.yml](../.github/workflows/release-cache.yml), because a new tag
can't read another tag's cache. **Release cache** runs when `main` changes Rust
dependencies or the toolchain, and twice a week. If a release changes either,
wait for it to finish on `main` before you start **Release**. Otherwise, the
release still works but compiles every dependency.

## Packaged resources

`npm run prepare:release-resources` fills `gui/src-tauri/resources/notices/`
before Tauri builds or starts a development build. That ignored folder gets
Pipeline's license, the [third-party notice](../THIRD_PARTY_LICENSES.md), a short
versioned notice, and `THIRD_PARTY_LIBRARIES.txt`. Tauri bundles only these four
files.

`THIRD_PARTY_LIBRARIES.txt` lists every Rust crate and JavaScript package the app
can include, for all platforms, with the license text each one publishes. It's
built from `cargo metadata`, the Cargo registry, `package-lock.json`, and
`node_modules`, so the same lockfiles produce the same file. An official build
fails if a library can't be read or states no license. A development build warns
instead.

`gui/src-tauri/resources/poppler/` is filled by
[bundle-poppler.sh](../scripts/release/bundle-poppler.sh) in the platform job:
- It gets `pdftoppm`, `pdftotext`, the libraries they load, Poppler's data, and
  its license files.
- macOS reuses the tools from the published Pipeline release pinned for each
  Mac in `scripts/release/poppler-lock.json`, after checking the download's hash
  and its file inventory. The job signs the binaries again before Tauri builds
  and notarizes the DMG. See [Updating tools](#updating-tools) for taking a
  newer Poppler.
- Linux uses the runner's Ubuntu packages and the shared libraries the AppImage
  needs.
- Windows downloads the archive pinned in the same file, checks its hash, and
  copies only the DLL dependencies of the two PDF tools. The normal and delay imports must match `poppler-windows-files.json`; unknown
  dependencies fail the build. Tools live in `poppler/Library/bin`, with language data
  at `poppler/share/poppler`, where this Windows build expects it. The PDF test
  corpus compares text, bounding boxes, and rendered pages before signing the
  executables and libraries and recording their hashes.

The committed PDFs in `scripts/release/fixtures/poppler` cover columns, embedded
fonts, CJK text, JPEG/PNG/JPEG2000/CCITT images, rotation, cropping, encryption,
and damaged input. To regenerate them, run
`python scripts/release/make-poppler-fixtures.py` with ReportLab, pypdf,
Pillow (JPEG2000 support), and the Bitstream Vera font installed. The font's
license is stored beside the fixtures. These files are test inputs, not app
resources.

Tauri builds enable the `cli-launcher` Cargo feature. This replaces the separate
CLI engine executable with a small launcher; the desktop executable handles
`--pipeline-cli` before starting the GUI. Existing command paths remain valid.
Settings can install or remove a per-user copy in `~/.pipeline/bin`, which
points to the installed app (the outer AppImage on Linux). Source builds of
`cargo build --bin pipeline-cli` keep the standalone CLI. Release checks enforce
the launcher size and exercise headless commands, stdin, output, and exit codes
from outside the app directory on each platform.

On Windows, [bundle-llama-vulkan.sh](../scripts/release/bundle-llama-vulkan.sh)
fills `gui/src-tauri/resources/llama-vulkan/` from the archive pinned in
`scripts/release/llama-vulkan-lock.json`. The release job signs these files with
Poppler. Keep its version equal to `LLAMA_CPP_VERSION` in `engines.rs`. When
raising it, keep the version it replaces in `engines/llama_build.rs`, so installed
parsers keep working until people update them.
The desktop installer excludes this directory. The Windows job uses
[package-gpu-runtime.ps1](../scripts/release/package-gpu-runtime.ps1) to create
`Pipeline-<version>-GPU-Windows-x64.zip` and a JSON manifest with the archive
hash and installed-file inventory hash. It signs the manifest with the updater
key and a trusted app-version comment, and uploads all three files to the draft.
Each executable in the optional download retains its Windows signature.

Windows debug builds instead download the upstream archive from this lock.
When updating it, also regenerate `developmentIntegritySha256` for the unsigned
server, all DLLs except `ggml-rpc.dll`, and `licenses/LICENSE-llama.cpp.txt`, under
the `runtime` scope used by `write_install_integrity`. Run the ignored native
`dev_download_verifies_and_probes_vulkan` test on Windows to qualify the download
and inventory together. Release builds do not compile this development path.

`resources/poppler/BUNDLE_INVENTORY.json` records the Poppler version and the
hash of every bundled file. See the
[Tauri configuration](../gui/src-tauri/tauri.conf.json) for the exact inputs.

The installer artwork in `gui/src-tauri/installer/` is committed, so builds don't
render it. After changing it, run
[render-installer-art.py](../scripts/release/render-installer-art.py) by hand.

The release produces four installers, two macOS update archives, a checksum file
for each, update signatures, and `latest.json`. It also produces the optional
Windows GPU runtime ZIP, signed JSON manifest, and their checksums. It doesn't produce a software bill
of materials or build attestations.
Runner images and signing services change over time, so
rebuilding the same source can produce different bytes.

## Manual checks before publishing

Automated tests and no-model probes cover only part of what a release needs.
Before you publish, test the candidate by hand.

### Every release

- Install it on clean machines for each platform. Check upgrading from the
  previous release with existing data, WebView2 setup on Windows, the
  AppImage on a Linux machine with FUSE 2, and that macOS accepts the
  signature and notarization. On Windows, confirm the installer and installed
  application show **Michael Droste** as the verified publisher. Signing
  doesn't guarantee that every SmartScreen reputation warning disappears
  immediately.
- Update from the previous release on each platform. Choose **Install** in the
  banner, then **Restart now**, and check that the new version opens with its
  data. On macOS, repeat this from an account that isn't an
  administrator. On Windows, check that the installer shows only its progress
  and reopens Pipeline.
- Hold one conversation and run one review with each connection: ChatGPT,
  Claude Code, OpenAI API, Anthropic API, Gemini API, and a local or custom
  server. Providers change without a change here.
- In one conversation, have the assistant edit a file, inspect the captured
  changes, accept them, and undo them. Run an automation with a saved model.
- Quit during a conversation and during a review, reopen Pipeline, and confirm
  both recover.
- Measure startup, the first message, and idle CPU and memory on each platform.
- Go through the table below.

### If this changed, also check

Compare the release commit with the last release's tag, for example with
`git diff --stat vX.Y.Z -- gui/src-tauri/src/engines`. Paths are relative to
`gui/src-tauri/src/` unless they start with `gui/` or `scripts/`. A new version
of an operating system, Codex, or Claude Code counts as a change to the rows
that depend on it.

| If this changed | Also check |
| --- | --- |
| `gui/src-tauri/installer/`, `gui/src-tauri/tauri.conf.json`, `gui/src-tauri/tauri.windows.conf.json` | [Installer windows](#installer-windows) |
| `main_window.rs`, `app_close.rs`, `app_menu.rs`, `gui/src/components/app/`, `gui/src/components/WindowTitleBar.tsx`, `gui/src/ui/ContextMenu.tsx`, `gui/src/lib/browserKeys.ts` | [Windows, menus, and quitting](#windows-menus-and-quitting) |
| `connections/`, `model_catalog/`, `agent_runtime/`, `pipeline/providers.rs`, `workbench/api/`, `workbench/codex/`, `workbench/claude/`, `usage_allowance.rs` | [Connections](#connections) |
| `gui/src-tauri/prompts/`, `gui/src-tauri/model-policy.json`, `workbench/research/`, or a new model came out | [Answer quality](#answer-quality) |
| `workbench/voice.rs`, `gui/src-tauri/Entitlements.plist`, `gui/src-tauri/Info.plist` | [Voice chat](#voice-chat) |
| `public_web.rs`, `public_web/`, `pipeline/api_common/web.rs`, `workbench/web.rs` | [Web access](#web-access) |
| `workbench/project/`, `workbench/conversation_tools/`, `workbench/missions/`, `workbench/discovery/` | [Assistant edits](#assistant-edits) |
| `workbench/shell.rs`, `workbench/shell/`, `workbench/claude/shell.rs`, `process_tree.rs`, `workbench/research/execution/` | [Commands](#commands) |
| `commands/export/`, `output/` | [Saved PDFs](#saved-pdfs) |
| `workbench/project/file_browser.rs`, `workbench/project/version_control/` | [Files on Windows](#files-on-windows) |
| `workbench/claude/wsl.rs`, `workbench/claude/transport.rs` | [Claude Code in WSL2](#claude-code-in-wsl2) |
| `pipeline/extract/slides/`, `pipeline/extract/slides.rs`, `workbench/research/execution/toolchains/` | [LaTeX on Windows](#latex-on-windows) |
| `emit.rs`, `agent_runtime/api/`, `gui/src/hooks/workspace/`, `gui/src/components/workspace/` | [Speed](#speed) |
| `runs/`, `storage.rs`, `commands/lifecycle.rs`, `commands/run_queue/`, `workbench/runtime/`, `workbench/store/`, `orchestration/` | [Crash recovery](#crash-recovery) |
| `engines/`, `engines.rs`, `paddle_parser_sidecar.py`, `gui/src-tauri/resources/paddle-parser/`, `scripts/release/llama-vulkan-lock.json` | [Full Parser](#full-parser) |
| `gui/src-tauri/Cargo.lock`, `gui/package-lock.json`, `scripts/release/poppler-lock.json`, `scripts/release/llama-vulkan-lock.json` | [Notices](#notices) |

#### Installer windows

- On macOS, open the disk image in light and dark mode. It should open without
  a license prompt and show Pipeline, an arrow, and Applications, with both
  labels easy to read.
- On Windows, go through the installer at 100% and 150% display scale. The logo
  should look sharp, no text should be cut off, and the installer should move
  from the progress bar to the finish page without a click.

#### Windows, menus, and quitting

- On Windows, test with the sidebar both open and folded to icons. Drag the
  window from the top and double-click there to maximize. Snap it to a screen
  edge, resize it from every edge, and use the minimize, maximize, and close
  buttons.
- Right-click a file, a folder, a file tab, a conversation tab, a History row,
  a link and a table in a report, and a context chip. Each menu should open at
  the pointer and close on Escape, returning focus to the item. With a row
  focused, the context-menu key and Shift+F10 open the same menu. Text fields
  and selected text keep the platform's own menu.
- With one review running and another queued, close the window, and on macOS
  also press Command+Q. Each should ask once. Confirm, reopen Pipeline, and check
  that it names the queued review and starts nothing. Turn on **Keep running when
  the window closes** and confirm that closing the window asks nothing.
- On macOS, open a page that can't answer, such as one paused in the debugger of a
  development build, and press Command+Q twice, three seconds apart. The second
  press should quit.
- With two file tabs and a conversation open, press Command+W on macOS and Ctrl+W
  on Windows and Linux until every tab is closed. The next press should ask before
  it quits, even with nothing running. On Windows and Linux, press F5,
  Ctrl+R, and Ctrl+P on a page with unsaved settings. Nothing should reload or print.

#### Connections

- Set up ChatGPT, Claude Code, OpenAI API, Anthropic API, Gemini API, and a
  local/custom server. In the conversation and review you run with each,
  include supported tool calls, image inputs, and approvals. Check model
  selection, thinking controls, provider switching, and API key errors.
- Restart the app and switch accounts to check saved usage reports. Check both
  usage windows, their reporting times, and the display after a window resets.

#### Answer quality

- When a new model has come out, or the Deslopify reading prompt, its cutoff, or
  its test passages have changed, run
  `node scripts/deslopify-benchmark.mjs --set <folder>` on your own account. It
  has to pass. The header of the script says what the folder holds. Replace the
  AI-written half of `gui/src-tauri/prompts/declaude/test_passages.json` with
  text from current models, and check the habits in `habits.json` that are due.
- Run the 20 tasks in
  [`research-evaluation-v1.json`](../gui/src-tauri/tests/fixtures/research-evaluation-v1.json)
  with the same files, model, and effort in each conversation mode. Have a
  researcher score correctness and traceability.

#### Voice chat

On macOS, try **Voice chat** with microphone and speech recognition access
denied, then granted. Ask two questions in one conversation. Check that
the microphone turns off during answers and when you switch conversations.
Try **Mute mic**, **Skip answer**, and **End voice chat**.

#### Web access

- Run review steps with **Web search** on OpenAI API and a tool-capable
  local/custom server. Check search results, page reads, citations, and usage.
  Turn search off and confirm web calls are denied. Cancel an active search,
  and check that a server rejecting tools reports an actionable error.
- In conversations, check web search, page reading, downloads, and each command
  internet setting.

#### Assistant edits

- For every conversation connection, create and undo files, edit in a working
  copy, interrupt commands, and inspect the captured changes before accepting
  them. Check that concurrent changes are preserved.
- Confirm discovery authors can edit their paper folders while referees remain
  read-only.

#### Commands

- Check native commands on macOS, Linux, and supported Windows 11. Verify
  read-only and working-copy access, protected-file denial, and child-process
  cleanup after interruption, timeout, and normal completion. On unsupported Windows
  systems, confirm that project, research, and web tools remain usable.
- On macOS, Linux, and supported Windows 11, run the native command probes:
  `cargo test --locked --lib workbench::shell:: -- --include-ignored --nocapture --test-threads=1`.
  Confirm restricted reads and writes, allowed and blocked sites, direct-network
  denial, and descendant cancellation. On Windows and Linux, first build the
  desktop executable with `cargo build --locked --bin pipeline-gui` and set
  `PIPELINE_NATIVE_TEST_HELPER` to its absolute path. Windows also needs
  `PIPELINE_LINK_TEST_MANIFEST=1` when compiling the test program.
  Windows Server CI checks compilation
  and refusal on unsupported hosts; it does not qualify Windows 11 isolation.
- On macOS, also check children detached through `posix_spawn` with `SETSID`,
  including children that close their output pipes. They must stop with the command.
  Confirm Python and subprocess commands work, and cleanup preserves unrelated commands.
- On Linux, check read-only and editable folders without `.env`. Create `.env`
  during a command and confirm it stays unreadable. Check FUSE access and
  app-specific namespace permissions with AppArmor enabled. On Ubuntu with its
  default AppArmor settings, **Access** must say that the system
  doesn't let Pipeline create the sandbox. Allow namespaces, choose **Check
  again**, and confirm that commands run without restarting Pipeline.
- On Windows, run from a standard account. Accept and decline the firewall
  guard's administrator prompt, and verify that offline commands need no prompt.
  Check that a networked command still works after reopening Pipeline, and that
  ending either Pipeline or the guard stops its commands. Test incoming IPv4
  and IPv6 connections and access to unrelated local services. Force a guard
  crash and confirm restrictions remain until cleanup stops its processes.
  Verify that allowed sites work, denied sites fail, and commands cannot bypass
  the site restriction. Check private-address and redirect denial in web tools.
- Stop a running Stata job and confirm its processes are cleaned up.

#### Saved PDFs

On macOS, Windows, and Linux, use **Save as PDF…** offline with no
command tools installed. Export a long report with inline and display equations,
a wide equation, and a table spanning pages. Check searchable text, complete
rows, page numbers, and consistent margins. Only the save dialog should appear.
Repeat with a destination containing spaces and Unicode, replace an existing
export, and cancel the save dialog. Check **Show in Finder** (**Show in File
Explorer** on Windows, **Show in folder** on Linux) and **Print…**.

#### Files on Windows

- Open a project on a mapped network drive. **Move to Recycle Bin** and
  **Discard changes** should refuse and leave the file in place.
- On a local project, check **Open externally** and **Show in File Explorer** on
  a file in a subfolder and on a file whose path has a space. Explorer should
  open that folder with the file selected.

#### Claude Code in WSL2

On Windows, test Claude inside WSL2 with paths containing spaces and Unicode,
a separate Linux sign-in, and cancellation that stops Linux child processes.
Send at least one message: no automated test starts the launcher that runs
Claude Code there.
Check native ChatGPT commands and native research jobs separately.

#### LaTeX on Windows

With native TeX Live and MiKTeX, review a Beamer project from a path
containing spaces and Unicode. Check pdfLaTeX, XeLaTeX, and LuaLaTeX, included
files, overlays, and saved page images. Cancel compilation and quit Pipeline
during a build; confirm the compiler and its children stop. Check missing-engine
errors and that MiKTeX does not install missing packages or open prompts.

#### Speed

Measure streaming, long conversations, and cancellation on each platform.
Include streamed API tool calls and a custom server that returns a complete
JSON reply.

#### Crash recovery

Quit the packaged app at each point in the crash and recovery table in
[Architecture](architecture.md#crash-and-recovery), and confirm it recovers.

#### Full Parser

- Install the PaddleOCR-VL Full Parser on each platform, on a machine with no
  earlier parser, and extract a PDF with a table and an equation. Windows matters
  most, because no automated run covers its recognition path.
- On a Windows machine with Smart App Control on and a graphics card, install
  the Full Parser and confirm that **Graphics card recognition** downloads and
  becomes available automatically. Repeat after upgrading a user who already
  has the parser and GPU model files; those model files must be reused. Test
  cancellation, an unavailable download, an unsupported GPU, repair, explicit
  removal, and turning **Use graphics card** off before installation. Extract
  the same PDF. Confirm in Task Manager
  that the graphics card does the work, and compare the time with the processor.
- On Windows, sign in to an account whose user folder has an accented letter, such
  as `José`, install the Full Parser, and extract the same PDF. Run this with short
  file names on, then off for that drive. With them off, the install must stop
  before any download and say why. No automated run covers this path.
- Run **Paddle parser qualification** on the release tag. It covers Linux x64
  only. It stays out of the **Release** workflow because it depends on
  third-party model and package hosts, and an outage there shouldn't fail a
  release.

#### Notices

Check that the third-party notices cover what's actually bundled, and that
GPL source obligations for Poppler are met. In `THIRD_PARTY_LIBRARIES.txt`,
read **Published without a license file**. Those libraries state a license but
ship no text, so add any notice their licenses require. The Windows Poppler
archive doesn't include a license file for every library, so add any missing
notices.

### Record the results

Record the results in an evidence file based on
[`docs/releases/1.1.0-qualification.json`](releases/1.1.0-qualification.json),
with the final commit, tool and provider versions, platforms, outcomes, and
the hashes of the evidence and installers. First download the complete, verified
draft's installers and checksum files into one folder. Fetch the signed tag, then
capture the candidate identity from that folder. Use the commit and version of the
tag, and keep this manifest separate from the observations:

```bash
git fetch origin tag vX.Y.Z
node scripts/release/qualify-release.mjs --candidate <candidate-commit> <candidate-version> /absolute/path/draft-installers > /absolute/path/candidate.json
node scripts/release/qualify-release.mjs /absolute/path/evidence.json /absolute/path/candidate.json --installers /absolute/path/draft-installers
```

Run both from a clone of this repository. Paths under `evidence` in the evidence
file are relative to the folder holding that file. `installer` is a bare file name
in the installers folder.

The evidence file has the same eight scenarios for every release. For a check you
skipped, write which release you compared with and that nothing in its row
changed.

It fails if the tag doesn't point at the candidate commit, a scenario is missing
or pending, the commit or version differs, an installer belongs to another
platform, or a file changed. Installer names and hashes must match the candidate
manifest. The evidence must cover all four platforms. Dropping a platform also
means updating [Support](../.github/SUPPORT.md) and the release checks.

## In-app updates

Each build signs a package for Pipeline's updater: an app archive on macOS, and
the installer itself on Windows and Linux. The final job adds a `latest.json` file
that lists them, and checks every signature against the public key in
`gui/src-tauri/tauri.conf.json`. A release without those files still shows
researchers the update, with **Download** in place of **Install**.

Copies of Pipeline trust only that public key, and they can't update themselves
past a change to it. Keep the private key and its password in a password manager.
If either is lost or exposed, generate a new pair with `npm run tauri signer
generate`, put the new public key in `tauri.conf.json`, and update both secrets.
Researchers on earlier versions then have to download that release once by hand.

Local builds don't create these packages, so they need no key.

## Publish

Before you publish the draft, confirm its tag and commit, the quality and
completeness results, the checksums, the release notes, and the platforms.
Publish only after the second command above passes on the final evidence file.
If a candidate fails, leave it unpublished, bump the version, and tag again.
Don't change a published tag or asset. GitHub doesn't enforce this.

## Updating tools

`gui/.nvmrc` and `rust-toolchain.toml` set the toolchains, and the Tests and
Weekly tests workflows read them. When either file changes, change the versions
in the Release, Release cache, and Dependency advisories workflows to match.
Third-party Actions are pinned to commit SHAs. Update a pin only after reviewing
the upstream change, then rerun the release tests.
Changes to Poppler packaging need a careful review of the bundling script and
its pinned inputs.

Poppler reads files from other people, so follow its security fixes. To take a
newer one on a Mac:

1. Remove that Mac's entry from `archives` in `scripts/release/poppler-lock.json`.
   The next release then builds from Homebrew's current Poppler, moving its
   library paths into the app bundle.
2. After you publish that release, add the entry back with the release's
   `.app.tar.gz`, its SHA-256, and Poppler's version and source.

Homebrew has no Poppler build for Intel Macs, so there it compiles Poppler and
its libraries. That can take longer than the 90 minutes the job allows. Don't
delete a release that the lock names.

## Local unsigned macOS builds

When `APPLE_SIGNING_IDENTITY` isn't set, the pre-bundle step skips signing the
CLI, so local builds work without a certificate. Official builds set
`PIPELINE_OFFICIAL_RELEASE=1` and require the identity. A signed build signs
`PIPELINE_CLI_BINARY` if set, otherwise the CLI for the configured target, or
`target/release/pipeline-cli`. It respects `CARGO_TARGET_DIR`, and fails if the
selected binary is missing.
