# Automations

An automation runs project work now, later, or over several research rounds.
Use one to follow up on a conversation, review and revise a paper, investigate
a question, or develop research ideas into papers.

## Start an automation

1. In the sidebar, choose **New → New automation**, or choose
   **New automation** on any automation tab. From a conversation, you
   can instead choose **+** (**Add to message**), then **Run an automation…**.
2. Choose a starting point:
   - **Review and revise** drafts or loads a paper, reviews it, and revises it.
   - **Follow up** sends a message to a conversation now or later.
   - **Wait for input** waits for your answer, then continues the
     conversation with it.
   - **Custom steps** lets you add every step yourself.
   - **Investigate a question** opens [investigation setup](#research-automations).
   - **Discover research ideas** opens [discovery setup](#research-discovery).
3. Under **Where**, choose the **Project conversation**. Under **What**, fill
   in the type's fields. Under **When**, choose when it runs. Under **Limits**,
   set how much work it may do. An investigation or a discovery has no
   **When**: it starts when you choose **Start automation**.
4. Choose **Check setup**. Check the project, conversation, steps,
   schedule and limits. For a saved template, check any named inputs.
   **Command access** shows file and network permissions for commands when
   available. Choose **Edit setup** to make changes or **Start automation**
   to begin.

If you have saved templates, **Use a saved template** appears beside **New
automation**. **Change type** returns to the starting points. **All
automations** returns to the list. Pipeline keeps a separate draft on this
computer for each type and saved template until you start or choose
**Discard draft**. An automation you check but don't start waits under
**Ready to start** on **Active**.

The **Active** and **History** tabs include regular automations,
investigations, and discoveries. Each row shows the starting point it was made
from as its type: **Review and revise**, **Follow up**, **Wait for input**,
**Custom steps**, **Investigation**, or **Discovery**. **Active** groups rows
under **Needs you**, **Running**, **Waiting**, and **Ready to start**. Paused
and scheduled automations are under **Waiting**. **History** lists finished and stopped runs. Hover over a row or
focus it with the keyboard for the exact time it last changed.

In the sidebar, click **Automations** to show or hide its choices. **All
automations** opens **Active**, and **Schedules** lists recurring schedules.
Below them, **Underway** lists up to three automations that need you or are
running, those that need you first. Choose one to open its details.

Select a row to see its status and the reason for it. If a run needs you,
the question or a link to the decision appears near the top. When you open
a run with the keyboard, closing it returns you to the row. Right-click a row
to pause, resume, or stop an automation, or to open its conversation, without
opening its details.

**Results** lists what the automation
produced, such as a reply, a file, or a review, with **Open**, **Save as…**, or
**Show in project**. **Run again** repeats a finished follow-up, review cycle,
or custom automation. If its schedule still exists, that starts another run of
the schedule. Otherwise the automation waits under **Ready to start** for you
to check. **Technical
details** at the bottom holds identifiers and **Copy diagnostic** for a support
request.

When the list has entries, search by name or open **Filters** to choose
a project, type or status. Remove a single choice or use **Clear filters**
to restore the whole list. To save a filtered view, open **Automation
options** and choose **Add this list to Dashboard**.

On **Active**, filter by **Needs you**, **Running**, **Waiting**, or **Ready to
start**. On **History**, filter by **Finished**, **Stopped**,
**Failed**, or **Limit reached**.

Finished runs built from steps leave **History** 30 days after they end,
once you've opened them, or if they saved no result. Their scheduled
conversations move to the archive. Investigation and discovery results stay
available in **History** until you delete them.

To delete a finished or stopped automation, choose **Delete…** in its details,
or right-click it on **History**. This can't be undone. Files it already
delivered, reviews it ran, and its project stay. Conversations it made in the
project move to the archive, unless you went on to use them. Everything else
goes, including papers a discovery hadn't delivered and methods you kept from
an investigation, so save what you need first.

Assistant steps use the conversation's
provider, saved model, thinking level, tools, and file permissions. This
applies to subscription, API, and local connections. To give one step another
model, open the step and choose its **Model**, then its **Thinking**. Reviews
use the workflows and models saved with the automation, and the account signed
in when they run.

A ChatGPT step uses the approvals that go with the conversation's **Access**,
except that **Automatic review** runs as **Work freely**. A Claude Code step
always runs commands the sandbox allows without asking. Nobody can approve a
request while a step runs, so edits made with Pipeline's file tools don't ask,
even under **Ask before changes**. If the assistant asks for approval, Pipeline
stops that turn and the automation asks for your attention. Open **More** and
choose **Retry unfinished steps…** to run the step again. Or reply in the
conversation first, then choose **Use the conversation as it is now…** and
**Retry unfinished steps…**. To let ChatGPT steps run commands the sandbox
allows without asking, set the conversation's **Access** to **Work freely**.

An assistant step runs in its conversation beside your other conversations
and reviews. It waits only while that conversation is already responding, and
you can keep chatting in any other conversation while it runs.

If you change the conversation's connection, choose **Use the conversation as
it is now…** before the automation continues. Older automations without a saved
connection need the same step. A schedule whose connection changes needs a new
schedule.

### Review and revise

Enter an idea under **Idea or instructions**, and the assistant drafts a paper
in Markdown. To start from a file instead, open **Start from an existing
paper**.

Pipeline reviews the paper with the **Workflow** you choose, asks the
assistant to revise it, and reviews it again. It stops when a complete review
has no high-priority or unclassified findings, or after **Maximum reviews**.
A review is complete when every step finished, the whole document was read, and
no comment was left for you to review by hand. A quote that needs checking
doesn't count against it, so check any flagged quotes in the final report. The
final paper is always the last version reviewed. It is the first row under
**Results**, where **Save as…** saves it.

A LaTeX paper stays in LaTeX. Choose its main `.tex` file, and the assistant
edits it and the files it includes. Each review reads the whole paper. The
conversation must be able to change files. If it keeps edits in a review copy, accept
or discard them in **Assistant edits**. **Save as…** saves the reviewed files as
a ZIP.

If a revision leaves the paper unchanged, the automation asks for your
attention. For papers other than LaTeX, a revision can include the text only
up to about 20,000 words. For a longer one, open **Steps** under **What**. Have
**Address the review** revise the file in the conversation's folder, and under
**Capture the revised paper** choose that file for **Save this**.

## Set a schedule

Under **When**, choose **Now**, **Once** for a single date and time, or
**Repeat**. For a repeating automation, start from the closest of these and
change its details:

- **Hourly** repeats every hour. Change the number or the unit to repeat every
  so many minutes, hours, or days, and set the first run.
- **Daily**, **Weekdays**, and **Weekly** run at a time of day in the time zone
  you choose. Click the days to add or remove them.

The form says how it repeats, such as
**Every weekday at 9:00 AM (America/New_York)**, and shows the next three run
times. **Schedules** shows the next run with its time zone, or the event
the schedule is waiting for. **After an event** starts the automation after a build, a run,
a file change, or new commits in the project instead. See
[Start after an event](#start-after-an-event).

You can go on using the conversation of an automation set for **Once**. Its
first message goes out at its time, after whatever was said before then. If the
conversation's permissions, research profile, or folder change, it asks for
your attention instead.

In **Schedules**, click a schedule’s name to change its steps, timing,
name or limits. Workflows and commands keep the settings you approved.
A run in progress keeps its old steps.

- **Pause** holds future runs. **Resume** turns the schedule back on.
- **Last run** shows the latest status and opens past runs. If an earlier
  run is holding up the next one, choose **Open previous run**. **Past runs**
  below it opens the others.
- Open the **⋯** menu or right-click the schedule for **Run now** and
  **Delete schedule…**. **Run now** leaves the schedule’s times
  unchanged. Deleting a schedule stops future runs. Past runs stay in
  **History**, and a run in progress keeps going.

**If a run fails** decides what happens when a run needs your attention. **Wait
for me** holds the next run until you retry or stop the failed one. **Start the
next run anyway** ends the failed run at the next scheduled time, and it moves
to **History** as **Failed**.


- A time skipped by the spring daylight-saving change doesn't run. A time
  that occurs twice in autumn runs once, the first time.
- Intervals stay tied to the first run time you chose.
- Missed runs are combined into one, and runs from one schedule never
  overlap. While an earlier run is unresolved, the schedule shows **Waiting
  for the previous run** and **Open previous run**.
- Each scheduled run gets its own conversation, with the original
  conversation's settings and selected sources.
- Project activity, such as a new note or a delivered result, doesn't stop a
  schedule. If the conversation's permissions, research profile, or folder
  change, the next run asks for attention. Choose **Use current conversation
  settings** in **Schedules** to accept the change, then **Stop** that
  run so the next one can start. A changed connection needs a new schedule.

### Start after an event

**After an event** watches the project of the conversation you
chose. Choose what to wait for:

- **After a build**: a manuscript build in the project finishes. Choose
  whether it counts when the build succeeded, failed, or either.
- **After a run**: a run of a saved command finishes, test runs included.
  Choose one command or any, and whether it succeeded, failed, or either.
- **When files change**: files in the project folder that match a pattern,
  such as `output/**`, are added, changed, or deleted. `*` matches within one
  folder, `**` across folders, and a folder name covers everything in it.
  Pipeline checks the folder about every 30 seconds, whichever page is open.
  Online-only cloud files don't count. A file over 32 MB counts when its
  modified time changes. A check stops at 5,000 files, so in a larger project
  add folders it doesn't need to **Folders and files to leave out** in
  **Project settings**.
- **When new commits arrive**: **Check GitHub**, **Check for updates**, or
  **Pull** finds new commits on the remote branch. Pipeline never checks
  GitHub on its own.

The run starts a set time after the first event: 60 seconds unless you
change it, from 10 seconds to one hour. Events in that time start one run.
Events during a run wait for it to finish, then start one more. A build or
run you stop doesn't count. Neither does what the automation's own runs do:
a build or run in one of its conversations, or a file changed while any of
its runs was going. That holds even when Pipeline first sees the change
during a later run. A deletion has no timestamp. If the time between two
folder checks overlaps one of its runs, Pipeline leaves the deletion out of
that automation. On the first check after you reopen Pipeline, or start or
resume the schedule, only files saved since then count. Deletions start
counting at the next check.

Each run gets what happened as the input named `event`. Write
`{{input:event#/summary}}` in a step for one line that says what happened, or
`{{input:event}}` for all of it: `kind`, `summary`, `at`, and
`count`, with `outcome`, `paths`, and `ids` when they apply. `paths` lists up
to 50 files and `ids` the runs or commits. `notListed` counts the rest,
each file once.

In **Schedules**, the schedule says what it waits for, such as
**After each build in Port Harlan**. While an event waits to start a run, it
shows when the run starts and what happened. **Run now** starts a run with the
waiting event, or with a note that you started it. **Pause**, **Edit**, and
**Delete schedule** work as for any schedule. Pausing, or changing what the
schedule waits for, drops an event that hasn't started a run yet.

### Keep Pipeline running

Automations run only while Pipeline is open and the computer is awake.
Pipeline doesn't wake a sleeping computer. Open **⋯** (**Automation options**)
on the Automations page and turn on **Keep running when the window closes** to
keep Pipeline in the system tray after you close its window. To bring the
window back, open Pipeline again as usual. Quitting stops all automations until you reopen
Pipeline. It asks first if an automation, review, conversation, or local job is
running, except when you quit from the Mac's Dock, log out, or shut down.

## Wait, pause, or stop

Open a run under **Needs you** to see its question and when it needs an
answer. Use **Next question** and **Previous question** to switch between
questions. Each keeps its own draft while the run is open. Choose
**Send answer** to send the current one. If sending fails, the answer
stays in the field. Waiting uses no model calls.

**Pause** lets the current step finish, then holds the next one. **Resume**
keeps the date and time of an automation set for **Once**. **Stop** cancels the current
work, including setup before a message is sent. Pipeline asks first, because
a stopped automation can't be resumed. Saved results stay available.

### When a step fails

Pipeline tries some failed steps again by itself, up to three times. The step
shows **Trying again** with the time, and **Try now** skips the wait. These
attempts don't count toward **Maximum actions**. This happens when:

- A search for papers fails, such as when arXiv doesn't respond. Pipeline
  waits one minute, then five, then 30.
- The assistant couldn't be reached or was too busy, and hadn't used a tool or
  changed a file yet. This includes a computer that is still offline when a
  schedule starts. The waits are the same.
- You reached your ChatGPT or Claude usage limit before the assistant did
  anything. Pipeline waits until Claude's limit resets. ChatGPT doesn't say when
  its limits reset, so Pipeline tries after one hour, then two, then two more.

An investigation or a discovery shows **Trying again** and **Try now** for its
current action in the same way. **Pause** holds an action that is waiting to try
again.

When any other step fails, or the automation reaches its deadline, it asks
for your attention and stops its other steps that are still running, such as
the other **Side by side** branches. Its details give that first reason, and
**Retry unfinished steps…**, under **More**, runs the stopped steps again.

If Pipeline loses track of whether a step finished, for example because the
app quit, the automation asks for attention and says why. If the app was
closed at the time, the notice appears the next time you open Pipeline:

- **Check saved results** looks for a saved reply, review, or command result.
  Use it before retrying.
- **Use the conversation as it is now…**, under **More**, accepts changes made
  to the conversation since the automation started.
- **Retry unfinished steps…**, under **More**, runs the unfinished steps again.
  Past the automation's deadline, it continues with a new deadline, as does
  answering a **Wait for input** step. Past **Maximum actions**, it allows as
  many again. A command whose inputs changed runs only after you approve it again.
  Choose **Open Commands** to go to **Project settings → Commands**, choose
  **Run**, check the command, then choose **Allow and run**.

**Activity log** keeps every earlier attempt and its output. If a step times out
while its result is being saved, the automation stops advancing. **Check saved
results** can adopt the original result. An action that is still running cannot
be submitted a second time.

A group’s deadline starts when the run enters that group. Pausing the run or
closing Pipeline does not stop the clock. Each step uses the shortest active
timeout and the time left in its enclosing groups. A retry uses another action
and does not extend a group’s deadline; start a new run if more time is needed.

**Budget preview**, on a discovery's **Check setup** page, gives the minimum
actions needed for the requested shortlist and ranked papers. It also shows how
many actions extra research rounds, reviews and replacements could take. You can
start with fewer and keep partial results. Reaching the minimum does not
guarantee eligible ideas, sound papers, or completion by the deadline.

Set **API allowance (USD)** to limit estimated list-price spending across the
run, including model calls inside Reviews and retries. Leave it blank for no
dollar limit, or enter zero to prevent paid calls. With an allowance, a model
without a known price cannot start a paid request. **Usage** separates
priced requests, unpriced requests, subscription work and local calls. A
request with no confirmed usage keeps its reservation. The allowance uses
estimated tokens before dispatch and reported tokens afterward; the provider’s
invoice can differ.

### Retrieve delivered files

When a step delivers a file to a conversation, the conversation keeps its own
copy. Open the conversation’s actions menu in the chat list and choose **Files
from automations…**, then choose the file to save. A delivered folder saves as
a ZIP. These copies stay available after the automation leaves **History** and
travel with a research backup. Earlier deliveries can be copied when their source files and original delivery
records are still available. The file list explains when a copy could not be recovered.

## Research automations

An investigation pursues a question over several rounds, with separate
conversations to plan, investigate, and challenge the findings. Use
one when the next step depends on what the investigation finds.

1. Open **Automations**, choose **New automation**, then **Investigate a question**.
2. Under **Where**, choose a **Project conversation**.
3. Under **What**, choose a **Starting point**: **Theory investigation**,
   **Empirical investigation**, **Quantitative model**, **Literature
   investigation**, **Generate ideas within a topic**, or **Project
   maintenance**. Then edit
   the **Research question and scope**, **Current understanding**, and
   **Completion criteria**, one per line.
4. Open **Tools and review** to choose project permissions, commands, saved
   analysis plans, and an additional review.
5. Under **Limits**, set the shared budget for every round and action. Open
   **More limits** for the number of actions, the times, and when to stop
   without progress. See [Limits](#limits) for the defaults.
6. Choose **Check setup**, check the plan and permissions, then
   choose **Start automation**.

When **Project maintenance** has nothing useful left to do, it waits. It starts
again after a build or run finishes, files in the project folder change, or new
commits arrive, the same events a schedule can
[start from](#start-after-an-event). What it did itself doesn't count.

| Tab | What it shows |
| --- | --- |
| Agenda | Your question and criteria, the current goals, and the latest round |
| Findings | Arguments, evidence, alternatives, and negative results |
| Questions | What the investigation asks you. Answer each with **Send answer** |
| Methods | Proposed methods you can **Save for reuse** in this project |
| Activity | The assistants' conversations, and a history that opens each action |
| Brief | A report with evidence links, limitations, and open questions |

Under **Claims and inspected evidence**, each assessment names the claim,
its scope, the records inspected, and any objections that remain. A proof
needs stated assumptions and a checked derivation. A numerical result needs
the data version, procedure, checked output, and the location and precision
of the reported number. A sourced interpretation needs an inspected passage.
A null result or counterexample can meet a criterion within its tested scope.

**Accept this assessment** records your decision about that round. It does
not accept manuscript edits. Earlier assessments remain available, with no
claim-level support or acceptance inferred from their original status.

Under **Results**, **Save as…** beside **Research brief** saves the brief as
Markdown. **Export complete automation record…** on the Activity tab saves
everything as JSON.

**Pause** lets the current action finish and holds the next. Answering a
question doesn't resume a paused run; choose **Resume**. A run that was
waiting for your answer or for a project change goes back to waiting, unless
the answer or change has arrived. **Stop** cancels the current action. A finished investigation shows
**Finished**, with **Criteria assessed as met** beside it.

The automation runs only the commands and saved analysis plans you chose. If a
command's scripts, inputs, or permissions change, you get a notice, the
automation shows the command as waiting for your approval, and it carries on
with other work. Approve the command again in **Project settings → Commands**,
and the next plan can use it. An action already using the command stops and
shows **Needs you**. **Check saved results** looks for a result the action
already saved. To run it again, approve the command, then choose **More →
Retry interrupted action**. Choose **More → Reconsider the agenda** to have the
planner pick something else, or **More → Open the interrupted action** to see
what it did. The investigator can edit files only if you turn on **Allow edits in a review
copy**. The source conversation must be able to change files, with **File changes** set
to **Review copy**. The investigation gets a copy of its own. Its edits wait in
**Assistant edits**, and you can accept them while it runs. An investigation
that edits can't also run commands or saved analysis plans.

## Research discovery

Research discovery turns a topic into ideas, investigations, and reviewed
paper drafts. It uses the same provider as the project conversation you
choose, or ChatGPT for a new project. A new project needs a folder; select it
with **Choose project folder…** under **Where**. Choose **New automation**,
then **Discover research ideas**.

Under **Who chooses the ideas?**, choose one of two options:

- **I’ll choose** pauses at the shortlist. **Choose from shortlist** takes you
  to **Choose ideas to develop**. Pick the ideas, then choose **Develop
  selected ideas**. Time spent waiting for your selection does not count toward
  **Deadline (hours)**.
- **Let Pipeline choose** selects ideas and continues without questions.

Set how many ideas to explore and shortlist, and how many papers to develop.
Expand **Sources and tools**, **Research and review**, or **Models and
ranking** to change the defaults. **Limits** cover the whole discovery. Choose
**Check setup**, check the plan and **Budget preview**, then choose **Start
automation**.

For a ChatGPT or Claude Code conversation, **Research and review → Idea
assistants** lets you request 1–8 assistants for the idea stage. For
example, request four assistants and 100 candidate ideas. A lead assistant
gives the four different angles on the topic, waits for their results,
and combines their sketches into 100 starting points. Pipeline develops and
screens those ideas in batches. The team runs once per discovery and
uses one action for each assistant you request plus one for the lead. Set the
count to zero to use the usual batches. A provider shortfall shows the run as
**Needs you**.

Each chosen idea gets its own author conversation and folder. Authors
can create and edit drafts there using project file tools with any connection.
Reviewers have read-only access to the research record and manuscript, without
the author’s chat. The original project folder stays separate.

While a run is open, **Activity feed** shows recent milestones, assistant updates,
and tool activity. **Last activity** shows how recently work was observed.
**Current step** shows elapsed time, and a list shows each idea assistant as
it starts and finishes. Open ideas and papers refresh as results arrive.

| Setting | Default | Range |
| --- | --- | --- |
| Candidate ideas | 75 | 50–100 |
| Shortlisted ideas | 10 | 1–25 |
| Papers requested | 5 | 1–9, no more than the shortlist |
| Detailed proposal reviewers | 2 | 0–4 |
| Proposal revision passes | 1 | 0–2 |
| Paper reviewers per round | 2 | 0–4 |
| Revision passes | 2 | 0–5 |
| Investigation rounds per paper | 8 | 1–16 |
| Maximum ideas Pipeline can replace automatically | 2 | 0–5 |
| Allow code and computation in isolated paper folders | On | Commands have no network access |
| Search public literature records and available abstracts | On for a new project | Up to eight Crossref searches |
| Research input files | None | Up to 20 files, copied into each paper's folder at the start |
| Maximum actions | 500 | 20–2,000 |
| Running time (hours) | 48 | 1–168 |
| Minutes per action | 30 | 1–120 |
| Deadline (hours) | 168 | 1–720 |

These counts are targets. Missing data or unresolved objections can leave
fewer papers. The final report compares the papers and lists unfinished work.

A delivered draft can still have unresolved claims. **Evidence complete** means
the assessor supplied the required inspections for the frozen version. Open **Claims and inspected evidence** to see what was checked. The
record distinguishes an investigator’s account, a source version, a captured
file and a completed command. Pipeline compares the number read from the cited execution with the value the
assessor read from the table. It does not independently verify a proof or
interpret a table. **Accept this
assessment** records your decision about that paper version. The report and
research export keep delivery, assessment, and acceptance separate.

Each manuscript includes Markdown, LaTeX, BibTeX, evidence references, and a
response to reviewers. Under **Results**, **Save as…** beside **Papers and
research** saves a ZIP, and beside **Portfolio report** a Markdown summary.

If a step fails, or Pipeline quits during one, the run shows **Needs you**. So does a reply that still can't be used after two repair
attempts. **Retry** repeats the step with the conversation as it is now, and
**Stop** ends the run. If you do neither before the run's time limit passes, it
ends as **Limit reached**. A run marked **Stopped · Needs review** has ended, and
its recorded work stays available to export.

## In a project

A project keeps its to-do list under **Notes → Action items**. See
[Action items](projects.md#action-items).

## Limits

| Limit | Default | Range or maximum |
| --- | --- | --- |
| Actions per automation | 64 | Up to 1,024 |
| Automation deadline | 168 hours | Up to 8,760 hours |
| Time per step | 2 hours | |
| Reviews in Review and revise | 3 | 1–32 |
| Schedule interval | | 1 minute to 1 year |
| Scheduled check interval | | 1 minute to 30 days |
| A file or folder saved by **Save a version** | | 32 MB per file, 64 MB in total |
| Research automation rounds | 8 | 1–32 |
| Research automation actions | 32 | 3–256 |
| Research automation running time | 6 hours | Up to 168 hours |
| Research automation minutes per action | 30 | 0.5–120 |
| Research automation deadline | 24 hours | 1–720 hours |
| Rounds without progress before stopping | 2 | 1–8 |
| Research discovery ZIP export | | 256 MB |

## Automation definitions (advanced)

Every automation is a JSON definition. Open **Template and definition** at the
bottom of setup for **Save as template**, **Copy definition**, or **Import
definition…** from a file up to 0.25 MB. When a step
reads a named input, such as one in an imported file, **Named inputs** appears
there too, and each one needs a value before you can start. A started automation offers **Export definition…** under **Steps
and limits**.

**+ Add step…** adds these steps:

| Step | `kind` | What it does |
| --- | --- | --- |
| Ask the assistant | `workspace` | Sends a message to the conversation |
| Run a review | `review` | Runs a saved workflow on a file, a folder, or a saved version. A folder with a LaTeX paper is read as that paper |
| Save a version | `snapshot` | Saves text, a file, or a folder as a fixed copy. A LaTeX paper is saved with the files it includes |
| Run a command | `check` | Runs a tested command from **Project settings → Commands** |
| Run a saved analysis plan | `capturedCheck` | Runs a plan approved in an earlier version (JSON only) |
| Look up literature | `literatureLookup` | Searches Crossref; needs project literature search on |
| Search arXiv | `paperSearch` | Lists recent arXiv papers that match the search words, up to the 40 newest |
| Gather the week's work | `digest` | Counts notes, action items, conversations, runs, and words across projects |
| Deliver a result | `deliver` | Copies a result into the conversation |
| Wait for me | `input` | Waits for your answer, with an optional timeout |
| Wait, Wait until a time | `delay`, `until` | Waits for a duration or until a set time |
| Only if… | `if` | Runs one branch or the other |
| Repeat until… | `repeat` | Checks the stop condition after each pass, up to 32 |
| Repeat while… | `while` | Checks the condition before each pass, up to 32 |
| Side by side | `parallel` | Runs up to 8 independent branches, then continues |
| For each item | `forEach` | Runs once per item, up to **Maximum items** and at most 64, with `item` and `index`. Any more are left out, and the automation says how many |
| Group of steps | `chain` | Includes another definition |

A definition can have up to 128 steps, nested up to 8 levels, with unique step
IDs.

### Conditions and references

The condition picker offers **is true**, **is false**, **equals**, **is
below**, **exists**, and **does not exist**, joined by **and** or **or**. In
JSON, conditions use `equals`, `lessThan`, `exists`, `all`, `any`, and `not`.
Each value is a `literal`, an earlier step's `output` with a JSON pointer such
as `/highPriorityCount`, a named `input`, or `firstAvailable` of several
values. A missing or mistyped value makes the condition unknown, and the
automation asks for your attention.

Prompts can include `{{input:key}}` and `{{output:stepId#/pointer}}`. A step
can use outputs only from earlier steps. Inside a loop, it gets the latest
pass. **Side by side** branches can't use each other's outputs, so put
dependent steps in the same branch.

The **Automations** tool in a conversation's assistant instructions lets the
assistant suggest automations as cards that you review and start.
