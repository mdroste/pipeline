# Reviews

A review asks several AI reviewers to assess a document, then combines and
checks their comments. Pipeline saves the report, each reviewer's response,
and the source material. Start from **Home → Review**. You don't need a
project.

Choose your document, review design, and model on **New review**. Use **Preview**
below the setup choices to check model calls, estimated use, and data sharing
before starting.

## Follow a running review

A running review lists its steps on the left. **Now**, pinned above the list,
shows the step the review is on, the run's clock, what is running in that step
with each reviewer's latest log line, and what the review detected about the
paper. Stop a single running step there with **Stop this step**; **Cancel
review** at the top stops the whole review.

Reviews run unattended. If a reviewer needs clarification, Pipeline leaves
the question unanswered. Reviewers should use the evidence they have and
flag any uncertainty that affects a conclusion. Pipeline does not choose
an option or grant permission on your behalf.

Click any step that has started to open it:

- **Output** shows its response as it arrives. Markdown is formatted and JSON
  fields expand individually. **Source** shows the text, and **Copy** copies
  it. Some providers send text as they write; others return it only when the
  call finishes.
- **Activity** lists that step's log lines, with search, a level filter, and
  clock times.
- **Request** shows the model, tools, limits, and prompt the step sent, and
  its token counts.

The page stays on the step you opened while the review moves on; the **Now**
row keeps showing what is running. To go back, click **Now**, the **‹ Now**
button above the step's title, or press Esc. **All activity**, below the list,
keeps the whole run's log. In a narrow window the steps follow the Now view,
and an opened step fills the page.

When the report opens, the log moves to the report's **Run log** tab, which
also shows how long each step took and the tokens it used. Saved responses,
including rejected attempts, are in **Sources**. A review that fails or is
cancelled keeps its step list; **Read saved responses**, or **Saved
responses** in **All activity**, reads the retained model outputs one at a
time. Live previews have a size limit; large responses use pages, and
truncated saved previews provide **Open full response**. Older reviews that
saved no log have no **Run log** tab.

## Choose an input

Choose a PDF, Word `.docx`, PowerPoint `.pptx`, `.tex` file, or LaTeX project folder.
Older `.doc` files aren't supported, so save them as `.docx` first. The
[command line](cli.md) also accepts Markdown and plain text.

Use LaTeX source when you have it. Pipeline reads the text and equations
directly and follows `\input` and `\include` to other files. If a compiled PDF
sits beside the source, with the same name as the main file or named
`paper.pdf`, `main.pdf`, or `manuscript.pdf`, Pipeline uses it for page
images.

A `.tex` file that isn't saved as UTF-8 is read as Windows-1252, and the report
notes it so you can check accented characters. A project can bring up to 512
files and 256 MB into a review. Figures past either limit are left out and
listed in the report's quality notes, and the review continues.

A PDF has to be converted to text first, which can lose equations, tables, or
reading order. See [PDF extraction](#pdf-extraction).

For slides, choose **Slide Review** and select a PDF, PowerPoint `.pptx`, or
Beamer `.tex` file. Use the folder picker for a Beamer project with included
files. Save older PowerPoint `.ppt` decks as `.pptx` first.

Pipeline automatically renders slide sources to PDF and saves page images
for reviewers to inspect. The source text and equations remain available too.

PowerPoint rendering uses an installed [LibreOffice](https://www.libreoffice.org/download/download-libreoffice/).
The PDF includes hidden slides in their original order; speaker notes stay
separate. Missing fonts or unsupported PowerPoint features can change the
converted layout.

Beamer compilation uses an installed TeX distribution with Beamer, such as
[MacTeX](https://www.tug.org/mactex/) or [TeX Live](https://www.tug.org/texlive/).
Pipeline uses pdfLaTeX by default, or XeLaTeX when the source loads fontspec
or unicode-math. A `% !TeX program =` line can select pdfLaTeX, XeLaTeX, or
LuaLaTeX. Linux also needs bubblewrap.

On Windows, install native [TeX Live](https://www.tug.org/texlive/) or
[MiKTeX](https://miktex.org/download) with Beamer. Pipeline checks PATH and the
usual installation folders. A missing engine stops the review with an
installation message. Compilation uses native Windows TeX directly; it does
not switch to WSL or install missing packages.

macOS and Linux add a filesystem sandbox around TeX. Windows runs the installed
engine with shell escape disabled, without that filesystem sandbox.

Compilation uses a private source copy with shell commands disabled. Source
frames and PDF pages have separate references because overlays can change
pagination. Rendering stops after two minutes or when a review limit is reached.
Generated PDFs can be up to 64 MiB.

If conversion or compilation fails, the review continues with source content
and explains the missing visual evidence. Open **Slide rendering log**
for details. Successful runs include **Rendered slide deck** and page images.

Large document structure indexes are split into pages that reviewers can
read as needed. Equations, tables, and source references remain available
even when they do not fit in one index file.

## Choose a review

| Review | What it does |
| --- | --- |
| Paper Review | Assesses the argument, presentation, and contribution. Adds subject and method specialists, combines their comments, and checks them against the paper |
| Slide Review | Assesses a deck's argument, figures, readability, and slide order. Comments cite slide numbers |
| Grant Proposal Review | Assesses aims, feasibility, readability for the panel, and consistency, then combines the comments |
| Deslopify | Finds formulaic prose and suggests replacements suited to the document's subject, audience, and style |

The gallery also has **Revision Response Check**, **Literature Positioning
Scan**, **Thesis Chapter Review**, **Rubric-Based Review**, **Reference
Check**, **Replication Package Readiness**, and **Paper and Code Check**. Each
template lists the inputs it needs.

A review of a folder, such as a replication package, reads a private copy. The
copy leaves out hidden items, symbolic links, and generated folders such as
`.git` and `node_modules`. It holds up to 2,000 files and 256 MB,
with no file over 32 MB, and keeps the smallest files when a folder is larger.
A review of three or more folders gives each a smaller share of the file limit.
The preview says when files won't fit, and the review's log lists everything
left out. The review sees the names and sizes of large files but can't open
them.

### Check a paper against its code

**Paper and Code Check** compares each table and figure in a paper with the
code that writes it. Choose the paper as the document: LaTeX, Quarto, R
Markdown, Word, or PDF. Then choose the code folder, such as the replication
package. The paper can be inside that folder or elsewhere. Nothing in the code
is run.

The review has four parts:

1. Pipeline reads the paper and the code without a model. It ties each table
   and figure to the script that writes the file it shows, and records what it
   couldn't tie and why. A picture in a Word paper is tied by its bytes to the
   file a script wrote. A PDF has no source to read, so Pipeline uses the
   paper's source in the code folder if there is one.
2. A model fills the gaps. It proposes the script for each table and figure
   Pipeline couldn't tie. When Pipeline can't read the paper's tables and
   figures, the model lists them too. Pipeline's own links always stand.
3. A model compares each table and figure with its code: the sample, standard
   errors and clustering, fixed effects and controls, variable definitions,
   the estimator, weights, and the number of observations. It also lists what
   it checked and what it couldn't.
4. The comparisons are combined, then checked against the paper and the code,
   as in Paper Review.

The report starts with a coverage table. Each row names a table or figure,
the script and line that writes it, and who made the link. Its status is
checked, partly checked, not tied to code, typed in the paper, or not checked,
with the reason. A comparison that checked nothing counts as **Not checked**.
**Model** in the link column, or "listed by the model" after a name, means a
model made that link or found that table, not Pipeline. Check those links
before you rely on a finding. The findings follow, grouped by area. Each
quotes the paper and the code, with the file and line.

The review compares up to 20 tables and figures, main text first, and lists
the rest as not checked. To compare more, raise **Max items** on the **Compare
with Code** step, up to 100.

### Editing prose with Deslopify

Deslopify identifies the document type and selects one to three topic reviewers.
It checks stock phrases, unnecessary contrasts, defensive framing, misplaced
jargon, repetition, and formulaic paragraphs. A final reviewer checks that
each replacement preserves the source's claims and qualifications.

The report lists each original passage, its location, a suggested replacement,
and the reason for the edit. Pipeline checks quotations against the captured
readable text and checks for overlapping edits or missing companion edits.
Accept edits marked **Accept together** as a group. The report preserves
source syntax in text blocks and identifies incomplete coverage and unresolved
wording. Check extraction uncertainties against your original document.

A final editor assesses meaning and the combined effect of the proposed edits.
Review the suggestions before applying them; this assessment is an AI judgment.
Deslopify assesses writing style, not whether AI wrote the document. Your source
stays unchanged.

#### Match my writing

When you have style notes or papers marked as style examples in
[About you](settings.md#about-you), **New review** shows **Match my writing**
below **Additional instructions** for Deslopify. It's on unless you turn it off
for that review. The topic reviewers, the editor, and the final reviewer then
receive your style notes and up to three passages from your marked papers, and
suggest replacement text in your voice. Your Additional instructions come first.
They don't receive your background, and they're told never to edit, quote, or
cite your papers.

The launch preview says when editors will match your writing. Each run keeps a
copy of what it sent under **Sources → Context**, and Resume and Regenerate
use that copy even if you change About you later. The CLI and automations don't
send your writing. Other review designs don't use it.

Use the supported document inputs above. Export website pages to PDF; the CLI
also accepts text and Markdown snapshots.

### How Paper Review picks reviewers

Paper Review first reads the document to identify its field, methods, and
type. If the document doesn't fit the selected review or is too hard to read
to identify, the review stops before assigning reviewers and explains why.

When Paper Review recognizes the document, it runs:

- three core assessments: argument, presentation, and contribution;
- one or two subject specialists, such as labor economics or number theory;
- one to four method specialists, such as difference-in-differences or
  formal proofs;
- a step that combines all reports into up to 40 comments; and
- a final step that checks each comment against the paper, fixes small
  errors, and removes comments the paper doesn't support.

That makes 7 to 11 review steps. Slide Review picks reviewers the same way,
with instructions for slide decks.

In Paper Review, each model sends its comments directly to the step that
combines the reports. A single specialist can identify a finding. Reviewers
can disagree, and several comments can support the same finding. The review
ranks findings by the strength of the evidence and how much the issue
matters to the paper’s claims.

**Document bundle preparation** reads the document and supporting inputs,
records their structure, and chooses reviewers. The planner starts with a
small set of relevant candidates from the reviewer registry. It can look up
additional reviewers and read selected passages together, with up to two
rounds of lookups before returning its plan. Each selected reviewer has a
paper-specific reason and supporting document locations.

The document bundle is saved before reviewer selection. **Document overview**
shows the observed structure, which may be incomplete, and **Review plan**
records the chosen reviewers. Selecting reviewers does not change the
captured document. Supporting inputs retain their own locations.

When an automatic review inherits High or higher thinking from a ChatGPT
review, preparation uses Medium thinking on models that support it. You can
set a different level under **Document bundle preparation** in Settings.

Every reviewer is told what kind of document it's reading. For example,
reviewers don't expect a published comment or reply to make a new
contribution, or a null result to find an effect. The document types are research articles, replications,
comments and replies, surveys, data descriptors, methods and software papers,
registered reports, null results, case reports, and slide decks.

To see every specialist, open a review in the designer and choose **Browse
catalog** in the **Selected for this document** slots. The reviewers chosen
for your document appear as separate steps when the run starts.

### Try the example review

**See an example review** on Home opens a finished review of an invented paper
on the same screen as a real report. You can read the report, check the evidence
for each comment, try accepting and rejecting comments, and see what each
reviewer wrote. It doesn't call a model, and nothing is saved.

## PDF extraction

Choose the default method in **Settings → Reviews**. You can change it for a
single review.

| Method | How it works | What to consider |
| --- | --- | --- |
| Poppler (`pdftotext`) | Extracts text on your computer with the bundled PDF tools | Nothing to install. Equations, tables, and reading order may be incomplete |
| Model extraction | Sends the document to the model connection you selected | Needs a working connection. The document leaves your computer |
| PaddleOCR-VL Full Parser | Extracts text, layout, formulas, tables, and figures on your computer | Install it from Settings. It needs about 4 GB of disk space. On Windows it runs on the processor by default, so it's slower and needs about 6 GB of free memory, or about 10 GB for a few seconds as it starts. To use your graphics card, see below |

On Windows, you can read pages with your graphics card instead. In **Settings
→ Reviews**, install **Graphics card recognition** after the Full Parser. It
works with NVIDIA, AMD, and Intel graphics and downloads about 1.9 GB. Page
layout still runs on the processor. If your graphics card runs out of memory,
the review stops and shows the error, and you can turn off **Use graphics card**
under **Advanced parser settings**.

On the processor, Windows reads pages with 4 cores. To change that, use
**Processor cores** under **Advanced parser settings**. Page layout uses the same
number of cores when your graphics card reads the pages.

If the parser or graphics card recognition reports a damaged file, choose
**Repair** beside it in **Settings → Reviews**. Repair checks the installed files.
It leaves a sound install alone and downloads again only if the check fails.

**By default, Pipeline uses the Full Parser if it's installed, and otherwise
sends the PDF to your model connection.** If extraction fails, the review
stops and shows the error. Pipeline never switches to another method on its
own.

Local extraction keeps the PDF on your computer during extraction. The review
itself still sends material to the provider you chose.

After a run, open **Sources** to check the extracted text, page images,
figures, and warnings. If equations or tables are missing, use the LaTeX
source or another extraction method and run the review again.

## Add a note from the author

In **New review**, use **Additional instructions** below **Review design**.
Describe what you want reviewers to pay particular attention to, for example:
“Prioritize critiques of the model, especially its assumptions and potential
failure cases.” The note is optional and can contain up to 4,000 characters.

Every review agent receives the note at the start of its context, including
document bundle preparation, subject and method specialists, merge, synthesis, and validation.
It guides emphasis while reviewers still report significant problems elsewhere.
Extraction and Pipeline checks do not use the note.

The launch preview shows the exact note and lets you return to edit it. For a
batch, the same note applies to every document. Once queued, the note is fixed
for that run. Find it later in **Details** or **Sources → Context → Note
from the author**. Resume and Regenerate reuse the saved note. To change it,
start a new review; new reviews start with an empty note. Notes are saved with
runs and sent to their review providers, but are not part of exported workflows.

The CLI accepts `--author-note "Prioritize critiques of the model"` with `run`,
`check`, and `batch`.

## Choose models for this review

**New review → Model settings** starts with your [default model](settings.md#default-model)
as **Primary model**. It handles the whole review, including orientation, reviewing,
combining feedback, synthesis, and validation. Choose its provider, model, and
thinking level here without changing your saved defaults.

Use **Add model** for up to two additional models from different providers.
Each additional model runs the parallel review steps again; the primary model
continues to handle preparation and combining, including final synthesis.
The model count is separate from the specialist-role count selected by the
review design. Adaptive designs show their specialist range beside the design.
Designs without parallel model steps do not offer additional models.
Configure specialized model assignments
in the review designer.

Under **Advanced**, you can opt into saved Settings model choices and
design-pinned models. The full model list, including any usage-limit
backup, is available there. Existing drafts with
separate parallel assignments keep those choices under Advanced until you
reset them. Check the model list in the launch preview before starting.

If no models are connected, **Connect a model** opens Settings. See
[Models](connections.md) for connection options.

## Run several reviews

Steps that don't depend on each other run at the same time. To see each
step's inputs before anything starts, open **Steps and what each can read** in
the run preview. In an automatic Paper Review, specialists can search the web
when the first enabled parallel model step permits **Web search**. Check the
**Specialists** row to see whether they have that tool.

You can queue reviews. **Settings → Reviews → Reviews at once** sets how many
run at once: two by default, four at most. **Activity** at the bottom of the
sidebar lists running and queued reviews. Stopping one review leaves the others
running. A queued re-run keeps the design and settings approved when it was
queued. Its source report stays available while it waits and runs. If a finished report cannot load, choose **Retry loading report** or
**Open report** to read the saved copy in Review history.

## Estimated use and limits

The run preview shows a rough range of model calls and tokens. For API
connections, it also shows the cost at the provider's list price. The
estimate comes from the document's length and the planned steps. Retries and
the specialists Paper Review picks change the actual use. The estimate uses
each agent's selected model, including the model that combines results. Each
repeated item includes its own combine call when several agents review it.

Paper Review checks up to eight consolidated findings per validation call.
Each group can consult the whole paper and gets a fresh reading allowance.
Pipeline combines the decisions in the original order. A longer list of
findings can therefore take more time and cost more to check.

**Settings → Reviews → Document read limits** controls how often a model
can use Pipeline's reader in one call. Each page image, text range or other
asset counts separately, even when requested together. The defaults are
128 reads for ordinary calls and 256 for validation. You can set either
allowance from 1 to 512. Large images can fill a provider's request before
the reader reaches that number. Claude Code uses its own reader.

If a limit prevents a required visual check, the validator should retain
independently supported findings and flag unresolved ones for manual review.
Open **Details → Manual review** to see which checks remain. Inspect the
cited pages in **Sources**.

**Settings → Reviews → Review limits** sets a cost, call, or time limit for
each review. Enter 0 for no limit. When a review reaches a limit:

- model calls already running finish;
- the remaining steps are marked as stopped at the limit; and
- the results so far are saved as a partial report.

Each provider request uses a call slot, including retries, follow-up tool
requests, and revision comparison. For a cost limit, Pipeline reserves an
estimate from the request size and output allowance before sending it, then
uses the provider's reported usage. If an API model has no known price,
Pipeline stops before calling it under a cost limit. Subscription calls count
toward the call and time limits.

Limits cover model extraction, review planning, review steps, and revision
comparison. If a limit stops document preparation, the partial report explains
what is incomplete. Start a new review with a higher limit to finish it.

If you reach your account's usage or credit limit,
**Settings → Models → Continue after an account usage limit** retries the call
with a backup provider. A review doesn't need the backup to start. If the backup
isn't connected, the run preview says so, and reaching a limit stops the review.

## Search the web during a review

In the **Review designer**, select a step and turn on **Web search**.
Search works with every connection. For API and local models, choose a model
that can use tools. Ask the step to cite the pages it uses.

OpenAI API and local/custom servers use Bing search and public page reads.
Queries can include terms from your paper, even when the model runs locally.
See [review search](connections.md#web-search-in-reviews) for model requirements
and limits.

## Read and use the results

The report combines the reviewers' comments. You can open each reviewer's
response and the source material to see where a comment came from. When a
review produces findings, you can accept, reject, or annotate each one. A
decision applied to several selected findings adds its rationale after any
note already there, and changes only the findings your filters are showing.
Right-click a finding to decide on it, add a note, view its evidence, or copy
it as Markdown with its evidence quote. With several findings selected, the
menu decides on all of them. Right-click a heading in the report or its
contents to copy the heading or its section.

In a new Paper Review, **Contents** lists findings **By priority**. When the
review provides topics, choose **By topic** to group the links by questions
specific to the paper. Expand a topic to see its findings. The numbers and
report order stay the same. Short reports and reports without a complete
topic list keep a single list. Earlier reports keep their saved headings and
numbers.

Choose **Evidence** beside a finding to see citations and contributing
reviewers. Select a saved page or file to open it in **Sources**. Under
**Details**, expand **Reviewer comments** to see how the review combined,
revised, or excluded each comment. You can show only comments that didn't
reach the final report, including those left for manual review or beyond
the finding limit.

If two windows edit different findings, Pipeline saves both changes. If both
change the same finding, Pipeline keeps the first save and shows the other
edit in its window. Copy any text you want to keep before choosing
**Reload saved decisions**.

The header shows the report's status. When there is something to check, such
as quotes that need checking, a chip beside the status lists it. A report with
a step that didn't complete keeps these notes in view above the tabs.
**Details** lists the models, usage, and quality checks. **Run log** shows what
each step did and how long it took, and filters the log by step, level, or
text. Find and **Aa** at the end of the tab row search the report and change
its text size, width, and line spacing. In Paper Review, **Serif text** in
**Aa** switches the report between serif and sans serif.

The reader typesets equations and recognizes common Greek letters, accents,
and subscripts in older reports. Ambiguous notation stays as written. Saved
report files and quoted evidence keep their original text.

Compare runs to see how the reports changed. In a project, a finding stays
open across drafts until you resolve it, even if a later review doesn't
repeat it.

Each run is saved in the `runs/` folder of your
[research data folder](settings.md#research-data-folder), `~/.pipeline/runs/`
by default:

| File | Contents |
| --- | --- |
| `report.md` | The combined review |
| `context/document.md` | The text Pipeline extracted from your document |
| `artifacts/pages/` | Page images, up to 300 pages |
| `artifacts/document/slides.pdf` | Automatically rendered slide deck |
| `context/slide-render.log` | Slide conversion or compilation messages |
| `manifest.json` | The settings, models, and usage for the run |

Each reviewer's response is saved in the run too. Open it from the report.

After a review finishes, Pipeline makes its saved files smaller. Reports and
their contents look the same in Pipeline and in exports:

- Large text and data files, such as `context/document_bundle.json` or a CSV
  from a project folder, are compressed. On disk they end in `.gz`.
- Page images are removed when the run's PDF recreates each one exactly.
  Pipeline renders them again when you open them, so `artifacts/pages/` can be
  empty.
- A file identical to one in another saved run is stored once and shared by
  both runs.

Pipeline also does this for older runs when it starts.

Deleting a run moves it to Trash. Choose **Trash** in **History** to restore it
or delete it permanently. After 30 days in Trash, Pipeline deletes it
permanently.

### Share the results with coauthors

The report's **Export** menu creates files that open without Pipeline. Your
saved run and your manuscript stay as they are.

**Print / save as PDF…** opens the report in your browser's print dialog.
Currency amounts stay as text. Wide equations shrink individually to fit the
page while the surrounding text keeps its print size.

| Format | What it contains | Notes |
| --- | --- | --- |
| **Save as PDF…** | A formatted report with typeset equations, tables, and page numbers | Choose a filename to save directly using native PDF printing |
| **Export as HTML** | One file with the report, each finding's severity, confidence, category, and quoted evidence, plus filters | Opens offline in any browser. Equations appear as LaTeX source |
| **Export as Word** | A new `.docx` with the report, findings, quoted evidence, and any revision comparison | Works for any input. Simple formatting |
| **Word with comments on the original** | A copy of your `.docx` with each finding as a Word comment on the passage it quotes | For `.docx` inputs. Quotes in footnotes, text boxes, or headers are listed in one comment at the start |
| **PDF with highlights** | A copy of your PDF with each quoted passage highlighted and a note attached | For PDF inputs. Scanned PDFs get notes only. Highlights are added as a new revision, so the original content and any signatures are left untouched |

**Save as PDF…** shows progress and offers **Show in folder** (**Show in File
Explorer** on Windows, **Show in Finder** on a Mac) when the file is ready.
PDF export works offline on macOS, Windows, and Linux. Use **Print…** to open the browser's print dialog instead.

Pipeline matches quotes while ignoring differences in spacing, letter case,
quote marks, dashes, and hyphenation. It skips quotes shorter than about a
dozen letters, which could match the wrong passage. If a quote is on a
different page from the one cited, the highlight goes where the text is and
the note says so.

Comments and highlights go on the exact file that was reviewed. If you've
edited or moved it since, export as Word or HTML instead, or run the review
again. Exported files contain quotes from your manuscript and model-written
text.

## How Pipeline checks quotes

After each review, Pipeline looks for every quoted passage in the extracted
document, or in the cited file for a folder input. A cited file can also come
from a folder given as an extra input, such as the code folder in Paper and
Code Check. Each piece of evidence gets a label:

| Label | Meaning |
| --- | --- |
| Quote found | The text is where the comment says. Exports add "(formatting differs)" when it matched only after ignoring punctuation, case, hyphenation, LaTeX markup, or an ellipsis |
| Partial match | The text is somewhere else in the document, or only a close paraphrase was found |
| Quote not found | The text isn't in the extracted document. Check the source before relying on the comment |
| Not checkable | There's no quote, the evidence cites an outside source, or the cited file wasn't saved with the run |

**Not checked** means the review has no quote-check results.

**Quote found** means the quoted text is in your document where the comment
says. It confirms the quote, not the comment's reasoning. A PDF that lost its
equations during extraction can make a real quote look missing. The details
are saved in the run as `products/evidence_verification.json`, listed in
**Sources** under **Findings and products**.

## Pipeline checks

A workflow can include checks that Pipeline runs itself, without a model. In
the designer, choose **+ Add step**, then **Pipeline check**. Or start from the
**Reference Check**, **Replication Package Readiness**, or **Paper and Code
Check** template.

| Check | What it does | Network |
| --- | --- | --- |
| Reference check | Finds the bibliography and reports undefined citation keys, duplicate entries, and malformed DOIs. With lookups on, it checks each reference against Crossref: found, mismatched details, another version (such as a working paper later published), retracted, partly retracted, expression of concern, or corrected | Only when you turn on lookups |
| Replication package check | Reads a package folder and checks the README against the Social Science Data Editors template. Also checks for a main script, absolute paths, package installation, random seeds, missing files, exported tables and figures, very large files, and a license. It doesn't run the code. A code file over 2 MB, such as a notebook with stored output, isn't read, and a finding names it | None |
| Paper and code map | Reads the paper's source and a code folder given as an extra input. Lists each table and figure with its notes and the sentences that describe it, and ties it to the script that writes the file it shows. Records what it couldn't tie, and why | None |
| Paper and code comparison list | Chooses what to compare. Keeps the map's links, adds a model's links only where the map found none, and marks them. Takes main-text tables and figures first, up to **Max items** of the step that compares them | None |
| Paper and code report | Writes the coverage table and the checked findings | None |

The templates pair each check with a model step that explains the problems
found. If Crossref can't find a reference, it may be a book, report, or
dataset that Crossref doesn't list, or its details may be wrong. If the
reference check can't find a bibliography, or can't read all of one, it says
so in a low-priority finding and doesn't report citation keys as undefined.

A reference is reported as retracted only when its Crossref record is confirmed
to be the cited work. If the record may be a different paper or another version,
the finding says the retraction could not be confirmed. If Crossref can't be
reached at all, you still get the checks that need no network, and a finding
says which online checks did not run. If only some references could be looked
up, or the list is longer than the limit, a finding says how many were not
checked.

With lookups on, the preview shows what's sent: the text of each reference as
written in your bibliography, and nothing else from the manuscript. Lookups
run about one reference per second, within Crossref's public limits.

## Find past reviews

In **Reviews → History**, search by name, review design, or tag. Open **Filters**
to narrow the list by status, provider, review design, collection, or date. Active
filters stay visible when the controls are closed. Choose **Compare** to
select two reports.

Right-click a review for the actions in its **…** menu. In the sidebar's
activity list, right-click a review to open it, cancel it, take it out of the
queue, or copy its input path or run ID.

## Customize a review

The designer lets you edit prompts, choose providers and models, set reasoning
effort, turn on tools, and choose what each step can read. A saved review can
include conditional steps, structured responses, and steps that repeat over a
set of files.

The active review name at the top of the designer opens the review picker.
The designer opens on **Review overview**. Select a stage to edit it, or use
**Choose a stage** to switch stages or find a disabled reviewer. **Back to
overview** returns to the graph. **Review settings** applies to the whole review.

Use **Step actions** to move a sequential step or remove a step. Choose
**Advanced** for model settings and output schemas. Choose **Save** to keep
your changes.

The built-in reviews (Paper Review, Slide Review, Grant Proposal Review, and
Deslopify) are read-only, so they always run as shipped and pick up
improvements in each release. To change one, choose **Duplicate to edit**, or
**Customize** under the review picker in **New review**, and name your copy.
You can also edit a built-in in the designer and choose **Save as new
design…**: your changes go into the copy and the built-in stays as it was.
Copies you make can be renamed and deleted.

In **Designer**, open **Design** to duplicate, rename, delete, or import a
review, or to open the gallery. Right-click the review name for the same
actions. Use **Export** to share a step or
review as JSON. A saved **workflow** contains steps and settings, never API
keys. Before you run an imported review, check its prompts, providers, tools,
and file access.

For batches, workflow files, and scripting, see the
[command-line guide](cli.md).

## When a review can't finish

| Problem | What to do |
| --- | --- |
| The provider is unavailable | Open **Settings → Models** and check the account or API key |
| PDF extraction fails | Read the error. In **Settings → Reviews**, choose **Repair** or **Install** for the parser, choose another method, or use LaTeX source |
| The document is too long for the model | Use a shorter document, or give the step less context |
| Calls are queued or rate-limited | Check your provider's limits and run fewer reviews at once |
| The run was interrupted | Open the saved run, check which steps finished, and use the recovery options it offers. **Resume** always runs the review design saved with that run. **Regenerate** does too, unless that design is the one selected now, in which case your edits apply. Both use the agents you chose for that run, and Pipeline names them first. If the run used a secret variable, Pipeline asks for it again, because a run never keeps secret values |

To report a bug, see [Support](../.github/SUPPORT.md).

Resume and Regenerate compare the saved instructions, selected inputs, and
upstream results before reusing work. A changed step and its dependents run
again. A step that uses a secret variable runs again when you re-enter the
secret. Under **Sources**, the effective workflow record lists reused steps
and their parent run. Older runs without this record reuse the captured
document and recompute the review. When extraction stopped before Pipeline
saved the document, start a new review with the original file. Changing the
order or contents of the selected inputs also causes Pipeline to plan again.

A missing or changed figure is listed in the rerun's quality notes. A
workflow that promises findings can report an empty findings list. If its
producer skips the step or returns an incompatible result, the report names
the missing product and the step responsible.
