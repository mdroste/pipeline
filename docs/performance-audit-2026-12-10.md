# Pipeline performance audit

December 10, 2026 · Pipeline 1.7.1 · `main` at `ee5e3f230f848fadecffce127af9c04eefd0560d`

The first three changes have the clearest evidence. Deferring the review console and four review components reduced the JavaScript required by the shell and Home from **761,472 to 457,053 bytes**. Streaming the content hash when opening a project PDF reduced peak memory by **32 MiB** on a 32 MiB fixture. A narrower project conversation query took **0.28 ms instead of 4.37 ms** on a 20,000-conversation fixture using an index Pipeline already ships.

| Order | Change | Evidence | Implementation scope |
| ---: | --- | --- | --- |
| 1 | Defer the review console and review setup UI | Two production builds and 71 component tests | Small |
| 2 | Stream file-preview hashes | Peak memory and digest measured | Small |
| 3 | Use the existing project index for scoped conversation lists | Query plan, results and time measured | Small |
| 4 | Reuse checked SQLite connections on frequent reads | Connection overhead measured on Pipeline's schema | Small |
| 5 | Stop fetching 200 conversations for three Home rows | Caller and response limits verified | Small |
| 6 | Index only the turns and jobs shown in Activity | Query plans, results and time measured | Small migration |
| 7 | Stream review checkpoints to their temporary file | Multiple simultaneous payload copies traced | Small for serialization, medium for ownership |
| 8 | Return the revision directly after a background inventory check | Discarded JSON parse traced and fixture sized | Small |
| 9 | Use bounded buffers for saved-review compaction | Compression and verification paths traced | Medium |
| 10 | Package only the KaTeX font format used by the desktop views | Two production builds | Small |
| 11 | Use one private SQLite snapshot for research backups | Standalone SQLite images compared | Medium |
| 12 | Hash backup files while copying them | Redundant full-file reads traced | Small for staged files, medium for immutable blobs |
| 13 | Reuse the Stata reader's content digest | Both SHA-256 passes traced | Small |
| 14 | Restore equations in a single pass during export | Rust benchmark and output comparison | Small to medium |

### 1. Load the review console and setup UI when a review needs them

Home does not display the review console, dependency dialog, variable prompt, run preview or run setup panel. All five enter the shell through static imports. The console brings in response rendering and its Markdown dependencies. Other major destinations already use dynamic imports.

I built three variants and counted each JavaScript file in the static import graph of the entry point and Home once. Deferring the four setup components reduced that total to **652,670 bytes**. Deferring the console as well, with local Suspense boundaries, reduced it to **457,053 bytes**, a **40.0% reduction** from the current build. The gzip equivalents were 240,200 and 147,912 bytes. Initial CSS also fell from 153,383 to 142,132 bytes. These figures measure code the webview loads before those features are requested. They exclude data-dependent imports and do not establish a launch-time saving in milliseconds.

**Fix and check.** Keep the lightweight console layout and review event subscriptions in the shell. Lazy-load the console body and the four conditional components, with loading boundaries scoped to their panels. Preload on explicit review navigation if first-use latency warrants it. The prototype passed the existing launch, shell, navigation and console suites. Time both cold Home launches and first review opens in a packaged app, including the first-launch guide, restored routes and immediate missing-dependency dialogs. [Shell imports](../gui/src/App.tsx#L14) · [Console mount](../gui/src/App.tsx#L599) · [Existing route splitting](../gui/src/components/app/routePages.ts#L1)

### 2. Stream the file-preview hash and keep only the displayed text

Opening a project or conversation file reads an 8 KiB header, seeks back to the start, and allocates the whole file for PDFs and text up to 32 MiB. A PDF needs a digest before the viewer receives its stream token. A text preview needs the digest and at most 2 MiB of source text. The current text path also copies that prefix out of the whole-file buffer.

On a 32 MiB PDF-shaped fixture, an isolated Rust process running the current read-and-hash sequence peaked at **33.88 MiB**. Feeding the same header and the remainder into SHA-256 in 64 KiB chunks peaked at **1.86 MiB** and returned the identical digest. Median times were 68.1 and 66.1 ms. The measured benefit is peak memory during open, before PDF.js renders anything.

**Fix and check.** Hash from the existing open handle, feeding the classifier's header into the digest once. Retain only the prefix needed for text decoding. Preserve the byte count, file-stamp checks, 32 MiB cutoff, lossy-decoding flag and existing stamp-based identity above the cutoff. Compare returned previews and saved passage hashes for empty files, threshold-sized PDFs, truncated Unicode text, and files replaced during a read. [Preview reader](../gui/src-tauri/src/workbench/project/file_open.rs#L363) · [File limit](../gui/src-tauri/src/workbench/project.rs#L117)

### 3. Let SQLite seek directly to a project's conversations

The scoped and global conversation lists share a query containing `(?3 IS NULL OR s.workspace_id=?3)`. In the project-specific case, SQLite scanned the global timestamp index even though the database already has an index beginning with workspace ID and update time. Replacing that clause with `s.workspace_id=?3` changed the plan to a search of `sessions_workspace_updated`.

On a fixture with 20,000 generated conversations spread evenly over 100 projects, the current and specialized queries returned the same 200 ordered results. Median time fell from **4.37 to 0.28 ms**. This change adds no index or persistent storage.

**Fix and check.** Add the equality predicate only when a workspace ID is supplied. Keep the existing archive, started-conversation and discovery filters, search matching, tie-breaking and cursor logic. Compare complete paginated results for global, scoped, unfiled and archived lists, including projects with identical update timestamps. [Query construction](../gui/src-tauri/src/workbench/store/sessions.rs#L34) · [Scoped UI caller](../gui/src/components/WorkspaceChatList.tsx#L113) · [Existing index](../gui/src-tauri/src/workbench/migrations/002_independent_workspaces.sql#L150)

### 4. Reuse the checked connection pool for Project and Activity reads

Pipeline already maintains a bounded connection pool for the default research database. Several frequent reads still open a fresh SQLite connection. Project Home starts its read transaction on a fresh connection. Activity opens one for turns and jobs, then opens another inside the attention-count helper. A visible Activity page requests these data every four seconds.

On the migrated schema, a lightweight lookup with the connection checks took **754 µs with a fresh connection and 5.8 µs with a reused one**. This is the connection and lookup cost in isolation. It excludes IPC, query-specific work and contention.

**Fix and check.** Use the existing `pooled_connection()` in Project Home and Activity. Give the attention-count helper a connection-taking variant and use the caller's connection. Preserve the current transaction boundaries and per-checkout version and durability checks. Check two simultaneous requests, a replaced database, a newer schema and pool shutdown. [Project Home](../gui/src-tauri/src/workbench/project/home.rs#L365) · [Activity](../gui/src-tauri/src/workbench/programs/commands.rs#L786) · [Attention count](../gui/src-tauri/src/workbench/programs/monitors.rs#L274) · [Checked pool](../gui/src-tauri/src/workbench/store.rs#L408)

### 5. Fetch only the three conversations Home can display

Home asks for a regular conversation index page. Rust constructs and serializes up to **200** summaries, the renderer stores them, and the Home list takes the first **three**. With a full page, **197 of 200** summaries are discarded for display. Title updates and completed turns can repeat the request.

**Fix and check.** Give the unfiltered Home read a limit of three, using the existing ordering and eligibility rules. Include the limit in the in-flight request key so the project lists and search palette still receive their full pages. For this first-page summary, apply the limit in SQL after eligibility filtering. Compare Home's ordered entries on fixtures with drafts, empty conversations, archived projects, ties and several live reviews. [Home caller](../gui/src/components/HomeRoute.tsx#L40) · [Display limit](../gui/src/lib/homePickUp.ts#L46) · [Request sharing](../gui/src/hooks/useConversationIndex.ts#L51) · [Native page size](../gui/src-tauri/src/workbench/store/sessions.rs#L79)

### 6. Keep Activity polling independent of completed history

Every visible four-second poll asks for active turns and queued, running or outcome-unknown jobs. On a fixture containing 50,000 turns and 10,000 executions, with one active row in each table, both queries scanned history and used temporary storage to order the results.

| Production query | Current median | With partial index |
| --- | ---: | ---: |
| Active turns | 1.666 ms | 0.007 ms |
| Active or unresolved jobs | 0.528 ms | 0.007 ms |

**Fix and check.** Index `turns(created_at DESC) WHERE terminal_at IS NULL` and `research_executions(created_at DESC) WHERE outcome IN ('queued','running','outcome_unknown')`. The measured plans used those indexes and returned the same rows. Keep the polling cadence. The indexes add a small storage and write cost for qualifying rows and a one-time migration scan. Check migration from an existing store, transitions into and out of the predicates, retired bindings, the 100-row limit and timestamp ties. [Poll](../gui/src/components/ResearchActivity.tsx#L163) · [Both queries](../gui/src-tauri/src/workbench/programs/commands.rs#L786)

### 7. Serialize checkpoints directly to their temporary file

Individual step checkpoints clone the step output into a blocking worker, serialize it to a byte vector, then copy those bytes to a temporary file. A wave checkpoint also clones the output slice and constructs a JSON value containing all outputs before allocating the serialized vector. Raw model responses, rendered Markdown and structured results can coexist in several of these allocations. Parallel review stages have the most to gain.

**Fix and check.** Start by streaming the existing serialization through a buffered writer. Use the pretty serializer for individual checkpoints and the compact serializer for waves. Flush the buffer before the existing sync and atomic publication. A second change can pass ownership or a shared reference-counted payload to the worker and serialize a typed wave envelope directly. Preserve receipt digests and the established JSON representation, including field ordering where bytes are observable. Compare output files, resume a partially completed wave, and exercise write, flush and cancellation failures. [Individual and wave checkpoints](../gui/src-tauri/src/pipeline/executor/checkpoints.rs#L39) · [Execution call sites](../gui/src-tauri/src/pipeline/executor/run.rs#L498) · [Step receipts](../gui/src-tauri/src/runs/receipts.rs#L16)

### 8. Avoid decoding a whole inventory to return a revision number

The background folder check already returns only an integer over IPC. Internally, the write helper serializes the inventory, commits it, then parses that same JSON into a generic record. The command immediately discards the body and returns the revision. A synthetic 5,000-file inventory using Pipeline's fields was **995,108 bytes**. Refocusing a visible project with an attached folder can trigger this path. Optional folder watching repeats it every 30 seconds.

**Fix and check.** Let the checked write return revision and timestamp without building a response body. Construct the full `ProjectRecord` only for callers that need it. Keep the post-commit scope checks, change events, revision increments, capture times and conflict behavior. Verify that explicit Refresh still returns the full record and that background checks return the same revisions and notifications. [Background caller](../gui/src/components/project-surface/useProjectSurfaceData.ts#L178) · [Native command](../gui/src-tauri/src/workbench/commands/project.rs#L94) · [Inventory commit](../gui/src-tauri/src/workbench/project/inventory.rs#L630) · [Discarded parse](../gui/src-tauri/src/workbench/project/records.rs#L174)

### 9. Stream compression and verification of saved review files

Background compaction reads an eligible source or context file entirely into memory, hashes it, and compresses it into a second growing buffer. Before retiring the plain file it expands the gzip member into another full-size allocation to verify length and digest. A 64 MiB eligible artifact therefore requires a 64 MiB uncompressed payload buffer during verification alone. This is an allocation estimate from the code.

**Fix and check.** The smallest change is to stream verification through a bounded buffer, counting and hashing all decompressed bytes and checking the decoder's final error before accepting the copy. Then stream the source into the existing encoder while hashing and counting it. Retain the compressed result only when it meets the existing 80% size threshold. Preserve modification times, the write-ahead compaction record, holds and the final independent verification before removing the plain file. Exercise compressible and incompressible inputs, corrupt gzip trailers, modified originals and interrupted compaction. [Compression and verification](../gui/src-tauri/src/runs/compaction.rs#L419) · [Publication and retirement](../gui/src-tauri/src/runs/compaction.rs#L243) · [Current gzip reader](../gui/src-tauri/src/runs/stored.rs#L153)

### 10. Omit redundant KaTeX font formats from the desktop bundle

KaTeX's browser stylesheet lists WOFF2, WOFF and TTF for its 20 faces. Vite emits the fallback formats even though Pipeline's own offline print path already uses the WOFF2 faces exclusively. In two otherwise identical production builds, selecting the WOFF2 source for each face removed **40 files and 819,314 bytes** from the uncompressed frontend distribution. Of that reduction, 816,780 bytes were font files. Signed installer savings depend on Tauri and installer compression.

**Fix and check.** Target only the KaTeX stylesheet during the frontend build, retain all 20 faces and preserve the upstream notices. Verify offline math rendering in reports and conversations in each supported webview, including symbols, bold, italic and large delimiters. Keep the print embed and PDF.js fonts on their existing paths. [Frontend stylesheet](../gui/src/components/ReportViewer.tsx#L43) · [Conversation stylesheet](../gui/src/components/WorkspaceTranscriptMessage.tsx#L6) · [Offline print fonts](../gui/src-tauri/src/commands/export/print.rs#L5)

### 11. Use one private SQLite snapshot for a research backup

Backup creates a consistent private copy of the live database, rewrites that copy for portability, then copies the entire transformed database into a second staging file solely to obtain a standalone image. Keeping both files costs one additional database-sized temporary file plus a full read and write. At the 512 MiB database-entry limit, that second file alone can occupy **512 MiB**.

**Fix and check.** Keep the first online backup. After the final write to that private snapshot, finish or verify its WAL checkpoint, close writable handles, and use the standalone staged file for the archive. Later metadata reads can use a read-only handle. In a SQLite experiment, a 10,493,952-byte staged database with a committed WAL update produced the same logical dump and schema version as the second backup. Both standalone images passed integrity and foreign-key checks. Before release, test the complete Pipeline export, inspect and restore sequence with concurrent live writes, an interrupted export, and paths and device settings that the export must remove. [First snapshot](../gui/src-tauri/src/workbench/release/archive/export.rs#L185) · [Second snapshot](../gui/src-tauri/src/workbench/release/archive/export.rs#L353)

### 12. Hash backup files in the same pass that copies them

Conversation files, About You files and private project copies are staged and then reopened to compute SHA-256. A later read writes the staged bytes to the ZIP. Computing the digest during the staging copy saves one full read per included file. For **500 MiB of staged files**, this removes **500 MiB of logical reads**. Physical disk traffic depends on the OS cache.

**Fix and check.** Extend the bounded copy helper to return byte count and digest. Keep its oversize probe, partial-file cleanup and omission behavior. Private project copies have a separate check for source changes during capture, which should stay. Immutable blobs also have a hash pass before a separate ZIP pass. Those can be hashed while writing the ZIP if the manifest is written afterward and all entry, byte and manifest budgets remain enforced. Inspect and restore locate the manifest by name. Test mixed backups, changing source files, omitted files and a failed write before publication. [Conversation staging](../gui/src-tauri/src/workbench/release/archive/conversation_files.rs#L83) · [About You](../gui/src-tauri/src/workbench/release/archive/about_you.rs#L103) · [Private copies](../gui/src-tauri/src/workbench/release/archive/project_copies.rs#L197) · [Immutable blobs](../gui/src-tauri/src/workbench/release/archive/export.rs#L270)

### 13. Hash retained Stata data once on import and preview

For a retained `.dta` file of up to 32 MiB, the scanner hashes every byte while profiling it. The import helper takes only the profile, discards the digest, and computes another SHA-256 over the same bytes. A retained row preview likewise verifies the bytes, then invokes the hashing scanner. A 32 MiB capture therefore does **32 MiB of avoidable SHA-256 input** on each of these operations. Large dictionary-only Stata imports already reuse the digest.

**Fix and check.** On retained import, use the profile and digest from the same scanner result. On preview, keep the up-front integrity check and use a non-hashing scan of that already-verified in-memory buffer. Preserve error precedence, byte-count and EOF checks, extended missing codes, value labels and long strings. Compare the returned digest with an independent hash across legacy and modern Stata fixtures and corrupt a captured blob before preview. [Import](../gui/src-tauri/src/workbench/data/catalog.rs#L37) · [Preview](../gui/src-tauri/src/workbench/data/catalog.rs#L329) · [Hashing reader](../gui/src-tauri/src/workbench/data/dta.rs#L195)

### 14. Restore mathematical expressions in one pass during export

The Markdown exporter protects equations with uniquely numbered tokens. The source-text restorer then loops over *all* equations, replacing one token at a time in the entire current string. Print has a similar loop with special handling for standalone display equations. Word also calls the source restorer on individual text events, even when the event contains no equation.

In an optimized Rust microbenchmark with 500 formulas and 159,890 bytes of protected prose, the current source restorer took **3.57 ms**, compared with **0.076 ms** for a single-pass token lookup. The outputs matched byte for byte. This measurement covers source restoration only. Word, PDF rendering and the print dialog were outside the timed section.

**Fix and check.** Locate the collision-free prefix once per fragment, decode the index and append directly to an output buffer. For print, preserve paragraph-level display-equation wrappers and existing escaping. Compare HTML, text, Word and print fixtures containing inline math, display math, literal token-like text, currency, fenced code, and repeated references. [Token creation and source restoration](../gui/src-tauri/src/output/formats/math.rs#L137) · [Print restoration](../gui/src-tauri/src/commands/export/print.rs#L132) · [Word text events](../gui/src-tauri/src/output/formats/docx_markdown.rs#L207)

### Measurement and release verification

The audit used the December 10 checkout on arm64 macOS 27.0, isolated frontend builds and disposable databases. The frontend comparison used Vite 8.3.5 production manifests. The SQLite experiments used SQLite 3.50.4, all 32 Pipeline migrations, analyzed fixtures and warm reads. Query medians cover 31 repetitions, and connection medians cover 101 with Python statement caching disabled. The file-preview comparison used nine fresh optimized Rust processes per variant, alternating implementations, with macOS peak resident set size and digest equality recorded. The equation benchmark used 11 repetitions per implementation. All byte counts in the table and text use bytes as written, with MiB equal to 1,048,576 bytes.

For release sign-off, measure time to interactive Home and time to first review in the same packaged build, then repeat with a populated library. For memory changes, measure peak resident memory during the operation as well as its elapsed time. For backups and review storage, use an export–restore or interrupt–resume round trip and compare contents and digests. No end-to-end launch latency, whole-app idle CPU percentage, or signed installer size was measured. Existing behavior already includes lazy route pages, pooled connections on several paths, streaming CSV previews, batched review-log handling and suppression of inventory history copies.

### Implementation and verification

All 14 changes were implemented in the development checkout. Review setup starts loading after Home is idle, when the pointer enters a Review control or the control receives keyboard focus, or when the user opens setup directly. The review console starts loading when a review runs. Both paths reuse an in-flight import, and a completed preload lets the first render proceed synchronously.

Two production builds of the same development source measured the effect of deferring the five review components. The eager build required **774,857 bytes** of JavaScript for the shell and Home. The build with preloading required **466,276 bytes**, a reduction of **308,581 bytes (39.8%)** before compression. The font change removed 20 WOFF and 20 TTF files containing a combined **816,780 bytes**. All 20 KaTeX WOFF2 faces remain available, including the inlined face.

| Time from clicking Review until the Document section appeared | Eager build | With preloading |
| --- | ---: | ---: |
| Immediate click on first Home render | 56.0 ms | 60.8 ms |
| Click after 1.6 seconds on Home | 20.3 ms | 20.9 ms |

Each cell reports the median of eight fresh processes. The comparison used the production JavaScript, the full-app fixture's simulated IPC and a DOM harness. The immediate click bypassed hover and focus. The idle case finished loading setup before every click. These timings cover JavaScript and DOM updates. Native painting and IPC latency still require a packaged desktop run.

The activity queries use the two partial indexes on the migrated schema. Regression checks cover scoped pagination, the hash and UTF-8 boundary of truncated previews, identical wave-checkpoint bytes, retention of cold-opened form state, and equation tokens split across export fragments. Archive tests cover restoration to an empty store, migration from prior archive versions, backup budgets, corrupt payloads, and applying and undoing a restored private edit.

The production build and TypeScript check passed. Of 239 native tests selected for these paths, 238 passed and the manual compaction probe was skipped. In the full frontend checkout run, 3,233 of 3,235 tests passed and both remaining tests passed on rerun. An earlier full native run reported 100 failures, 92 with explicit permission errors. Five of the other eight passed on a later run. The remaining three covered Paddle subprocess output, a storage rename check, and macOS TLS paths. Clippy separately flagged `ceil_char_boundary` in `workbench/project/map/numbers.rs`, which requires Rust 1.91 while the project declares 1.90.
