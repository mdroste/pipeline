# Reviews

A review asks several AI reviewers to assess a document, then combines and
checks their comments. Pipeline saves the report, each reviewer's response,
and the source material. Choose **New → New review** at the top of the
sidebar, or **Review a document** on Home. You don't need a
project.

On **New review**, choose a **Workflow**. To see what each workflow accepts and
produces, choose **Workflow actions → Compare workflows…**. You can also drop a
document first.
Check the required inputs below the workflow and choose a model. The bar at
the bottom shows the estimated use and any limits you set, and **Start
review** starts the review. **Details** lists the workflow's steps. Select one
to see what it reads, which model runs it, and what it produces. **Edit in
designer** opens that step in the designer, and **View diagram** shows how the
steps connect. Once the review is prepared, **Details** also shows the estimate,
the models, and which providers receive your document. If a review may exceed a
limit or leave files out, **Start review** opens **Details** first so you can
check before it starts.

### Add optional documents

To review a paper alongside its online appendix and replication code, choose
the paper under **Document**. Under **Optional documents**, use **Add files…**
for the appendix and **Add folders…** for the code. You can also drop files
and folders there. In **Additional instructions**, you might write “Check
Table 3 against the sample restrictions in analysis.do.”

You can add up to 12 files and folders in all. **Add files…** accepts PDF,
Word, PowerPoint, LaTeX, Markdown, and plain text. You can also attach
individual Stata, R, Python, or Julia scripts and text data such as CSV.
Save scripts and text data as UTF-8, up to 8 MiB each.

**Add folders…** gives reviewers a list of files and a private copy to
consult. The [folder limits](#choose-a-review) apply. To have Pipeline
extract the text of a PDF inside a folder, attach the PDF separately.
Attach only material you want the review providers to read.

By default, model steps that read the main document can also consult these
files. **Details** shows which steps have access. Reviewers get the text of
each document and can open individual files in a folder. Planning and Pipeline
checks skip optional documents. The usage estimate excludes the extra work
of reading them. Your review limits still apply.

In the report's **Details**, select a name under **Optional documents** to
open the saved text or folder inventory in **Sources**. **Resume** and
**Regenerate** use the saved copies. Start a new review to use revised files.
If a workflow asks for a particular input, such as the code folder in
**Paper and Code Check**, use that field so the workflow can identify it.

### Review several documents

Choose several files, or a folder and **Several documents**, on **New review**.
Each document becomes its own review with the same workflow, models, and
instructions. Each review can consult the same optional documents. When
you choose a folder, any file you attach as a reference is left out of
the list of documents to review.

The start button then reads, for example, **Add 3 reviews to
queue**. It prepares the reviews and opens **Details** with the estimate per
document and in total; confirm there to queue them. The **Batch reviews**
page then shows each document's progress and status, with **Open report**
for each finished one and **Stop batch** while any are still running.

## Follow a running review

A running review lists its steps on the left, each with the time it took. A
step with several reviewers lists them below it and counts the ones that have
finished. Optional steps your document doesn't need aren't listed. The right
side shows the step the review is on, the run's clock, each running reviewer's
latest log line, and what the review detected about the paper. Stop a single
running step there with **Stop step**. If the request fails, **Retry** appears
when the step is still running. Use **Check status** if Pipeline couldn't
confirm whether it stopped. **Stop review** at the top stops the whole review.
A step the stop cut off reads
**Stopped** in gray; only a step that went wrong reads **Failed**.

While PaddleOCR reads a PDF, choose **Pause parsing** to keep your progress.
Work already in progress may finish. **Resume parsing** continues from there.
A paused review keeps its slot. Other PDFs may have to wait for PaddleOCR.
Paused time does not count toward the extraction or review time limit. **Stop review**
stops the review and discards the unfinished parse. You can also right-click
the review in the sidebar for these controls.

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

The page stays on the step you opened while the review moves on; the list
keeps showing what is running. To go back, click the running step, the **‹ Now**
button above the step's title, or press Esc. **Activity log**, below the list,
keeps the review's whole log. In a narrow window the steps follow what is running,
and an opened step fills the page.

When the report opens, the log moves to the report's **Activity log** tab, which
also shows how long each step took and the tokens it used. Saved responses,
including rejected attempts, are in **Sources**. Live previews have a size
limit; large responses use pages, and truncated saved previews provide **Open
full response**. Older reviews that saved no log have no **Activity log** tab.

A review that fails or is stopped keeps its step list. Its message
offers **Open** with the step that failed, and **Open saved outputs**, which
shows the model outputs the review kept, one at a time. They are also under
**Saved outputs** in **Activity log**. When the message is about sign-in, an
API key, or a usage limit, **Check model settings** opens your model settings.
At the top, **Resume unfinished steps** continues the review. The **…** menu
has **Open in Review history**, **Model settings**, and **New review**.

## Choose an input

Choose a PDF, Word `.docx`, PowerPoint `.pptx`, `.tex` file, or LaTeX project folder.
Older `.doc` files aren't supported, so save them as `.docx` first. The
[command line](cli.md) also accepts Markdown and plain text.

Use LaTeX source when you have it. Pipeline reads the text and equations
directly and follows `\input` and `\include` to other files. If a compiled PDF
sits beside the source, with the same name as the main file or named
`paper.pdf`, `main.pdf`, or `manuscript.pdf`, Pipeline uses it for page
images. If a folder holds more than one LaTeX document, Pipeline reviews the
paper and skips standalone figures, slides, and short letters. The report's
quality notes name the file it read. If two files could both be the paper,
select the paper's main `.tex` file instead of the folder.

A `.tex` file that isn't saved as UTF-8 is read as Windows-1252, and the report
notes it so you can check accented characters. A project can bring up to 512
files and 256 MB into a review. Figures past either limit are left out and
listed in the report's quality notes, and the review continues.

A PDF has to be converted to text first, which can lose equations, tables, or
reading order. See [PDF reading](#pdf-reading).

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
| Paper Review | Assesses the argument, presentation, and contribution. Adds subject and method specialists, checks their comments against the paper, and ranks the findings |
| Slide Review | Assesses a deck's argument, figures, readability, and slide order. Comments cite slide numbers |
| Grant Proposal Review | Assesses aims, feasibility, readability for the panel, and consistency, then combines the comments |
| Deslopify | Finds the paragraphs that read as AI, and offers ways to cut or reword them |
| Pangram Check | Shows which passages [Pangram](https://www.pangram.com) labels as AI-generated or AI-assisted. Uses your own Pangram account and credits |

The **Workflow gallery** also has **Revision Response Check**, **Literature Positioning
Scan**, **Thesis Chapter Review**, **Rubric-Based Review**, **Reference
Check**, **Replication Package Readiness**, and **Paper and Code Check**. Each
template lists the inputs it needs. **Add workflow** copies a template
into your workflows without changing the one **New review** uses; then choose
**Use for a new review**, or **Open in designer** to change it first.

**Revision Response Check** starts with a table of every referee comment: what
your response says, what the manuscript shows, and whether the change is
**Verified**, **Partial**, **Unsupported**, **Unanswered**, or **Not
checkable**. The comments that still need work follow, and **Findings** lists
them too.

**Thesis Chapter Review** first lists the chapters in your thesis folder, then
reviews up to 20 of them. It reads LaTeX and Markdown. The report names any
chapter it couldn't read, such as a Word or PDF file. If it finds no chapter
it can read, the review stops without a report and says so.

A review of a folder, such as a replication package, reads a private copy. The
copy leaves out hidden items, symbolic links, generated folders such as `.git`
and `node_modules`, and installed Python and R packages. It holds up to 2,000
files and 256 MB, with no file over 32 MB. When a folder is larger, the copy
keeps code and READMEs first, then other documentation and LaTeX, then the rest,
starting with the smallest files of each kind. A review of two or more folders
gives each a smaller share of the file limit. **Details** says when files won't
fit and how many of them are code, and the review's log lists everything left
out. The review sees the names and sizes of files that didn't fit but can't open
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
before you rely on a finding. The findings follow, most serious first. Each
names its area and quotes the paper and the code, with the file and line.

The review compares up to 20 tables and figures, main text first, and lists
the rest as not checked. To compare more, raise **Max items** on the **Compare
with Code** step, up to 100.

### Editing prose with Deslopify

Deslopify finds the paragraphs in your draft that read as AI, and helps you cut
or reword them. It isn't a copyeditor. It leaves a sentence that is only long,
dull, or hard to follow.

1. **Read every paragraph.** A reader judges every paragraph, with the
   footnotes and the notes under tables and figures.
2. **Name the habits.** A second reader goes through the paragraphs that read
   as AI and names what each sentence does wrong, if anything.
3. **Write suggestions.** A writer offers up to three ways to fix each of those
   sentences. Pipeline drops a suggestion that loses a number, a citation, a
   cross-reference, a footnote, or a formula.
4. **Check the meaning.** A checker compares each suggestion with your sentence.
   It rejects one that changes what the sentence says or how sure it is. It
   rejects a cut only when a fact would go with the sentence, or the text around
   it would mislead.

When you choose a PDF for Deslopify and its LaTeX file is in the same folder,
**New review** offers a button to use that file instead. LaTeX has none of the
split words that come from reading a PDF.

If you have a draft from before you used AI, open **Optional files and folders**
on **New review** and add it as **Earlier draft**. A paragraph that was written
over then offers its earlier version, and one whose wording was mostly there
already says so. You don't need one.

#### What the verdicts mean

| Verdict | What it means |
|---|---|
| **Reads as AI** | The paragraph has clear signs of AI writing, and the reader doesn't take it for your own |
| **No clear signs** | The reader found none. AI may still have edited it |

A verdict is one model's reading. It can't show who wrote a passage. Light
editing by AI usually can't be seen. Passages under 40 words are too short to
judge, and the report says how many there are.

Every review tests its reader. The reader also gets short passages whose origin
is known, half written by people and half by AI. If it gets too many wrong, the
review gives no verdicts and stops before it writes anything. Choose a stronger
model and run it again. **Details** shows how the reader did.

#### What Deslopify looks for

Inside a paragraph that reads as AI, a sentence can have one of these habits:

| Habit | What it means | Example |
|---|---|---|
| Empty caveat | States a limit or a defense that changes nothing for the reader | “Enrollment also reflects demographics, migration, and grade retention.” |
| Unasked contrast | Rejects something nobody claimed, or sets short sentences against each other for effect | “Tenure captures experience, not a separate return to loyalty.” |
| Said already | Repeats the sentence before it, or another page | “Prices rose. This increase shows that prices went up.” |
| Dressed-up wording | Uses an abstract noun, a stack of nouns, or a made-up name where a plain word says the same | “Hours worked offer a window onto effort.” |
| Trailing comment | Adds a clause that says why a result matters | “Attendance rises by 2 percent, highlighting the role of class size.” |
| Closing verdict | Ends a paragraph by pronouncing on it without a new fact. Shown when several paragraphs end this way | “The other cohorts tell the same story.” |
| Chat leftover | A line that a chat window added. Pipeline finds these anywhere in the document, without a model | “Here is the revised paragraph.” |

People write all of these too. A habit is a reason to edit a sentence. It isn't
why the paragraph reads as AI.

#### Work through the report

The report opens on **Edits**. A table counts, for each section, the paragraphs
that read as AI, the sentences to edit, the paragraphs with no clear signs, and
those you've decided. **Paper**
shows your text with the paragraphs that read as AI shaded. Select one to decide
on it there. Exports leave the shading out. If you also ran a
[Pangram Check](#check-a-paper-with-pangram) on the same file, **Pangram labels**
adds what Pangram says of each paragraph.

Start with **Cuts**, a list of the sentences you can delete anywhere in the
paper, each between the sentences beside it. Then go through the sections: the
abstract, introduction, and conclusion first, and the notes and appendices last.
Each paragraph answers two questions separately:

| Line | What it tells you |
|---|---|
| **Reads as AI** | Why the reader gave that verdict. The words it noticed are highlighted in the paragraph |
| **Sentences** | What the second reader found in the writing: the number of sentences to edit, **No habits found**, or **Not checked** |

A sentence to edit names its habit, and the words that show it are underlined.
A paragraph can read as AI and have no sentence to edit. Then the verdict is
all the report has, and you decide whether to rewrite the paragraph. Your
choices are:

| Choice | What it does |
|---|---|
| **Cut** | Deletes the sentence. Offered when no fact goes with it |
| **Use** | Puts in the suggested wording beside it, labeled **Written by AI** |
| **Keep** | Leaves the sentence as it is |
| **Use** under **Earlier draft** | Puts back the paragraph your earlier draft had in its place |
| **Write my own** | Opens the whole paragraph for you to rewrite. Beside it is a list of the numbers, citations, cross-references, and formulas to keep, each ticked off when your text has it |
| **Keep mine** | Leaves the whole paragraph as it is |

Suggested wording comes in four kinds:

| Kind | What it does |
|---|---|
| **Trim** | Takes out the words that show the habit |
| **Say it** | Says who does what, or gives the number |
| **Join** | Folds what is worth keeping into the sentence beside it |
| **Finish it** | Says what a caveat changes, when your document says so elsewhere |

**Change** takes a decision back. For your own wording it opens the box again,
and **Don't use my wording** takes it back. Pipeline keeps what you typed but
haven't used, and **Continue my draft** returns to it.

Some sentences come with a question only you can answer, and some have no
suggestion good enough to offer. Select the page to see the passage in
**Sources**. J and K move between paragraphs, and Enter takes the first choice.

**Open in Files** takes you to the paragraph in your [project](projects.md)'s
LaTeX. Pipeline looks in the main file and the files it includes, such as
`model.tex`. This works for reviews of both PDF and LaTeX documents. Pipeline
asks you to choose a project if it can't tell which one to use.

If the paragraph changed, is missing or appears more than once, a note in
**Files** explains where Pipeline took you. The note stays until you dismiss
it or leave the passage. **Back to report** returns to the same paragraph.
**Choose another source…** lets you look for it in a different project or paper.

Pipeline saves your choices with the review. They don't change your document.
When you've decided, [use the edits you chose](#use-the-edits-you-chose).

The second reader checks the sentences of every paragraph that reads as AI, up
to 300 of them. In a document with more, the abstract, introduction, and
conclusion come first, then the rest of the paper in order, and notes and
appendices last. The paragraphs left out say **Not checked** and offer **Write
my own** and **Keep mine**, and a line under the table says how many were
checked. To check more, raise **Max items** on the **Name the habits** step.

If you plan to rewrite a whole section, choose **I'll rewrite this section**.
That takes its paragraphs out of the count and lists what your new text has to
keep.

**Repeated sentences** lists sentences and passages your document repeats word
for word and the pages they are on. Pipeline finds these without a model. It
leaves out figure and table notes, which often repeat on purpose.

The verdicts, suggestions, and checks are AI judgments, so read each suggestion
before you use it. Check sentences from a PDF against the original, because
reading a PDF can introduce errors.

Deslopify reviews from earlier versions open as they did.

#### Disclose the wording you used

Many journals ask how you used AI. When you use suggested wording, **Details**
counts the sentences that use it. It also drafts a sentence for your paper:

> We used gpt-6.3-astra through Pipeline to suggest wording for 14 sentences and
> reviewed each one.

Edit it, then choose **Copy**. Cuts and your own wording don't count. **Details**
links to the rules of the
[AEA](https://www.aeaweb.org/journals/aer/submissions),
[Elsevier](https://www.elsevier.com/about/policies-and-standards/generative-ai-policies-for-journals),
and
[Springer Nature](https://group.springernature.com/gp/group/ai/ai-guidance-for-our-researchers-and-communities).

#### Use the edits you chose

**Apply to LaTeX…** at the top of the report works the edits you chose into
the LaTeX of a [project](projects.md). It works for a review of a PDF as well
as of LaTeX.

1. Choose the project whose folder holds the paper. If the folder has several
   papers, check that **Paper** names the right main file.
2. Read what is **Left to make by hand**. Pipeline leaves out a change it isn't
   sure of. The LaTeX may read differently from the document you reviewed. Or the
   change may touch a footnote, a new cross-reference, or text that a LaTeX
   command prints. A cut is also left out when it would pass the sentence's
   footnote or citation to the sentence before it.
3. Look at **Missing from your wording**, if it's there. It lists the citations,
   cross-references, numbers, formulas, and footnotes that a paragraph you
   rewrote no longer has. You may have dropped them on purpose, so Pipeline
   proposes the paragraph anyway.
4. Choose **Propose changes**. The changes open in the project under
   [**Changes → Assistant edits**](analysis-and-writing.md#assistant-edits),
   where you see each file's differences and accept all or some of them. Your
   files stay as they are until then.

For suggested wording, Pipeline changes only the words that differ, so citations,
cross-references, formulas, and commands stay as you wrote them. It reads the
main file and the files it includes, not other drafts in the folder. Rebuild the
paper after you accept the changes. You can decide on more edits later and apply
again: Pipeline leaves alone the ones your paper already has.

To rewrite whole paragraphs after a review of a PDF, choose **Use LaTeX from a
project…** at the top of the report first. Pick the project and the paper, then
choose **Use this LaTeX**. **Write my own** then opens the paragraph as your
LaTeX file has it, with its citations, cross-references, formulas, and
footnotes. If Pipeline can't find the paragraph there, it says why and opens the
text it read from the PDF. LaTeX commands you type into that text go in only
when the paragraph is plain prose. After a review of LaTeX, **Write my own**
always opens the LaTeX.

**Apply to LaTeX…** puts a paragraph you wrote in the place of the old one, and
the suggestions inside that paragraph no longer count. Comments in the file stay.
Signs you type as in $5, 3%, or R&D get the backslash that LaTeX needs, and a
line that starts with % stays a comment. An earlier draft that was a PDF or Word
file is written as LaTeX too. If the old paragraph has changed in the file since,
or a footnote has lost its sentence, Pipeline leaves it for you to make by hand.

For Word documents and PDFs, **Export → On your manuscript** saves a copy with
each suggestion as a comment or a highlight on the passage it changes. It
carries the edits you chose. If you haven't chosen any, it carries every edit
except those where you kept your own text.

#### Match my writing

When you have style notes or papers marked as style examples in
[About you](settings.md#about-you), **New review** shows **Match my writing**
below **Additional instructions** for Deslopify. It's on unless you turn it off
for that review. The step that writes suggestions then receives your style notes
and up to three passages from your marked papers, and writes in your voice. It
starts with your oldest papers, which are the likeliest to be all your own words.
Without marked papers, it follows the paragraphs in your document that have no
clear signs of AI. Your Additional instructions come first. It doesn't receive
your background, and it's told never to edit, quote, or cite your papers. The
readers and the checker don't receive your writing.

**Details** on **New review** says when editors will match your writing. Each run keeps a
copy of what it sent under **Sources → Files**, and Resume and Regenerate
use that copy even if you change About you later. The CLI and automations don't
send your writing. Other workflows don't use it.

Use the supported document inputs above. Export website pages to PDF; the CLI
also accepts text and Markdown snapshots.

### Check a paper with Pangram

**Pangram Check** sends the prose of a paper to Pangram, a paid AI detector,
and marks the passages it labels. It uses no model, and it needs your own
Pangram API key.

1. Under **New review**, choose the paper, then choose **Pangram Check** under
   **Workflow**. LaTeX and Word give Pangram cleaner text than a PDF.
2. The first time, choose **Connect Pangram to start** and paste your API key.
   Pangram has to accept the key before Pipeline saves it. To change or remove
   it later, open **Settings → Reviews → Pangram**.
3. Under **Text to check**, choose the main text, or the main text and
   appendices.
4. Check the price at the bottom, then choose **Start review**.

The price is Pangram's list price for the words Pipeline counted. It comes out
of your Pangram API credits, which are separate from the scans on Pangram's
website. Your limit under **Settings → Reviews → Review limits** applies too. For
a scanned PDF, the price is the most it can be. If the paper turns out to have
many more words than the price covered, Pipeline stops before it sends
anything. A PDF printed in two columns needs the Full Parser, because the
PDF's own text mixes the columns together. Without it, choose the paper's LaTeX
or Word file.

Pipeline sends the paragraphs and footnotes. It leaves out tables, figures, equations,
headings, references, and everything before the abstract or introduction, such as
the title page. To read exactly what goes, open **Details** and then
**Text to send**. A PDF is read on your computer, never by a model.

The report is the paper itself:

- **AI-generated** passages are shaded, and **AI-assisted** passages are
  underlined. Select either name above the text to hide its marks.
- **Contents** shows both shares for each section, and lists the parts that
  weren't checked.
- The arrows go from one labeled passage to the next. Select a passage to see
  how confident Pangram is, and to open its page.

The labels are Pangram's, and they don't prove who wrote a passage. Pangram
counts help with grammar and wording as AI-assisted. Its labels can change when
it updates its model, so the report names the version that read your paper.

If you stop the review or close Pipeline after the text is sent, choose
**Resume**. Pipeline collects the result without sending the text again. If you
checked the same file before and it hasn't changed, **New review** offers that
result first.

Pangram Check takes one document at a time. It doesn't run in automations,
batches, or the CLI, because each check spends your credits.

### How Paper Review picks reviewers

Paper Review first reads the document to identify its field, methods, and
type. If the document doesn't fit the selected review or is too hard to read
to identify, the review stops before assigning reviewers and explains why.

The running review shows four steps. **Details** lists each reviewer and check
on its own.

1. During **Reading the document** and **Planning the review**, Pipeline
   reads the paper and supporting files, records their structure, and selects
   reviewers.
2. Once preparation finishes, **Independent reviewers** shows the full list.
   **Claims & Consistency** checks claims against the results and flags
   missing definitions or buried qualifications that affect interpretation.
   **Independent Challenge** looks for objections that span several sections.
   **Contribution & Literature** compares the paper's claimed advance with
   its results and earlier work. It shares passages from primary sources
   with the checkers.
   One or two subject specialists assess the paper in its field, such as labor
   economics or number theory. One to four method specialists assess methods
   such as difference-in-differences or formal proofs.
3. In **Validate reviewer feedback**, checkers assess related comments in
   parallel. They start with cited pages and related passages. They can read
   the full paper, inspect exhibits, and consult the original sources.
   They confirm, revise, combine, reject, or defer each objection they receive.
4. In **Produce final review**, an editor compares the checked findings across
   groups, removes remaining duplicates, and ranks up to 40 findings for the report.

**Contribution & Literature** starts with the opening pages, conclusions,
and references. The other reviewers read a compact copy that preserves the
paper’s text and table structure. All reviewers can consult the original
and look for evidence against their own objections before submitting them.

Pipeline groups comments by shared wording and citations on your computer.
It can match an isolated minor wording correction to an exact quotation and
send it straight to ranking. Checkers also assess a sample of those corrections.
**Reviewer comments** explains how each comment reached the report.

A single specialist can identify a finding, and several comments can
support the same finding. The final step weighs
the evidence and how much the issue matters to the paper’s claims. It keeps
the checked text, suggested revisions, and evidence for each selected finding.

The planner starts with a small set of relevant candidates from the reviewer
registry. It can look up
additional reviewers and read selected passages together, with up to two
rounds of lookups before returning its plan. Each selected reviewer has a
paper-specific reason and supporting document locations.

The document bundle is saved before reviewer selection. **Document overview**
shows the observed structure, which may be incomplete, and **Review plan**
records the chosen reviewers. Selecting reviewers does not change the
captured document. Supporting inputs retain their own locations.

When an automatic review inherits High or higher thinking from a ChatGPT
review, preparation uses Medium thinking on models that support it. You can
set a different level under **Settings → Reviews → Review models → Stage
exceptions → Reading the document**.

Every reviewer is told what kind of document it's reading. For example,
reviewers don't expect a published comment or reply to make a new
contribution, or a null result to find an effect. The document types are research articles, replications,
comments and replies, surveys, data descriptors, methods and software papers,
registered reports, null results, case reports, and slide decks.

To see every specialist, open a built-in review in the designer, select
**Specialists**, and choose **Browse** beside **Subjects** or **Methods**.

### Try the example review

**See an example review**, in **Help** and at the bottom of Home, walks you
through a review of an invented paper. Open **Findings**
and follow a quotation to its page in the paper. **Sources** also has each
reviewer's report. The example calls no model and
saves nothing.

## PDF reading

Choose the default method in **Settings → Reviews → PDF reading**. To change it
for a single review, open **More options** on **New review** and use **Read this
PDF with**. The file you chose then shows the method's name.

| Method | How it works | What to consider |
| --- | --- | --- |
| **Text layer** | Extracts text on your computer with the bundled PDF tools | Nothing to install. Equations, tables, and reading order may be incomplete, and two printed columns are mixed together |
| **Your model** | Sends the document to the model connection you selected | Needs a working connection. The document leaves your computer |
| **Full Parser** | Extracts text, layout, formulas, tables, and figures on your computer | Install it from Settings. It needs about 4 GB of disk space. On Windows it runs on the processor by default, so it's slower and needs about 6 GB of free memory, or about 10 GB for a few seconds as it starts. To use your graphics card, see below |

On Windows, you can read pages with your graphics card instead. In **Settings
→ Reviews**, install **Graphics card recognition** after the Full Parser. It
works with NVIDIA, AMD, and Intel graphics and downloads about 1.9 GB. Page
layout still runs on the processor. If your graphics card runs out of memory,
the review stops and shows the error, and you can turn off **Use graphics card**
under **Full Parser tuning**.

On the processor, Windows reads pages with 4 cores. To change that, use
**Processor cores** under **Full Parser tuning**. Page layout uses the same
number of cores when your graphics card reads the pages.

If the parser or graphics card recognition reports a damaged file, choose
**Repair** beside it in **Settings → Reviews**. Repair checks the installed files.
It leaves a sound install alone and downloads again only if the check fails.

**Automatic**, the default, uses the Full Parser if it's installed, and otherwise
sends the PDF to your model connection. If the installed parser is damaged or
incomplete, the review stops until you repair it or choose another method. If
extraction fails, the review stops and shows the error. Pipeline never switches
to another method on its own.

Local extraction keeps the PDF on your computer during extraction. The review
itself still sends material to the provider you chose.

After a run, open **Sources** to check what the reviewers read:

- **Paper** shows the original pages. Choose **Extracted text** for the text
  the reviewers read.
- **Figures** and **Tables** show each one whole, with its number, title, notes,
  and page. For a table, **Extracted text** shows the numbers as they were read.
- **Files** lists everything the review saved. **Technical details** below the
  list gives each file's path in the review's folder.
- Each reviewer has a row with its findings. Choose **Raw** for the response as
  it was saved. A reviewer with a rejected or repeated attempt has a menu of
  its responses.

If equations or tables are missing, use the LaTeX source or another extraction
method and run the review again.

Figures and tables get their numbers from the captions in the document. Full
Parser reviews show each figure cropped from its page. With another PDF method,
Sources shows the page a caption is on. LaTeX figures and tables are numbered
in order up to the appendix; after that, Sources shows their titles alone.

## Add instructions for reviewers

In **New review**, use **Additional instructions** below the document.
Describe what you want reviewers to pay particular attention to, for example:
“Prioritize critiques of the model, especially its assumptions and potential
failure cases.” The note is optional and can contain up to 4,000 characters.

Every review agent receives the note at the start of its context, including
planning the review, subject and method specialists, checking, and ranking.
It guides emphasis while reviewers still report significant problems elsewhere.
Extraction and Pipeline checks do not use the note.

**Details** on **New review** shows the exact note and lets you return to edit
it. For several documents, the same note applies to every one. Once queued, the
note is fixed for that review. Find it later in the report's **Details** or
**Sources → Files → Note from the author**. Resume and Regenerate reuse the saved note. To change it,
start a new review; new reviews start with an empty note. Notes are saved with
runs and sent to their review providers, but are not part of exported workflows.

The CLI accepts `--author-note "Prioritize critiques of the model"` with `run`,
`check`, and `batch`.

## Choose models for this review

**New review → Model** starts with your [default model](settings.md#default-model),
which runs the whole review. Select it to choose another model and its
thinking level for this review. Your saved defaults don't change.

Choose **Add a model** to use up to three. A table then shows which model runs
each stage:

| Stage | What it covers |
| --- | --- |
| **Plan** | Plans the review and picks the specialists |
| **Review** | The reviewers and specialists, each working independently |
| **Check and rank** | Combines and checks their comments, then writes the final review |

An added model also reviews, so you get a second opinion on every step in
**Review**. Select a cell to add or remove a model there. Several models can
share **Review**; the other stages use one each. Open a stage to set its steps
one at a time. A count such as **1 of 4** means the model runs only some of
the stage's steps.

One step can't run two models from the same provider, so choosing one takes
the other's place. A second model from a provider that already reviews starts
with nothing selected. If two columns have the same model name, the
connection, thinking level, or model number distinguishes them.

A thinking level in the **Plan** row, such as **Medium**, means planning runs
at that level instead of the model's own.

If you set models for single stages in [Settings](settings.md), a new review
starts with them. If the workflow sets models for some of its steps, **Use
them** applies those to this review. **Reset** returns to your saved defaults.
**Details** lists every model, including any usage-limit backup, before you
start.

If no models are connected, **Connect a model** opens Settings. See
[Models](connections.md) for connection options.

## Run several reviews

Steps that don't depend on each other run at the same time. To see each
step's inputs before anything starts, open **Details** on **New review** and
select the step. The **Terminal sign-in (older)** reviews
connection, under **Settings → Models → ChatGPT → Advanced connection
settings**, can read files outside those inputs, anywhere your account can.
Use it only with documents you trust. Paper Review gives **Web search** to **Contribution & Literature**
and the checkers. In a custom workflow, the specialists inherit search access
from the first enabled parallel model step. Check the **Specialists** row
to see whether they have that tool.

**Settings → Reviews → Model calls at once** sets how many calls one review
makes at a time, up to eight. Pipeline never makes more than eight at once
across all reviews and automations, so a step may wait for another call to
finish. Waiting doesn't count toward a step's time limit. Messages you send in
a conversation never wait.

You can queue reviews. **Settings → Reviews → Reviews at once** sets how many
run at once: two by default, four at most. **Activity** at the bottom of the
sidebar lists running and queued reviews, and **All activity** there opens
them on a page with your conversations and automations. Stopping one review leaves the others
running. Each row says where its review stands: the current step and clock
while it runs, or **Queued**, **Paused**, **Finished**, **Partial result**
(finished with failed steps), **Failed**, or **Stopped**. A review stopped
before it started reads **Removed from queue**. A queued re-run keeps the
workflow and settings approved when it was
queued. Its source report stays available while it waits and runs. If a finished report cannot load, choose **Retry loading report** or
**Open report** to read the saved copy in Review history.

Quitting Pipeline stops the reviews that are running, and those still queued
don't start. Pipeline asks first and says how many are waiting. It can't ask when
you quit from the Mac's Dock, log out, or shut down. You can resume a stopped
review from Review history. A review that was still reading its document isn't
saved there.

The next time you open Pipeline, a message at the top of the window says how many
reviews never started or were still reading. Choose **Show reviews** to see them.
**Set up again** opens **New review** with the same document, workflow, and
project. It doesn't keep the optional documents, additional instructions, or
models you chose, or the other inputs a workflow asks for, so add those again
before you start. **Set up all** does the same for every document of one workflow.
**Open in Review history** opens the original of a re-run. Dismissing the message
clears the list.

## Estimated use and limits

The bar on **New review** shows a rough number of model calls, and for API
connections the cost at the provider's list price; for subscription models it
says which plan the calls count toward. **Details** adds the tokens, and **How
this is estimated** lists what can change the actual use. For several
documents, **Details** shows the estimate per document and in total. The
estimate comes from the document's length and the planned steps. A reviewer
that reads the document or searches the web sends the document again with
each request, so a long paper can use tens of millions of input tokens. Most
of that input repeats earlier requests and counts as cached, which API
providers bill at a lower rate. With a ChatGPT plan, reviewers that start from
the same document load it once and share that copy. Retries, how much each reviewer reads, and
the specialists Paper Review picks change the actual use. The estimate uses
each agent's selected model, including the model that combines results. Each
repeated item includes its own combine call when several agents review it.

Paper Review aims for 14 comments per group, with up to eight groups.
Each group can consult the whole paper and gets its own validation read
allowance. **Model calls at once** determines how many groups can run together.
More groups can mean more calls and repeated reads. The final ranking step
uses the checked findings and the overview.

In **Details**, **Time and usage by step** lists each step with the model,
thinking level, and provider that ran it, how long it took, and its requests
and tool calls. For a new review, **Preparation** shows reading the document
and planning the review; a rerun counts them only in the total.
**Uncached** and **Cached** together make up the input. **Peak input** shows
the largest single request for each step and model. A step can use a large
total across many requests while keeping each request small. A dash means
the provider didn't report the value. Hover a number to see the exact count.

**Settings → Reviews → Document read limits** controls how often a model
can use Pipeline's reader in one call. Each page image, text range or other
asset counts separately, even when requested together. The defaults are
128 reads for ordinary calls and 256 for validation. You can set either
allowance from 1 to 512. Large images can fill a provider's request before
the reader reaches that number. Claude Code uses its own reader.

If a limit prevents a required visual check, the validator should retain
independently supported findings and flag unresolved ones for manual review.
In **Details**, **Manual review** under **Checks** lists the checks that
remain. Inspect the cited pages in **Sources**.

**Settings → Reviews → Review limits** sets a cost, call, or time limit for
each review. Enter 0 for no limit. On **New review**, **Details** shows them,
and **Change in Settings** opens them. When a review
reaches a limit:

- model calls already running finish;
- the remaining steps are marked as stopped at the limit; and
- the results so far are saved as a partial report.

Each provider request uses a call slot, including retries, follow-up tool
requests, and revision comparison. On an API or local connection, one reviewer
can use a slot each time it reads or searches, so **Start review** asks you to
confirm when a review may need more slots than your limit. For a cost limit, Pipeline reserves an
estimate from the request size and output allowance before sending it, then
uses the provider's reported usage. A model released after your version of
Pipeline is priced like the newest one it knows in the same family. If an API
model has no known price, Pipeline stops before calling it under a cost limit. Subscription calls count
toward the call and time limits.

Limits cover model extraction, review planning, review steps, and revision
comparison. If a limit stops document preparation, the partial report explains
what is incomplete. Start a new review with a higher limit to finish it.

If you reach your account's usage or credit limit,
**Settings → Reviews → Continue after an account usage limit** retries the call
with a backup provider. A review doesn't need the backup to start. If the backup
isn't connected, **Details** says so, and reaching a limit stops the review.
Claude subscription calls never switch to an API key or a local server, so the
model list leaves out a backup that no call in the review could use.

## Search the web during a review

In the **Workflow designer**, select a step and turn on **Web search**.
Search works with every connection. For API and local models, choose a model
that can use tools. Ask the step to cite the pages it uses. If the provider
refuses search for the chosen model, the step stops rather than running
without it.

With a ChatGPT plan, OpenAI searches the web, and searches count toward your
plan's limits. With an OpenAI API key, OpenAI also searches, for about one cent a
search. Local and custom servers search papers through OpenAlex, not the whole web.
Queries can include terms from your paper, even when the model runs locally.
See [review search](connections.md#web-search-in-reviews) for model requirements
and limits.

## Read and use the results

Open **Findings** to work through the review's findings. Each row shows the
finding's number from the report, so #7 in **Findings** is Finding 7 in the
report, with its severity, title, section, first cited page, and any quote
that needs checking. In a wide window the finding you select appears beside
the list. In a narrower one it opens under its row.

Search covers titles, text, reviewers, and quoted evidence. Open **All
severities** to narrow the list by severity. **Filters** offers quote checks
when available and revision status in a linked project. Active filters and
the number of matching findings appear above the list. **Clear filters**
shows all findings again. To put the most serious first, change **Report
order** to **Severity**. The numbers stay the same.

Write a note in the box under a finding. It grows as you type, and Pipeline
saves it after a short pause. Right-click a finding to show its evidence in the
document or copy the finding and its quotes as Markdown. The export button shows the total number of findings. It saves
every finding in report order, including those hidden by filters, with its
evidence, latest note edits, and any earlier decisions. The report's **Export**
menu offers the same Markdown file. Right-click a heading in the report
or its contents to copy the heading or its section.

You can triage from the keyboard. Up and Down, or J and K, move between
findings, Enter opens one, E opens its first evidence, and N goes to its
note. In a project, A adds the finding to the revision list and D dismisses
it. Select **Keyboard shortcuts** above the list to see the keys.

When you review a saved project document, each finding in **Findings** offers
**Add to revision list** and **Dismiss**, with **Discuss** and **Propose a
revision** to start a conversation about it. Once you
decide, the finding's row shows its status: **On revision list**,
**Addressed**, or **Dismissed**. To see the rest, open **Filters** and choose
**Undecided**. In the report header, **Revisions** offers **Work through these
revisions**, a draft conversation about the items you added from this report,
**Open project revision list**, and **Automate follow-up**, which opens a new
automation for the same document. In other reports, **Automate follow-up** is
in the **⋯** menu. See
[the project revision list](analysis-and-writing.md#reviews-and-findings) to
work across reports.

When a report includes **Revision priorities**, select one to jump to the
full finding. **Contents** lists findings in **Report order**. Choose **By
topic** to group the links, by questions specific to the paper in Paper Review
and by category in other reviews. Expand a topic to see its findings. The
numbers and report order stay the same. Reports whose findings share no topic
keep a single list.

Reports list the most serious findings first. Paper Review uses the order its
editor ranked them in. Earlier reports keep the order and numbers they were
saved with.

In the report, each finding shows its number and severity above its title, and
its category or topic when the review gives one. Choose **Evidence** beside a finding to see
its citations and reviewers. This works in every review whose report
lists its findings. Other reports, such as **Revision Response Check**, keep
them in **Findings**. Select a saved page or file to open it in **Sources**. Sources
highlights the quoted passage in text, and shows it above a page image so you
know what to look for. Choose **Back to finding** in the Sources toolbar to
return to the finding where you left it. In a wide window, evidence you open
from **Findings** appears beside the findings instead; choose **Open in
Sources** there for the full view. Under
**Details**, expand **Reviewer comments** to see how the review combined,
revised, or excluded each comment. You can show only comments that didn't
reach the final report, including those left for manual review or beyond
the finding limit.

If two windows edit notes on different findings, Pipeline saves both changes. If both
change the same finding, Pipeline keeps the first save and shows the other
edit in its window. Copy any text you want to keep before choosing
**Reload saved notes**.

The header shows where the report came from, its title, and its status. A
report you opened from a project starts with the project's name and
**Reviews**; one opened from history starts with **Review history**. Select
either to go back. When there is something to check, the status is followed by
what it is, such as **2 quotes need checking** or **1 limitation**. Select it to
read the limitations or to open **Findings** at those quotes. A report with a
step that didn't complete keeps its **Limitations** in view above the tabs. If
a review has no final report, **Open Sources** shows each reviewer's full
response. The date of the review is at the end of the tab row. **Details** shows
the models, the automatic checks, and the time and usage of each step. **Activity log** shows what
each step did and how long it took, and filters the log by step, level, or
text. Find and **Aa** at the end of the tab row search the report and set its
**Text size**, **Width** (**Comfortable** or **Wide**), and **Spacing**
(**Compact** or **Relaxed**). In Paper Review, **Typeface** switches the
report between serif and sans serif. Text you open in **Sources** has the same
two buttons above it.

A very long report opens in parts. Each part is a group in **Contents**, and
**Previous part** and **Next part** above the report move between them. When
you search with Find, it lists the other parts that contain the text; select
one to open it with the matches marked. Numbers in report tables line up on
the right.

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

To delete a review, choose **Move to Trash** from its **…** menu in **Review
history**. **Undo** in the message brings it back. Later, choose **Show Trash**
from the page's **…** menu to restore the review or delete it permanently. After
30 days in Trash, Pipeline deletes it permanently.

### Share the results with coauthors

The report's **Export** menu creates files that open without Pipeline. Your
saved run and your manuscript stay as they are.

Under **Read or print**, **On your manuscript** offers the copy of the
reviewed file with the findings or edits on it, when the reviewed file is a
Word document or a PDF. **Report** saves the report as a PDF, Word, HTML, or
Markdown file, or prints it. **Findings list** saves every finding with your
notes as Markdown. Suggested file names start with the reviewed file's
name, such as `draft review.pdf` and `draft findings.md`. A saved report is
titled with the name of its workflow, such as **Grant Proposal Review**.

**PDF…** lists numbered findings in report order. Select a title in
**Contents** or a PDF bookmark to jump to a finding. Select its blue number
to return to the list. On Linux, the PDF has no links, bookmarks or page
numbers in **Contents**. Shaded blocks identify recommended actions.

The report ends with **Quality and limitations** and the recorded model and
token usage, when available. Currency amounts stay as text. Wide equations
shrink individually to fit the page while the surrounding text keeps its print size.

| Format | What it contains | Notes |
| --- | --- | --- |
| **Word with comments…** | A copy of your `.docx` with each finding as a Word comment on the passage it quotes | For `.docx` inputs. Quotes in footnotes, text boxes, or headers are listed in one comment at the start |
| **PDF with highlights…** | A copy of your PDF with each quoted passage highlighted and a note attached | For PDF inputs. Scanned PDFs get notes only. Highlights are added as a new revision, so the original content and any signatures are left untouched |
| **PDF…** | A formatted report with typeset equations, tables, and page numbers | Choose a filename to save directly using native PDF printing |
| **Word…** | A new `.docx` with the report, findings, quoted evidence, and any revision comparison | Works for any input. Simple formatting |
| **HTML…** | One file with the report, each finding's severity, confidence, category, and quoted evidence, plus filters | Opens offline in any browser. Equations appear as LaTeX source |
| **Markdown…** | The report as plain text with Markdown formatting | Opens in any text editor |
| **All 4 findings with notes…** for a report with four findings | Every finding with its evidence and your notes, in report order | The same file as **Export all 4 findings with notes…** in **Findings** |

Word and HTML files start with the findings when the findings are the report.
When a workflow writes a report of its own, such as the table in **Revision
Response Check**, that comes first and the findings follow.

While a file is being made, its progress shows under **Export**. When it is
saved, the same place names the file and offers **Show in folder** (**Show in
File Explorer** on Windows, **Show in Finder** on a Mac). A copy of your
manuscript also says how many findings were placed on it.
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
| Found | The text is where the finding says. Exports add "(formatting differs)" when it matched only after ignoring punctuation, case, hyphenation, LaTeX markup, or an ellipsis |
| Partial match | The text is somewhere else in the document, or only a close paraphrase was found |
| Not found | The text isn't in the extracted document. Check the source before relying on the finding |
| Not checkable | There's no quote, the evidence cites an outside source, or the cited file wasn't saved with the review |

**Not checked** means the review has no quote-check results.

**Found** means the quoted text is in your document where the finding
says. It confirms the quote, not the finding's reasoning. Focus or point at a
label in **Findings** to read this explanation. A PDF that lost its
equations during extraction can make a real quote look missing. The details
are saved in the run as `products/evidence_verification.json`, listed in
**Sources → Files** under **Results**.

## Pipeline checks

A workflow can include checks that Pipeline runs itself, without a model. In
the designer, choose **Add step**, then **Pipeline check**. Or start from the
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
found. If you turn off or delete a workflow's model steps, so that only checks
are left, its reviews call no model and you don't need one connected. **New
review** then leaves out **Model** and **Additional instructions**. Reading a
PDF with **Your model** still makes model calls.

If Crossref can't find a reference, it may be a book, report, or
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

With lookups on, **Details** on **New review** shows what's sent: the text of each reference as
written in your bibliography, and nothing else from the manuscript. Lookups
run about one reference per second, within Crossref's public limits.

## Find past reviews

**Reviews → Review history** lists each review with its workflow, status,
start time, and duration. A review you renamed shows its document's name below the title.
Choose **All**, **Running**, **Needs you**, **Finished**, or **Stopped**
to filter by status; each shows how many reviews it holds. Search by name,
workflow, or tag, and open **Filters** to narrow the list by model,
workflow, collection, or date. Active filters stay visible when the
controls are closed. Choose **Compare** to select two reviews. **Compare
reports** shows the older report first. **Next change** opens a difference
between the saved responses. Reading those differences makes no model calls.
For a separate assessment of the findings, choose **Compare findings with AI…**,
check the model and its **Connection**, then select **Compare findings**. This sends both reports and
their saved outputs for one additional model call. API use is billed by the provider.

The **…** menu beside **New review** shows disk space used, toggles the **Usage**
column and opens **Review collections** or Trash. In a collection, choose
**Add report** to include a saved review. Select its name to open it. **Remove**
keeps the original in Review history. Open **Findings** to track findings
across reports. Pipeline links the ones that match. Choose a **Decision** for
each, or **Follow the reports** to use the decisions made there. The
**Collection actions** menu includes **Details…** and
**Move to Trash**, which you can take back with **Undo**.

Right-click a review for the actions in its **…** menu. **Show usage** there
lists the review's input, cached input, output, and model calls. A review that
can continue from its last completed step shows **Resume** on its row. In
**Activity** at the bottom of the sidebar, right-click a review to open it,
stop it, take it out of the queue, or copy its input path or review ID.

## Customize a workflow

The designer lets you edit prompts, choose providers and models, set reasoning
effort, turn on tools, and choose what each step can read. A workflow can
include conditional steps, structured responses, and steps that repeat over a
set of files.

**Workflow** at the top of the designer opens another workflow. Opening one
here doesn't change the one **New review** uses. Choose **Use for a new review**
to open **New review** with the
open workflow selected. Save your changes first: a review runs the saved
workflow.
The designer opens on **Workflow overview**. Select a stage to edit it, or use
**Choose a stage** to switch stages or find a disabled reviewer. **Back to
overview** returns to the graph. **More workflow actions → Workflow settings**
applies to every step.

To choose which reviewers can open [optional documents](#add-optional-documents),
select a model step and open **Inputs**. Set **Optional documents**
to **Auto** to follow access to the primary input, **Always** to allow access
independently, or **Never** to withhold the files. A later step can still read
what an earlier reviewer wrote about them if it receives that reviewer's report.
The workflow saves the setting. You choose the files for each new review.

The final step can answer in fields, such as a score for each criterion,
instead of Markdown. Pipeline lays the fields out as headings and tables in the
order the output schema lists them under `required`. Give a field a `title` to
choose its label.

**Advanced** adds each step's model and agents, standing instructions, and
settings for waiting, repeating, and filtering files. It also adds **Schemas**,
the output formats, at the end of **Choose a stage**. **Basic** still shows any
of these step settings that the workflow uses.

Use **Step actions** to move a sequential step or remove a step. **Undo** and
**Redo** are in **More workflow actions**. Choose **Save** to keep your changes.

To build a review that checks comments in parallel before ranking the findings,
add these steps in order.

1. Give each independent reviewer the **Review comments** output.
2. Select **After earlier steps** and **Checked findings**. It waits for the selected
   reviewer reports and checks related comments in parallel. Select the source
   material it needs to read. In its output schema, use **Target comments per group**
   to adjust how many comments a checker usually receives.
3. Select **After earlier steps** and **Ranked findings**. Choose one checked report.
   The designer uses this step for the main report and findings.

In a step’s output schema, choose **Evidence strategy** to change how it
uses the selected material. **Standard** keeps the usual behavior.

| Strategy | What the step does |
|---|---|
| **Whole paper** | Reads the compact paper and records contrary evidence and open questions |
| **Independent challenge** | Looks for up to three consequential objections across the whole paper |
| **Source research** | Starts with selected passages and shares source evidence with the checkers |
| **Check every comment** | Gives checkers relevant passages and a decision to make for every comment |
| **Selective checks** | Lets Pipeline match minor quoted repairs locally and sends the rest to checkers |

The first three choices apply to **Review comments**. The last two apply to
**Checked findings**. Select the document text for each reader and checker.
Include visual material for exhibit checks. Enable **Web search** for external
research. Each strategy uses only the files and tools the step can access.

You can name the steps yourself and change which reports they read.
Each checking step accepts up to 256 comments. For larger reviews, divide
the reviewer reports between checking steps and rank each set separately.

The built-in workflows (Paper Review, Slide Review, Grant Proposal Review, and
Deslopify) are read-only, so they always run as shipped and pick up
improvements in each release. To change one, choose **More workflow actions → Duplicate to edit…**
in the designer, or **Workflow actions → Duplicate to edit…** beside
**Workflow** on **New review**, and name your copy.
You can also edit a built-in in the designer and choose **Save as new
workflow…**: your changes go into the copy and the built-in stays as it was.
Copies you make can be renamed and deleted.

In **Workflow designer**, open **⋯** (**More workflow actions**) to duplicate, rename,
delete, or import a workflow, or to open the **Workflow gallery**. Right-click
the workflow name for the same actions. Use **Export** to share a step or
workflow as JSON. A saved workflow contains steps and settings, never API
keys. Before you run an imported review, check its prompts, providers, tools,
and file access.

For batches, workflow files, and scripting, see the
[command-line guide](cli.md).

## When a review can't finish

| Problem | What to do |
| --- | --- |
| The provider is unavailable | Open **Settings → Models** and check the account or API key |
| A PDF can't be read | Read the error. In **Settings → Reviews**, choose **Repair** or **Install** for the parser, choose another method, or use LaTeX source |
| The document is too long for the model | Use a shorter document, or give the step less context |
| Calls are queued or rate-limited | Check your provider's limits and run fewer reviews at once |
| The run was interrupted | Open the saved run, check which steps finished, and use the recovery options it offers. **Resume** always runs the workflow saved with that run. **Regenerate** does too, unless that workflow is the one selected now, in which case your edits apply. Both use the agents you chose for that run, and Pipeline names them first. If a review option was secret, Pipeline asks for it again, because a run never keeps secret values |

To report a bug, see [Support](../.github/SUPPORT.md).

Resume compares the saved instructions, selected inputs, and upstream results
before reusing work. A changed step and its dependents run again. Before
**Resume** repeats finished steps, Pipeline names them and asks. Choosing a backup
provider doesn't repeat them. Nor does updating Pipeline, except for a Pipeline
check that the update changed and the steps after it. Regenerate runs every step
again. A step that uses a secret option runs again when you re-enter the
secret. Under **Sources → Files**, the effective workflow record lists reused steps
and their parent run. Older runs without this record reuse the captured
document and recompute the review. When extraction stopped before Pipeline
saved the document, start a new review with the original file. Changing the
order or contents of the inputs used for planning also causes Pipeline to plan again.

When several models review the same part and their reports can't be combined,
the review uses each report as it is, and the report says so.

A missing or changed figure is listed in the rerun's quality notes. A
workflow that promises findings can report an empty findings list. If its
producer skips the step or returns an incompatible result, the report names
the missing product and the step responsible.
