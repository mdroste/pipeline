//! Exact command help text for the Pipeline CLI.

pub(super) const MAIN_HELP: &str = "\
Pipeline CLI

USAGE:
  pipeline-cli run [OPTIONS]
  pipeline-cli check [OPTIONS]
  pipeline-cli batch --input-dir <DIR> [OPTIONS]
  pipeline-cli workflow <schema|template|validate|install> ...
  pipeline-cli profiles [--json]
  pipeline-cli profiles show <ID>
  pipeline-cli engines [status] [--json]
  pipeline-cli engines install paddle
  pipeline-cli engines uninstall paddle --yes
  pipeline-cli models [list] [--json]
  pipeline-cli models <setup|install|remove|check> ...
  pipeline-cli project <status|checks|map> [FOLDER] [OPTIONS]

COMMANDS:
  run       Run one workflow
  check     Check dependencies for one prospective run
  batch     Run one workflow over each supported document in a folder
  workflow  Author, validate, or explicitly install portable workflow JSON
  profiles  List or inspect installed workflows
  engines   Inspect or manage the PaddleOCR-VL Full Parser bundle
  models    List local models, or download and check them
  project   Read a project folder: what is behind, its checks, and its map
  help      Show help for Pipeline or one command

Run `pipeline-cli help <COMMAND>` for command-specific help.
The CLI shares settings, profiles, and run history with the app. Every run is
saved in your research data folder, ~/.pipeline/ by default.
";

pub(super) const RUN_HELP: &str = "\
Run one Pipeline workflow

USAGE:
  pipeline-cli run [--input <PATH>] [--interpret-as <KIND>]
                       [--profile <ID> | --workflow <FILE|->]
                       [--var <KEY=VALUE>]... [--attach <PATH>]...
                       [--extra-input <KEY=PATH>]... [--out <FILE>] [--force]
                       [--max-cost <USD>] [--max-calls <N>] [--max-minutes <N>]
                       [--model <PROVIDER[:MODEL[:THINKING]]>] [--model-everywhere]

OPTIONS:
  -i, --input <PATH>          Primary document or folder. Omit only for a
                              workflow configured with no primary input.
      --interpret-as <KIND>   document, latex-project, or source-tree.
  -p, --profile <ID>          Workflow for this run. Does not change the
                              desktop app's active workflow.
  -w, --workflow <FILE|->     Portable workflow JSON file, or '-' for stdin.
                              Runs ephemerally and is not installed.
      --author-note <TEXT>    Author priorities shared with every review agent
                              (up to 4,000 characters).
      --var <KEY=VALUE>       Workflow variable; repeat for multiple values.
      --attach <PATH>         Optional document or folder for context.
                              Repeat for each attachment.
      --extra-input <KEY=PATH>
                              Named input; repeat for multiple inputs.
  -o, --out <FILE>            Write Markdown to FILE instead of stdout.
      --force                 Replace an existing --out file.
      --max-cost <USD>        Stop starting new calls once estimated direct-API
                              spend reaches USD (API list prices). 0 = no limit.
      --max-calls <N>         Stop starting new calls after N model calls.
      --max-minutes <N>       Stop starting new calls after N minutes.
      --model <PROVIDER[:MODEL[:THINKING]]>
                              Review model for this run, for example
                              claude:claude-opus-5-5:max or chatgpt. Calls that
                              follow the default model use it; an empty MODEL
                              lets the provider choose. For local models,
                              colons belong to the ID: local:qwen2.5:14b.
                              Use --thinking for their thinking level.
      --model-id <ID>         Exact model ID, including colons; use with
                              --model <PROVIDER> instead of an inline ID.
      --thinking <LEVEL>      Thinking level; use this for tagged local models.
      --model-everywhere      Also use --model for stages Settings assigns to
                              another model and for steps the workflow pins.
  -h, --help                  Show this help.

Progress goes to stderr. A non-zero exit status indicates invalid arguments,
failed preflight, interruption, or one or more failed workflow steps.
";

pub(super) const BATCH_HELP: &str = "\
Run one Pipeline workflow over a folder of documents

USAGE:
  pipeline-cli batch --input-dir <DIR> [--profile <ID> | --workflow <FILE|->]
                     [--var <KEY=VALUE>]... [--attach <PATH>]...
                     [--extra-input <KEY=PATH>]... [--out-dir <DIR>] [--force]
                     [--max-cost <USD>] [--max-calls <N>] [--max-minutes <N>]
                     [--model <PROVIDER[:MODEL[:THINKING]]>] [--model-everywhere]

OPTIONS:
  -i, --input-dir <DIR>       Folder containing PDF, TeX, DOCX, or PPTX inputs.
  -p, --profile <ID>          Workflow for this batch. Does not change the
                              desktop app's active workflow.
  -w, --workflow <FILE|->     Portable workflow JSON file, or '-' for stdin.
      --author-note <TEXT>    Author priorities shared with every review agent
                              (up to 4,000 characters).
      --var <KEY=VALUE>       Workflow variable; repeat for multiple values.
      --attach <PATH>         Optional document or folder shared by every run.
                              Repeat for each attachment.
      --extra-input <KEY=PATH>
                              Named input shared by every run; repeatable.
  -o, --out-dir <DIR>         Also write each Markdown report to DIR.
      --force                 Replace existing reports in --out-dir.
      --max-cost <USD>        Stop starting new calls once estimated direct-API
                              spend reaches USD (API list prices). 0 = no limit.
      --max-calls <N>         Stop starting new calls after N model calls.
      --max-minutes <N>       Stop starting new calls after N minutes.
      --model <PROVIDER[:MODEL[:THINKING]]>
                              Review model for this run, for example
                              claude:claude-opus-5-5:max or chatgpt. Calls that
                              follow the default model use it; an empty MODEL
                              lets the provider choose. For local models,
                              colons belong to the ID: local:qwen2.5:14b.
                              Use --thinking for their thinking level.
      --model-id <ID>         Exact model ID, including colons; use with
                              --model <PROVIDER> instead of an inline ID.
      --thinking <LEVEL>      Thinking level; use this for tagged local models.
      --model-everywhere      Also use --model for stages Settings assigns to
                              another model and for steps the workflow pins.
  -h, --help                  Show this help.

Folder discovery is non-recursive and skips hidden files. Every run is also
saved in your research data folder, under ~/.pipeline/runs/ by default. Limits
apply to each document's run and override Settings for this batch only.
";

pub(super) const CHECK_HELP: &str = "\
Check dependencies for one prospective Pipeline run

USAGE:
  pipeline-cli check [--input <PATH>] [--interpret-as <KIND>]
                     [--profile <ID> | --workflow <FILE|->]
                     [--var <KEY=VALUE>]... [--attach <PATH>]...
                     [--extra-input <KEY=PATH>]... [--json]

OPTIONS:
  -i, --input <PATH>          Primary document or folder. For a PDF, this
                              checks the workflow's selected PDF parser.
      --interpret-as <KIND>   document, latex-project, or source-tree.
  -p, --profile <ID>          Workflow to check without changing the desktop
                              app's active workflow.
  -w, --workflow <FILE|->     Portable workflow JSON file, or '-' for stdin.
      --author-note <TEXT>    Author priorities shared with every review agent
                              (up to 4,000 characters).
      --var <KEY=VALUE>       Workflow variable; repeatable.
      --attach <PATH>         Optional document or folder for context.
                              Repeat for each attachment.
      --extra-input <KEY=PATH>
                              Named input; repeatable. Named PDFs also trigger
                              the selected PDF-parser dependency check.
      --model <PROVIDER[:MODEL[:THINKING]]>
                              Review model to check, as for run and batch.
      --model-id <ID>         Exact model ID; requires --model <PROVIDER>.
      --thinking <LEVEL>      Thinking level; requires --model.
      --model-everywhere      Override Settings stage choices and workflow pins.
      --max-cost <USD>        Per-review API cost limit (0 means no limit).
      --max-calls <N>         Per-review model-call limit (0 means no limit).
      --max-minutes <N>       Per-review time limit (0 means no limit).
      --json                  Print the complete dependency report as JSON.
  -h, --help                  Show this help.

No extraction or model call is made. With --json, output includes the
normalized workflow hash, scheduler waves, work bounds, and dependencies.
Exit status 0 means the exact run is
ready; exit status 1 means one or more required dependencies are unavailable.
";

pub(super) const WORKFLOW_HELP: &str = "\
Author and use portable Pipeline workflow JSON

USAGE:
  pipeline-cli workflow schema
  pipeline-cli workflow template
  pipeline-cli workflow validate <FILE|-> [--json]
  pipeline-cli workflow install <FILE|-> [--json]

COMMANDS:
  schema    Print the current JSON Schema.
  template  Print a small valid workflow agents can modify.
  validate  Strictly parse and semantically validate without installing.
  install   Validate, then save as a new installed profile.

Unknown fields are rejected. '-' reads at most 10 MB of UTF-8 JSON from
stdin. `run`, `check`, and `batch` use --workflow ephemerally; only this
explicit install command changes the profile store.
";

pub(super) const PROFILES_HELP: &str = "\
List or inspect Pipeline workflows

USAGE:
  pipeline-cli profiles [--json]
  pipeline-cli profiles show <ID>

OPTIONS:
      --json  Print the profile-summary list as JSON.
  -h, --help  Show this help.

The active desktop workflow is marked with `*` in the human-readable list.
`profiles show` prints the workflow's current export JSON.
";

pub(super) const ENGINES_HELP: &str = "\
Inspect or manage Pipeline's local PaddleOCR-VL Full Parser bundle

USAGE:
  pipeline-cli engines [status] [--json]
  pipeline-cli engines install paddle
  pipeline-cli engines uninstall paddle --yes

COMMANDS:
  status      Show availability, installation state, version, and disk usage.
  install     Install or repair the checksum-pinned managed bundle.
  uninstall   Remove both app-owned Paddle bundle roots. Requires --yes.

`paddle` is an alias for the registry ID `paddleocr-vl-parser`. Installation
downloads roughly 2.9 GB and requires roughly 3.8 GB after installation. All
files remain under ~/.pipeline/native/; no system Python, pip, Conda, Docker,
or llama.cpp installation is used.

On Windows, `paddle-gpu` adds graphics card recognition to an installed parser.
It downloads roughly 1.9 GB and uses the Vulkan build included with Pipeline.
";

pub(super) const MODELS_HELP: &str = "\
List the local models on this computer, or manage Pipeline's own

USAGE:
  pipeline-cli models [list] [--json]
  pipeline-cli models setup
  pipeline-cli models install <PUBLISHER/MODEL> [VERSION]
  pipeline-cli models remove <PUBLISHER/MODEL> <VERSION> --yes
  pipeline-cli models check <NAME>

COMMANDS:
  list      Models from Ollama, LM Studio, the shared Hugging Face folder, and
            Pipeline's own engine, by the name to pass to --model local:NAME.
  setup     Download the engine that runs models without another app. macOS on
            Apple silicon and Linux only.
  install   Download a model from Hugging Face into the shared folder. Without a
            VERSION, takes the one suggested for this computer. A link works too.
  remove    Delete a model Pipeline downloaded. Requires --yes.
  check     Try a model on finding a fact, using a tool, and keeping a format.
";

pub(super) const PROJECT_HELP: &str = "\
Read what the project Overview knows about a folder

USAGE:
  pipeline-cli project status [FOLDER] [--root <FILE>] [--json]
  pipeline-cli project checks [FOLDER] [--root <FILE>] [--json] [--no-fail]
  pipeline-cli project map [FOLDER] [--root <FILE>]
                           [--json | --format <text|markdown> | --agents]

COMMANDS:
  status  The paper's main file, when it was last built, its pages and words,
          and each table or figure that is not current, with its state and
          the script line that writes it.
  checks  The checks on the Overview's Checks page. Each holds or needs a
          look, with the file and line behind it.
  map     Each table and figure with the script line that writes it, how it
          was matched, and the data that script reads.

OPTIONS:
      FOLDER             The project folder. Defaults to the current folder.
      --root <FILE>      The paper's main file, when Pipeline should not pick.
      --json             Print structured output.
      --no-fail          checks: exit 0 even when a check needs a look.
      --format <FORMAT>  map: text, or markdown for the README's list of
                         tables and programs.
      --agents           map: print the block for AGENTS.md that Write a map
                         for coding assistants writes.
  -h, --help             Show this help.

Nothing is run, no model is called, and nothing is written. The folder is read
as it is now, with Git commit times for files that are committed. Exit status
3 means `checks` read the folder and at least one check needs a look.
";
