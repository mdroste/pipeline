# Command line

`pipeline-cli` runs reviews and other saved workflows without opening a desktop
window. It uses the same settings, connections, workflows, and run history.
It can also [check a project folder](#check-a-project-folder) as the project
**Overview** does.

Only one of the app and the command can use your ChatGPT plan at a time. The app
keeps it from the first time it uses ChatGPT until you quit, so quit the app
before you run a review on ChatGPT from Terminal.

To run a review on a Claude plan, first
[confirm the Claude plan notice](connections.md#connect-claude-code) in the app.

## Find or build the command

Open **Settings → Advanced → Command-line tools** and choose **Install
command**. This installs a small launcher in `~/.pipeline/bin`, using the engine
and PDF tools in the installed app. No extra download is needed. Settings shows
commands to try it and add its folder to your terminal's `PATH`. For future
terminals, add that folder to your user `PATH`.

The command follows app updates. After moving the app or replacing the command,
open the app and choose **Repair command** if needed. **Uninstall command**
removes the user launcher, leaving your data, models, and app intact.

Existing bundled command paths still work. The installer keeps a small
compatibility launcher beside the app, so scripts need no changes. On macOS:

```bash
"/Applications/Pipeline.app/Contents/MacOS/pipeline-cli" --help
```

On Windows it's in the install folder, which is `%LOCALAPPDATA%\Pipeline` unless
you chose another:

```powershell
& "$env:LOCALAPPDATA\Pipeline\pipeline-cli.exe" --help
```

On Linux, installing the command in Settings points it to the AppImage file.
Keep that file in a stable location. You can also extract the image to reach
its bundled command, or build from source:

```bash
./Pipeline-*-Linux.AppImage --appimage-extract
./squashfs-root/usr/bin/pipeline-cli --help
```

To build the standalone CLI from a source checkout (no desktop installation
required):

```bash
cd gui
npm ci
npm run prepare:release-resources
cd src-tauri
cargo build --locked --bin pipeline-cli
./target/debug/pipeline-cli --help
```

The examples below call it `pipeline-cli`. Use the full path if it isn't on
your `PATH`. During development you can also run
`cargo run --locked --bin pipeline-cli -- <COMMAND> [OPTIONS]` from
`gui/src-tauri/`, after the same two `npm` commands.

## Run a review

First set up a connection in the desktop app under **Settings → Models**.
Then check that the input, connection, and PDF parser are ready:

```bash
pipeline-cli check \
  --profile auto-paper-review \
  --input /path/to/paper.pdf
```

Run the review and save the report:

```bash
pipeline-cli run \
  --profile auto-paper-review \
  --input /path/to/paper.pdf \
  --out /path/to/report.md
```

Without `--out`, the report goes to standard output. Progress and errors go to
standard error. The full run is also saved in your research data folder's
`runs/` folder, `~/.pipeline/runs/` by default.

`--force` lets the command replace an existing output file. Without
`--profile`, the command uses the workflow selected in the desktop app.
Choosing a profile for one command leaves the app's selection as it is.

## Commands

| Command | What it does |
| --- | --- |
| `profiles` | List saved workflows |
| `profiles show <ID>` | Print a workflow as JSON |
| `workflow` | Print the template or schema, validate a file, or install a workflow |
| `check` | Check a planned run without extracting the document or calling a model |
| `run` | Run one workflow |
| `batch` | Run a workflow on every document in a folder |
| `engines` | Check, install, repair, or remove the optional PDF parser |
| `models` | List, download, check, or remove local models, and set up the engine that runs them |
| `project status` | Show where a project folder's paper stands and which tables and figures aren't current |
| `project checks` | List the checks in **Overview → Checks**, each holding or needing a look |
| `project map` | List each table and figure with the script line that writes it |

`pipeline-cli help <COMMAND>` lists every option. A value can follow its option
after a space or an equals sign: `--out report.md` or `--out=report.md`.
Commands that accept `--json` print structured output for scripts.

## Choose inputs

A single document can be a PDF, DOCX, TeX, Markdown, or plain-text file. For a
folder, say how to read it:

```bash
pipeline-cli run \
  --input /path/to/latex-project \
  --interpret-as latex-project

pipeline-cli run \
  --workflow /path/to/source-review.json \
  --input /path/to/repository \
  --interpret-as source-tree
```

`--interpret-as` accepts `document`, `latex-project`, or `source-tree`. The
workflow must support that input. Leave out `--input` for workflows that don't
need a document.

Use `--attach` once per [optional document or folder](reviews.md#add-optional-documents).
For example, to review a paper with its appendix and code, run

```bash
pipeline-cli run --input paper.tex --attach appendix.pdf --attach replication/
```

`check` accepts the same options. With `batch`, every review gets the same
references. If an attached file is in the batch folder, Pipeline skips it
when deciding which documents to review.

A custom workflow can declare variables and extra named inputs. Pass each one
with the key the workflow declares:

```bash
pipeline-cli run \
  --workflow /path/to/custom-review.json \
  --input /path/to/paper.pdf \
  --var journal=AER \
  --var audience=editor \
  --extra-input appendix=/path/to/appendix.pdf
```

A folder input takes a folder path. After you add **Paper and Code Check**
from the gallery, this compares a paper with its replication package:

```bash
pipeline-cli run \
  --profile paper-and-code-check \
  --input /path/to/paper.tex \
  --extra-input code=/path/to/replication-package \
  --out /path/to/report.md
```

## Check before you run

`check` confirms the workflow, input files, variables, connections, and parser
are ready. It doesn't call a model or extract the document. It also prints a
rough range of model calls and, for API connections, the cost at list price.
For a folder, it notes any files too large for the review's private copy.

Pass the same model and limit options you will use with `run` or `batch`:

```bash
pipeline-cli check --input paper.pdf --model chatgpt --max-calls 8 --json
```

Add `--json` to see the planned stages, the workflow's fingerprint, the most steps and provider calls the run can use, and the usage
estimate with the review limits that apply.

PDF inputs need:

- `pdftotext` and a working connection for **Your model**;
- `pdftotext` for **Text layer**; and
- the installed parser for **Full Parser**.

TeX and DOCX files don't need PDF tools. If something required is missing, the
run stops before extraction or any model call.

## Run a batch

`batch` reads the PDF, TeX, DOCX, and PowerPoint (`.pptx`) files directly inside
one folder. It skips hidden files and subfolders, lists the files it found, and
runs them one at a time:

```bash
pipeline-cli batch \
  --profile auto-paper-review \
  --input-dir /path/to/papers \
  --out-dir /path/to/reports
```

Each result is saved in your run history. `--out-dir` also writes a Markdown
report for each file. Pipeline checks for clashing output names before it
starts, and `--force` replaces existing files.

A failed file doesn't stop the rest of the batch. If you start a review in the
app meanwhile, the batch waits for it before its next file. The command exits with a
failure status if any file fails. The batch keeps the workflow and settings it
started with, even if you change them in the app.

## Limit cost, calls, or time

`run`, `check`, and `batch` accept `--model` to choose the review model for that
command, in the form `PROVIDER[:MODEL[:THINKING]]`:

```bash
pipeline-cli run --input paper.pdf --model claude:claude-opus-5-5:max
```

`PROVIDER` is `claude`, `chatgpt`, `gemini`, or `local`. Leave `MODEL` empty to
let the provider choose. Every call that follows your default model uses the
review model: orientation, parallel and sequential steps, combining results,
reading PDFs with a model, and revision comparison. Stages that **Settings → Reviews → Review
models** assigns to another model, and steps the workflow assigns to a
model, keep their own models. Add `--model-everywhere` to use the review model
for those too. The usage-limit backup is unchanged.

For an exact model ID containing colons, use `--model-id` with a provider-only
`--model`, and set thinking separately:

```bash
pipeline-cli run --input paper.tex --model local --model-id qwen2.5:14b --thinking high
```

The local shorthand `--model local:qwen2.5:14b` also preserves the complete
model ID. All colons after `local:` belong to the ID; use `--thinking` for its
thinking level. Cloud providers retain the `PROVIDER:MODEL:THINKING` shorthand.

Use `--author-note` to share priorities with every review agent:

```bash
pipeline-cli run --input paper.pdf --author-note "Focus on the model assumptions"
```

`check` and `batch` accept the same note. A batch uses it for each document.
Notes are limited to 4,000 characters, saved with the run, and excluded from
exported workflows. See the [review guide](reviews.md) for their scope and reuse.

`run`, `check`, and `batch` accept `--max-cost <USD>`, `--max-calls <N>`, and
`--max-minutes <N>`:

```bash
pipeline-cli run --input paper.pdf --max-cost 2 --max-minutes 30
```

These replace **Settings → Reviews → Review limits** for that command. In a
batch, they apply to each document. When a limit is reached:

- model calls already running finish;
- the remaining steps are marked as stopped at the limit;
- the partial report is saved; and
- the command exits with a failure status.

The cost limit counts API calls at list prices. Subscription calls count
toward the call and time limits. Limits include model extraction, orientation,
review steps, and revision comparison. A limit reached during document
preparation saves a partial outcome explaining what could not finish.

## Create and share workflows

The CLI and the app use the same JSON format. A workflow holds its steps,
prompts, dependencies, inputs, variables, tools, and output settings. It never
holds account credentials.

List or export a saved workflow:

```bash
pipeline-cli profiles
pipeline-cli profiles --json
pipeline-cli profiles show auto-paper-review
```

Start a new one from the template, and look up fields in the schema:

```bash
pipeline-cli workflow template
pipeline-cli workflow schema
pipeline-cli workflow validate /path/to/workflow.json --json
```

Validation reports unknown fields, broken dependencies, unsupported
connections or tools, and file access the workflow isn't allowed. A workflow
also needs at least one enabled step set to Sequential, which writes the
report. Older
exports are converted to the current format, version 11, and read what they
read when imported in the app. Validation also warns about a step that reads
nothing from the run.

A named product may set `required` to `true` if the workflow must deliver it.
By default a conditional named product may be absent when its producer skips.
A declared primary report or findings product must be delivered. An empty
findings array counts as a delivered product.

### Give a step the document

Each step chooses which forms of the main document it can read. Add a `primary`
selector to the step's `context.include` list, and name the parts in `parts`:

```json
"context": {"include": [{"kind": "primary", "parts": ["text", "visuals"]}]}
```

| Part | What the step can read |
| --- | --- |
| `text` | The extracted text |
| `structure` | An index of equations, tables, figures, and captions |
| `visuals` | Page images and figures |
| `source` | The original file or folder you selected |

By default, a model step with any `primary` part can read the files supplied
with `--attach`. Set `context.attachments` to `false` to withhold them or
`true` to give the step access even when it reads no part of the primary
input. The workflow stores only that choice. If no files are supplied, the
step runs with its other inputs.

### Add a Pipeline check

A step with `"kind": "analyzer"` runs a [Pipeline check](reviews.md#pipeline-checks)
instead of a model call. It names the check and its version:

```json
"analyzer": {"id": "reference_audit", "version": 1, "options": {"network": true}}
```

Set its `prompt` to an empty string. Such a step can't set a provider, model,
effort, output schema, or fan-out (repeating the step over a list of files).
The checks are `reference_audit`, with the options `network`,
`check_retractions`, and `max_references`, and `replication_static`, with the
option `max_files`. Paper and Code Check uses three more: `paper_code_map`,
`paper_code_plan`, and `paper_code_report`. The first two take `code_input`,
the key of the folder input that holds the code, `code` by default. Pipeline
1.1.1 and earlier reject a workflow with an analyzer step.

### Run or install a workflow file

Use a file without installing it:

```bash
pipeline-cli check \
  --workflow /path/to/workflow.json \
  --input /path/to/paper.pdf \
  --json

pipeline-cli run \
  --workflow /path/to/workflow.json \
  --input /path/to/paper.pdf \
  --out /path/to/review.md
```

`--workflow` works with `check`, `run`, and `batch`, but not together with
`--profile`. `--workflow -` reads the JSON from standard input, up to 10 MB.
Running from a file doesn't save it or change the app's selected workflow.

To add it to your saved workflows:

```bash
pipeline-cli workflow install /path/to/workflow.json --json
```

Installing gives the workflow a new ID, so it never replaces an existing one.
Every run saves the workflow it used in `context/workflow.json`, with its
SHA-256 fingerprint in `manifest.json`. You can see what ran even after you
edit the original.

The repository includes a `pipeline-workflow` skill for Codex and Claude that
creates workflows from a plain request, using the template, schema,
validation, and run check. See
[the skill instructions](skills/pipeline-workflow/SKILL.md).

## Check a project folder

`project` reads a project folder the way the project **Overview** does. A
coding assistant in a terminal, or a CI job, can ask it:

- which tables and figures are behind their script or data;
- which checks need a look; and
- which script line writes each table and figure.

```bash
pipeline-cli project status
pipeline-cli project checks ~/papers/returns
pipeline-cli project map --root paper/main.tex
```

| Command | What it prints |
| --- | --- |
| `project status` | The paper's main file, when it was last built, its pages and words, and each table or figure that isn't current, with its state and the script line that writes it |
| `project checks` | The checks in **Overview → Checks**, each marked **Holds** or **Needs a look**, with the file and line behind it |
| `project map` | Each table and figure, the script line that writes it, how that line was matched, and the files that script reads |

The folder is the current one unless you name another. Pipeline picks the
paper's main file from the files alone, without the project's settings. To use
another, name it with `--root`, from the folder or from where you are.

All three accept `--json`. `project map` also prints the two Markdown texts
the app writes:

- `--format markdown` prints the **List of tables and programs** for a
  replication README.
- `--agents` prints the block **Write a map for coding assistants** writes,
  with its marker comments, ready for `AGENTS.md`.

The states and checks use the words in
[What Pipeline reads from the folder](projects.md#what-pipeline-reads-from-the-folder)
and [Checks](projects.md#checks). Nothing is run, no model is called, and
nothing is written to the folder or to Pipeline's data. The commands need no
Pipeline data, so they work on a computer where the app has never run.

Pipeline compares times, not contents. In a new clone, as on a CI runner, it
compares each file's last commit. A table committed before the last change to
its script is **Not compared**, not behind: it may have been made again with the
same result, and Git keeps no record of that. A shallow clone holds only its newest commit,
so fetch the full history before you compare, as in the example below.

**Numbers in the text** compares each table with the earlier versions the app
keeps for a project. When no project on this computer uses the folder, as on a
CI runner, that check is left out and the output says so.

`project checks` exits with status `3` when at least one check needs a look.
This includes a folder where Pipeline skipped possible manuscripts and
could not read any paper. The check lists the files and why it skipped them.
Use `--root` to require a particular manuscript. Add `--no-fail` to exit
with `0` whenever the folder and any required manuscript could be read.

### Fail a pull request when a check needs a look

This GitHub Actions workflow runs the checks on each pull request. It takes
`pipeline-cli` from the latest Linux release.

```yaml
name: Project checks
on: pull_request

jobs:
  checks:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
        with:
          fetch-depth: 0
      - name: Get pipeline-cli
        env:
          GH_TOKEN: ${{ github.token }}
        run: |
          cd "$RUNNER_TEMP"
          gh release download --repo mdroste/pipeline \
            --pattern 'Pipeline-*-Linux.AppImage' --output Pipeline.AppImage
          chmod +x Pipeline.AppImage
          ./Pipeline.AppImage --appimage-extract > /dev/null
          echo "$RUNNER_TEMP/squashfs-root/usr/bin" >> "$GITHUB_PATH"
      - name: Check the project
        run: pipeline-cli project checks
```

`fetch-depth: 0` gives Pipeline the commit times it compares. The job log
shows each check and the file and line behind it. To see the checks without
failing the job, use `pipeline-cli project checks --no-fail`.

## Install the optional PDF parser

```bash
pipeline-cli engines status
pipeline-cli engines status --json
pipeline-cli engines install paddle
pipeline-cli engines install paddle-gpu
```

The Full Parser download is about 2.9 GB and takes about 3.8 GB once
installed. The CLI uses the same verified downloads as Settings. Progress goes
to standard error. Press Ctrl+C to cancel the install.

To remove it:

```bash
pipeline-cli engines uninstall paddle --yes
```

This deletes the parser from `~/.pipeline/native/`. Your saved runs and any
Python on your system stay as they are.

## Manage local models

These commands share their models with **Settings → Models → Local models**:

```bash
pipeline-cli models
pipeline-cli models setup
pipeline-cli models install Qwen/Qwen3-8B-GGUF
pipeline-cli models check pipeline::Qwen/Qwen3-8B-GGUF/Qwen3-8B-Q4_K_M
```

`models` lists what is on this computer, with the name to give `--model-id`. Add
`--json` for a script. `setup` downloads the engine that runs models without another
app, on a Mac with Apple silicon or on Linux. `install` downloads the version Pipeline
suggests for your computer, or the one you name after the model, such as `Q8_0`.
`check` tries a model on finding a fact, using a tool, and keeping a format.

To delete a model Pipeline downloaded, name the model and its version:

```bash
pipeline-cli models remove Qwen/Qwen3-8B-GGUF Q4_K_M --yes
```

If the same name and version match both an installed model and an update,
the command leaves both in place. To stop just the update, choose **Cancel**
next to its download in the app.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Finished, or the planned run is ready |
| `1` | A missing dependency, a failed run, a failed report write, a parser problem, a failed file in a batch, or a workflow that `workflow validate` or `workflow install` rejects |
| `2` | Invalid command or input, found before anything ran |
| `3` | `project checks` read the folder, and at least one check needs a look |
| `130` | You interrupted a review, an install, or a model check |

## Running alongside the app

The CLI and the app share settings, workflows, parsers, and run history, so
only one of them runs reviews at a time. If the app is running a review, batch,
or automation, the CLI says the run lock is taken. Wait for that work to
finish or stop it, then try again.
