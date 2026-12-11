# Pipeline pre-release UI and UX audit

December 10, 2026 · Development checkout of Pipeline 1.7.1 · [main at ee5e3f2](https://github.com/mdroste/pipeline/tree/ee5e3f230f848fadecffce127af9c04eefd0560d)

All 17 findings below have fixes in the development checkout. The numbered findings record the behavior at the audited commit. The first three warranted a release hold because they affected saved edits or authorization of model usage.

## Implemented changes

| Finding | Behavior after the fix |
| ---: | --- |
| 1 | A failed report save retains the finding decisions and notes for that report in the current window. Returning to the report offers Retry. Writes for one report complete in order. |
| 2 | Edit note initializes the editor once. Save and Cancel remain available while editing, and a failed save preserves the draft. |
| 3 | Both batch entry points prepare each document before queueing. Confirmation lists each file, attributes warnings to the affected file, totals the estimated model calls and priced API usage, and identifies unpriced calls and per-review limits. |
| 4 | Back from review preview returns to the options form with the entered values and named file selections. |
| 5 | Open folder resolves the registered folder, opens the existing project's Files view, and prompts before restoring an archived project. |
| 6 | Once the project exists, the creation sheet says **Project created** and offers **Done**. The project list refreshes even if the user skips the optional starting document. |
| 7 | Both project importers accept PowerPoint, suggest the Slides document type, and capture each revision. The native store can hand the selected revision to a review. The migration preserves earlier revisions and review links. |
| 8 | A credential row displays saving, failure with Retry, or saved according to the acknowledged settings write. |
| 9 | Get started distinguishes saved API keys from verified connections. **Verify API keys** requests a fresh provider model list. Failed checks and stale catalogs leave the key unverified. One confirmed provider satisfies setup. |
| 10 | A mixed drop retains supported documents and names each skipped file. The selected document list can be expanded from the keyboard. |
| 11 | The project Ask shortcut yields to an open modal. In a stack of dialogs, the top dialog handles Escape and Tab. |
| 12 | The selected model uses the theme's selection text and background colors. Required and optional project field labels use the theme's muted text color. |
| 13 | The recurring schedule editor offers the trigger types it can save. Task creation retains the one-time choices. |
| 14 | Global search includes tool destinations for each matching project. Selecting a result opens the tool in the named project. |
| 15 | The schedule card shows the next run in the saved schedule's time zone and labels it. |
| 16 | Batch progress counts completed, failed, and cancelled jobs as finished. The outcome counts remain visible separately. |
| 17 | Home distinguishes a failed recent-projects request from an empty list. It offers Retry and preserves previously loaded projects. |

### Verification of the fixes

The full frontend suite passed all 3,236 tests across 408 files. The frontend build and UI contract checks also passed. Regression cases cover failed writes, returning to a review draft, batch estimates with reversed input order, mixed file drops, modal keyboard ownership, API credential checks, scheduling, and project navigation.

On macOS, 75 native storage tests and four document-type tests passed. One test upgraded a populated version-35 database and checked retained review references, foreign keys, and revision indexing. Another imported two versions of a real PowerPoint file, selected the older revision, reopened the store, and compared the file staged for review byte for byte with the original. In the separately named macOS development app, the native file picker accepted `render.pptx` and the project form selected **Slides** automatically. With the example project dialog open, pressing Command-J left the dialog and its keyboard focus intact. This pass also corrected the project form’s format hint. Provider checks used simulated responses. Windows and screen-reader behavior remain unverified.

## Original findings

| Priority | Findings | Release decision |
| --- | ---: | --- |
| P1 | 1–3 | Fix and reproduce the corrected behavior before shipping. |
| P2 | 4–13 | Target this release. These affect ordinary workflows, accessibility, or the accuracy of feedback. |
| P3 | 14–17 | Suitable for a maintenance release if time is limited. |

## P1 · Release blockers

### 1. Leaving a report can silently lose a finding decision

Accept a finding and leave the report within the 600 ms autosave interval. The table attempts a final write. When I made that write fail and reopened the report, the finding was undecided and there was no error or retry action. A failed save while the same table stays open already offers Retry. The failure occurs on the transition away, when the component clears its dirty flag and no longer owns the feedback.

**Fix.** Keep pending decisions and notes by run ID until the write succeeds. Let the report reopen from that pending state and provide a retry action that survives navigation. If the app cannot retain the draft, keep the user in the report with the failed write visible. **Verify** by immediately switching reports after accepting a finding and typing a note, failing the write, and returning. The exact edits should be recoverable, and a retry should update only the original report. [Write queue and navigation cleanup][annotation-save]

### 2. Clicking Edit note a second time erases the draft

Open an accepted project note, choose **Edit note**, change the text, then click the still-visible **Edit note** action again. The editor immediately replaces the draft with the saved text. This took one ordinary click, with no error or deliberate discard. The same handler is available for the entire editing session.

**Fix.** Initialize the text only when entering edit mode. While editing, expose Save and Cancel and make repeated edit requests harmless. **Verify** with mouse and keyboard after replacing a paragraph. Only an explicit discard should restore the original paragraph, and a failed save should leave the draft editable. [Edit initialization][note-start] · [Action shown during editing][note-action]

### 3. Batch confirmation can omit a later document's warnings and cost

In **New review**, selecting two documents produced a **Queue 2 reviews** confirmation after requesting an execution plan only for the first file. Its usage estimate is labeled “per document.” In the separate **Batch reviews** screen, Pipeline prepared both plans, discarded the detailed usage estimate from the summary, and fell back to a model-call count. With a known over-limit estimate and a notice specific to the second file, neither the warning nor the second file's notice appeared. Native launch still checks the selected paths and dependencies. The user can therefore learn of a blocker only after confirming, or authorize a batch without seeing a warning Pipeline already has.

**Fix.** Use the same per-document preview in both entry points. Show the selected files, any blocking problems, and a batch estimate that sums the priced portions and identifies unpriced calls. Preserve the distinction between a per-review limit and a batch total. **Verify** with a short PDF and a second document with different usage and a unique notice. Reversing their order should leave totals and warnings unchanged. An invalid document should be identified by name before the queue action. [New review planner][batch-first] · [Batch planner][batch-plans] · [Batch details][batch-details] · [Usage display][usage] · [Native launch checks][batch-native]

## P2 · Target this release

### 4. Back from review preview resets the user's options

I replaced a workflow option's default, chose **Continue**, went **Back** from **Ready to start**, and chose **Preview** again. The field contained its original default. The same initialization path supplies named input files, so these selections also lack a way back through ordinary Back navigation. This makes checking a preview costly and can change the review if the user accepts the restored defaults.

**Fix.** Return to the preceding options step with its values and file selections intact. Scope the draft to the review design and inputs. **Verify** by changing a default and attaching a named file, going back twice, and checking the values in the eventual launch request. [Preview and options navigation][review-back] · [Form initialization][variable-init]

### 5. Open folder cannot reopen a folder already registered as a project

From **Projects**, I chose **Open folder** and selected the root of a project already visible in the list. Pipeline opened **New project**. Submitting it issued a create request and surfaced a record conflict when the backend rejected it. The native store gives each creation a new ID and enforces unique project roots. Clicking the existing project by name works, but the folder action offers no route to it.

**Fix.** Resolve the selected folder against registered roots first. Open an existing project's Files view directly, and show the creation form only for a new root. Handle an archived match explicitly. **Verify** by reopening an active root under a different display name and checking that its project ID and history are preserved. [Open folder action][open-folder] · [Native insert][workspace-insert] · [Root constraint][workspace-schema]

### 6. Cancel remains available after a new project already exists

Create a project from a folder with two detectable starting documents, such as a paper and a slide deck. Pipeline saves the project and its access settings, then asks for a starting document in the same **New project** dialog. In the reproduction, **Cancel** closed the form after the create request had succeeded and skipped the callback that opens the new project. Retrying from the folder can then lead to finding 5.

**Fix.** Once creation succeeds, title the second step **Project created**, keep the starting document optional, and let the user choose **Open project** or **Done**. Refresh the project list on either exit. **Verify** that Cancel before creation leaves no record and that dismissing the starting-document step leaves exactly one visible, reopenable project. [Creation and document detection][project-create] · [Dialog actions][project-cancel]

### 7. A PowerPoint deck can be reviewed but cannot be tracked as a project document

**New review** accepts a `.pptx` deck. **New project** offers the document type **Slides**, yet its file picker excludes PowerPoint. I tried to select the repository's `render.pptx` in the macOS file picker. **Open** stayed disabled during project creation. The same file enabled **Open** in **New review** and appeared by name in the review form. The existing project's document importer also excludes the extension, and the native importer rejects it. This breaks the workflow of keeping a paper and successive seminar decks in the same project.

**Fix.** Share the supported project formats across both pickers and add PowerPoint to native import and revision handling, using the existing PowerPoint text extractor. If format support is deferred, state the accepted slide formats at the picker and direct PowerPoint users to New review or a PDF export. **Verify** by importing two revisions of one deck, reopening the project, and starting a review of the selected revision. [Review formats][review-formats] · [New project formats][project-formats] · [Project document types and formats][document-types] · [Native importer][paper-import] · [PowerPoint extractor][pptx]

### 8. A credential field reports success after a failed settings write

In **Settings**, I entered a local API key, clicked Save, and forced the settings write to fail. The row displayed **API key saved · encrypted** alongside the page's **Some Review settings could not be saved** error. The field renders success from the edited settings object before persistence acknowledges the change. A user cannot tell whether reopening Pipeline will recover the new credential.

**Fix.** Derive the row's saved status from the last acknowledged value. Show pending status during the write and put a retry action beside the affected credential after failure. **Verify** first-time saves, replacements, and removals with a delayed or rejected write. The row and page should agree throughout, and reopening after a failed replacement should show the previously saved state. [Credential field][credential] · [Settings write and failure handling][settings-save]

### 9. Get started treats any nonempty API key as a working model connection

The guide reports **A model is connected, so reviews and conversations can run** when a provider key contains any nonblank string. The existing test obtains that message with a one-character Google key while other checks are pending. The last step then reports **Pipeline is set up**. A typo or revoked key can send a new user straight from a success message into a failed first run.

**Fix.** Distinguish “Key saved” from a verified connection. Use the available provider status, or offer an explicit connection check where status is unavailable. One confirmed provider should satisfy setup. **Verify** the displayed state with a saved but unverified key, a rejected credential, checks in progress, and one working provider with the others disconnected. [Readiness logic][guide-ready] · [Existing test][guide-test] · [Finish screen][guide-finish]

### 10. A mixed file drop silently excludes some documents

Drop a PDF, a Word document, and a `.txt` file onto the review input. The supported documents are accepted and the text file disappears from the selection without a notice. Dropping the text file by itself does produce an explanation. With one supported and one unsupported file, the selection also becomes a single review. The existing test explicitly expects a mixed drop to produce no alert.

**Fix.** Keep the accepted documents and show the count and names of skipped files beside the selection. Make the accepted list inspectable by keyboard before preview. **Verify** all-supported, mixed, and all-unsupported drops. The user should be able to account for every file in the original drop. [Drop handling][mixed-drop] · [Mixed-input test][mixed-test]

### 11. The project Ask shortcut can open a second modal and Escape dismisses both

With a project dialog open, pressing **Ctrl+J** opened Ask over it. Both components claimed to be the active modal. Pressing Escape in the Ask field closed both. I confirmed the sequence in the macOS development app. From a project overview I opened global Search, pressed **Cmd+J** to open **Ask about this project**, then pressed Escape once. Both dialogs closed and the overview was visible again. The app's global Search shortcut already checks whether another dialog owns the keyboard.

**Fix.** Apply the same ownership check to Ask. If a nested dialog is intentional elsewhere, give Escape and focus restoration to the topmost dialog. **Verify** that invoking Ask from inside a project dialog leaves the current dialog and focused field intact, and that Ask still opens and closes normally from the project page. [Ask shortcut][ask-key] · [Shared Escape handling][modal-escape] · [Search shortcut guard][search-guard]

### 12. Selected model text and project field labels have low contrast

Using the default palette's declared colors, the selected model's blue label measures **3.68:1** on the white popover and **3.37:1** on its light hover or focus background. In the dark **New project** dialog, the small “required” and “optional” labels measure **3.07:1** on the raised surface. All three fall below Pipeline's existing 4.5:1 target for ordinary text.

**Fix.** Use the tested selection text color for the model name and the muted text color for the field qualifiers. Keep the checkmark and focus indicator as separate visual cues. **Verify** the actual component foreground/background combinations in both appearances, including the selected-and-focused state. [Model option styling][model-color] · [Palette][palette] · [Project labels][field-labels] · [Neutral colors][neutral] · [Contrast tests][contrast-test]

### 13. Recurring schedule editing offers two choices that cannot be saved

Open a recurring automation, select **Edit timing**, and change **Start rule** to **Later**. A date field appears and accepts input, but **Save schedule** stays disabled. **Now** has the same outcome. Both options come from a timing control shared with task creation, where they are valid.

**Fix.** Limit the recurring editor to the trigger kinds it can save. Keep one-time start options in task creation. **Verify** that each visible rule in the recurring editor can produce a valid saved change, and that **Later** still works when creating a one-time task. [Timing choices][timing-choices] · [Recurring editor][timing-save]

## P3 · Maintenance release

### 14. “All projects” search offers tool destinations for only one project

With two projects and no active project, searching for **Responses** offered only the most recently updated project's Responses view. The search constructs tool destinations for one project, even though project records themselves are searchable across projects. The omitted project's tool is accessible by opening the project first.

**Fix and verification.** Resolve a project-qualified query such as “Responses trade paper” against all matching projects, or have a generic tool result prompt for a project. With two projects, verify that each Responses destination can be reached from global Search regardless of update order. [Tool destination generation][search-project] · [Project ordering][search-order]

### 15. A saved schedule changes the displayed time zone without labeling it

For a calendar schedule, the timing preview formats upcoming runs in the selected schedule zone and prints its name. The saved card formats the same instant in the computer's zone and omits the zone. A 9 a.m. New York schedule therefore appears as 6 a.m. on a Los Angeles computer. Someone checking the saved schedule has reason to think its timing changed.

**Fix and verification.** Use the schedule's zone on its card. If local time is useful, label it separately. Compare a New York schedule on a Los Angeles machine before and after saving, including a date across a daylight-saving transition. [Preview formatter][timing-zone] · [Schedule card][timing-card] · [Local formatter][task-time]

### 16. A fully stopped batch can still read “Jobs 1/3 done”

With one completed job and two cancelled jobs, the batch screen displayed **Jobs 1/3 done** after all activity had stopped. The numerator includes successful and failed jobs and omits cancellations.

**Fix and verification.** Count all terminal jobs in progress, then show outcomes separately. For this example, show **3 of 3 finished · 1 completed · 2 cancelled**. Check a mixed batch and an entirely cancelled batch, both immediately and after reopening. [Status counts][batch-status] · [Heading][batch-heading]

### 17. Home tells returning users “No projects yet” when loading fails

I forced the initial recent-projects request to fail. Home replaced **Loading projects…** with **No projects yet**, the same message shown after a successful empty response. The Projects index already has a useful load-error state, but Home gives no indication that another attempt might recover the list.

**Fix and verification.** Preserve the distinction between loading, empty, and failed. Show **Couldn't load recent projects** with Retry, keeping any previously loaded rows. Reject the first request and succeed on retry with an existing project. Reserve the onboarding copy for a successful empty result. [Recent projects read][recent-read] · [Home empty state][home-empty]

## Verification of the original findings

The existing frontend suite passed all 3,216 tests across 406 files, and `npm run check:ui` passed. I also ran 13 targeted interaction tests using the app's React components and simulated desktop command responses. These reproduced findings 1–6, 8, 11, 13, 14, 16, and 17, including both batch entry points in finding 3. For finding 5, I separately confirmed the duplicate-root rejection in SQLite using the project's schema. Findings 9, 10, 12, and 15 are grounded in the existing tests, color calculations, or time formatters linked above.

I built the macOS Tauri debug app from `ee5e3f2` with the checkout's frontend embedded and opened `gui/src-tauri/target/debug/bundle/macos/Pipeline.app` by its full path. The installed app and the checkout both report version 1.7.1. I verified the running window independently in **Settings → Conversations**. It contained **Show answer bubbles**, a control added in the audited commit after the 1.7.1 release. [Development build identifier][dev-control]

In that window I inspected Home, Projects, Settings, and New review, and reproduced findings 7 and 11 using the macOS file pickers and keyboard. Findings 1–3 were reproduced with component tests and simulated desktop command responses. Minimum-window clipping, screen-reader announcements, Windows behavior, and a review using live provider credentials remain unverified.

[annotation-save]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/IssuesTable.tsx#L435-L536
[note-start]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/project-surface/ProjectNotes.tsx#L71-L75
[note-action]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/project-surface/ProjectNotes.tsx#L205-L213
[batch-first]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/hooks/app/useReviewLaunch.ts#L180-L221
[batch-plans]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/BatchPanel.tsx#L405-L414
[batch-details]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/BatchPanel.tsx#L858-L912
[usage]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/RunUsageEstimate.tsx#L45-L84
[batch-native]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src-tauri/src/commands/batch.rs#L45-L63
[review-back]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/App.tsx#L414-L444
[variable-init]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/VariablePrompt.tsx#L75-L84
[open-folder]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/ProjectIndexPage.tsx#L100-L119
[workspace-insert]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src-tauri/src/workbench/store/workspaces.rs#L16-L25
[workspace-schema]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src-tauri/src/workbench/migrations/002_independent_workspaces.sql#L1-L12
[project-create]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/WorkspaceProjectDialog.tsx#L116-L158
[project-cancel]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/WorkspaceProjectDialog.tsx#L367-L396
[review-formats]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/PaperSelector.tsx#L11-L18
[project-formats]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/WorkspaceProjectDialog.tsx#L23
[document-types]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/lib/documentTypes.ts#L3-L42
[paper-import]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src-tauri/src/workbench/research/papers.rs#L246-L260
[pptx]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src-tauri/src/document_bundle/pptx.rs#L243-L254
[credential]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/settings/CredentialField.tsx#L18-L95
[settings-save]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/settings/useSettingsDraft.ts#L145-L165
[guide-ready]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/get-started/guide.ts#L184-L233
[guide-test]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/get-started/guide.test.ts#L85-L94
[guide-finish]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/get-started/FinishStep.tsx#L127-L138
[mixed-drop]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/PaperSelector.tsx#L149-L160
[mixed-test]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/PaperSelector.test.tsx#L258-L284
[ask-key]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/project-surface/map/ProjectAsk.tsx#L59-L74
[modal-escape]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/hooks/useModalDialog.ts#L87-L124
[search-guard]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/App.tsx#L236-L249
[model-color]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/WorkspaceModelPicker.css#L63-L72
[palette]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/App.css#L13-L122
[field-labels]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/WorkspaceProjectDialog.tsx#L239-L285
[neutral]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/ui/color-themes.css#L1-L14
[contrast-test]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/ui/semanticColors.test.ts#L65-L97
[timing-choices]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/tasks/Timing.tsx#L117-L162
[timing-save]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/tasks/ScheduleCard.tsx#L225-L239
[search-project]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/AppSearch.tsx#L135-L165
[search-order]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/hooks/useSearchSources.ts#L50-L59
[timing-zone]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/tasks/Timing.tsx#L296-L308
[timing-card]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/tasks/ScheduleCard.tsx#L190-L201
[task-time]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/lib/taskPresentation.ts#L2-L10
[batch-status]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/BatchPanel.tsx#L457-L459
[batch-heading]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/BatchPanel.tsx#L760-L773
[recent-read]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/hooks/useRecentProjects.ts#L13-L32
[home-empty]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/HomePage.tsx#L247-L252
[dev-control]: https://github.com/mdroste/pipeline/blob/ee5e3f230f848fadecffce127af9c04eefd0560d/gui/src/components/settings/PreferenceSettings.tsx#L338-L347
