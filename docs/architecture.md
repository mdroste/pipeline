# Architecture

This page is for contributors. It explains how Pipeline fits together and which
rules hold across modules. Each module's header comment carries its own
details.

## What Pipeline is made of

Pipeline is a Tauri desktop app with three parts:

- **Rust backend** in `gui/src-tauri/src/`. It owns processes, files,
  credentials, and saved data. The crate builds the `pipeline_gui_lib` library
  and two binaries, `pipeline-gui` and `pipeline-cli`.
- **React and TypeScript frontend** in `gui/src/`. It owns presentation and
  interactive state. It calls Tauri commands and listens for events, mostly
  through typed clients in `gui/src/lib/`. Put new calls in the client for their
  feature.
- **Headless CLI** in `gui/src-tauri/src/bin/cli.rs`. It runs the review
  engine without a window, and reads a project folder's map for a terminal
  or a CI job. See the [CLI guide](cli.md).

`lib.rs` sets up Tauri and registers every command. Engine code reports
progress through the `EventBus` in `emit.rs`, so it runs the same way under the
window and the CLI. The CLI's code is in the library, in `cli.rs` and `cli/`,
because the Tauri bundler treats each folder under `src/bin/` as another binary.

`pipeline-cli project` reads a folder with no project behind it, so it works
on a machine with no Pipeline data. `workbench/project/folder_map.rs` lists
the folder and hands it to `map::read_listing`, the reader the app uses for a
project, so both see the same files, times and paper formats. It reads no
project settings, so a project's ignored paths and build configuration don't
apply. It writes nothing. When a project in the store has the folder attached,
it reads that project's kept table readings and dismissals, opening the
database read-only. The README table and the `AGENTS.md` block are written in
TypeScript for the app and in `cli/project_markdown.rs` for the CLI. Both are
held to `gui/tests/fixtures/project-map/cli-outputs-v1.json`.

## Names in the app and in the code

The code uses implementation names that differ from the app's. Don't rename
commands, stored fields, or tables to match the app.

| In the app | In the code |
| --- | --- |
| Project | A workspace (`Workspace`, `workspace_id`) in the `workbench` store; files and records in `workbench/project/` |
| Conversation | A session (`sessions` table), linked to a native or app-owned thread through `session_bindings` |
| Review | A run of a workflow (`runs/`) |
| Workflow | Also called a profile or pipeline (`pipeline_config/`) |
| Collection of reviews | A review project (`projects/`): finished reviews grouped by document |
| A project's working copy for an edit | A project task (`workbench/project/tasks/`), not a step of an automation |
| Backup, project package | `.pwrx` in `workbench/release/archive/`, and `.pwex` in `workbench/release/exchange/` |
| Automation | A task chain (`orchestration/`); a research automation is a mission, and research discovery is self-discovery |
| Assistant instructions | The harness: presets, modules, and tools resolved for each turn (`presets` table); **Assistant settings** calls a preset an assistant profile |
| About you | The researcher (`researcher.rs`): plain files in `researcher/` inside the research data folder |

Code and comments also call the conversation subsystem Workspace and the
review subsystem Workflows. Use the app's nouns in UI text and user guides.

## Three subsystems and what they share

Each subsystem owns its store, processes, and cancellation.

- **Conversations** (`workbench/`): persistent subscription or API
  conversations with optional research tools.
- **Reviews** (`pipeline/`, `commands/`, `runs/`, `pipeline_config/`): saved
  dependency graphs of isolated model calls.
- **Automations** (`orchestration/`): delayed, recurring, or multi-step work
  that calls the other two through adapters and copies their results.

They share the Tauri shell, stateless utilities such as `safety.rs` and public HTTP retrieval in `public_web.rs`, the Codex
protocol code in `agent_runtime/codex/`, and the Claude subscription check in
`agent_runtime/claude.rs`. One ChatGPT account in
`agent_runtime/codex/chatgpt/` serves both runtimes. Pipeline signs in as its own
app with Sign in with ChatGPT and keeps the refresh token. Each Codex process
runs Pipeline's credential command for a one-hour access token, so a renewal
needs no restart and no token reaches the environment of a model's commands.
Codex's own web search refuses this sign-in, so both runtimes offer a tool that
asks OpenAI's hosted search instead (`chatgpt/web.rs`,
`agent_runtime/api/hosted_search.rs`). OpenAI API connections use the same request
code with their own key (`workbench/web.rs`, `pipeline/api_common/web.rs`).
Connections whose provider gives Pipeline no search look for papers in OpenAlex.

Device connection settings supply independently resolved API credentials to
each runtime. Conversations never read Review run snapshots. The runtimes never
share stores, run state, process registries, cancellation, or writable artifact roots. Results cross between subsystems
only as copies.

- Automations go through the owning adapter: `commands/orchestration.rs` for
  reviews, and `workbench/tasks.rs`, `workbench/missions.rs`, or
  `workbench/discovery.rs` for conversations.
- What happens in a project reaches automations the other way, as a copied
  notice: a finished build or run, files a folder check found changed, or
  commits a fetch or pull brought in. `workbench/project/events.rs` sends each
  one through `orchestration/project_events.rs`. Sending never waits and reads
  nothing back. With no coordinator, or a full queue, the notice is dropped.
  For a project an automation follows for files, the coordinator also asks
  Workspace for that folder check every 30 seconds. It skips a project that is
  busy, reads no online-only file, and saves nothing when nothing changed.
- Keep recipes, harness modules, workflows, and task chains separate.
- Avoid `utils.rs` files, service locators, and shared runners with many flags.

## Connections and provider code

`connections/` translates saved choices into a connection and model. Reviews
supply the settings captured at run start. Conversations supply current device
settings at the start of a turn. The shared code does not read run state.

A model that Ollama or LM Studio runs on this computer is saved as `ollama::name`
or `lmstudio::name`, and a plain name belongs to the typed-in server.
`local_models/app_routes.rs` turns the name into an address for both runtimes, and
the saved key goes only to the typed-in server. `local_models/` reads other apps'
folders without changing them. The model Pipeline has LM Studio load is held by the
calls using it, from either runtime, and unloaded when none are.

On macOS with Apple silicon and Linux, `local_models/engine.rs` can also run a model
itself, saved as `pipeline::publisher/model/file`. Loading is the riskiest thing
Pipeline does to a computer, so every load goes through its memory check, and nothing
else may start that engine. Reviews and Conversations hold separate claims on the one
loaded model. A file lock covers startup through shutdown, including recovery
of a server left behind by a previous process. The PDF parser asks for room
first (`engine::make_room`). Downloads (`library.rs`) go in the shared Hugging
Face folder. One process runs the download queue at a time. Other processes
can read the library and merge updates under a separate lock. Each download
has its own ID and partial files. Cleanup checks which files Pipeline created, whether they
changed and whether another snapshot still needs the data.

A model on this computer answers one review call at a time, in a line of its own
that uses none of the app's model-call slots (`model_calls.rs`). Its requests start
with a fixed instruction and the shared document, and everything that differs
between steps follows (`pipeline/api_local.rs`), because a local server reuses only
an identical beginning. Keep it that way: one changed word before the document
makes every reviewer read it again.

`model_catalog/` discovers models through shared API clients, independent CLI
probes, or the app's ChatGPT account. Catalogs remain tied to their connection.
Model information distinguishes supported, unsupported, and unknown options;
it does not grant access to files or the internet. `model-policy.json` names
each API tier by a family pattern, and `model_catalog/tiers.rs` fills it with
the newest listed model that fits. It also holds list prices, which
`model_catalog/pricing.rs` reads.

`agent_runtime/api/` owns HTTP and provider message formats. Each caller keeps
its own request limits, tools, retry decisions, logs, and cancellation. Reviews
continue through `pipeline/call.rs`; Conversations keep their turn journal.
Automations invoke those same runtime entry points.

`gui/connections.json` supplies connection names and saved IDs to both Rust
and TypeScript. Existing settings, workflow fields, and IPC names retain their
meaning.

## Where code lives

The repository root holds `gui/` (the React app in `gui/src/`, the Rust crate
and CLI in `gui/src-tauri/`), `docs/`, `scripts/` for checks and release
tooling, and `.github/` for CI and community files. Inside the crate,
`prompts/` and `model-policy.json` are compiled into the app, `codex-protocol/`
holds the pinned schema reference, and `tests/fixtures/` holds test inputs.

Paths are relative to `gui/src-tauri/src/` unless they start with `gui/`.
Each module's header comment has the details.

| Path | Owns |
| --- | --- |
| `commands/` | Review commands for launch, rerun, queue, and export |
| `commands/run/execute.rs` | Running a planned review and saving its report, for new reviews and reruns |
| `commands/run/extraction.rs` | Capturing the chosen inputs and reading their text, before a review is planned |
| `commands/run_queue.rs`, `commands/run_queue/` | The reviews waiting and running, their responses, and what is restored after a restart |
| `commands/orchestration.rs` | Reviews that an automation runs |
| `commands/local_advice.rs` | What to say before a local model starts a review |
| `commands/run_context/`, `commands/review_setup.rs` | Immutable launch snapshots, input checks, and execution previews |
| `commands/settings.rs`, `commands/profiles.rs`, `commands/maintenance.rs` | Renderer settings, workflow profiles, and app maintenance |
| `pipeline/executor/` | Workflow scheduling, step calls, fan-out, checkpoints |
| `pipeline/budget.rs`, `budget/` | A review's limits on cost, calls, and time |
| `run_scope.rs`, `review_run.rs` | What belongs to one running job: stopping it, its child processes, and its log; and what only a review adds, such as its usage and frozen settings |
| `review_run/settings.rs` | Which settings a caller gets: a review's frozen ones, or the saved ones |
| `pipeline/call.rs` | The supervised model-call boundary |
| `pipeline/call/` | A call on a local model, and what happens when a plan has run out |
| `pipeline/merge.rs`, `pipeline/merge/` | Combining the reports several models wrote for one step |
| `pipeline/correction.rs` | Asking for a corrected answer in the conversation that wrote it |
| `pipeline/structured.rs`, `pipeline/structured/` | The JSON Schema dialect a workflow may use, and the form each provider accepts |
| `pipeline/context_cache.rs` | The document shared by calls whose provider can reuse it |
| `pipeline/analyzers.rs`, `pipeline/analyzers/` | Checks that run without a model: references, prose, quotations, and code |
| `pipeline/editorial.rs`, `pipeline/editorial/` | Deslopify: its contracts with the model, one folder for each version that saved workflows use |
| `model_calls.rs` | The app-wide limit on review calls and Automation turns |
| `pipeline/providers.rs` | Review provider dispatch |
| `pipeline/api_*.rs`, `pipeline/api_common/` | Review API tools and retries; `api_common/loops/` has one tool loop for each message format |
| `pipeline/claude/`, `pipeline/codex.rs` | Review calls through Claude Code, and through one `codex exec` process each |
| `pipeline/cli_paths.rs`, `pipeline/cli_session.rs` | What the command-line adapters share: paths, and warmed sessions |
| `connections/` | What a saved choice means: its connection, model, and options |
| `model_catalog/` | Which models there are. `listing.rs` and `discovery.rs` ask for them, `cache.rs` keeps the answers, `policy.rs` and `tiers.rs` fill the tiers, `resolution.rs` settles a choice, and `connection.rs` gives a request its address and key |
| `local_models/` | Models other apps downloaded, starting those apps, LM Studio loading, Pipeline's own engine and its memory check, Hugging Face search and downloads, and which server a saved local name reaches |
| `local_models/server.rs`, `app_routes.rs`, `facts.rs` | What a local server is, the model apps found on this computer, and what each of their models can do |
| `agent_runtime/api/`, `agent_runtime/api/wire/` | API request and response formats, streaming, and tool-result encoding |
| `http_client.rs`, `http_client/api.rs` | Where every HTTP client starts, and the ones that carry keys to a model API |
| `agent_runtime/events.rs`, `connections/models.rs` | App event and model records |
| `agent_runtime/process.rs`, `agent_runtime/io.rs` | Process construction and limited output reads |
| `gui/connections.json` | Connection names and saved IDs shared by Rust and TypeScript |
| `pipeline/api_common/web.rs` | Review host search tools, per-call budgets, and web execution deadlines |
| `public_web.rs`, `public_web/` | Stateless public HTTP retrieval, OpenAlex paper search, and the result format every search returns, shared by both runtimes |
| `pangram.rs`, `pangram/` | Pangram Check: the researcher's encrypted API key, the text a check sends and its price, one receipt for each approved check, and Pangram's labels placed on the document. The module header has the rules on approval and on who may see a result |
| `scholarly.rs`, `scholarly/` | OpenAlex and arXiv request addresses and parsers for Dashboard, Automations, and paper search, plus the shared arXiv request pacing; callers fetch through their own clients |
| `pipeline/codex_server/` | Review connection to the Codex app server |
| `latex_text.rs` | LaTeX as text: comments, file names, figures, and tables |
| `pipeline/extract/`, `document_bundle.rs` | Extraction and the `DocumentBundle` format |
| `pipeline/extract/exhibits.rs` | Figures and tables: captions, panels, and the page region that shows each whole |
| `runs/exhibits.rs` | The list of figures and tables in **Sources**, worked out from the saved document on each read |
| `auto_review/`, `auto_review/registry/` | Reviewer modules, local candidate retrieval, and role selection |
| `pipeline/orient/` | Document inventory, review planning, and batched discovery |
| `pipeline_config/` | Built-in Workflows, validation and migrations. `order.rs` defines the step order for execution and recovery. `run_limits.rs` counts attempts, including merge retries. |
| `runs/`, `models/` | Review storage, recovery, retention and saved records. `runs/step_paths.rs` names step folders. `runs/waves.rs` publishes and reads completion records, including separate files for large answers. |
| `findings/`, `output/` | Published findings, report artifact contracts, and rendering |
| `replication.rs`, `replication/` | The check of a replication package that needs no model |
| `projects/`, `projects/revisions.rs`, `projects/ledger.rs`, `ledger/` | Group finished reviews by document and retain revision decisions across drafts. In `ledger/`, `scan.rs` reads findings, `matching.rs` pairs them, and `edits.rs` changes one |
| `gui/src/hooks/useRevisionList.ts` | Project revision list and explicit copies of findings into unsent conversation drafts |
| `gui/src/ui/`, `gui/src/App.css` | Shared interface primitives and design tokens; `gui/src/ui/README.md` says which primitive to use, and `scripts/check-ui-contracts.mjs` ratchets code that bypasses them |
| `app_menu.rs` | The macOS menu bar and its sidebar item |
| `settings/`, `storage.rs` | Device settings and research folder choice; the header of `settings.rs` says which loader to call |
| `device_key.rs` | This computer's key, which seals API keys and sign-ins |
| `env/`, `env/command.rs`, `silent_command.rs` | The PATH, finding a program, and starting one without a console window |
| `private_temp.rs` | Temporary folders: private ones for what the app stages, and ones a conversation's commands may use |
| `safety.rs`, `safety/persist.rs`, `read_root.rs` | Bounded reads, one safe way to replace a file, and reads that stay in one folder |
| `cli.rs`, `cli/` | The `pipeline-cli` commands |
| `researcher.rs`, `researcher/` | About you: the researcher's background note, style notes, and past writing, kept as plain files beside the stores. The conversation harness reads them at the start of each turn, and `conversation_tools` reads examples for the Your writing tools; no store owns them |
| `updates.rs`, `updates/` | Update checks, their preference, and in-app install |
| `agent_runtime/codex/` | Shared Codex transport, launch, and version checks |
| `agent_runtime/codex/chatgpt/` | The shared ChatGPT account |
| `agent_runtime/claude.rs` | Claude subscription check |
| `workbench/commands.rs`, `workbench/commands/` | Workspace command handlers, one file for each subject, which call the services below |
| `workbench/error.rs`, `workbench/ids.rs` | The error every Workspace service returns, and what an identifier may look like |
| `workbench/store/restore.rs` | Reconcile an interrupted restore against the database commit and the identities and contents of the installed folders |
| `workbench/sync/` | Dropbox sync. `engine.rs` applies incoming records one at a time. `outbox.rs` uses the last inventory to queue missing revisions and publishes them in batches. |
| `workbench/store/access.rs`, `workbench/store/pool.rs` | The gate and workers that every store operation goes through, including the exclusive gate for backup and restore, and the idle database connections it reuses |
| `workbench/runtime/turns.rs`, `lease.rs`, `admission.rs`, `submission.rs` | One slot for each conversation with a running turn, the running turns the interface shows, and sending a message |
| `workbench/runtime/codex_submission.rs`, `interrupt.rs`, `control.rs`, `reconcile.rs` | A turn sent to ChatGPT, the page's Send and Stop, when a cancellation is certain, and settling how a saved turn ended |
| `workbench/runtime/local_turns.rs` | An API or Claude turn from its saved submission to its ending, Stop, and closing what a quit left open |
| `workbench/runtime_kind.rs` | Which runtime a conversation uses, and which one made a saved binding or thread name |
| `workbench/live_events.rs` | Every conversation event on its way to the window. The pieces of a reply wait up to 33 ms for each other, and any other event sends them first |
| `workbench/runtime/tool_calls.rs` | The one path a model's tool call takes in every runtime, including the wait for a research command it started |
| `workbench/store/`, `workbench/migrations/` | Private SQLite store and migrations. `session_index.rs` lists conversations, and `session_defaults.rs` says what a new one starts from |
| `workbench/store/folders.rs`, `workbench/project/folders.rs` | A project's further folders, each a workspace row under the project, the folder each conversation works in, and `@Name/path` |
| `workbench/recall.rs`, `workbench/store/recall.rs` | What an assistant may look back at in its project: other conversations and saved review findings |
| `workbench/codex/`, `workbench/codex/supervisor/` | Conversation app server supervisor and probe. In `supervisor/`, `pool.rs` holds one server for each conversation, `threads.rs` starts and reads threads, and `validation.rs` checks a request first |
| `workbench/api/` | Conversation API turns, tool execution, history, and recovery |
| `workbench/claude/` | Claude Code conversations, WSL2 transport, and the MCP bridge |
| `workbench/second.rs` | A conversation's second model: one read-only turn by another connection |
| `workbench/idea_agents.rs`, `workbench/store/discovery_roles.rs` | The helpers of a research discovery's lead, and what the store knows about its conversations |
| `workbench/tasks.rs`, `workbench/tasks/` | What automations may do with conversations: deliver files, read a turn's outcome, and hand over proposals |
| `workbench/capabilities.rs`, `conversation_tools.rs`, `web.rs` | Conversation access, receipts, and web transport error mapping |
| `workbench/host_requests.rs`, `conversation_tools/file_changes.rs` | Requests Pipeline raises itself while a turn waits, and the file changes it asks about |
| `workbench/shell.rs`, `shell/` | Commands of API and local conversations, their sandbox and network proxy. Claude Code's own sandbox settings are in `workbench/claude/shell.rs` |
| `workbench/research/` | Harness, sources, notes, evidence, tools, local jobs |
| `workbench/research/papers/`, `page_images.rs`, `blobs.rs` | Capturing, saving, and reading a paper; a page as an image; and files kept under their hash |
| `workbench/research/jobs/` | Local jobs: which are waiting or running, which copy of Pipeline owns one, and what it printed |
| `workbench/research/harness.rs`, `harness/` | What each turn is given: the conversation's settings, instructions, and access. A tool call is checked against the settings and access as they are now, without writing the instructions again |
| `workbench/research/execution/console.rs`, `gui/src/components/project-surface/ScriptWorkbench.tsx` | Files owns one temporary interpreter per project. It holds a local job slot, checks the project and live session on each command, and keeps interactive results separate from execution receipts. |
| `stata.rs` | The project map and replication checks share the Stata statement reader and estimate export pattern. Each decides which files to read and what to report |
| `workbench/project/` | Project files, working copies, edit acceptance, file browsing and viewer formats. `actions.rs` is the one way in for the interface's changes, and `locks.rs` holds the locks |
| `workbench/project/map.rs`, `map/` | The project map: a pure reading of the paper's outline, its tables and figures, the scripts that write them, staleness, prose numbers tied to table cells, theorem-like statements and their proofs (`theory.rs`), what each slide deck shows (`slides.rs`), and checks. `papers.rs` chooses the paper; LaTeX is read by `paper.rs`, with `flat.rs` for its includes and macros and `floats.rs` for its tables and figures, Quarto and R Markdown by `quarto.rs` and `markdown.rs`, and Word by `word.rs` from the parts `docx.rs` takes out, with `pictures.rs` matching stored pictures to folder files by their bytes. Word needs the byte reader `read_with_bytes` takes; `read` reads text only. `inspect.rs` binds it to a project: `inspect/listing.rs` reads the folder with its file times, `git_times.rs` asks Git for commit times, and `kept.rs` keeps earlier table readings under `project-map/` in the store's folder. Nothing is run and no model is called |
| `workbench/project/review_edits.rs`, `review_edits/` | A Review's accepted edits worked into a project's LaTeX. It matches each passage word by word and writes only the words that differ, or puts a paragraph the author rewrote in the place of the old one. It reads the result back, and leaves out what it isn't sure of. It plans and never writes; the app stages the new text as an assistant edit |
| `workbench/project/history.rs` | What Git says changed since a moment: commits by author, changed files with line counts and hunk positions, uncommitted and untracked files, and commits on the upstream branch not merged yet; and the commit log a page at a time for the Journal. It runs read-only Git with bounded output and never fetches. The Overview names the changes by section, table and figure in `src/lib/project-map/catchup.ts`. `history/earlier.rs` reads a file's copy before its last change with `git cat-file`, for **Compare with earlier copy** |
| `workbench/project/version_control/` | Researcher-directed Git: changes, commits, branches, sync, and conflicts, with the writes in `actions/`. Reads and writes stay here; no assistant or automation reaches it |
| `sha256.rs` | SHA-256 hashing of bytes, readers, and copies. Saved hashes must keep matching, so callers keep what they feed it |
| `file_stream.rs` | Token-gated `pipeline-file` delivery to viewers: range reads, headers, and the token registry. Each owner validates paths and registers its own source |
| `workbench/release/` | Backups, project packages, retention, recipes. `archive/local_state.rs` lists what never leaves a computer |
| `workbench/desk/`, `workbench/data/`, `workbench/followups.rs` | Saved research records, data files, and follow-ups and branches of a conversation. `data/dictionary.rs` reads what a Stata or Parquet file in the project declares, without its rows; the assistant's `project_read` and **Ask about this** return that dictionary in place of the file, and only the viewer pages rows |
| `orchestration/` | Automations: chains, missions, discovery |
| `orchestration/coordinator.rs`, `coordinator/` | The one coordinator, and its scheduling, completion, retries, recovery, retention, and deletion |
| `orchestration/commands.rs`, `orchestration/commands/` | The app commands of the automations |
| `orchestration/adapters/`, `orchestration/store/journal.rs` | Running one step through Workspace or Reviews, and the files that say after a restart what it did |
| `orchestration/managed.rs`, `folder_watch.rs` | Actions a mission or a discovery manages, and the folder check behind file events |
| `engines/`, `deps/` | Managed local engines and dependency checks. `engines/archives.rs` unpacks downloads and `engines/uv.rs` keeps uv |
| `gui/src/lib/` | Feature clients, transport records, and pure helpers |
| `gui/src/lib/manuscriptReferences.ts`, `gui/src/components/file-workspace/useReferenceNavigation.tsx` | Files and Editor share a bounded source index and preview. Each supplies its own file reader, draft scope, and navigation history |
| `gui/src/lib/project-overview/` | Project source selection, changes since the last visit, and related work |
| `gui/src/components/project-surface/overview/` | The one Overview page subscribes to one set of folder, status and history readers. Its sections link to the project views that hold the full lists; only the brief, build status and theory open a panel, which keeps open drafts. |
| `gui/src/hooks/workspace/` | Conversation runtime in the UI |
| [Dashboard](../gui/src/components/dashboard/DashboardPage.tsx), [external sources](../gui/src-tauri/src/dashboard.rs) | The shell combines project, conversation, Review usage, and automation summaries on demand. Writes go through the original feature. View layouts and planning dates are local to the active research folder. Settings and Dashboard share [connections](../gui/src-tauri/src/dashboard/connections.rs) scoped to the active research folder. The [account flow](../gui/src-tauri/src/dashboard/auth.rs) keeps OAuth tokens in Rust. Remembered credentials, links and project assignments are encrypted on the device. Session links and feed results stay in memory. |
| `gui/src/components/NavRail.tsx`, `nav-rail/` | Primary sidebar. Global destinations and the current project have separate sections, and every row is a place; starting work belongs to the New menu. WorkspacePage supplies project navigation through a slot and owns the save and busy checks |
| `gui/src/components/app/` | Shell services: lazy routes, the one banner place, the window's location and title, focus after navigation, and window-wide shortcuts, including Back and Forward |
| `gui/src/components/pipeline-editor/` | **Workflow designer** |
| `gui/src/components/artifact-explorer/` | A report's Sources page: the paper, figures, tables and saved files of a run. Entry: `ArtifactExplorer.tsx`, beside the folder |
| `gui/src/components/console/` | The Console drawer: session output, saved model responses and token use. Entry: `Console.tsx`, beside the folder |
| `gui/src/components/flappy/` | The model and drawing of the game. Entry: `FlappyBirdGame.tsx`, beside the folder |
| `gui/src/components/get-started/` | Welcome, setup steps, and the example project and review with their tours. Entry: `GetStartedHost.tsx` |
| `gui/src/components/harness-editor/` | The parts of the assistant preset editor. Entry: `WorkspaceHarnessEditor.tsx`, beside the folder |
| `gui/src/components/help/` | The Help topics and how they are drawn. Entry: `HelpPage.tsx`, beside the folder; the text is in `topics.tsx` |
| `gui/src/components/history-page/` | Review history: its table, filters, comparison and Trash. Entry: `HistoryPage.tsx`, beside the folder |
| `gui/src/components/issue-ledger/` | One finding's row, filters and wording in a review collection. Entry: `ProjectIssueLedgerPanel.tsx`, beside the folder |
| `gui/src/components/local-models/` | Local models in Settings: downloads and the installed list. Entry: `LocalModelList.tsx` |
| `gui/src/components/report-viewer/` | The readers that draw a report's text, findings and marked paper. Entry: `ReportViewer.tsx`, beside the folder |
| `gui/src/components/report-workspace/` | The page around a report: header, findings with their source, notes and checks. Entry: `ReportWorkspace.tsx`, beside the folder |
| `gui/src/components/research-desk/` | Opens one saved research record, with the notices its data source requires. Entry: `ObjectPane.tsx` |
| `gui/src/components/research-missions/` | The investigation automation: its builder and detail pane. Entry: `Builder.tsx` and `Detail.tsx` |
| `gui/src/components/research-panel/` | The research panel beside a conversation: setup, results and handoff. Entry: `WorkspaceResearchPanel.tsx`, beside the folder |
| `gui/src/components/research-studio/` | The manuscript editor with its builds, and responses to reviewers. Entry: `WorkspaceResearchStudio.tsx`, beside the folder |
| `gui/src/components/review-run/` | A review while it runs: current step, activity and recovery. Entry: `ReviewRunWorkspace.tsx` |
| `gui/src/components/review-setup/` | The parts of New review: inputs, models, settings and the workflow's steps. Entry: `RunSetupPanel.tsx`, beside the folder |
| `gui/src/components/self-discovery/` | The research discovery automation: its builder and detail pane. Entry: `Builder.tsx` and `Detail.tsx` |
| `gui/src/components/sync/` | Dropbox sync settings, notices and conflicts. Entry: `DropboxSyncSettings.tsx` |
| `gui/src/components/tasks/` | The rest of Automations: the list's rows, the task builder and past runs. Entry: `TasksPage.tsx`, beside the folder |
| `gui/src/components/version-control/` | Git changes, history, remotes and conflicts for a project. Entry: `VersionControl.tsx` |
| `gui/src/components/workspace/` | A conversation on screen: tabs, transcript, composer and approvals. Entry: `ConversationPane.tsx` |
| `gui/src/hooks/app/` | App-wide state: navigation, unsaved work, theme, review setup and launch |
| `gui/src/lib/workbench/` | Typed clients, events and records for conversations and the research they use |
| `gui/src/lib/project-map/` | What the Overview knows about a project's sections, figures and tables, and what it derives from them. Entry: `client.ts` |
| `gui/src/test/` | Set-up and fixtures the interface tests share |
| `gui/e2e/` | Preview pages that draw the interface in a browser with stand-in data. Entry: `app-full.html`, whose native layer is `app-full-shim.ts` |
| `gui/src/ui/` | Shared controls; design tokens are in `App.css` |

`scripts/owner-map.test.mjs` fails when a path in this table no longer exists.

Interface code follows three patterns. Commands go through the client for their
feature, `gui/src/lib/*Client.ts`. Lazy pages are registered in
`gui/src/components/app/routePages.ts` and
`gui/src/components/reviewPreload.ts`. Fixtures that several tests share live in
`gui/src/test/`.

Keep modules between about 300 and 800 lines.
`node scripts/source-size-report.mjs --check` fails when a file grows past
the budget. The Paddle parser sidecar has a size exception because the managed
engine embeds, verifies, and refreshes it as a single executable script.

## How a review runs

1. **Ingest.** The launch reads the input as `document`, `latex_project`,
   `source_tree`, `batch`, or `none`. Extraction uses the configured method
   and never switches to another.
2. **Prepare.** Capture the document, declared supporting inputs, and optional
   documents selected for this review. Persist
   the `DocumentBundle` before review planning.
3. **Plan.** Automatic reviews prefetch routing cards from the local reviewer
   registry. A provider-neutral structured tool loop can batch catalog and
   evidence requests before returning a validated plan. Custom reviews retain
   their configured document-overview prompt and schema.
   A workflow of Pipeline checks alone makes no overview and calls no model.
4. **Execute.** Ready parallel steps run up to `max_workers` at a time. Every
   review call also takes one of the app's eight slots (`model_calls.rs`), which
   Automation turns share.
   Sequential steps run alone. Every finished step is checkpointed.
5. **Persist.** The report, manifest, responses, and artifacts go to the run's
   folder under `runs/`.

A new review records its expanded step instructions and selected input
identities under `context/execution-contract.json`. Step checkpoints also
record digests of the accepted output and producer files. Resume checks these
records before reusing a step. Changed instructions, inputs, or products
invalidate the step and its graph dependents. Runs that predate the records
can resume from their captured document. The run store verifies the images
it restores and records missing visual evidence in the child bundle.

Optional documents share the named-input capture and recovery path. Their
ordered keys are reserved for the run and cannot be declared by a workflow.
Only model steps with access receive their extracted text and private folder
trees, on demand. By default this follows the primary input selector.
`context.attachments` can override it per step. The planner and Pipeline
checks receive only their existing inputs. Resume compares each reader's
selected text and folder snapshots. The workflow stores no attachment paths.

Every provider submission checks the review's call and elapsed-time limits.
Direct API submissions reserve estimated list-price spend and settle it when
the provider reports usage. Report publication checks explicitly declared
products and attributes a missing result to its producer.

PDF reading methods are `llm`, `paddleocr-vl-full` (the managed PaddleOCR-VL
Full Parser), and `pdftotext`. The `auto` setting picks the Full Parser when it
was installed, even if it is damaged now, and `llm` otherwise. LaTeX projects
resolve `\input` and `\include` and use a compiled PDF as a visual companion.
DOCX files are read as Office Open XML.

**DocumentBundle.** `document_bundle.rs` defines the format every extractor
produces: origins, pages, ordered semantic nodes, run-relative assets,
alternate representations such as LaTeX or OMML, provenance, and quality
warnings. `context/document.md` is a readable projection, not the source of
truth. The schema version is `1.0`, and validation accepts only that value.
Add optional fields with Serde defaults and keep the version. A breaking change
needs a new major version and a migrator. New extractors produce the same
bundle, so later steps never branch on the engine.

**Reviewer registry.** Automatic reviews discover roles from
`gui/src-tauri/prompts/auto_review/catalog/`. `build.rs` validates each manifest
and generates the bundled modules. `auto_review/registry/` returns routing
cards through local prefetching and batched `SearchReviewers` and
`GetReviewers` operations. Full reviewer prompts are loaded only after
selection. The model chooses among supplied IDs; the host supplies executable
steps, tools, and file access. See the
[catalog README](../gui/src-tauri/prompts/auto_review/catalog/README.md).

**Checking and ranking findings.** Workflows connect review steps through
report selectors and the portable output contracts `review-comments`,
`checked-findings`, and `ranked-findings`. The checking step partitions its
selected reports locally using shared terms and citations. The optional
`x-pipeline-group-size` sets the target number of comments per group.
The optional `x-pipeline-review-mode` sets the evidence strategy. Comment
steps can use `compact`, `challenge`, or `sources`. Checking steps can use
`focused` or `selective`. Omission preserves the original contract.

`pipeline/review_context.rs` indexes the selected text once per run.
The compact projection retains page markers, table cells, and visual
references to the original inventory. Checking groups use citations,
structural targets, and keyword matches. Each group sees its own comments
and shared evidence from selected reports. Reading further uses the step’s
ordinary file permissions and read limits.

`pipeline/executor/evidence.rs` checks quoted passages and simple decimal
calculations. Only selective checks can forward an isolated, directly quoted
wording repair to ranking without a model check. The host restores unchanged
comments that a checker confirms by ID. The executor maps decisions back to
original comment IDs and checks completeness before publishing the step.

Reported input totals include cache hits. When the provider supplies
individual request measurements, the saved call also records their maximum.
Groups and retries combine those peaks by maximum. Missing measurements
remain unknown.

The ranking call returns selections, omissions, severities, and navigation
labels. The host checks that each candidate has one decision and that each
duplicate points to a selected finding. It assembles the published report
from the original checked text and evidence. The reader joins these decisions
to reviewer comments by ID, including for workflows with custom step names.

**Preparation and planning.** `pipeline/orient/preparation.rs` projects
observed structure into the compatibility overview. Stock inventories stay
out of the planning response; edited inventory schemas remain model-owned.
`pipeline/orient/planning.rs` admits at most two catalog/evidence batches and
two repair attempts through the normal supervised call boundary. This
structured protocol works across providers without changing their native
tool surfaces. A final plan must satisfy the saved contract, reference known
document locations, and select only supplied routing cards. An invalid final
response cannot start reviewers.

The run saves `document_preparation.json`, `review_plan.json`, and
`reviewer_registry.json` under `context/`, alongside the compatibility
`orientation.json`. The registry snapshot records its revision, supplied
cards, expansion results, and selected module definitions. Reruns copy these
artifacts when reusing a plan. A plan is reused while the planning template,
schema and reviewer descriptions behind it are unchanged; `run_contract.rs`
holds those keys. A reviewer whose instructions changed runs again on its own. New document bundles contain captured structure;
model-authored annotations stay in the overview. Legacy enriched bundles remain
readable. Review preparation and registries do not share mutable state with
Conversations.

**Model calls.** Every provider call goes through
[`pipeline/call.rs`](../gui/src-tauri/src/pipeline/call.rs). Provider modules
must not bypass it. `pipeline/response_journal.rs` saves each response before
schema checks. A rejected response stays as evidence and never becomes context
for a later step. Each step reads only its selected roots and writes only to
its own folder.

Deslopify (profile ID `declaude`) is owned by `pipeline/editorial/`. Judging
paragraphs, naming habits, writing, and checking meaning are separate model
steps, so no call is asked both to find and to improve. The first asks for a
verdict on every paragraph, because a model asked to list what sounds like AI
stops early and says nothing about the rest. It also reads passages of known
origin (`prompts/declaude/test_passages.json`). A model that fails on them gives
no verdicts, and nothing is written. The prompt (`read.md`) and the score a
paragraph is flagged at (`editorial/v3/verdicts.rs`) were tested together, so
changing either needs that test again. The score decides the verdict and nothing
else: nothing ranks, picks, or retries wording by it, and the writer never sees
the verdict. Habits come from a dated list with a source for each
(`prompts/declaude/habits.json`). The steps whose IDs start with `declaude_find`
read the document, so they get no style examples, and the run page gives
neighbors among them one row.

No step reads a document overview, so a run makes none
(`PipelineConfig::makes_overview`). Between the model steps, the model-free ones
in `editorial/v3/` match the verdicts to the paragraphs, keep only marks and
versions the document bears out, and build `products.edits`. The registry calls
these `bookkeeping`: the designer shows them, and the run page leaves them out
unless one fails. The paragraphs they share come from
`pipeline/analyzers/prose/passages.rs`. A saved choice names a version or holds
the author's own wording, and `DocumentEdit::chosen` turns it into the text that
the LaTeX and the exports use. Wording not yet used is saved as a `draft`, which
only its card reads. The three workflows before it still run for
copies. The first two have editors, and `editorial/v2/` and
`editorial/context.rs` accept their answers. Raw records stay in
`StepOutput.raw_text`, so opening an older run derives the same list. The
optional `rendered_markdown` field carries the list as Markdown for exports, the
CLI, and Tasks, and is included in checkpoint receipts. Semantic fidelity
remains a model judgment.

**Pipeline checks.** Analyzer steps (`pipeline/analyzers/`) make no model
call. `executor/analyzer_step.rs` gives a check the primary source, the named
folder inputs by key, and the parsed reports of the upstream steps it selects.
A fan-out unit's report carries its item id. An item may hold its own text for the
prompt, so a model can quote a document without JSON's escapes. The check also receives the
smallest `for_each.max` among the steps that fan out over its output, so a
list holds no more than its consumer runs. The check's JSON is the step's
`raw_text`; a `report_markdown` field, when present, moves to
`rendered_markdown`. Paper and Code Check is built this way: `paper_code_map`
reads the paper and code through `workbench/project/map`, `paper_code_plan`
adds model-proposed links only where the map has none, and
`paper_code_report` renders the coverage table and findings. Its workflow and
prompts live in `gui/src-tauri/prompts/paper_code/`, shared by the gallery and
the backend tests. Source-evidence capture in `runs/writer.rs` resolves a
cited `source_path` against the primary source, then each named folder input
in key order.

## How a conversation runs

**Codex app server.** Conversations and reviews each start their own
`codex app-server` process with an isolated `CODEX_HOME`. Each conversation
gets its own process on first use, with its own connection epoch, event bridge,
and pending requests, from the pool in `workbench/codex/supervisor/pool.rs`.
One left without a running turn or a waiting request for five minutes is shut
down. Account, model, and title requests use a shared connection.
`agent_runtime/codex/compatibility.rs` sets the version rules:

- Reject malformed version output and builds older than 0.165.0. Admit newer
  builds.
- Treat the checksum-pinned schemas in `gui/src-tauri/codex-protocol/0.147.0/` as
  the field reference. Never edit them.
- After every thread start or resume, check the returned provider, working
  folder, roots, permission profile, approval policy, and reviewer. Reject a
  substituted model when a specific one was requested.
- On a failed check, stop with an error. Never weaken permissions or fall back
  to `codex exec`.

**Claude Code.** `workbench/claude/` runs each turn as `claude -p` with
stream-json. Before each turn, `agent_runtime/claude.rs` requires a
first-party subscription sign-in. It strips inherited `ANTHROPIC_*` and
`CLAUDE_*` variables and never falls back to an API key. Pipeline supplies up
to 128 KiB of recent history from its own transcript store.

**Queued messages.** `workbench/runtime/queued.rs` sends a message written while
a response runs. When the response completes, the host claims the message's queue
row and submits it by the message box's route, with no page involved. Which
messages go out by themselves is kept in memory, so a relaunch sends nothing. A
response that fails or stops holds them. Automations keep their own stricter
checks (`workbench/tasks.rs`).

**Messages added to a running turn.** `workbench/runtime/steering.rs` adds a
queued message to the turn a conversation is running. It starts no turn and
changes no settings. A refusal means the message was not sent, so it returns to
the queue; an uncertain result is never sent again. Codex records the message
before it answers. A Claude turn ends at a `result` only when no added message
is waiting to be read (`workbench/claude/input.rs`).

When ChatGPT needs a new native thread after changed settings, including the
approval mode, a project move, recovery, or a connection switch, it receives
the same bounded app-owned history. So does a conversation whose thread belongs to
an earlier model provider, which Codex can read but not reopen. A normal native
resume uses the provider's existing history.

**Direct APIs.** `workbench/api/` owns OpenAI, Anthropic, Gemini, and
OpenAI-compatible conversations. It reads device credentials independently of
Review access modes and run snapshots. The conversation owns its cancellation,
turn records, bounded history, and host tools. Requests and responses are
bounded; SSE text is streamed to the UI while complete native messages retain
tool arguments and thinking signatures. Only terminal replies enter the tool
loop. OpenAI uses its Responses format, because its models take function tools
and thinking together only there. The model's own items, including encrypted
thinking, go back unchanged with each tool result, and every request asks
OpenAI not to store it. Local and custom servers use Chat Completions, except
Ollama. Its compatible route cuts a long prompt without saying so, so requests
go to its own route (`agent_runtime/api/ollama.rs`). When a local server refuses
a request as too long, the conversation is shortened and sent again, because the
server did no work (`workbench/api/fit.rs`); a review step stops. Before that, history
over the model's share is condensed by the model itself, with file names and links
carried over by Pipeline (`workbench/api/condense.rs`). Reviews and conversations
repair small slips in a local model's calls only for tools that read, and both turn
tools off when one call keeps giving one result (`agent_runtime/api/repair.rs`,
`repeats.rs`).
Redirects and other automatic retries are disabled. Accepted submissions
interrupted by a restart are marked interrupted and never resent. API turns
use the same turn registry and store gate as subscription turns.

API replies with tool calls are commentary; a terminal reply without calls is
the final answer. Claude's successful result completes its last assistant item
as the final answer. Automations read that answer separately from tool updates.

**Second model.** `workbench/second.rs` runs one turn by another connection
through the same submission path, permit, and transcript. `secondModel` in the
conversation's settings names the connection, and optionally its model and
thinking level. The turn resolves its harness
from those settings overlaid with that connection and Read only access, and
nothing is saved back. The host checks the expected connection, model and
thinking level against the saved choice before dispatch. The renderer also
sends the kind (`opinion`,
`independent`, or `reply`), the answer an opinion is about, and any passage
selected in it, which the instructions quote. Sync sends the kind with the
turn. The receiving device uses it to reconstruct the submission ID prefix
that identifies a second answer. These turns use sync format 4. Other
records use format 3, and the reader accepts formats 1 through 4.
Instructions for the turn travel with its history and are never stored as the
message. The renderer identifies the first submission for an independent
answer. The host checks the completed turn and its saved question, then
stops the history before the first item of that turn. If the host cannot
verify the question, it stops the second send. An opinion names the author
of the selected answer from the saved message and its connection.
History names the model that wrote each assistant message. The turn binds the
conversation to its connection as a provider switch does, so a native Codex
thread is not resumed afterward. `secondModel` is left out of the harness
fingerprint. The renderer chains the second turn of a message sent to both.

**Conversation tools.** All providers resolve the same file, web, and command
capabilities. Interactive Edit turns use `project/conversation_copy.rs` to
prepare, refresh or reuse a task copy in the existing conversation, whoever
sends the turn. Its `live_copy` alone decides whether a conversation has one.
Automation scopes hold the project folder, never a copy's address. Direct edits
retain the project acceptance journal, and manually prepared copies remain
fixed. Shell writes require a task copy. Copy identity participates in
the harness fingerprint so a replacement copy gets a successor native thread
with app-owned history. Codex thread-local configuration travels on
start and resume. Claude receives sandbox settings and an allowlisted native
tool catalog. Windows Claude uses a separately authenticated WSL2 environment
when qualified dependencies are present. API commands use the native Rust runner
in `workbench/shell.rs` and `shell/`. The pinned MXC Rust library applies
Seatbelt on macOS, Bubblewrap on Linux, and native ProcessContainer on Windows.
Compatibility tiers that change host ACLs are refused. Each command receives
its authorized root, system tools, and a private temporary folder. Rust owns
bounded output and cancellation independently of Review processes.

The per-command Rust proxy admits domain names before DNS resolution, rejects
nonpublic addresses, and connects to the checked addresses. HTTP requests are
checked independently. CONNECT and SOCKS5 carry admitted destinations only.
OS restrictions prevent direct outbound connections around the proxy. Dropping
a command stops its owned processes before releasing its proxy. macOS also identifies
descendants by their inherited sandbox policy, so detached children remain
subject to cleanup. Ownership is verified before the command starts. Normal
Python, subprocess, and session creation remain available. Output readers have
a separate shutdown deadline.

Windows networked commands require a temporary,
elevated firewall guard in the same executable. The app and workloads remain
unelevated. The guard authenticates its parent and installs per-container WFP
restrictions before the command starts. Restrictions survive guard failure.
Cleanup stops the matching processes before removing their filters. The guard
runs before desktop initialization and exits with its parent. Web search and
page reading remain separate host tools.

Unix socket access is denied by
the macOS profile and a Linux seccomp guard entered inside Bubblewrap. The
Linux guard runs before desktop initialization in the same executable. It
mounts a filtered project view in a private user and mount namespace before
installing the syscall restrictions. The view protects absent secret paths
without creating mountpoints in the project. Rust serves authorized file
operations through the kernel FUSE interface; no filesystem helper is downloaded.
The command owns the view's lifetime and drops its server after process cleanup.
Linux hosts must permit user namespaces for Pipeline and its sandbox helpers,
including through any AppArmor policy.
Unsupported policies fail before the workload starts.

Windows allows the Win32k initialization required by PowerShell while retaining
native UI resource isolation, clipboard denial, and input-injection denial.
Protected paths with absent parents are denied at their first missing ancestor,
so later-created secrets stay covered without creating host placeholders.

Review PDF export in `commands/export/pdf.rs` uses a short-lived mode of the
Pipeline executable with an isolated native webview. WKWebView on macOS,
WebView2 on Windows, and WebKitGTK on Linux print the self-contained report to
private staging. The shared PDF pass uses the printed positions of numbered
findings to add page references, internal links and bookmarks. It adds page
counters before the atomic save.
The helper starts before ordinary app setup and exposes no app commands. Its
parent owns the deadline and process cleanup independently of conversation tools.
Claude Code runs
its commands in its own sandbox, set up by `workbench/claude/shell.rs`. Public web
search uses the same bounded retrieval policy as page reads. Discovery writer
file tools journal changes in their role folder and retain immutable versions.
They do not redirect writes into the main project.

File and web tools journal admission before acting, compare the captured
configuration with current access, and never repeat an ambiguous call. Network
waits release database workers. Public retrieval validates and pins DNS at each
redirect. Account
services retain identity-scoped quota observations with individual reset times;
observations are not fresh account balances.

**One turn per conversation.** Each conversation runs at most one turn, and
any number of conversations run at once, on any provider. No app-wide cap
applies to messages someone sends. The registry in `workbench/runtime/turns.rs` keeps one slot per
conversation, from admission through setup, submission, and the matching
terminal event. Only an event with the same connection epoch, thread, and turn
releases a slot, and it releases only its own. A send to a busy conversation is
refused with `turn_busy` before anything is written. It never waits, because
the turn ahead may be waiting on an approval. Stop, a closed connection, and a
terminal event stop only their own conversation's tool calls and local jobs;
only quitting stops every conversation's.

Work that must not overlap a turn takes a hold from the same registry, scoped
to what it changes. A hold is refused rather than queued, and waits only for
turns in its scope:

- a conversation hold: delete, move, context selection, task delivery, and
  conversation files;
- a project hold: file actions, version control, and detached jobs;
- an app hold: private storage maintenance and archive restore.


A turn whose project is not read yet counts in every project. Each running
turn and review holds a share of the ChatGPT account lease, so changing the
account considers all of them.

The renderer reads every running turn from `workbench_active_turns`, on mount
and after `activeTurnChanged`, so they survive page changes. Each conversation
follows its own send, stream, and Stop. Drafts are saved before sending.
A file lock identifies the instance that owns a conversation during a turn.
Recovery skips turns while another instance owns the lock. A normal send
checks the selected connection and the saved draft revision before submission.
A request for the primary model to respond leaves the composer draft alone.
Pipeline never retries an ambiguous send.

**Database gate.** Every production store operation goes through the helpers
in `workbench/store/access.rs`. Ordinary work shares a read gate and four
blocking workers. Whole-store export and restore take the gate exclusively.
Process waits hold neither a worker nor the gate. Blocking workers own their
admission guards until completion, including after a caller cancels its wait.

Project home reads share one SQLite snapshot, released before checking files.
Folder scans and working-file previews use two separately admitted file workers
between short database phases. The storage gate stays held across these phases;
scans also retain the project lock and revalidate captured revisions before
publishing their results. Overlapping review-history reads share a native scan.
Manifest publication, Trash, and restore invalidate scans started before the change.

Report notes carry the reader's original snapshot. Under a file lock,
the host merges edits to different findings and rejects conflicting
changes to the same finding. Settings saves likewise apply only the changed
fields to the latest settings under the device settings lock.

**Journal and projection.** Turn and item events are projected into the store
by `workbench/store/projection.rs`. Each gets a deterministic operation ID in
`change_log`, so a replayed event changes nothing. App Server items don't name
their model, so after a send the turn records the thread's model, and the
projection adds it to that turn's answers, as Claude and API answers carry it.

**Recovery.** Each thread can queue up to 128 events and 16 MiB of serialized
data for storage. If either limit is reached, the router reserves the next
slot for recovery and pauses delivery to that thread. On lag or resume,
the supervisor reconciles from the app server's history with
`thread/turns/list`, one turn per page, applying the oldest first. A heartbeat
finds a terminal event the stream lost.

**Approvals.** A pending request is keyed by connection epoch, request ID, and
method. The backend claims it before answering, so a duplicate click can't
replay it, and an old connection can't approve on a new one. Requests reach the
event bridge through a lossless queue, so lag can't drop one, and a method no
screen can answer is refused at once rather than left waiting. The request card
reads the app-owned record built in `workbench/codex/requests.rs`, not App Server
params. Each conversation's requests wait on their own, so approvals in several
conversations can be open at once.

Pipeline raises requests of its own, for a command from Claude Code, an API, or a
local model and for a write by one of its file tools, and keeps them in `workbench/host_requests.rs`. They
use the same card and answer command. A request lives as long as the call that
waits for it, so the end of the turn, or a provider that gives up on the call,
withdraws it. A file change is asked about only under Ask before changes, when
it would write to the project itself in a turn someone can answer
(`conversation_tools/file_changes.rs`). It is checked before it is shown and
again as it is written, and no lock or store worker is held in between. App
Server is told while a ChatGPT turn waits, because its `exec` tool otherwise
returns to the model.

**Harness.** Each turn saves a snapshot of the resolved harness. A changed
fingerprint starts a new native binding. Bump `TOOL_CATALOG_VERSION` in
`workbench/research.rs` when you change a dynamic tool. Tools record a running
receipt before any side effect. Model-created notes and evidence stay
proposals until the researcher accepts them.

Plain chat must not load research stores or heavy editors. The app sends the
pieces of a reply to the window in groups of up to 33 ms, and the page draws them
in batches of 50 to 300 ms, longer as an answer grows. A transcript mounts 12
messages, grows by 24 as the reader scrolls toward either end, and trims the far
end past 72.

## Crash and recovery

Each boundary saves state before acting. After a crash, Pipeline shows an
uncertain outcome instead of repeating work.

| Boundary | Saved first | After a crash |
| --- | --- | --- |
| Conversation send | Draft and submission ID | No automatic resend |
| Approval | Pending request with its epoch | An old request can't approve on a new connection |
| Tool call | Running receipt | `outcome_unknown`; never reruns |
| Local job | Record with the process instance, whose lock file shows it is alive | `outcome_unknown` once that instance has ended; reconciling re-hashes outputs first |
| Output adoption | Content-addressed staging | Unreferenced staging is disposable |
| Store migration | Online backup in the store's `backups/` folder | Rollback keeps the old schema |
| Review model call | Response journal; attempt receipt for Codex | No repeat; open receipts block new Codex calls until reviewed |
| Review step | Checkpoint | Startup turns checkpoints into a partial report that a rerun reuses |
| Automation action | Action journal | Marked uncertain; the researcher reconciles or retries |

## Automations coordinator

`orchestration/` owns task definitions, a pure interpreter, the scheduler, and
a SQLite store in the research folder. `owner.lock` lets one process own it.
The store uses WAL, optimistic revisions, unique schedule occurrences, and
append-only events.

The Automations page combines regular runs, investigations, and discovery in
one read-only index. Detail reads and controls continue through each kind's
own commands.

- At most four leaf actions run at once, with one step in each conversation
  and one review action at a time. A conversation step takes its own
  conversation's slot, so it never waits for a chat in another conversation,
  and a chat never waits for it. Before admission it waits for one of the app's
  eight model-call slots, which review calls share. A review action takes the run lock
  exclusively, so it waits until no other review is running.
  **Reviews at once** governs the review queue, not these actions.
- `orchestration/adapters/execute.rs` is the one cancellation and publication
  envelope.
- A receipt identifies one action kind and operation. A durable dispatch marker
  precedes the owner call; a new receipt without that marker proves no submission.
  Recovery asks only the action’s owner or reads its result journal. A failed
  coordinator write retries publication of the same attempt without repeating
  the action. Earlier receipts use their saved definition to find the owner.
- A failed step runs again by itself only when it provably did nothing: a
  read-only step, or a turn that ended in a recorded failure with no tool or
  file change (`orchestration/coordinator/retries.rs`). An unknown outcome is
  never sent again.
- An unfinished run holds back its schedule's next one. A schedule set to
  continue ends a run that needs attention, once its steps have stopped, in
  the transaction that starts the next. Editing a schedule's steps pins only
  what they add; its approved permissions stay.
- Group clocks are absolute deadlines keyed by iteration and branch. Admission
  applies all enclosing action limits and the shortest remaining timeout.
- Each runtime admits its own model requests through a narrow caller-supplied
  meter. The Automations store reserves estimated API spend transactionally
  across sibling Reviews and retries; missing usage keeps its reservation.
  Subscription and local work have separate counters.
- Delivered files are copied by verified digest into Workspace. Each file
  belongs to its conversation exchange, with the bytes and receipt references
  covered by Workspace retention, relocation, and research backups.
- Automation file and folder snapshots resolve against the selected library.
  A committed literature lookup can be recovered by its project and operation
  without issuing another network request. An unreadable active record is
  isolated from dispatch and keeps its original body for repair.
- Settings are pinned at preparation. Review credentials are resolved only
  inside the review adapter.
- A task keeps its review pinned until it adopts the result
  (`commands/orchestration/pins.rs`).
- An event schedule (`orchestration/store/schedule_events.rs`) keeps the
  notices it matches as its waiting event, due a settle window after the
  first. The scheduler starts it like any due schedule, so one run answers a
  burst and runs never overlap. It ignores builds and runs in its own runs'
  conversations and files modified during its latest run. Notices are not
  kept across a restart.
- Finished runs leave the store 30 days on, once opened or if they saved no
  result (`orchestration/coordinator/retention.rs`). Actions of a research
  automation stay. A blob goes only when no surviving record or journal names it.
- An ended automation of any kind can be deleted from History
  (`orchestration/coordinator/deletion.rs`). Workspace drops a discovery's
  hidden role conversations and folders first, and the coordinator's records go
  last, so an interrupted deletion can be repeated. Delivered files, Reviews,
  and the project stay.
- Before an automated turn, the conversation adapter checks the project,
  connection, harness, root, and unsent draft. Any change needs attention.
  Older tasks without a saved connection require refreshed context; older
  schedules require preparation again. The submission
  boundary inherits the saved model and effort when an automation leaves them
  unset. An explicit model override uses its own effort or the model default.
- Task cancellation reaches conversation setup before prompt dispatch. Once a
  native request is in flight, the adapter retains ownership until it can
  interrupt the acknowledged turn. API and Claude workers also observe the
  task's stop signal before sending a prompt.

Research automations (`orchestration/missions/`) add planning and assessment
on the same coordinator. Their completion is an assessment that never accepts
edits or widens permissions. `orchestration/claims.rs` grades inspections against
host-retained evidence for an exact round or manuscript version. A model reply
cannot grant researcher acceptance. The explicit researcher command checks the
run revision and subject version before saving that decision. Older assessments
without a claim record retain their original status. Research discovery (`orchestration/discovery/`)
uses the same adapters. Its conversation roles in `workbench/discovery.rs` run
without network access and never ask for approval. Optional idea teams run
inside a single discovery step and hold their own conversation's turn slot.
Workspace starts an isolated Codex app server or Claude Code process, verifies
the native child events, and returns the lead's sketches through the task
adapter.
The coordinator journals that result before developing the proposals.

## Data on disk

```text
~/.pipeline/               always on this device
  settings.json, keyfile   device settings; encrypted API keys
  storage.json             research folder choice
  updates.json             update-check state
  waiting-reviews/         queued reviews, one list per open Pipeline
  providers/dashboard-*.enc  calendar and repository connections
  providers/chatgpt/       shared ChatGPT account
  providers/workflows/     review Codex home and receipts
  workbench/codex/         conversation Codex home
  native/, cache/          managed engines and caches
  cache/tmp/               files staged for running reviews and turns

<research folder>/         ~/.pipeline/ unless storage.json names another
  workbench/               conversation store and blobs
  runs/                    review runs
  profiles/, prompts/      saved workflows and prompt overrides
  projects/                review run groups
  orchestration/           automations store
```

The review Codex home keeps a call's native thread only while its receipt is
unresolved, because checking a saved result reads that thread, or while its
step checks the answer. A rejected answer is corrected in a second turn on the
same thread, under its own receipt. Other settled calls delete their threads,
and connection startup deletes any left from earlier calls.

Each native thread has its own prompt cache. Reviewers in a wave share one when
they open with the same material, instructions, tools, model, and response
schema. The first loads the material on a thread, and each reviewer runs on an
ephemeral fork of it, which reads that cache. The loaded thread is deleted when
the run ends. A fork isn't saved, so its answer can't be checked after a crash.
If loading or forking fails, or a fork doesn't reuse the cache, reviewers go
back to their own threads with the full prompt.

`storage.json` has one field, `directory`: an absolute path, or `null` for the
default. `storage.rs` fixes the location for the life of the process, so a new
choice applies after restart. A missing folder is an error, never a fallback to
the default. The CLI uses the same root. Credentials and engines stay on the
device when the folder moves.

Migrations are append-only. Never edit an applied file in
`workbench/migrations/`. Add the next numbered one. The store refuses a schema
newer than the build.

## File formats

**Workflow JSON** has `"type": "profile"` and `schema_version` 11. Readers
accept versions 1 to 11 and reject newer ones. `pipeline-cli workflow schema`
prints the schema. See the [CLI guide](cli.md).

**`.pwrx` research backup** is a zip, format version 4; readers also accept
versions 1 to 3. It holds an online SQLite backup of the conversation store,
the blobs its records use, conversation working files, private project edit
copies, transcripts, and About you, which is kept beside the store. About you's notes, records, and
extracted text are staged before conversation files and its original files
last, so a full backup leaves out originals first. Restoring About you adds
what is missing and replaces nothing. The restore journal tracks these files
alongside the database so that an interrupted restore can recover both.
Before exporting a private copy, Pipeline resolves interrupted saves and
checks the copy against its recorded files. A disputed save stops export.
Private copies include uncaptured regular files and empty directories. Missing,
unreadable, changing, or oversized copy content stops export. Restored private
Git worktrees become ordinary edit copies without the old host's Git link.
It excludes external project folders, review and automation
stores, Trash, the Codex home, and credentials. Restore requires an empty store
and a remap-or-detach choice for every root. Every schema object must match what
that schema version creates, and older archive databases then migrate on an
extracted copy. Before installing the copy, restore reserves the destination
for writing and checks again that it is empty. Native bindings are retired,
and imported tools never run. The
manifest can list references the researcher chose to leave out because their
files were lost; restore clears those and reports them. Entry names must work on
every system. A file whose name does not is left out of a saved folder and
reported, a finished edit's copy is left out whole, and an unfinished one stops
export. Limits are 2 GiB, 20,000 entries, and 512 MiB per entry.

**`.pwex` project package** is a zip, format version 1, with `manifest.json`,
`README.md`, `objects/<kind>/<id>.json`, and `blobs/`. It imports into a
nonempty store:

- An unknown ID is inserted as is.
- An ID in the target project is compared by content fingerprint. Each import
  records the version taken or matched in `exchange_bases`, per sender
  namespace. An update requires the local copy to match that base and the
  incoming sender revision to be strictly newer. Preview binds the package,
  destination, outcomes and local observations to the import. A replaced
  conflict gets a fresh ID. Taking a proposal requires an open question and
  the matching local revision in the same transaction.
  Any other difference becomes a conflict, and the local version stays.
- An ID in another project is remapped deterministically from the source
  namespace, so reimporting is idempotent.
- Child IDs follow their owner. Blobs resolve by content hash.

Packages are limited to 5,000 objects, 2 GiB expanded, 256 MiB per entry,
64 MiB per blob, and 20,000 entries. They never include conversations,
credentials, execution settings, or declared inputs. The two formats share zip
mechanics in `workbench/release/archive.rs`, never import policy.

**`.pwrc` replication capsule** is a zip with a `research-capsule-v1`
manifest and up to 16 command plans. Import stays inert until the recipient
binds each plan to a local toolchain. Limits are 64 MiB in total and 8 MiB per
entry.

**Results files** use `research-results-v1` or `research-results-v2`. No view
imports them since Experiments was retired; the parser stays until the back
end behind that view is removed.

## Finding the state owner

The shell declares lazy routes in
[routePages.ts](../gui/src/components/app/routePages.ts). Project environment
services live in [projectEnvironment.ts](../gui/src/lib/projectEnvironment.ts),
so hooks and UI can share the desktop or tutorial environment without importing
one another's internals.

| Change | Start here | Contract to preserve |
| --- | --- | --- |
| Studio actions | [studioTypes.ts](../gui/src/lib/studioTypes.ts), [studioClient.ts](../gui/src/lib/studioClient.ts) | The action determines the result; unknown outcomes never auto-retry. The shared Studio fixture tests native actions and frontend transport. |
| Draft recovery | [sharedFileDrafts.ts](../gui/src/lib/sharedFileDrafts.ts), [manuscriptDraftStorage.ts](../gui/src/lib/manuscriptDraftStorage.ts) | Identity is adapter scope plus path. Memory retains drafts when storage fills. Legacy Write drafts stay recoverable until reconciled. |
| Manuscript editing | [useManuscriptDocument.ts](../gui/src/components/research-studio/useManuscriptDocument.ts), [Manuscript.tsx](../gui/src/components/research-studio/Manuscript.tsx) | The document owner handles save/discard races and flushes. Build records and source navigation have separate hooks. The page orders saving before building. |
| Conversation transitions | [useWorkspaceConversationRuntime.ts](../gui/src/hooks/workspace/useWorkspaceConversationRuntime.ts), [useConversationTransitions.ts](../gui/src/hooks/workspace/useConversationTransitions.ts) | Submission and native-event adapters call intents. Acknowledgment, terminal events, navigation and draft revisions retain their own identities. |
| Project refresh | [projectQueries.ts](../gui/src/lib/projectQueries.ts), [useProjectSurfaceData.ts](../gui/src/components/project-surface/useProjectSurfaceData.ts) | Concurrent reads coalesce by project. Reading home never scans the folder; scans remain explicit mutations. Signals retain independent source status. |
| Native conversation lifecycle | [runtime/mod.rs](../gui/src-tauri/src/workbench/runtime/mod.rs) | Submission admits its conversation before preparing, acknowledges before clearing the sent draft, and publishes terminal state before releasing that conversation's slot. IPC wrappers import services; services never import wrappers. |
| Process ownership | [process_tree.rs](../gui/src-tauri/src/process_tree.rs), [cancellation.rs](../gui/src-tauri/src/cancellation.rs) | Review scope cancellation cannot kill independently owned conversation, installer or probe processes. |
| Project persistence | [operations.rs](../gui/src-tauri/src/workbench/project/operations.rs), [records.rs](../gui/src-tauri/src/workbench/project/records.rs) | The caller holds the project lock. Unknown outcomes are durable before filesystem writes; replay preserves stored JSON. Typed reads retain the raw compatibility boundary. |
| Review scheduling | [contracts.rs](../gui/src-tauri/src/pipeline/executor/contracts.rs), [schedule.rs](../gui/src-tauri/src/pipeline/executor/schedule.rs), [run.rs](../gui/src-tauri/src/pipeline/executor/run.rs) | Immutable inputs are separate from scheduling progress. Completed and successful steps remain distinct. Provider failure classification preserves displayed errors. |

From `gui/`, run `npm test -- Manuscript FileWorkspace` for draft changes and
`npm test -- useWorkspacePageController` for conversation ordering. Run
`npm run test:rust -- workbench::runtime::` for native turn ownership, `npm run test:rust -- workbench::project::` for records and recovery,
and `npm run test:rust -- pipeline::executor::` for scheduling. Put
`../scripts/dev/turn.py` before each when other builds share the computer.
The structural checks in `gui/frontend-ownership.test.mjs` and
`scripts/architecture-rules.json` enforce these boundaries. Each exception in the
second file gives its reason; add no new ones.

## Testing

**What to run.** `node scripts/dev/affected.mjs` prints the checks for the
files you changed. While you move code, format and type-check after each step,
run one set of focused tests after a few steps, and run everything once at the
end. A move that compiles can lose a test only if nothing declares its file;
`node scripts/dev/test-inventory.mjs --diff HEAD` lists lost tests without a
build.

**Where Rust tests live.** Tests of `part.rs` are in `part/tests.rs`, or at the
end of a short file. A test's name is its module path, which can differ from the
file's path. To run one, from `gui/src-tauri/`:

```bash
../../scripts/dev/turn.py cargo test --locked --lib -- <module::path::name> --exact
```

`node scripts/dev/where.mjs <folder or word>` lists what each Rust file owns.

[Contributing](../.github/CONTRIBUTING.md) lists the standard checks. Only the
tests marked "uses quota" below make a signed-in model turn.
[Releasing](releasing.md) covers packaged builds.

**Fixtures.** `gui/src-tauri/tests/fixtures/` holds TeX, Stata, and Python
sources for real-tool tests, and `research-evaluation-v1.json` there defines
scored evaluation tasks. Harness snapshots are in
`workbench/research/fixtures/`.

**Browser fixtures.** Run `npm run dev` in `gui/` and open
`/e2e/app-full.html`. It renders the app over synthetic data. Add
`?project=rich`, `?project=thin` (conversations only), or `?project=bare`
(folder only).

**Disposable store.** In debug builds, set `PIPELINE_WORKBENCH_DEV_ROOT` to an
absolute path before `npm run tauri dev`. Release builds ignore it.

**No-model probe.** After `npm ci` and `npm run prepare:release-resources` in
`gui/`, run `cargo run --locked --example probe workbench` from
`gui/src-tauri/`. It needs a compatible Codex CLI but no sign-in. It checks the
handshake, permission profiles, thread lifecycle, sandbox rules, and process
cleanup without a model turn. With `workflow` in place of `workbench` it checks
the review connection. Run both after changing Codex transport, sandbox, or process code. On Windows, both runtimes
explicitly select Codex's MXC sandbox to enforce file read restrictions. Startup
fails if MXC is unavailable. Project discovery stops at the selected folder;
local project instructions still load without searching ungranted ancestors. Set
`PIPELINE_PROBE_NETWORK=1` for the optional public-domain, denial, and proxy-bypass
checks. Shared web transport tests run with
`cargo test --locked --lib public_web` from `gui/src-tauri/`.

**Opt-in tests** are marked `#[ignore]`. Run one with
`cargo test --locked --lib <name> -- --ignored`.

| Test | Needs |
| --- | --- |
| `live_supervisor_starts_in_an_isolated_temporary_home_and_shuts_down_cleanly` | Codex CLI |
| `claude_subscription_handshake_probe` | Claude Code sign-in |
| `claude_subscription_model_probe` | Claude Code sign-in; uses quota |
| `claude_review_read_confinement_probe` | Claude Code installed; no sign-in or network. Run after changing Review Claude Code permissions |
| `live_oldstata_and_cooperative_cancellation` | The `oldstata` wrapper |

Search for `#[ignore` to find the others. Most give a reason that names what
they need.

GitHub's **Weekly tests** workflow runs the ones that need only the internet,
Python, Git, or TeX, on a Mac. You can also start it by hand. Add a new opt-in
test to it if the test needs no secret, account, model, or license.

**Codex schemas.** To review a new Codex release, generate its schemas and
compare them with the pinned bundles:

```bash
codex app-server generate-json-schema --out <stable-dir>
codex app-server generate-json-schema --experimental --out <experimental-dir>
```

Moving the reference to a newer generation is a separate change. Update the
bundles, `SCHEMA_REFERENCE_CODEX_VERSION`, and the checksums in
`agent_runtime/codex/compatibility.rs` together.
