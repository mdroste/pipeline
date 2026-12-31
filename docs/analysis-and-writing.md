# Write and review

This guide covers the **Documents**, **Reviews**, and **Changes** areas of a
project, and the commands Pipeline runs for it. Building a manuscript and
editing files need an attached project folder. See
[Projects and conversations](projects.md) for creating projects and the other
areas.

## Documents

### Editor

**Editor** edits TeX, Markdown, BibTeX, and text files up to 2 MB. It opens
your main TeX file by itself, and the file menu at the top switches files. Under
**Edit in**, choose the **Project working copy** or an edit's copy. This menu
appears when an edit has its own copy. Unsaved drafts are kept for each file. If
a file changed elsewhere, Pipeline tells you when you come back to it, and stops
any save. Choose **Compare with current file** to keep your draft and see it
against the current file. A file with no draft updates by itself.
**Source** and **Changes** appear once you have a draft. If the file was moved
or deleted, choose **Save as a new file…** to keep your draft under its old name
or another one, or **Discard draft…**.

Edits appear in other open editors of the same file immediately. Pipeline
keeps a recovery copy after typing pauses and before closing an editor or
quitting. If draft storage is full, save the file before closing Pipeline.

To build the manuscript:

1. Choose **Build**, or **Save and build** when the open file has edits.
   Pipeline saves manuscript drafts in the selected working copy before preparing
   the build. A file conflict stops the build and keeps the conflicting draft.
2. Check **Root TeX document** and **Engine**. Pipeline detects installed TeX
   tools and suggests latexmk when available, or xelatex when the paper loads
   `fontspec` or `unicode-math`. With latexmk installed, every TeX engine runs
   through it, so citations and references are settled in one build. Open
   **TeX installation** to choose a different executable or repeat detection.
3. Leave **Track dependencies automatically** on to find sources, bibliographies,
   and figures throughout the build folder before each build. TeX's recorder
   also supplies other local inputs after a build. Put unusual inputs needed for
   the first build under **More build settings**. Turn automatic tracking off to
   list every input yourself.
4. Choose **Save build settings**. Review the command, then choose
   **Allow and build**.

The project saves its root document, engine, executable choice, and build settings.
When you return, Manuscript restores your selected configuration. Later builds
open the command review directly. **More manuscript actions → Build settings**
opens settings without saving manuscript drafts. **More build settings** holds
extra inputs, saved configurations, the expected PDF, working directory, and timeout.

Automatic tracking covers up to 1,000 inputs inside the build folder. It skips
links, cache folders, and generated TeX files. For a larger folder, use a smaller
build folder or list inputs manually. It includes nearby source files even when
the current document does not use them.

Full shell escape is always off. TeX can run only the few converters it allows
by default, such as the one that turns an EPS figure into a PDF. A successful
build keeps its PDF, log, and SyncTeX file. When a build ends, its result opens
beside the source: the PDF, or its errors with file and line if there is no PDF.
Messages come from the last pass, so a citation that an earlier pass had not
settled is not listed. The PDF keeps your page and zoom when a new build opens.
Double-click the PDF to find the source line.

Select text in Files or Manuscript and choose **Comments** to add a note or
suggest a revision. **Suggest wording** sends the selected passage
and your guidance to your configured model. You can also type a replacement
yourself. **Apply to editor** updates your draft. Save when you are ready.

Right-click selected source text for **Add note…** or **Suggest a revision…**.
In a PDF, right-click highlighted text to add a note, suggest a revision, or find
its source. Choose **More actions → Select region** to mark a figure or table with
a rectangle. Open **Comments** without a selection to see saved comments and jump to a passage.
After a new build, comments made on the PDF before it are listed under **From
earlier versions**. Comments on a source file follow it when you rename or move
it in **Files**.
**Suggest a revision** keeps a suggestion with the PDF. **Find source** uses the
build’s SyncTeX file when available, or searches its recorded inputs for the
selected text. For an imported PDF, you can choose a source file to search.
Inspect the matching line before applying wording to an open draft or staging
it in **Edits**.

The panel beside the source has three views. **PDF** shows the build. **Builds**
lists past builds and the chosen build's messages, with **Find between source and
PDF**, **Compare with another build**, **Record a page check**, and **Build
details**. **Citations** searches your bibliography and checks the citations in
the open source. A button in the top bar hides or shows this panel.

### Documents and versions

**Documents** holds named papers, presentations, appendices, response letters,
and other documents. Choose **Add document**, select a file, then enter a name
and **Document type**. Use **Import LaTeX folder** in Project settings to add a
source folder. Import a PowerPoint deck to read its extracted text. Use **Open
externally** for the linked deck and **Capture and compare saved version**
after saving it in PowerPoint. Add a PDF to inspect slide layouts. Typst
files open as source text. Use the working file to edit the source.

**All documents** shows the list of saved documents. Choose **Current** or
**Archived**, then search by name or filter by type. Choose a row to read it.
**Return to document** goes back to the copy you were reading. The menu at the
end of each row also opens with a right-click or Shift+F10. Use **Add document**
for a new document, or open **More actions** for **Discover outputs…**
and **Lock several documents…**.

While reading, choose the title to switch documents or open an earlier version.
**More actions** includes **Details…** for the name, type, and pin, and
**Archive document** or **Restore document**. These actions preserve the
versions and annotations. **Add version…** captures another version.
**Make current version** makes the open version current without deleting any
other version. Reading an earlier version alone leaves the current one unchanged.
A short conference deck and a seminar deck should be separate documents when
they evolve independently.

The **Editor** uses the selected document's source and build configuration.
Each document keeps its own build history, and successful builds add PDF
versions to that document. An imported PDF without an associated source or
build configuration starts with the file chooser. Existing project build
settings remain available with the main paper.

New versions open in **Source**. Pipeline remembers the view and
position for each version. **Find** searches the **Whole document**
or **This segment**. Choose **Find** to open the first match in the source.
Press Enter for the next match or Shift+Enter for the previous one. Choose
the match count to see excerpts and jump to a particular match. Escape closes
the list first, then the search bar.

Long documents show **Next text segment** at the bottom. **Start** returns
to the beginning.

Select text in **Source** and choose **Ask** to ask the assistant about it.
**More** has **Add to conversation**, which attaches just that passage, **Add
note**, **Add action item**, and **Suggest a revision**. **More actions → Add
document to conversation** attaches the entire open version. Saved passages reopen the version they came from.

**More actions → Compare** pins the open copy. Choose a second version or document from
the title menu. In **More actions**, **Swap sides** reverses the panes, **Sync
scrolling** links their positions, and **Layout** puts them side by side or
stacks them.

A document captured from a folder keeps the folder's files. **More actions →
Open a captured file…** opens any of them.

### Tables and figures

**Tables and figures** lists every table and figure in the main paper: where it
sits in the paper, the script line that writes its file, and its state. The
paper may be written in LaTeX, Quarto, R Markdown, or Word. Pipeline reads
this from the paper and the code in the folder, as described under
[What Pipeline reads from the folder](projects.md#what-pipeline-reads-from-the-folder).

- **Behind** and **Not in code** narrow the list. In a Word paper, **Older
  than file** lists the pictures that are earlier copies of their files.
  **More → By script** groups the list by the script that writes each file.
- A table or figure a Quarto or R Markdown chunk makes has that chunk as its
  script. It is behind when the paper or its data changed after the last
  render.
- A picture in a Word paper is matched to the file in the folder with the same
  bytes, so its script is that file's script. When Word holds an earlier copy
  of the file, the row says so: insert the file again in Word to update it.
- Choose a row to see where it comes from: the data the script reads, the
  script line, the output file, and its place in the paper. Each step opens
  its file. **Open in the paper** and **Open script** go straight there, and
  **Ask** starts a conversation about that table or figure.
- **Numbers that match a cell** lists the numbers in the paper's text
  that equal one of the table's cells, and marks any whose cell has changed.
- **Compare with earlier copy** shows the file next to its copy before the
  last change, read from Git. Text shows the changed lines, images and PDFs
  show both copies, and a table shows the cells that changed value. If the
  file has uncommitted changes, it is compared with the last commit.
- **More → Copy as README table** copies the list of tables, programs, lines, and
  output files as Markdown for a replication README.
- **More → Refresh** reads the folder now. Pipeline also reads it again when the
  folder's files change.

**Flow** draws the same map in four lanes: **Data**, **Code**, **Tables and
figures**, and **Paper**. Select a file, table, or section to highlight what
feeds it and what depends on it. **Show details** opens a table or figure in
the list. A lane with many entries draws the ones that lead to a stale table
or figure first and counts the rest.

**Bring N up to date** appears when tables or figures are behind. It lists the
scripts that write them, plus any script that rebuilds data they read and has
changed since. Each step shows its exact command and how long it took last
time. The order comes from the main script, or else from which script writes
a file another reads. Pipeline doesn't guess an order when the scripts read
each other's files in a loop. Nothing runs until you choose **Run**, which
runs the scripts one at a time and stops at the first that fails. A script
needs a run set up, with a passing test, before the plan can run it; set one
up with **Run settings…** in the script's file. Commands not yet approved on this
computer are approved when you choose **Allow and run**. That also covers
input files that an earlier script in the plan writes while it runs. If a script,
its program, or an input changes in any other way after you review the plan, that
script doesn't run.


## Reviews

### Reviews and findings

**Reviews and findings** lists reviews of documents in your project folder
and versions you sent for review. Pipeline groups findings across completed
reviews automatically when they have the same title and section, or when the
reviews gave them the same descriptive ID. Use **Document** to switch between
saved documents when you have several.

Each saved document has its own revision list. Reviews of files in the
project folder that you did not send for review share one list for the
project, even when they cover different files. Your decisions and notes stay
when you move a report to Trash or when Pipeline clears old reports under your
history limits. A finding stays on the list while its report is in Trash, but
the report opens only after you restore it, and a restored report does not
repeat its findings. Once Trash deletes every report that raised a finding,
the finding leaves the list. Revision lists stay with the project and do not
appear among review collections.

1. Under **Findings**, expand a comment to see the recommendation, open the
   original report, or save a revision note. Choose **Add to revision list**
   for changes you want to make. Choose **Dismiss** to set a finding aside.
2. Choose **Discuss** to ask about one finding or **Propose a revision** to
   request an edit. To work on several, open **Revision list**, narrow the
   list if needed and choose **Select revisions**. Check the findings to
   include and choose **Work through these revisions**. The count shows how
   many findings will go into the draft. Changing the search clears the
   selection.
3. Check the draft message and the quoted passages before sending it.
   Discussion opens a read-only conversation. Revision requests use a review
   copy when a folder is attached. Check the proposed changes in
   [Assistant edits](#assistant-edits) before accepting them.
4. Return to **Revision list** and choose **Mark addressed**. If a later
   review of a changed document raises the same issue, it returns to the list
   as **Reported again**. Regenerating a report of the same version does not
   reopen it. A finding stays on the list even if a later report omits it.
   Use **Reopen** under **Addressed** or **Dismissed** to work on it again.

A report you open from the project offers the same decisions under each
finding in its **Findings** tab, and **Revisions** in its header offers **Work
through these revisions**, **Open project revision list**, and **Automate
follow-up**.

In **Editor**, choose **Show review findings** in the top bar to keep the list
beside your draft. The project overview counts outstanding revisions.

### New review

**New review** reviews a saved copy of your paper. Choose the
**Document to review**, then **Review this revision…**. In the preview, choose
the review and models, then start it. The review uses your review settings
and account, and project notes stay out of it. See [Reviews](reviews.md).

### Responses

**Responses** organizes your replies to referees and editors.

1. Choose **Import…** and select **Referee or editor report** or **Review
   findings**. For a report, choose one from the list or **Choose a report
   file…**, then **Split into comments**. Check the numbering and
   choose **Import selected comments**. One import holds 500 comments, and
   the preview says if a report has more. For review findings, choose a
   finished review and **Show findings**, or **Import from a file…**. The menu
   beside **Import selected findings** saves the selected findings to a file.
2. Choose a comment to read the original and draft your reply. The editor
   opens beside the list or below the comment in a narrow pane. Set the
   **Status** and choose **Save response**. Under **Comment details and
   rationale**, you can change the number, category, and severity or explain
   your decision. **Evidence and linked work** connects the reply to a
   manuscript, accepted edit, check, or passage.
3. Check the replies to include in the letter. **Preview letter** shows the
   count and uses only their saved versions. You can edit a different reply
   while keeping the same selection. Choose Markdown or LaTeX in the preview.
   After changing the format, choose **Update preview**.

The preview flags replies that claim an added analysis without linked
evidence, empty drafts, and deferrals or rejections with no reason. A flagged
letter exports as a draft.

In **Focused re-review**, choose the changed passages and their supporting
passages. If you want to include comments, choose them under **Include comments
in this review**. This selection is separate from the letter. Choose
**Preview review of selected passages** to check the handoff before starting.

## Changes

**Changes** has three tabs: **Assistant edits**, **Your changes**, and
**History**. Assistant edits are proposals in review copies. **Your changes**
compares saved files with Git and counts the changed files. **History** shows
commits. Accepting a proposal does not commit it. Assistant review state and your commit message stay available as
you switch views.

### Assistant edits

**Assistant edits** lets the assistant change files in a separate copy. Your
folder changes only when you accept. Edits you chose in a Deslopify review
arrive here too, when you choose
[**Apply to LaTeX…**](reviews.md#use-the-edits-you-chose) in its report.

Edit conversations use **File changes → Review copy** by default. Pipeline
prepares the copy automatically, keeps the same conversation, and collects
changes when the assistant finishes or stops. Choose **Assistant edits** in the
conversation to inspect, accept, or discard them. **Undo** remains available
after acceptance. Your next message after accepting or discarding starts a
fresh copy from the project.

For a smaller selection of files, create a copy yourself:

1. Under **Start an edit**, choose the action item the edit is for and tick
   the files the assistant may change.
2. Choose how to make the **Edit’s copy**. **Plain copy of the files** copies them.
   **Git branch in a separate worktree** puts them on a new `codex/` branch.
   Then start the edit.
3. Choose **Open conversation** to work with the assistant in the copy.
4. When it's done, choose **Check for changes** and read each file's diff.
5. Choose a filename to inspect its diff. Check the files you want to
   accept, then verify the destination folder beside the file count before
   accepting. To accept part of a text file, select individual changes in
   the diff and use its separate acceptance button. The edit then shows
   what is left, and you can accept the rest later. **Discard this edit** drops what you haven't accepted and
   keeps the copy for reference.

Wait for the assistant to finish before you check for or accept changes. A
file can be accepted only if your original hasn't changed since the copy was
made or since you last accepted part of it. If it has, such as after a pull,
choose **Bring this edit up to date** to merge those changes into the edit and
review it again. Afterward, rebuild the manuscript or rerun your checks.

**Accepted edits** lists what you've accepted. **Undo** reverses an
acceptance while the files still match it. If accepting was interrupted,
**Restore original files** puts the originals back.

**Your saves** lists the files you saved in **Files** or **Editor**, each with
its own **Undo**. They are not assistant edits, so they don't appear in
**Journal** or among the edits to review.

Accepting an edit never commits or pushes. With a Git branch, you decide what
to commit.

### Version control

**Your changes** and **History** track this project's folder with Git. Pipeline commits,
pushes, and pulls only when you choose it here. Assistants, reviews, and
automations don't use this page.

Choices here that change your files wait while an answer is running, as they do
in [Files](projects.md#files). They also wait for a local job, which the message names. A commit
goes ahead if it leaves out the job's files. Git uses saved files, so Pipeline asks first if a file it would
touch has an unsaved draft in **Files** or **Editor**. A running push stays in place
when you leave the page and come back. Your commit message and the files you
unchecked also stay after you close Pipeline.

Right-click a changed file to open it, include or leave it out of the commit,
copy its path, add it to `.gitignore`, or discard its changes. Right-click a
commit in **History** to show its changes, copy its SHA or message, or open it
on GitHub or Bitbucket.

A folder's own Git settings can name programs, such as filters or an SSH
command, and can decide where a connection goes. Pipeline ignores them when it
reads a repository or looks at a remote, so opening or checking a folder you
were sent can't start them. That covers **Check GitHub** on the project's
overview, **Check for updates**, and the first step of **Pull**. **Commit**,
**Push**, and the merge that finishes **Pull** do use them, as Git does in a
terminal, so look at a folder you don't trust before you choose one.

If a repository needs a connection setting of its own, such as an SSH command
for a second account, those checks can fail. So can a remote that's a group of
remotes or that uses a Git helper program. The error names the setting. If you
set it up yourself, run `git fetch` from a terminal in the folder.

A submodule shows as changed when its commit changes, not when it has
uncommitted work inside. **Push** never publishes a submodule's own commits.
Publish those from its folder.

A new folder that holds its own Git repository, such as an Overleaf clone, can't
be included in a commit here. Git would save a link to it and none of its files,
so coauthors would get an empty folder. Commit it in its own repository, or add
it to `.gitignore`.

**To start**, choose **Start tracking this folder**. Pipeline creates a
repository and a starter `.gitignore`. Your files stay on your computer until
you connect a remote and push.

**To save your work**:

1. Open **Changes** and select a file to see what changed.
2. Clear the checkbox beside anything you want to leave out. It stays out of
   later commits until you check it again. If you rename or move it outside
   Pipeline, any new file that may be it starts unchecked too.
3. Write a summary, then choose **Commit**.

The first time, Pipeline asks for the name and email to record on your commits.
They're saved for this repository only. **Undo last commit…**, in the **…** menu,
puts a commit's changes back in your list if you haven't pushed it.

Pipeline keeps the inputs of programs it generates in a hidden folder and leaves
it out of Git. If an earlier version committed that folder, its files still
appear here when they change, and you can commit or discard them, but they don't
open in **Files**.

Git lists a new folder as one item. If that folder holds a file you unchecked,
the whole folder stays out of the commit. Select it to add that file to
.gitignore and commit the rest.

**Discard changes**, in a file's **…** menu, returns the file to its last
commit. Your current copy goes to the Trash. A file you deleted simply comes back.

**Add to .gitignore** keeps a new file out of Git. Use it for raw data and other
large files. GitHub refuses files over 100 MB, so Pipeline lists any new file
that size above your changes. It checks up to 5,000 new files at a time and says
so when there are more.

**History** lists the commits that touch this folder. Select one to see its
message and changed files. Commits marked **Not pushed** exist only on this
computer.

**Branch**, at the top, shows the current branch. Open it to switch branches or
choose **New branch…**. A branch that several remotes have is listed once for
each, such as `journal/revision` and `origin/revision`. If a project folder is
part of a larger repository, the page shows only that folder, but branches apply
to the whole repository.

#### Connect GitHub or Bitbucket

1. Choose **Connect remote**, then **Create on GitHub** or **Create on
   Bitbucket**.
2. Create an empty repository on the host's site, with no README or license.
3. Paste its HTTPS or SSH address and choose **Add remote**.
4. Choose **Publish branch**.

Other Git hosts work the same way, including Overleaf. If **Publish branch** says
the remote already has commits, choose **Change remote…** in the **…** menu to
connect an empty repository, or combine the two from a terminal. **Change
remote…** changes the address of the remote shown at the top of the page. Any
other remotes stay as they are.

Pipeline signs in with your computer's Git setup and never sees your password or
token. If a push or pull is refused, set up Git once:

| Host | What to set up |
| --- | --- |
| GitHub | Run `gh auth login` from [GitHub CLI](https://cli.github.com), install [Git Credential Manager](https://github.com/git-ecosystem/git-credential-manager), or add an SSH key |
| Bitbucket, HTTPS address | Create an [API token](https://support.atlassian.com/bitbucket-cloud/docs/create-an-api-token/) with scopes to read and write Bitbucket repositories. Run `git fetch` in a terminal in the project folder, and sign in with your Bitbucket username and the token as the password. App passwords don't work |
| Bitbucket, SSH address | Add an SSH key to your Bitbucket account and use an address that starts with `git@ssh.bitbucket.org:`. Addresses at `git@bitbucket.org:` stopped working in December 2026 |

Git saves a sign-in from the terminal if your computer has a credential helper,
as macOS and Git for Windows do. If Pipeline says Bitbucket's SSH address moved,
choose **Update address**. If your SSH config has a section for `bitbucket.org`,
change it to `ssh.bitbucket.org`.

#### Work with coauthors

The main button shows the next step: **Push**, **Pull**, **Publish branch**, or
**Check for updates**. On a new branch in a repository with several remotes, it is
**Choose remote**, because Pipeline never picks one for you. **Stop**
ends a push or pull that's taking too long.

On a branch other than `main` or `master`, **Open pull request** opens the
pull request page on GitHub or Bitbucket.

When a pull finds the same lines changed on both sides, Pipeline stops and
marks those files as conflicts. For each one, choose **Keep this branch's
version** or **Keep incoming version**. Pipeline asks first, and your current
copy of the file goes to the Trash. To combine them, edit the file, remove
Git's conflict markers, and choose **I fixed this file**. Then commit to finish.
**Abort** puts your committed files back as they were before the pull. That
undoes conflicts you resolved and changes you staged since. If it would also lose
a file you added since, or an edit Git holds no copy of, Pipeline stops and names
the file. Move or rename it, then abort again.

Git keeps no copy of a file it isn't tracking, such as one that `.gitignore`
lists. If a pull, a branch switch, or **Abort** would write over one, Pipeline
stops and names it. Move or rename the file, then try again.

If you renamed a folder and a coauthor added a file to it under the old name, the
pull leaves their file in a folder with the old name. Move it if you want it with
the rest.

Finish a rebase from a terminal. **Version control** shows that one is
unfinished and can abort it.

## Command settings

**Command settings** sets up the programs Pipeline runs on your computer. Open
**Project settings**, then the **Commands** tab. A manuscript build
sets up its own command, so you need this page only for other programs.

1. Under **New command**, name the command and choose its kind.
2. Enter the program and each of its arguments, then the input files and
   expected outputs, one path per line. Give scripts as paths inside the project
   folder.
3. Set **Time limit (seconds)**. Pipeline stops a command that runs longer.
   The default is 300 seconds, and the longest allowed is 7,200 seconds.
4. Choose **Save command**.
5. Choose **Test**. Pipeline shows the exact command, folder, inputs, outputs,
   and time limit. Choose **Allow and test**.
6. After a passing test, **Run** works the same way.

Choose **Edit** on a saved command to change it. Saving a change clears its
test result, so test it again before running. **Delete** removes the command and
keeps its past runs.

Runs and builds appear under **Jobs** above the Editor and Responses. Up to two
jobs run at once, one per project. Files used by waiting or running jobs stay
locked until the job ends. Keep Pipeline open while a job runs, because an
interrupted job does not restart by itself.

Verbose runs keep their outcome and output references available to the
assistant, which can read more of the saved log as needed. A job cancelled
before its command starts keeps a cancellation receipt without claiming
files already in the project as its outputs.

Conversations with any provider can use these commands when you enable the
research execution tools and choose **File changes → Direct edits** in
**Assistant settings → Manage assistant profiles… → Access**. For general shell commands, see
[Conversation access](connections.md#conversation-access).

| Kind | Runs | Also checks or records |
| --- | --- | --- |
| Stata do-file | Your installed Stata in batch mode: `stata-mp -b do main.do`, or `StataMP-64.exe /e do main.do` on Windows | The log must be an expected output. A log with an error code such as `r(198)` fails. |
| R script | `Rscript analysis.R` | The R version, `renv.lock`, and `.Rprofile` |
| Python script | `python3 analysis.py`, or the project's `.venv` interpreter | The Python version, and files such as `uv.lock`, `requirements.txt`, and `environment.yml` |
| Julia script | `julia --project=. analysis.jl` | The Julia version, `Project.toml`, and `Manifest.toml` |
| Jupyter notebook | `jupyter nbconvert --execute`, into a new file | The executed copy must be an expected output. Your notebook stays as it was. |
| Quarto or R Markdown document | `quarto render report.qmd` | The rendered file must be an expected output |
| LaTeX | latexmk, pdflatex, xelatex, lualatex, or tectonic | Full shell escape stays off. The PDF must be an expected output. |
| Command | Any program | Expected outputs only |

Arguments go straight to the program, so shell operators such as `;`, `|`,
and `$` aren't allowed. Your approval covers that exact command. If you change
the program, a script, or a lockfile, Pipeline asks you to approve it again.
Commands run with your computer's file and network permissions.

**Detect installed tools** looks in standard install folders, on your `PATH`,
and in the project folder, such as a `.venv` environment. Choose **Use** next
to a tool to fill in its path. Detection reads a project environment's Python
version from its `pyvenv.cfg` file and never starts a program from the project
folder.

If you start Stata through a shell alias, choose **Stata do-file** and enter a
launcher such as `/bin/zsh -lic "stata -q -b do main.do"`. When you stop a
run, Stata stops at once, and the launcher gets up to 30 seconds to finish
before Pipeline forces it to stop. After a forced stop, check that Stata
has exited and that anything your launcher changes, such as the clock, is
restored.
