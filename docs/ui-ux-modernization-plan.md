# Pipeline interface and interaction plan

December 10, 2026 · Pipeline 1.7.1 development checkout · base commit `ee5e3f23`, including local changes

Start with three screens. On **Home**, give returning researchers one action that reopens their work at the right place. In **New review**, give the document and review design most of the room. In **Findings**, let the researcher read a claim, check its evidence, and record a decision without losing their place. These screens establish patterns that Projects, Conversations, and Automations can adopt incrementally. [Open the three layout studies](ui-ux-layout-studies.html).

| Read by workflow | Decisions covered |
| --- | --- |
| [Visual specification](#visual-specification) and [shared controls](#1-distinguish-editable-fields-from-structural-dividers--first--s) | Field visibility, density, type, focus and responsive behavior |
| [Home and navigation](#3-make-home-useful-on-the-first-and-fiftieth-visit--first--m) | First use, returning work, sidebar and search |
| [Projects and documents](#6-simplify-the-project-list-and-folder-intake--next--m) | Intake, project overview, versions, exhibits and dependencies |
| [Conversations](#10-give-the-conversation-to-the-transcript--next--m) | Transcript, search scope, actual assistant context and reading |
| [Reviews](#13-put-the-document-and-review-design-first--first--m) | Setup, confirmation, findings, exports and design authoring |
| [Settings and automations](#18-organize-models-around-usable-connections--first--m) | Connections, monitoring, schedules, appearance and storage |
| [Research tools](#22-make-the-response-letter-an-editing-workspace--next--m) | Response letters, dataset inspection, scripts and builds |
| [Delivery sequence](#delivery-sequence) and [acceptance](#evaluation-and-acceptance) | Dependencies, implementation order and user tasks |

## What the audit found

I inspected the separately identified **Pipeline UX Dev** macOS build from this checkout (`com.pipeline.uxreview.dev`) at 1400 × 800 in dark appearance. The walkthrough covered Home, global search, New review, the dependencies dialog, Designer overview and prompt editing, General and Models settings, active automations, and the built-in example project and report. The review example used its fictional data. Findings about other states and specialized tools below come from the development source, disposable fixtures, and focused tests.

| Surface | What was visible in the development window | Consequence |
| --- | --- | --- |
| Home with an existing project | Three equally sized launch cards above the recent project. Three onboarding actions below it. | A returning user scans two sets of introductory choices to resume work. |
| New review, no model connected | The wider column contained a Models/Steps switch, a short status, and a connection button. The dependency dialog directed the user to Models in text and offered Dismiss. | The recovery action sits behind the dialog. The work of choosing an input and a design has less space. |
| Example report | Ten findings. Each collapsed row carried a checkbox, severity, disclosure and three bordered decision buttons. The report reader already had a resizable outline and reading controls. | Thirty repeated decision buttons compete with ten titles. The existing reader provides a good starting point for a quieter findings view. |
| Project example and Designer | The example grouped Resume, Working set and Attention. The designer showed parallel and sequential stages clearly. Opening a stage introduced a second toolbar and a row of prompt variables. | Preserve the named project actions and stage relationships. Give editing space to the selected item. |
| Settings → Models | Six jump links, the default-model form and review overrides preceded the provider configurations. The first provider began near the bottom of the window. | Finding a usable connection takes a substantial scan, particularly on initial setup. |
| Automations and Search | With another instance owning task execution, Active showed the same diagnostic twice and “No active automations.” Search separately reported incomplete automation results while other results remained usable. | A failed read needs a distinct state. Search already demonstrates how to retain useful partial results. |

The [earlier release audit](releases/ui-ux-audit-2026-12-10.md) records 17 fixes already present in this checkout. In particular, current code retains failed finding edits for retry, prepares each batch document, restores review options on Back, distinguishes a saved key from a verified connection, and supports PowerPoint revisions. These are regression cases for the redesign. The proposed changes reuse those behaviors. The automation queue requires a small native query change to filter outcomes before pagination.

## Visual specification

Pipeline already has a coherent identity in its monochrome desktop shell, bundled typefaces, restrained icons and report reader. Use hierarchy, alignment and the treatment of selected work to carry that identity through the rest of the app.

| Element | Proposed treatment | First application |
| --- | --- | --- |
| Page and pane | Keep the current 24 px default page gutter. Align the title, summary, first row and footer action on a common edge. Give each piece of scrolling content one clear owner. | Home and New review |
| Type | Use the existing 24 px page title, 16 px pane title, 14 px body, 13 px control label, and 12 px metadata roles at default scale. Reserve metadata for dates, counts and paths. Preserve reader-size and typeface preferences. | Findings, file tools and settings |
| Surface and border | Put peer records on one surface with fine dividers. Use an outlined or sunken area for an editable field, selected detail or a meaningful change of context. Reserve elevation for floating controls and dialogs. | Projects list, findings rows, specialist catalog |
| Color and focus | Keep the inverse primary button, existing theme selection colors and semantic status hues. A label or icon also conveys the state. Hover, keyboard focus and current selection must remain distinguishable. | All three studies |
| Actions | Give the immediate task one prominent action. Put related, infrequent actions in a labeled menu. Keep the current item's common actions visible to keyboard and pointer users. | Resume, Preview, finding decisions |
| Width | Choose layouts from the usable **pane** width. At the supported 1024 × 700 window minimum, a dock or expanded rail can leave a much narrower reading pane. At wide widths, pair list and detail. At narrow widths, give the detail the pane and a named Back action. | Findings, exhibit inspector, conversation files, response letters |

Start with the existing [interface tokens](../gui/src/App.css), [shared controls](../gui/src/ui/foundations.css), [typefaces](../gui/src/ui/typefaces.css) and [development specimens](../gui/e2e/ui-foundation.tsx). The studies use sample content and illustrate proposed hierarchy. Actual route names, keyboard behavior, native dialogs and persisted preferences belong to the application.

## Implementation backlog

**First** items address misleading states, establish shared behavior or define the three pilot screens. **Next** items extend those decisions into adjacent workflows. **Later** items are independently shippable refinements. Size reflects the extent of each change. **S** is localized, **M** spans several components and their tests, and **L** crosses a workflow or a frontend/native boundary. Priority applies to the proposal. Narrow correctness fixes within a larger item can ship immediately.

### 1. Distinguish editable fields from structural dividers · First · S

At rest, a shared input or select can have the same fill as its surroundings. Its default strong edge against the surface measures **1.48∶1 in light** (#d4d4d4 on white) and **1.85∶1 in dark** (#454545 on #181818). Give fields a semantic edge of their own. Target at least 3∶1 where the boundary identifies the field. Keep subtle table and pane separators. Pilot the change on the global query, review instructions and project-name input. Check local overrides as well as the shared classes.

Extend the existing color tests across the default and custom palettes. Inspect empty, focused, invalid, disabled and read-only examples on actual form surfaces. Preserve the stronger focus ring and the independent error message. [Field styles](../gui/src/ui/foundations.css) · [Select styles](../gui/src/ui/dropdowns.css) · [Palette tests](../gui/src/ui/semanticColors.test.ts)

### 2. Make density, tabs and focus predictable · First · M

Projects sets an 80 px row minimum irrespective of density. Some console and viewer toolbar labels stay at 12 px when the user increases interface scale. Use the existing row padding, control height and type tokens for interface chrome. Keep code, PDF pages, data-grid virtualization and report scale under their own controls. Migrate the specialist catalog to the shared dialog frame and field roles. Give real tab sets the existing roving keyboard behavior. Keep radio choices such as density in segmented controls.

Add a first-focus **Skip to main content** link. When the user navigates to a page, focus the new heading unless a file, message or form already has a more specific target. Honor reduced motion for programmatic jumps as well as CSS. Verify Compact shows more comparable rows, 125% type scales toolbar labels, arrow keys move among tabs, Escape restores the opener, and background refresh never takes typing focus. [Projects row CSS](../gui/src/components/ProjectIndexPage.css) · [Catalog](../gui/src/components/AutoReviewCatalogDialog.tsx) · [Tab behavior](../gui/src/hooks/useTabList.ts) · [Find navigation](../gui/src/hooks/useFindBar.ts) · [App shell](../gui/src/App.tsx)

### 3. Make Home useful on the first and fiftieth visit · First · M

For a new profile, lead with **Open a project**, **Review a document** and the offline example. For a returning profile, lead with one resumable item and an action named for the destination, such as **Resume conversation** or **View running review**. Use existing deep links when the saved work identifies a revision, line, conversation or run. Follow with short recent-project rows and compact new-work actions. Move introductory actions to Help once the user has established work. Leave them reachable through setup.

Home currently withholds the whole continuation list while conversations load. Render an already-known live run immediately. Reserve a stable place for asynchronous rows and do not displace a focused target. Give the sidebar the same recent-project loading/failure state and Retry as Home. In the first-run guide, offer an offline example on the first screen and return from either tutorial to its launch point. Verify fresh offline, populated, running, stale and failed reads, plus an unsent draft reopened at the correct destination. [Home](../gui/src/components/HomePage.tsx) · [Data and routes](../gui/src/components/HomeRoute.tsx) · [Continuation targets](../gui/src/lib/homePickUp.ts) · [Guide host](../gui/src/components/get-started/GetStartedHost.tsx)

### 4. Give global and project navigation distinct destinations · Next · M

The Projects label navigates while a separate chevron expands it. The Reviews and Automations labels expand groups. In compact project mode the same review glyph can represent a global section or a project tool. Use the label to open a stable landing view and a separate disclosure to reveal children. Pilot **Reviews → History** and **Automations → Active**. Keep New review in New and in the expanded Reviews group. Visibly group project tools under the project identity and name both scope and destination in compact tooltips and accessible names.

Check an expanded and manually collapsed rail with a long project name, a report deep link, and an active automation. Opening project findings must retain the intended project. Resizing must respect manual rail preferences. In a later pass, consider Back/Forward in the title bar only after guarded edits, local reading positions and platform caption controls work through the typed router. [Rail](../gui/src/components/NavRail.tsx) · [Project shortcuts](../gui/src/components/nav-rail/ProjectShortcuts.tsx) · [Router](../gui/src/lib/router.ts)

### 5. Make Search stable while sources arrive · Next · M

Put the query first, scope and type on a compact second line, and a single coverage indicator near the results. Keep each group's **Show more** beside that group and outside selectable result options. Retain partial-results and Retry information through the coverage disclosure. Keep the selected result by stable entry ID as more sources return. Use index for presentation only. If the result disappears, move predictably to the nearest surviving item and update the active descendant.

Test a keyboard user selecting the third result before a higher-ranked match arrives. Enter must open the originally selected item. Repeat with an input method editor, a failed source, many project-specific tools, a zero-result filter and enlarged text. [Search and result groups](../gui/src/components/AppSearch.tsx) · [Source loading](../gui/src/hooks/useSearchSources.ts) · [Search regression cases](../gui/src/components/AppSearch.test.tsx)

### 6. Simplify the project list and folder intake · Next · M

Use a project row with name, one useful secondary line, last activity and a trailing menu. Show a pin or attention indicator where it carries information. Clicking the name should continue opening the saved destination. Keep **Open overview** in the row menu along with existing project actions. Make the independent Overview destination discoverable on focus. In the creation sheet, start with folder selection, suggest an editable name, and give the selected path and file-format hint a wrapping line of their own. Keep assistant access visible and starting-document choice optional.

Verify long paths, pinned and archived projects, an interrupted edit and a folder already registered under a different name. After creation succeeds, skipping document selection must leave a single reopenable project. [Project index](../gui/src/components/ProjectIndexPage.tsx) · [Project menu](../gui/src/components/ProjectMenuItems.tsx) · [Creation sheet](../gui/src/components/WorkspaceProjectDialog.tsx)

### 7. Put actionable work first on the project overview · Next · M

When a paper map exists, its left column groups Paper, Exhibits, Theory and Working set. Below the two-column breakpoint, those sections precede attention items in the other column. Promote one outstanding decision or interruption alongside Resume, then show the paper and its working set. Group the remaining checks and changes by consequence. Make DOM order follow reading order in a narrow pane. Keep the existing shorter layout for a project without a paper.

Connect the visible **Ask** button and Cmd/Ctrl+J to the same scoped project palette. Keep **New conversation** for a blank thread. Check an interrupted project, no-paper folder, slow map, stale snapshot, dismissed suggestion and long project. A question with an exhibit mention should open as an unsent draft from either entry point. [Overview](../gui/src/components/project-surface/ProjectOverview.tsx) · [Map layout](../gui/src/components/project-surface/map/ProjectMap.css) · [Ask palette](../gui/src/components/project-surface/map/ProjectAsk.tsx) · [Destination wiring](../gui/src/components/project-surface/ProjectDestination.tsx)

### 8. Put documents and their versions under the reader's control · Next · M

The empty reader asks the user to add a document, but Add document sits inside its selector. Compare initially pins the open revision and can show two identical panes until the user changes one. Put **Add document** in the empty state and normal toolbar. Separate the document switcher from a **Compare versions** picker showing document title, type and capture date. Suggest the preceding revision of the same document when one exists. Allow another document, including a second slide deck, to be chosen deliberately. Label both panes throughout.

For a newly opened PDF with no saved location, show its page view. A saved position or cited source passage takes precedence. Keep the full revision identifier in Details. Verify a one-version document, several decks with similar names, an unavailable PDF preview, and a note linked to a passage in an older revision. [Document toolbar](../gui/src/components/project-surface/ProjectDocuments.tsx) · [Selector](../gui/src/components/project-surface/DocumentControls.tsx) · [Reader](../gui/src/components/WorkspaceDocumentReader.tsx)

### 9. Separate project relationships from the drawing limit · First · M

Flow caps each visible lane at 18 nodes. A disposable fixture with two scripts and 19 linked exhibits reproduced a misleading result. A visible script reported no reachable exhibit with the cap at 18. Increasing only the cap to 19 restored its connection to exhibit 19. Compute adjacency and reachability from the full map, then choose a smaller graph to draw. Keep the cap for legibility. Give the selection a named list of upstream and downstream items, a remaining count and type-to-find across hidden items.

At a narrow width, show named relationships even when curves disappear. The Tables & figures inspector currently follows the whole list in a narrow pane. Open selected detail in place and restore the originating exhibit, scroll and filter on Back. Test a link to exhibit 19, cycles or repeated paths, and a direct jump from Overview into a 40-exhibit project. [Flow calculation](../gui/src/lib/project-map/flow.ts) · [Flow display](../gui/src/components/project-surface/map/ProjectFlow.tsx) · [Exhibit inspector](../gui/src/components/project-surface/map/ProjectExhibits.tsx)

### 10. Give the conversation to the transcript · Next · M

A chat-only desk can show the desk toolbar, conversation switcher/actions, and a tab bar for a single thread before the transcript begins. Use the active title as the switcher. Show the tab strip once there are two open threads. Keep Files, Find and the overflow menu reachable from the heading. In a narrow dock, let an inspector or file use the pane and offer **Back to conversation** at the previous message. Preserve keyboard tab reordering, per-thread drafts, exact file locations and the original desk layout.

Wire the outline's existing older-history action to the transcript cursor in the actual workspace. With older pages outstanding, describe the search scope and offer **Search earlier messages**. Show the matching passage in context instead of always showing the beginning of a message. Test a match on an unloaded page and after character 300, alongside an unsent draft, at 320 px and in a wide desk. [Desk](../gui/src/components/WorkspaceDesk.tsx) · [Inspector wiring](../gui/src/components/workspace/WorkspaceInspectors.tsx) · [Outline](../gui/src/components/WorkspaceConversationOutline.tsx) · [Transcript paging](../gui/src/hooks/useWorkspaceTranscript.ts) · [Files pane](../gui/src/components/WorkspaceArtifactsPane.tsx)

### 11. Tell the researcher what a conversation can actually use · First · M

The context inspector labels every available catalog module “Enabled tools.” Native code separately computes availability across the catalog and the effective modules enabled for the selected profile. An available tool omitted by that profile can therefore appear enabled. Display the returned `enabledModules` with catalog names. Distinguish tools from context sources, keep unavailability reasons, and put module IDs and the assembled text behind Details. Keep truncation visible when the context exceeds its budget.

Align attachment gestures with their stated purpose. **Add to message → Choose files** should attach the readable revisions just as a drop does. Show the receipt per file, including partial failures and retry. Use a separate labeled action to change the conversation's active document. Test an available-but-disabled tool, optional metadata absent, two revisions with the same filename, a mixed-validity drop and an unfiled conversation. Opening the panel or changing a draft must send nothing. [Context inspector](../gui/src/components/WorkspaceContextInspector.tsx) · [Native effective modules](../gui/src-tauri/src/workbench/research/harness.rs) · [Attachment flow](../gui/src/components/WorkspaceAttachmentsPanel.tsx) · [Source chips](../gui/src/components/WorkspaceContextTray.tsx)

### 12. Give equations and tables consistent reading treatment · Next · S

Messages already support GitHub-flavored Markdown and KaTeX. Wide Markdown tables have no dedicated message-table scrolling treatment. Share a small table renderer between compatible reading surfaces. Put overflow on the table region, preserve semantic headers, and align numeric columns when their type is known. Keep Markdown copy and the normal message context menu. Use ordinary body type for authored prose. The report stylesheet currently assigns metadata styling by position to a paragraph after a title and footer styling to the final block. Target actual generated metadata and footers instead.

Verify a regression table with eight columns, an equation wider than the dock, a report whose last paragraph is its recommendation, and a report ending in a list. At enlarged reading size, only oversized content should need horizontal scrolling. Test with answer bubbles both enabled and disabled. [Message rendering](../gui/src/components/WorkspaceTranscriptMessage.tsx) · [Markdown components](../gui/src/components/file-workspace/markdownComponents.tsx) · [Report typography](../gui/src/App.css) · [Report reader](../gui/src/components/ReportViewer.tsx)

### 13. Put the document and review design first · First · M

New review allocates its columns in a 1∶1.12 ratio, with the larger one given to Models/Steps. Give the main column to document selection, review design and optional instructions. With a working configuration, summarize the model team, connection and overrides in a small editable region. Expand the relevant controls when a selected design requires attention. Put Steps under the review design. Keep document-free and folder designs usable. Keep Preview pinned and distinguish it from the eventual action that starts work.

Replace the three-at-a-time comparison pager with a searchable chooser. Describe designs by outcome, inputs and output. Distinguish built-ins from the user's designs and retain Edit/copy affordances. A setup blocker should offer **Open model settings** or the relevant PDF remedy directly and restore the entered review on return. Verify a single connected provider, a multi-provider custom review missing a required connection, folder input, two slide decks, cancellation, and Back with a customized option. [Setup grid](../gui/src/components/RunSetupPanel.css) · [Setup](../gui/src/components/RunSetupPanel.tsx) · [Design comparison](../gui/src/components/review-setup/ReviewWorkflowComparison.tsx) · [Descriptions](../gui/src/lib/workflowDescriptions.ts) · [Dependencies dialog](../gui/src/components/DepsCheck.tsx)

### 14. Put the decision to start a review on one screen · First · M

At the top of the final preview, show the documents, design, recipient providers, expected calls, priced estimate, any unpriced portion and all blocking or budget warnings. Identify the affected file next to each warning. Show the full roster, token arithmetic, per-step access and detailed plan in disclosures. The same summary should serve New review and Batch reviews. Keep the existing per-document prepared plans as the source of every figure. Distinguish a per-review limit from a batch total. Use a verb and quantity on the launch control.

Verify a 20-document batch with its only warning on the final document, mixed priced/unpriced calls, zero-priced local work, a stale plan, a missing input and a review without cost information. At minimum window size and enlarged type, the first summary must communicate the outstanding warning before the user can start work. Back must preserve their choices. [Single preview](../gui/src/components/RunPreview.tsx) · [Batch usage](../gui/src/components/BatchUsage.tsx) · [Roster](../gui/src/components/PreparedModelTable.tsx) · [Batch preparation](../gui/src/lib/batchReview.ts)

### 15. Pair each finding with its evidence and decision · First · L

Use a compact list with finding title, severity and current decision. Give the selected item space for the full claim, note, source location and status of the cited evidence. Show **Accept**, **Reject** and **Done** together for that item. Keep frequent actions one click away on focused rows. Put checkboxes in a **Select findings** mode with the current bulk-action semantics. Show “Reviewed X of N” from all three recorded decisions. On wide screens, keep evidence beside the selection. In a narrow pane, use **Back to finding** with a stable origin.

Carry the run ID, finding ID, citation target, filter and return focus through source navigation. Reuse the existing PDF-page and file-line targets. Distinguish missing, partially verified and unverified evidence. Keep the full report and stand-alone Sources tab. Test 40 findings, an equation, a missing source page, a rejected note save, a cross-project deep link, a hidden bulk selection, and selecting the next row from the keyboard. Back must restore the same finding and scroll position. [Finding state and actions](../gui/src/components/IssuesTable.tsx) · [Report navigation](../gui/src/components/ReportWorkspace.tsx) · [Source reader](../gui/src/components/report-workspace/LocalSources.tsx)

### 16. Make run recovery, comparisons and exports legible · Next · M

A rejected Stop-step request currently re-enables the control without explaining the failure in either live-run view. Show a step-scoped reason and Retry. Clear it when a newer terminal event arrives. Focus the step heading when entering compact detail and restore the invoking step on Back. Show human-readable design names and shared work statuses in Batch, keeping technical IDs in Details. Keep distinct finished, failed and stopped counts.

In Compare, expose links to both dated reports in the column headers, label deterministic counts as changes to **step outputs**, and put the cost of the optional model comparison next to its action. Use one completion treatment for file-producing exports with the returned filename and **Show in folder**. Keep annotation placement counts, package details and confirmation for exports that contain sensitive material. Test stop failure followed by success, mixed batch outcomes, keyboard access to both originals, one canceled native save and a partially anchored export. [Live run](../gui/src/components/review-run/NowView.tsx) · [Step inspector](../gui/src/components/review-run/StepInspector.tsx) · [Batch](../gui/src/components/BatchPanel.tsx) · [Comparison](../gui/src/components/ComparePage.tsx) · [Export formats](../gui/src/components/ReportFormatItems.tsx) · [Existing PDF receipt](../gui/src/components/PdfExportResult.tsx)

### 17. Give Designer one vocabulary and more room for the prompt · Next · M

Keep the overview's readable grouping of parallel steps. Generate the overview tiles and stage chooser from the same presentation model so a stage has the same name in both. Show disabled steps in a collapsed editing list. Move reference warnings into a scrollable list beside Save, preserving deep links to the affected fields and making blocking validation visible. Give the prompt one searchable **Insert variable** control with token meaning and scope. Insert at the caret or over the selection. Return focus to the same stage when leaving the editor.

The gallery already includes seven local template definitions. Add a read-only preview of stages, inputs and outputs using the existing overview builder, then **Add and use** when the user chooses a design. Browsing should create or activate nothing. Test a folder workflow, disabled last reviewer, many variables, 20 warnings at enlarged type, and a template preview closed without adoption. [Stage options](../gui/src/components/pipeline-editor/stageOptions.ts) · [Overview model](../gui/src/lib/workflowOverview.ts) · [Warnings](../gui/src/components/pipeline-editor/WorkflowWarnings.tsx) · [Prompt editor](../gui/src/components/PromptEditor.tsx) · [Gallery](../gui/src/components/WorkflowGalleryPage.tsx)

### 18. Organize Models around usable connections · First · M

Start with the default model and a short list of provider rows. Each row should show the connection method, whether it works for conversations and/or reviews, its last known verification state, and one action such as **Connect**, **Check connection** or **Manage**. Expand credentials and troubleshooting for the selected row. Keep review-stage overrides available in their own section. Preserve the distinct ChatGPT conversation account and review connection paths. A saved key should only be called verified after the existing successful check.

Reuse current connection-status and save-response data. Let Settings Search and direct links expand the named row and focus the target. Do not initiate a verification or billable action simply to display the page. Check no provider, one verified provider, a saved unverified key, failed save with Retry, and a custom design that uses a second provider. [Settings route](../gui/src/components/SettingsPage.tsx) · [Provider configuration](../gui/src/components/settings/ProviderSettings.tsx) · [Status presentation](../gui/src/components/settings/ConnectionStatus.tsx) · [Search targets](../gui/src/components/settings/navigation.ts)

### 19. Make Automations a reliable queue · First · L

Give Active and History different filters. A user looking for work waiting on them should not need to distinguish 17 engine states. Keep Search visible, move optional project/type filters behind **Filter**, and show applied filters beside it. Group outcomes by meaning and preserve the exact technical state in detail. Map those groups to the native states **before pagination**, using the existing kind plus ID identity. Show time and reason on each row. A finished entry without a reason needs its actual outcome in place of “Ready for the next step.”

Resolve the native error case seen in this audit first. A failed initial read should show one recoverable notice and an unknown state. A failed refresh should retain the previous rows and mark them stale. Deduplicate equivalent event and refresh notices while keeping distinct actionable failures. For a lock owned by another instance, identify the available recovery; offer retry after the lock clears. Show the new-user empty state only after a successful empty read. Test equal IDs across types, results that span pages, a locked owner, failure after success, and Back from narrow detail to the same filtered row. [Automation page](../gui/src/components/TasksPage.tsx) · [Responsive layout](../gui/src/components/TasksPage.css) · [Shared work states](../gui/src/lib/workStatus.ts) · [Native filter](../gui/src-tauri/src/orchestration/store/automations.rs)

### 20. Show a schedule the way the user specified it · Next · M

Lead with **Now**, **Later**, **Repeat** or **Project event**. Reveal recurring presets inside Repeat. Use one formatter for the timing editor, confirmation and saved row, for example “Weekdays at 9:00 AM · America/New_York.” Follow that rule with its next occurrence, pause state or reason for waiting. Retain native occurrence computation and zone labeling.

Order task, investigation and discovery previews by objective and output, scope and models, timing, then budget and permissions. Reuse presentation only. Each workflow keeps its own prepared records, consent and launch handler. Verify weekday recurrence across daylight-saving time, an interval with an anchor, paused schedules, blocked previous runs, and zero work performed on preview. [Timing editor](../gui/src/components/tasks/Timing.tsx) · [Saved schedule](../gui/src/components/tasks/ScheduleCard.tsx) · [Rule presentation](../gui/src/components/tasks/schedulePresentation.ts) · [Task preview](../gui/src/components/tasks/ScopePreview.tsx) · [Discovery builder](../gui/src/components/self-discovery/Builder.tsx)

### 21. Let researchers evaluate appearance and storage settings in context · Later · M

The custom palette picker lists names, and editor/report appearance is configured from form controls alone. Show named swatches using the real theme tokens, one representative project row and a short report excerpt. The sample should reflect the user's density, report typeface and reading size. Keep existing saved values, System behavior and rollback on a failed settings write. Verify each palette in both modes, keyboard selection and the bundled sans/serif pair.

In Data & Storage, distinguish the active research folder, the sync transport folder and backup archives. Put actual sync status, conflicts and pending local changes first. Show **Restart required** when a changed location is pending. Move connected-device administration and cleanup details behind their corresponding actions. Preserve ownership explanations, restore confirmation and cleanup preview. Opening Settings should not trigger a disk scan. [Appearance](../gui/src/components/settings/PreferenceSettings.tsx) · [Storage location](../gui/src/components/StorageSettings.tsx) · [Sync](../gui/src/components/sync/DropboxSyncSettings.tsx) · [Backup and cleanup](../gui/src/components/WorkspaceResearchDataSettings.tsx)

### 22. Make the response letter an editing workspace · Next · M

Once a response matrix exists, two import panels still precede it. Selected-response links sit above the matrix and the draft form below. Give the user a list with referee/comment number, a short passage and disposition. Beside it, keep the selected comment, response draft, supporting evidence and outstanding flags together. Show actual link counts instead of “Links recorded” whenever there are no export flags. Keep Import visible as a secondary command and prominent in the empty state.

At narrow widths open one response with **Back to comments**. Use exact response IDs when saving or linking evidence. Preserve the unsaved-edit guard, the choice to include review comments, and export-preview invalidation after edits. Test the existing 24-comment fixture, two referees, a row with zero links, a declined discard and a stale letter preview. [Responses](../gui/src/components/research-studio/Responses.tsx) · [Evidence links](../gui/src/components/research-studio/ResponseLinks.tsx) · [Populated fixture](../gui/e2e/overviewFixture.ts)

### 23. Make a research dataset easier to inspect · Later · M

In Files, the variable dictionary and value-label sets appear separately. The view caps the displayed entries in a set at twelve. In row view, a decoded label occupies the cell and the original value is primarily available on hover. Put variable-name/label search above the dictionary, reveal a variable's mapping in place, and show **Labels / Codes** when a mapping exists. Give keyboard users the same access to values and labels. Communicate partial loading and native caps.

Reuse the metadata and rows already returned. Do not scan the full file to produce counts or offer a search that implies it covered unloaded variables. Verify long Stata labels, a mapping with more than twelve returned values, extended missing codes, partial dictionaries and the read-only Parquet path. [Dataset viewer](../gui/src/components/file-workspace/viewers/DataViewer.tsx) · [Table](../gui/src/components/file-workspace/viewers/TableViewer.tsx) · [Format fixtures and tests](../gui/src/components/file-workspace/viewers/DataViewer.test.tsx)

### 24. Make execution approvals readable across tools · Next · M

A script launched from Files presents a multiline JSON preview. Manuscript builds and Jobs display a command joined with spaces, which can obscure argument boundaries in paths. Use one presentation for executable, ordered arguments, working directory, access, time limit and expected outputs. Each argument must remain inspectable exactly as supplied, including empty arguments and spaces. Keep the action specific to its destination, such as **Test**, **Run script** or **Build manuscript**.

Render the existing prepared request without reconstructing a command string or changing its execution. Preserve each surface's approval fingerprint, expiration and receipt. Test spaced paths, empty arguments, no expected output, several outputs, dismissal and an expired approval. [Scripts](../gui/src/components/project-surface/ScriptRunControls.tsx) · [Builds](../gui/src/components/research-studio/ManuscriptBuildReview.tsx) · [Jobs](../gui/src/components/research-studio/Jobs.tsx)

### 25. Give Help, notifications and collections precise destinations · Later · M

These are separate small changes and can ship independently.

| Entry point | Proposed interaction | Check |
| --- | --- | --- |
| Help search | Show one title and matching passage per topic. Open the selected heading. Preserve the previous accordion and scroll state when the query clears. | Search for text in a collapsed reference, open the result, and return to the same results or reading position. [Help content](../gui/src/components/help/HelpContent.tsx) |
| In-app automation notification | Open the exact task, investigation or discovery by kind and ID. Explain when a test notification is suppressed by the selected preference. Keep native notification text free of project contents. | Two runs with the same ID and different kinds open correctly. A deleted run returns to its list. [Notification actions](../gui/src/lib/appNotifications.ts) · [Typed routes](../gui/src/lib/router.ts) |
| Review collections | Put report membership and the issue ledger ahead of collection administration. Place rename, description, trash and restore under a named management action. Keep the term **Review collection** wherever an adjacent link opens a research project. | Open a collection by deep link, locate the cited report, then restore a trashed collection. Autosave failure must keep the pending edit accessible. [Collections](../gui/src/components/ProjectsPage.tsx) · [Issue ledger](../gui/src/components/ProjectIssueLedgerPanel.tsx) |

## Delivery sequence

| Increment | Deliverable and dependencies | Exit decision |
| --- | --- | --- |
| 1. Small correctness fixes | Ship the full-map calculation in 9, the effective-module list in 11, report-body typography in 12, the failed-stop feedback in 16, and the failed-read state in 19. These are local changes with separate reproductions. | The 19th exhibit is reachable, the disabled tool is absent from Enabled, substantive final blocks retain body type, and native failures produce one actionable message. |
| 2. Shared visual foundation and Home | Add the field role, density rules and focus behavior in 1–2. Use Home (3) to establish the heading, primary action and row treatment. Apply the same recent-project read state to the rail. | Compare development-window captures at default and minimum size. Fresh, returning and running profiles each expose the correct first action. |
| 3. Review setup through launch | Implement the Models summary (18), New review (13), then confirmation (14). Use the same prepared-data summary for both batch entry points. | A researcher can choose a design and identify recipients, estimated usage and the file responsible for a warning without opening advanced controls. |
| 4. Report reading and decisions | Build the Findings workspace (15). Carry source and focus identity through Back. Complete reader tables (12) and consistent completion receipts (16). When Findings is available, enrich Home resume with a lightweight last-visited run/finding pair and acknowledged decision counts. | A saved report resumes at a specific finding when known. Missing IDs fall back to the report. Looking at a source and returning preserves the filter, note and position. |
| 5. Projects and conversations | Extend row and pane conventions to 4–11 and 22. Prioritize document comparison, exhibit detail and conversation history. Keep independent fixes from increment 1 in place. | Open a project, compare versions, ask about a passage, find an old answer and return to the same evidence using keyboard alone. |
| 6. Automations and specialized tools | Complete 17 and 19–20, then 24. Schedule the refinements in 21, 23 and 25 independently. Each migration keeps its native workflow owner. | Filter a mixed queue across pages, explain a saved recurrence, inspect a template without activating it, and read an exact host command before approving. |

Search (5) can proceed alongside the Home pilot once focus/selection behavior is specified. Maintain the current lazy route imports and idle review preload. Home should read lightweight metadata rather than loading reports, project maps or full transcripts. Use an existing screen as the first real consumer of any new shared component. Local feature styling can then migrate as each workflow is touched. [Route loading](../gui/src/components/app/routePages.ts) · [Review preload](../gui/src/components/reviewPreload.ts) · [Performance audit](performance-audit-2026-12-10.md)

## Evaluation and acceptance

Use the same disposable research project for before/after runs. Capture desktop windows at **1400 × 800** and **1024 × 700**, then exercise **320–480 px content panes** within supported windows. Include comfortable and compact density, light and dark, one nondefault palette in each mode, 125% interface type, 150% report type, reduced motion and Windows forced colors. Use both the macOS and Windows development builds. Capture a populated state and a broken/empty state for each pilot. Existing fixtures cover a [full app](../gui/e2e/app-full.tsx), [workspace layouts](../gui/e2e/workspace-layout.tsx), [example review](../gui/e2e/example-review.tsx) and [project overview](../gui/e2e/overviewFixture.ts).

| Task to give a researcher | Proposed acceptance target |
| --- | --- |
| Resume a saved finding or unfinished conversation from Home | One activation when it is the featured item. The destination, project and saved location are correct. |
| Try Pipeline on a fresh machine | Reach an offline example from the first screen without entering credentials. Finish or leave it and return to the same setup point. |
| Preview a batch with a warning on the final document | Identify its filename, known cost, unpriced portion and recipients before authorizing. Opening Preview makes no model call. |
| Inspect supporting evidence, then decide on a finding | One action opens the evidence. At most one Back restores the exact finding. Check this with a keyboard and screen reader, including a failed note save. |
| Compare two slide revisions, then follow a specific exhibit | Both version labels remain available. An exhibit beyond the graph's drawing limit is findable and its linked script is named. |
| Find an old answer and check what context a new turn would receive | Previously unloaded messages are discoverable. An available, disabled tool is never presented as enabled. The correct source revision is identifiable. |
| Check a scheduled automation created in another time zone | The recurrence rule, zone and next occurrence agree in the editor and saved row. A failed list read yields a recovery state. |

Run focused component tests for each changed workflow, the shared UI contract check (`npm run check:ui`), the frontend build and the existing native tests where a query or IPC payload changes. Include VoiceOver, Narrator, keyboard-only operation and native dialog return focus in manual qualification. Before adopting a layout across the app, observe a researcher who has used Pipeline and one who is new to it complete the pilot tasks. Record completion, wrong destinations, Back steps and any missed warning. These proposed targets have yet to be measured with users.

The focused component suites passed. They covered 64 shell/onboarding cases, 90 review cases, 37 specialist-tool cases, 14 designer cases, and 50 controls, automation-list and inspector cases. These characterize current behavior. The Flow counterexample also ran against the development graph functions. Native observation in this pass was limited to the macOS development build in dark mode. Windows rendering, assistive-technology announcements, live paid reviews and the proposed layouts in production remain to be evaluated.
