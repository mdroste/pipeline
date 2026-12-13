# Projects and conversations

A project keeps papers, slide decks, other documents, files, notes, and conversations together. This guide covers projects, conversations, and the **Overview**,
**Files**, and **Notes** areas. [Write and review](analysis-and-writing.md)
covers **Documents**, **Reviews**, and **Changes**.

On **Home**, choose **Explore an example project** for a guided walkthrough
using the fictional Port Harlan paper from the Reviews tutorial. Try the
project controls, edit sample notes, and track action items without a model
connection. Sample changes are discarded when you close the tutorial.

Right-click a row, tab, or card for its actions. The menu matches its **…**
button and adds items to copy its name, path, or text. Right-click a project in
the sidebar or on **Projects** to open it, go to one of its sections, copy its
folder path, or pin it. To open the same menu from the keyboard, press the menu
key or Shift+F10 on a focused row. Text fields and selected text keep your
computer's own menu.

## Dashboard

Choose **Dashboard** below **Home** to work across projects. Start with **Today**
for open decisions, your schedule, conversations, and action items. **Activity**
shows local commits, usage, conversations, and automations. **Discovery** brings
together research discovery runs, automations, and conversations with no project.

Select **All projects** to narrow the current view to a project. Choose
**Customize** to include several projects. **Follow view** uses that selection.
Choose a project on an individual module to keep it there as you change the view.

### Make a view

Choose **New view** or **Duplicate view** beside the view names. Enter a name,
then choose **Add module**. You can add the same module twice. For example,
put **Conversations** for one paper beside **Conversations** set to **No project**.
Drag the grip or use the arrows to reorder modules. Choose the width and number
of rows, then **Save layout**. **Cancel** discards layout changes. Removing a
module leaves its contents in the project.

Use **Add to Dashboard** to save the current search and filters from
**Browse conversations**, open **Action items**, or **Active** and **History**
in **Automations**. The list appears at the top of the last view you used
and includes new matches as they arrive.

### Plan your work

- **Needs attention** includes interrupted edits, suggested notes, action items
  pinned for today, and automations waiting for a decision. Choose a shortlist
  to open the discovery run and choose projects to develop.
- **Action items** uses the same list as **Notes → Action items**. Choose
  **Add action item** and select its project. Check an item to complete it.
  The clock lets you set a due date and reserve work time separately.
- In **Schedule**, choose **Add meeting** and select a project. Open the
  meeting to see recent commits, open items, and the last conversation.
  For a recurring calendar event, Pipeline uses the previous meeting when
  available. Otherwise it shows the past week.
- **Commits** shows local history. Select a commit to see changed paths.
  Choosing a file opens the current copy. Use **Changes** for version control.
- **Usage** shows account limits and reported token totals from saved reviews.
  These figures cover all projects even when the view shows one paper.

Views, meeting times, work blocks, and due dates stay on this computer
for the selected research data folder. They are separate from project exports.
To open Dashboard at launch, see [Startup](settings.md#startup).

### Connect a calendar or issue list

Open **Dashboard → Connections** or **Settings → Connections**. If you already
have a connection, choose **Add connection**. Pick the method that fits your source.

- **Paste a link** accepts a public GitHub repository URL or a Google Calendar
  or Trello iCalendar link ending in `.ics`. Keep private calendar links secret.
- **GitHub → Use a fine-grained token** works for private repositories without
  registering an app. Choose **Create token**. On GitHub, select the owner
  and repositories, then give **Issues** read-only access. Paste the token in
  Pipeline, choose **Load repositories**, and pick a repository. Some
  organizations require [approval for private access](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens).
- **GitHub → Sign in with GitHub** uses a [GitHub App](https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/registering-a-github-app).
  Enable device flow, grant read-only access to issues, and install the app
  on the repositories you need. Enter its client ID in Pipeline. Enter the
  code shown by Pipeline on GitHub, then choose a repository in Pipeline.
- **Google Calendar** uses a [Google Desktop app](https://developers.google.com/workspace/calendar/api/quickstart/python#authorize_credentials_for_a_desktop_application)
  with the Calendar API enabled. Enter its client ID and the client secret
  if provided. Choose **Sign in with Google**, allow read access in your
  browser, then choose a calendar in Pipeline.

Give the connection a display name and choose a project or **All projects**.
**Busy only for calendars** hides event titles. Leave **Remember on this
computer** checked to save the connection after restarting Pipeline. Clear
it for a connection that lasts until you quit. Choose **Connect**.

Pipeline encrypts saved connections and credentials on this computer.
All Dashboard views in the same research data folder share them. Changing
views or removing a module leaves your connections intact. When adding another
source, you can select an existing account to reuse its permissions.

**Schedule** shows events for the next 60 days. Open an event to link its
series to a project for meeting preparation. Pipeline keeps this choice with
the connection. Choose **Remove series link** to use the calendar’s project
again. **Action items** shows recent open GitHub issues. Choose an issue to
open it on GitHub.

Connections are read-only. Pipeline fetches events and issues when you open
Dashboard and keeps the results in memory. It refreshes every 15 minutes by
default while Dashboard is open. Choose **Refresh** for an immediate check.
If a calendar exceeds 5 MB, try a smaller calendar.

Choose **Manage** to change the refresh interval, project, privacy options,
or link. Leave **Replace link** empty to keep the current address. If access
expires, choose **Reconnect GitHub** or **Reconnect Google** and sign in again.
Choose **Save changes**. To remove a connection and its project links, choose
**Disconnect**, then **Confirm disconnect**. Other connections using that
account keep working. Revoke access at the provider to stop access for the
entire account.

## Create a project

In the sidebar, choose **Projects → All projects**, then **New project**.
Choose a folder and enter a name.
Every new project needs a folder; an existing local Git repository works too.
You can also choose an initial document and its type: **Paper**, **Slides**,
**Appendix**, **Response letter**, or **Other**. Under **Assistant access**,
choose **Read only** to let assistants read the folder, or **Allow edits** to
let them create and change files. Before allowing edits, make sure the folder
is backed up, for example with Git or Dropbox, so you can undo any changes an
assistant makes. Then choose **Create project**.

Choose **Open folder** to start from an existing research folder or local Git repository.
**Discover outputs** looks for papers and presentations when you connect the folder.
Review the selected files, adjust their titles or types, then add them together.
A matching compiled PDF appears beneath its source. Two talks in different folders
stay separate even if both use the filename `main.tex`. Archived drafts and
unmatched PDFs are available under **Other possible outputs**. To scan again
after adding a new talk, open **Documents** and choose **Discover outputs**.

To protect a talk and its compiled PDF together, choose **File locks…** on
its row in **Discover outputs**, or **Assistant file locks…** in its
**Documents** menu. Review the paths and choose **Lock both files**.
For talks already imported, open the document picker in **Documents** and choose
**Lock multiple outputs…**. Choose **Archived only** to narrow the list to
archived documents. When connecting a folder, the same bulk action is available
in **Discover outputs**.
Filter to **Slides** and search by venue, folder, or title. Check individual talks
or select all matches, then choose **Lock files** (the button shows the number
of new locks). The list includes talks already in Documents. You can protect
an old talk while leaving it unchecked for import.

To protect an individual file or a whole folder of raw data, right-click its file or folder in **Files**
and choose **Lock for assistants**. The row’s **…** menu offers the same action.
Use Ctrl-click (Command-click on Mac) to add or remove individual files and
folders, or Shift-click to select a range. Right-click any selected row and choose
**Lock selected for assistants** or **Unlock selected for assistants**.
Unlock removes direct locks on the selected entries. Unselected parent folders
keep protecting their contents, and files with their own locks stay protected
when you unlock only their folder.

A padlock beside the name in the tree or search results shows the file is protected.
Hover over it to see which folder supplies an inherited lock. Locking a folder
protects its current and future contents. You can still edit the files. To lift a lock, use the same menu or
open **Assistant file locks** in the project's folder settings. While locks
are active, assistants use their file tools to edit unlocked paths. Their shell
commands have read-only project access, and you can launch processing jobs yourself.

A folder lets you browse and edit files, run your own code, and see Git
status. Git is optional. Projects saved by an older version without a folder
keep their conversations, notes, and documents. Attach their folder in
**Project settings**. You can change a project's folder there too. If setup
stops after the project is created, choose
**Try again** to finish the same project.

In the sidebar, click **Projects**, **Reviews**, or **Automations** to show
or hide its choices while staying on the current page. Choose **Projects →
All projects** to see **Pinned** and **Recently active** projects. Search
by project name, research brief, or folder. Choose a project row to open its
last working view. Choose **Overview** on the row to see where that project stands. **Pin** keeps it at the top on this computer; **Unpin** returns it
to the recent list. An interrupted edit that needs recovery also appears on
the row.

Inside a project, navigation starts as a compact icon rail to leave more room
for your work. Files, Documents, Changes, Project reviews, Notes, and
Conversations open directly from the rail. **Projects** opens the full project
navigation. Expand the sidebar if you prefer labels; Pipeline remembers
that choice separately from the rest of the app. Choose **All reviews →
History** to see reviews across projects.

The project has seven areas:

| Area | What it holds |
| --- | --- |
| **Overview** | Where the paper stands and what to do next |
| **Documents** | Named papers, slide decks, and other documents, each with its own versions |
| **Files** | Everything in the project folder |
| **Reviews** | Reviews, their findings, and replies to referees |
| **Changes** | Edits the assistant proposed, and version control |
| **Notes** | Notes the assistant can use, and action items |
| **Conversations** | Conversations with the assistant in this project |

Each area's views are tabs in the desk toolbar, beside the project's name.
**Overview** has **Overview**, **Checks**, and **Journal**. **Documents** has
**Documents**, **Editor**, and **Tables & figures**. **Changes** has **Assistant
edits**, **Working tree**, and **History**. Choose the project's name in
the sidebar or desk toolbar to move to another project or open **Project settings**.
The desk toolbar keeps the project name visible when the sidebar is collapsed. Press
Command/Ctrl+K, or choose **Search** in the sidebar, to find any project,
conversation, message, review, automation, document, note, finding, or file.
Choose **This project** or **All projects**, then narrow results with **Type**.
Notes and saved findings are searchable by their text. Enter at least two
characters to search the current captured versions of documents, text files
in project folders, and conversation messages. Content search matches the
phrase you type. Results show
the surrounding text, project, and document version or file path; opening one
takes you to its passage, page, or line. Current files are searched even when
they are absent from the saved file list. Search reads local text and does not
start extraction, reviews, or models.

**Messages** results come from your messages and the assistant's answers in
conversations. Each shows the surrounding text, who wrote it, the
conversation, its project, and the date. Opening one scrolls the conversation
to that message and marks it for a moment. **All projects** includes
conversations with no project.

Coverage reports missing captured text, unavailable folders, skipped files,
and search limits. **Load more matching passages** expands document results;
narrow the phrase when a document or folder reaches its limit. Findings
initially cover the newest 50 reviews, and **Search older findings** includes
more. Messages are searched in the newest conversations first, and **Search
older messages** reads further back.
**Search older automations** includes additional saved step automations.
Step automations retain their project context when opened from search.
Archived records, older document versions, binary
files, and ignored folders are excluded. **Actions** opens pages or review
setup; it does not start a review. The layout menu switches
between **Project only**, **Conversation only**, and
**Project + conversation**, and places the conversation on the **Left**,
**Right**, or **Bottom**. You can also drag a conversation tab onto the
project to move the conversation to that side, and drag the edge between them
to resize it. Each project remembers its layout, and **Reset layout** puts the
conversation back on the right. Project areas work without a model connection.
Conversations and reviews need one. See [Models](connections.md).

## Work in a conversation

Start a conversation from the Overview, with **New conversation** above the conversation, or
from **New → New conversation** in the sidebar. Outside a project, **New →
New conversation** starts one with no project. **Browse conversations** at the bottom of **Projects** opens the conversation list.
Use **New conversation** there to start a conversation without a project. Search conversations or use
the **No project** and **Archived** filters. Choose a chat to resume it, or its project name to open the project.
**Move to project…** adds a standalone chat to a project; **Change project…**
lets you move it elsewhere or choose **Unfiled** to remove its project.
The transcript stays with the conversation. Choose **Conversations** in a project to search its conversations, open **Archived**,
or **Show older conversations**. A conversation joins these lists once you send
it a message or leave an unsent draft; one you only opened stays out of them. A chat’s actions menu offers rename, move,
archive, restore, and delete. Choose **Browse conversations** above a conversation to
return to the list. Standalone conversations use a separate list marked **No project**.

Each conversation you open gets a tab above its messages. Choose a tab to
switch conversations, drag tabs to reorder them, or close a tab to put the
conversation away. Closing a tab deletes nothing; reopen the conversation from
the conversation menu or the conversation list. A reply keeps running when you
switch to another tab. Each project remembers its open tabs.

Right-click a conversation in a list, in the sidebar, or on its tab to rename,
move, archive, or delete it, or to copy its title. A tab's menu also closes
it, the other tabs, or the tabs to its right. Right-click a message to quote it
in your reply, copy it as Markdown or plain text, or remember it as a decision.
A table, equation, code block, or link inside a message has its own copy menu.

The conversation’s **Outline** searches the messages loaded so far. In a long
chat, choose **Search older messages** to include the preceding page. To
search the messages of every conversation, press Command/Ctrl+K.

**Artifacts** starts collapsed. Use the folder button in the conversation
header to browse files, or select a file link to preview it beside the chat.
Drag the divider to resize the pane. Use **Show file list** to browse from a
file preview.

### Voice chat

On a Mac, choose **Voice chat** (the microphone beside **Send**) with an
empty message box. Choose **Start talking** and allow access to the
microphone and speech recognition. Wait for **Listening…** before speaking.

Your Mac transcribes speech on the device. After a short pause, Pipeline
sends the text to the conversation’s primary model with the usual tools,
approvals, and charges. Pipeline saves the exchange as text and keeps no
audio recording. The microphone stays off while the assistant answers.
Pipeline reads the completed reply aloud, then listens for your next question.

- **Mute mic** discards the question in progress. Choose **Resume** to speak again.
- **Skip reply** stops playback and opens the microphone for your next question.
- **End voice chat** or Escape turns off voice chat. Switching conversations
  also ends it. Use **Stop response** to stop a reply still in progress.

Keep each question under 55 seconds. For long replies, Pipeline reads the
opening aloud and shows the full text in the conversation. Voice chat
requires on-device speech recognition for your Mac’s language.

### Work with files outside a project

A conversation with no project folder has its own private working folder. The
assistant can create and change scripts, data, and other files there, and they
stay available in later messages. This works under **Read only** too, because
the folder holds only what the conversation made. Commands can't reach your
other folders.

API and **Local / custom** models need general commands for this, which run on
macOS, or Linux with `bubblewrap` and `socat`. **Local / custom** models also
need **Allow edits** or an enabled tool. See
[API conversations](connections.md#api-conversations).

**Artifacts** lists the files in the conversation's working folder. Deleting
the conversation deletes its folder. **Move to project…** leaves the files in
that folder, and the conversation works in the project instead. A conversation
that uses an agent profile or recipe made for its current project can't move
until you switch it to a built-in or shared one, or disable the recipe.

In a conversation with a project folder, **Artifacts** lists local files linked
by the assistant. Choose **Find files in earlier messages** to look farther back.
Use **Source** to read Markdown with syntax highlighting, or **Preview** to read
the rendered document. Scripts open in the source viewer. Choose **Edit**
to change a supported text file up to 2 MB, then choose **Save**. When the
conversation uses a review copy, saves go to that copy. For files in the
project folder, **More file actions → Open in Files** opens the full editor.

For a Python script or Stata do-file, choose **Run** and review the working
folder before starting. Save any edits first. The script runs with your local
file access, and its output appears in the pane. Choose **Stop** to cancel.
Runs time out after 10 minutes. Recent output stays available while Pipeline
is open.

Choose **More file actions → Open a copy with…** to pick an editor or runner on
your computer. The app receives a temporary copy with the original filename.
Use **Save As** in that app to keep changes.

### Choose a model

Below the message box, the first selector shows the provider and model. Open
it to choose **ChatGPT**, **Claude Code**, **Claude Code (API)**, **OpenAI API**, **Anthropic API**, **Gemini API**,
or **Local / custom**, then a model. **Automatic** uses the connection’s
default. API and local connections also accept a name under **Model ID**.
The thinking selector beside it shows the levels available for the selected
model.

The conversation remembers your choice. Switching providers keeps recent
history available to the next provider. For ChatGPT, the model selector also
shows the signed-in account and remaining usage. See [Models](connections.md)
for sign-in, keys, local servers, and command setup.

For **ChatGPT** and either **Claude Code** connection, the third selector sets
tool approvals. **Ask** lets ChatGPT request approval when it needs additional access
and asks you before Claude Code runs a shell command. **Sandbox only** runs
commands the sandbox allows without prompting. **Auto** uses the provider's
automatic approval review. The conversation saves your choice for future messages.

When a command offers **Always allow**, that choice also approves matching
requests in the same conversation. Use **Clear saved approvals** in the tool
approvals selector to remove those choices.

To keep the provider, model, thinking, and tool approvals in one menu, turn on
**Settings → Conversations → Combine model settings in one menu**.

### Ask a second model

A conversation can have a second model from a different connection. It checks
an answer or takes a message when you ask; it never answers on its own. Choose
it under **Second model** in the model selector, or the first time you use one
of the actions below. Below its connection, choose its **Model** and
**Thinking** level, as for the conversation's own model. **Automatic** uses
the connection's default model.

- **Second opinion**, under the latest answer, asks the second model to check
  that answer. Its reply opens with a verdict, then lists what it checked and
  where, and ends with what it did not check. For an earlier answer,
  right-click the answer and choose **Second opinion on this answer**. What
  you have typed in the message box stays there.
- To check part of an answer, select the passage. **Second opinion** appears
  beside the selection and asks about that passage alone. The request, with
  the passage quoted, stays in the conversation, so you can see what was
  checked.
- Start a message with **@** to address it. Choose the second model, or
  **Both**, from the list, or type the name and a space. The message box shows
  who the message is for; press Backspace at the start, or the **×**, to send
  to the conversation's own model again. The **@** button in the composer
  offers the same choice. The draft keeps its address when you reopen the
  conversation or when a send fails. If the model could not be saved, choose it again before
  sending.
- With **Both**, the conversation's model answers first. The second model then
  answers the same message without seeing that answer. Keep the conversation
  open until the first answer finishes. If Pipeline cannot identify the
  original question in the saved conversation, it stops the second send.
- Under a second opinion, **Reply** addresses your next message to the second
  model, and **Have … respond** asks the conversation's model to accept or
  dispute each point and revise its answer. This leaves your draft and its
  address in place.

The second model's messages carry its name and a rule at the left. It reads
the conversation and can open project files, but it cannot change them,
whatever the conversation's **Access mode**. In a conversation without a
project folder, it shares the conversation's working folder. Both models see
every message in the conversation, each labeled with the model that wrote it.

When the conversation's model is **ChatGPT**, its next message after the
second model has answered starts from Pipeline's saved history instead of
resuming ChatGPT's own thread, as it does after a provider switch.

### Add sources

A document reaches the assistant only when you add it as a source or an
enabled tool reads it. Select an item and choose **Add to conversation**.
Adding a source sends nothing until your next message.

Sources appear as chips above the message. Choose a chip to set its role:
**Main paper**, **Source**, **Data dictionary**, **Earlier draft**,
**Referee report**, **Result**, or **Supporting material**. A conversation
holds up to 12 sources, with one main paper. To see everything the assistant
receives, choose **Context** in the conversation menu.

### Set assistant instructions

Open **Assistant settings**, the gear below the message. Choose an agent
profile for the kind of work the conversation is for:

- **Default** adds nothing to the assistant's usual behavior.
- **Research** helps sharpen questions, design analyses, interpret results,
  and plan next steps. It can suggest notes, claims, and evidence for you to
  review.
- **Writing** drafts, edits, and revises the manuscript and referee
  responses. It follows your style notes and examples from
  [About you](settings.md#how-assistants-use-your-writing) once you add some.
- **Data & code** writes and checks analysis and replication code. With
  **Allow edits**, it can also run commands you have tested.

For a structured check, such as an empirical results audit, a theory audit, or
a literature review, choose a recipe on the **Recipes** tab instead. If the
recipe suggests a different **Access mode**, Pipeline asks before switching the
conversation to it, and **Disable recipe** puts back the mode you had before.
In a project, every profile can read and search the project's papers and
sources, and a paper you attach is sent with your messages.

Set **Access mode** to **Read only** or **Allow edits** for this conversation.
To change it for every conversation in the project, open **Project settings**
and choose under **Assistants**. Conversations pick up the project's choice
with their next message, unless they set their own **Access mode**.

Field conventions, such as your field's notation and how it reports results,
belong to the project, not to a profile. Write them under **Field and
conventions** in **Project settings** → **Assistants**, for example
"Economics. Use the field's notation; report standard errors clustered as in
the paper." Then choose **Save field and conventions**. The text can be up to
4 KiB. Every conversation in the project receives it after its profile's
instructions, on every connection, starting with its next message. After a
change, each conversation's next message starts a new assistant session, which
keeps the conversation's history. An automation that continues a conversation
in the project stops once, until you review the new context.

Your background from [About you](settings.md#about-you) is sent with every
conversation too, before the project's field and conventions, and assistants
follow the project where the two differ. To leave it out of this project, turn
off **Use About you in this project** under **Assistants**. For a grant
project, choose **Grant proposals** under **Start with** so conversations read
your proposals from **Your writing** first. The choice appears once a grant
proposal there is marked **Use as style example**.

An assistant's instructions start from a base prompt. ChatGPT conversations
use Codex's built-in prompt, and Claude Code conversations use Claude Code's.
API and local connections have no built-in prompt, so Pipeline starts them
with one line. Every built-in profile keeps the base prompt and adds its own
instructions. Pipeline also adds its project instructions, which tell the
assistant to cite what it has read and never to invent sources, data, or
checks.

**Manage agent profiles…** opens the profile editor:

- Built-in profiles are read-only. Choose **Duplicate profile** to make your
  own copy.
- On **System prompt**, keep the provider's base prompt or choose
  **Replace base prompt**. **Additional instructions** are added either way.
- On **Tools & context**, choose which Pipeline tools the profile can use.
- On **Access & inheritance**, set file changes, web search, and
  command internet access.

Editing a custom profile changes every conversation that uses it, starting
with the next message. These settings apply to every connection.
[Conversation access](connections.md#conversation-access) explains file access,
web search and commands.

Replies stream as the assistant works. Choose **Stop** to interrupt the turn
and its tools. API billing after an interruption is explained under
[API conversations](connections.md#api-conversations).

Each conversation runs one response at a time, and conversations run side by
side. You can send in one conversation while others are responding, and an
automation working in another conversation never holds yours. Each tab and the
conversation list mark the conversations that are responding, **All activity**
lists every response that's running, and **Stop** stops only the conversation
you're in.

If you send a message while a response or an automation is still running in
the same conversation, it isn't sent: it stays in the message box, and a notice
says what's running. A response that needs your approval shows a notice
wherever you are in the app, one for each conversation that's waiting.

### Queue your next message

While the assistant works, choose **Activity & follow-ups** in the
conversation menu. Under **Follow-up messages**, write your next message and
choose **Queue next message**. It's sent only when you choose **Run next**,
and it waits only for this conversation's response.
You can queue up to 20 messages, reorder them, or cancel them. If your
sources or settings change, **Review current context** shows the difference.
If Pipeline can't tell whether a message was sent, it's marked `attention`.
**Check message status** looks again, and **Dismiss** ends it without resending.

### Start fresh with selected sources

Under **New conversation from selected context**, choose
**Preview selected context**, tick the sources to keep, and choose
**Start a new conversation with these sources**. The new conversation starts
without the chat history or edit permission.

## Overview

Each project starts with **Compact desk**. On **Overview**, choose **Options**
and then **Overview** to change the layout. Pipeline saves the choice for
this project on this computer.

| Layout | How to use it |
| --- | --- |
| **Compact desk** | Scan **Attention**, **Pick up**, paper tools and recent changes together. Choose a heading's link to see the full list. |
| **Action inbox** | Select an item or recent change to inspect it beside the list. For an outdated table or figure, open the script that produced it when available. |
| **Working set** | Open a recent file, conversation or saved document from the top row. Use a document's menu for more actions. |
| **Quick jump** | Type part of a file name, section title or action. Use the arrow keys to select a match and Enter to open it. Escape clears the search. |

The sections below appear as the project grows. For a LaTeX, Quarto,
R Markdown or Word paper, Pipeline reads the status from the attached folder.

| Section | What it shows |
| --- | --- |
| Status line | The paper's main file, when it was last built, its pages and words, and a count of anything that needs a look. Each count opens its list. A Quarto or R Markdown paper was last rendered; a Word paper was last saved, by whom, as its document properties say |
| **Pick up** | Return to a conversation, a saved version, or your last place in the code or paper. **Recent work** lists more places to resume. |
| **Paper outline** | Open a section at its first line, or at the start of the document for Word. Each section lists changes, open items and the tables and figures it discusses, including those printed at the end of the paper. Choose a table or figure to open **Tables & figures**. |
| **Tables & figures** | Up to eight of the paper's tables and figures, in the paper's order, always including those that need a look. Each shows its state and the script line that writes it |
| **Theory** | For a paper with theorems, lemmas, propositions, or assumptions: each result, what it uses, and what uses it. A proof that relies on a statement edited since your last visit is marked to reread, with **Ask which steps depend on it** |
| **Checks** | The checks that need a look, then those that hold. **All checks** opens the **Checks** view |
| **Responses** | For a revision: each referee comment, whether it has a reply, and the sections the change for it touched. Comments with no reply come first |
| Saved documents | **Edit** opens attached source, **Read** opens a saved version, and **Compare** pins that version for comparison. |
| **Attention** | Blockers, proposed decisions, and open tasks; **All items** searches the full loaded list |
| **Since your last visit** | Inspect changes by coauthor, section, table or figure, including commits waiting to merge. For Word papers, Pipeline uses the authors recorded for tracked changes and comments. |
| Repository footer | Local changes and ahead/behind counts as of the last remote fetch |

Use an attention item's menu to **Pin for today** or choose **Later · 24 hours**.
A deferred item returns after 24 hours or when its source revision changes.
Blockers cannot be deferred. Ordinary uncommitted work stays in repository
status. If action items span multiple pages, the full attention panel says so
and links to **All action items**.

**Context** combines the brief and notes. **Brief** shows accepted, pinned notes
together; **All notes** and **Suggested** keep other records accessible without
losing unsaved edits. **Pin in project brief** chooses its contents.
**Hide from the assistant** keeps a note out of conversations. A transcript's
**Remember this decision** action lets you edit a proposed note before saving
it, with a reference to the original message.

**Builds & reviews → Sources and freshness** explains scope, last load time,
partial results, and unavailable sources, with independent refresh buttons.
Build results belong to the document recorded in their receipt. Review coverage
uses matching content identity, not import dates. Local Git checks never fetch
from a remote; use the repository panel to check the remote.

**File by file** lists each change with the lines Git counted and what follows
from it. A changed script names the tables and figures it writes, which are now
behind it; a rewritten table names any number in the text that no longer
matches. Commits waiting on the remote branch come first, with **Compare in
version control**. **Summarize in a paragraph** starts a conversation with the
changes as an unsent draft, asking for a summary that cites its sources; nothing
is sent until you send it. Without Git, the card lists the folder's changed
files instead.

**Theory** reads statements from the paper's theorem environments, including
ones defined with `\newtheorem`. A proof belongs to the statement before it,
or to the one its title cites. A statement uses another when it or its proof
cites that one's label. In **Trace dependencies**, choose an assumption or
definition to see a shortest chain of citations to each result that depends
on it. Choose a chain to open the result. The chains describe the saved
source. If an assumption changed, the card still suggests rereading the
affected proofs, even those marked **Proof edited**. You decide whether the
edits address the change.

**Mark as seen**, or **Mark these changes seen** in the full list, advances the
activity baseline. Returning to a project or leaving it open does not
acknowledge changes.

A commit counts from when it reached your computer, not from its own date. A
coauthor's commit made before your last visit and pulled after it is listed as
new. Names come through the repository's `.mailmap`, so a coauthor who commits
from two addresses appears once. Commits waiting on the remote that you pushed
from another computer are listed as yours.

Files and Write share unsaved source text for the same file and working copy.
Saved snapshots and isolated edit copies stay separate. In Write, choose
**Review findings beside source** to keep feedback visible; select source text
and choose **Ask about selected source** to carry that passage to a conversation.

### What Pipeline reads from the folder

Pipeline reads the paper and the code in the attached folder to work out how
they fit together. Nothing is run, no model is called, and nothing in the
folder is changed. You don't enter any of it.

- **The paper** is the main file and the files it includes. Pipeline reads
  its sections, labels, references, tables, figures, and notes such as `TODO`.
  When the project has a saved build, its main file is the paper, in any format.
  Otherwise Pipeline takes a LaTeX paper first, then a Quarto or R Markdown
  paper, then a Word document. Among Word documents, a name such as `paper`,
  `manuscript`, `main`, or `draft` comes first, then the one changed last.
  - **LaTeX:** the files the main file includes with `\input` and `\include`.
    Numbers and pages come from the last LaTeX run when its `.aux` file is in
    the folder. Otherwise tables and figures are numbered in order of
    appearance.
  - **Quarto and R Markdown:** the title and authors in the header, the files
    `{{< include >}}` and knitr `child` documents name, and a book's chapters
    in `_quarto.yml`. Sections are `#` headings outside code. A code chunk
    labelled `fig-` or `tbl-`, or with a caption, is a table or figure the
    paper makes as it renders. An image and a table with a caption are ones
    too. References are `@fig-`, `@tbl-`, `@sec-`, `@eq-`, `\@ref()`, and
    `\ref`. A PDF, HTML, or Word file with the paper's name, beside it or in
    `_output`, `_book`, `_site`, or `docs`, is its last render, not another
    paper.
  - **Word:** the title, authors, last save, and page count come from the
    document properties. Sections come from heading styles, tables and figures
    from their captions, and references from cross-reference fields. Open
    comments and tracked changes are read with who made them and when. A Word
    document's lock file (`~$paper.docx`) is skipped.
- **Pictures in a Word paper** are copies of files. A picture with exactly the
  bytes of a file in the folder is that file, and the script that writes the
  file is the figure's script. A picture named for a file, with the file's
  format and size in pixels but other bytes, is an earlier copy of it: it is
  **Older than its file**. A linked picture names its file. A table typed into
  Word has its cells read, so numbers in the text can be tied to them.
- **The code** is the Stata, R, Python, Julia, and MATLAB scripts in the
  folder. Pipeline reads the files each script reads and writes, and the order
  a main script runs the others.
- **Each table and figure** is tied to the script line that writes the file it
  shows. **Path matches** means the script names the same path. **Matched by
  file name** means only the file name agrees. **Matched by a pattern in a
  loop** means the script builds the name in a loop. **Made by a code chunk of
  the paper** means a Quarto or R Markdown chunk makes it as the paper renders.

Each table and figure has one state:

| State | Meaning |
| --- | --- |
| **Current** | The file is newer than the script that writes it and the data that script reads |
| **Behind its script** | The script changed after the file was written |
| **Behind its data** | A file the script reads changed after the table or figure was written |
| **Not in code** | No script in the folder names the file. It may be made by hand or by a notebook |
| **File missing** | The paper shows a file that is not in the folder |
| **Typed in the paper** | The table is written in the paper's own source |
| **Older than its file** | A Word paper holds an earlier copy of the picture's file. Insert the file again to update it |
| **Not compared** | Pipeline could not compare times for this file, or a Word picture is stored at another size or in another format than its file |

A table or figure made by a chunk is as new as the paper's last render. It is
behind when the paper or the data its code reads changed after that render.

Pipeline compares times, not contents. For a file that is committed and
unchanged since, it uses the time of the commit, so a fresh clone does not
make everything look current or behind. For a file you are editing, it uses
the time the file was last saved. A script that changed without changing its
results still puts its tables and figures behind until you run it again.

Pipeline does not follow notebooks or paths a script builds while it runs.
The line under each list says what was read.

**Numbers in the text.** Pipeline remembers the last few versions of each
generated table. A number in the paper's text that equals a table cell is tied
to that cell. If the cell later changes and the text does not, the number
appears under **Numbers the text takes from it** for that table, with the
cell's new value. Choose **Dismiss** when the match was a coincidence. These
table versions are kept with Pipeline's own data, not in your folder.

### Checks

**Overview → Checks** lists facts about the files as they are now, with the
ones that need a look first. A check that holds does not show that a result
is right.

| Group | What it checks |
| --- | --- |
| **Manuscript** | References that name no label, table and figure files missing from the folder, and notes left in the text. In a Word paper, a cross-reference that shows "Error! Reference source not found.", and open comments and tracked changes |
| **Results** | Tables and figures older than their code or data, files no script writes, numbers in the text whose table cell changed, and outputs the paper does not show. In a Word paper, pictures that are earlier copies of their files |
| **Replication package** | Paths that only work on one computer, a main script that runs everything, random seeds, and installed packages |

A README and a license file belong to the deposit, not the paper, so the
Overview does not ask for them. The **Check Package Files** step still does.

Both the project map and the replication package check recognize Stata
tables written with `esttab` or `estout`, including commands that name
several estimates before `using`. The package check looks for an export
command. The map also tries to match its destination to a file.

Choose a check to see each file and line behind it. **Open** opens the file
there, and **Show** opens the table or figure.

`pipeline-cli project checks` runs the same checks from a terminal or a CI job;
see [Check a project folder](cli.md#check-a-project-folder).

**List of tables and programs** is the table a replication README carries,
filled in from the paper and the code. **Copy as Markdown** copies it. A blank
program means no script was found that writes the file.

**Watch** on a check keeps an eye on it. When a watched check stops holding,
the Checks view and the Overview say so, with when it changed, until you
choose **Got it**. Watched checks are kept on this computer.

**Slides** holds each slide deck's tables and figures against the paper's. It
flags a slide that shows a stale table or figure or a file missing from the
folder. It also flags another version of a file the paper shows, such as
`fig1_v2.pdf` where the paper shows `fig1.pdf`.

**Write a map for coding assistants** shows a short block for `AGENTS.md`,
which Claude Code, Codex, and similar assistants read first. The block names
the paper, the code, how to build, and which script writes each table and
figure. Nothing is
written until you choose **Write to AGENTS.md**. The block sits between marker
comments; writing it again replaces only that block. **Copy instead** copies
it.

**How Pipeline reads this folder** shows which files it took as the paper,
slides, code, outputs, and data. The checks you set up yourself are under
**Research checks** on the same page.

### Journal

**Overview → Journal** lists what happened in the project, day by day: commits,
runs, captured versions, edits the assistant proposed, decisions, and
conversations. Nothing is typed in for it; each entry comes from Git or from
Pipeline's own records and opens what it names. Filter by **Writing**,
**Analysis**, **Decisions**, or **Coauthors**, or search the entries.
**Show older commits** reads further back in Git.

Beside the days, **Decisions** lists the decisions you kept, with retired ones
struck through, and **Left open** lists open questions, next steps, and notes
such as `TODO` left in the paper's text. Without Git, the journal lists only
Pipeline's records.

**Write a session note** on a day drafts a short note from that day's entries:
the commits, runs, decisions, and edits. Edit it and choose **Save to Notes**
to keep it as a handoff note for your next session.

### Ask

Press Command/Ctrl+J in a project to ask a question. Type `@` to mention a
section, table, figure, script, or file of the paper, or a Stata or Parquet
file the scripts read or write. A mention adds what Pipeline read about it,
such as the script line that writes a table and the sentences that quote it,
and attaches its files as sources. A data file is attached as its dictionary,
without rows. **Suggested** offers questions drawn from where the project
stands, such as a number in the text whose table changed. **Jump to** opens a section, table, or file, and
**Recipes** starts a recipe's instructions. A question opens as a draft in a
new conversation; nothing is sent until you send it.

### Project settings

Choose **Options** at the top of the Overview to set up the project. Its
**Assistants**, **Documents**, **Folder**, **Exclusions**, and **Git** sections
keep common settings within the panel. **More tools** opens command settings,
sharing, version control, and review tools. **Full project settings** opens the
complete settings page, including earlier research records.

**Command settings** and **Share project** are covered under
[Command settings](analysis-and-writing.md#command-settings) and
[Project package](#project-package).

- **Add document** and **Import LaTeX folder**, also available under **Add** on **Overview**, add papers, decks, and other documents.
- **Main paper** selects an optional reference version for the project. Each document has its own current version and history in **Documents**.
- **Assistants** sets the access mode, field and conventions, and use of About
  you for every conversation in the project. See
  [Set assistant instructions](#set-assistant-instructions).
- **Folder** has **Attach folder**, **Refresh file list**,
  **Check for changes every 30 seconds**, and
  **Folders and files to leave out**. **Refresh file list** reads every file.
  The 30-second check, and the check when you return to Pipeline, compare each
  file's size and modified time.
- **Earlier research records** appears only in a project that has some. See
  [Earlier research records](#earlier-research-records).

An older project with no folder and no paper has a shorter Overview: the brief,
conversations, anything that needs you, and **Add** to import a document or attach
a folder. The project overview and common Options sections fit typical desktop windows;
narrow windows, enlarged text, and long notes can scroll so content stays readable.

### Earlier research records

Earlier versions of Pipeline had separate views for theory notes, experiments,
literature notes, claims and evidence, decisions, symbols, datasets, tables
and figures, and other structured records. Those views are gone, but their
records stay in Pipeline, in backups, and in project packages.

**Earlier research records** in **Project settings** lists what the project
holds. Choose **Export as Markdown…** and pick a folder, such as the project
folder. Pipeline writes a new **Earlier research records** folder there, with
a `README.md` and one Markdown file per kind of record. Exporting again writes
a second folder and never replaces files.

Abandoned theory approaches, with the reason you gave, become accepted
decision notes pinned to the brief, so the assistant still knows what didn't
work. This happens by itself when Pipeline starts. Decisions were already
saved as notes.

### Repository status

When the folder is in a Git repository, **Repository** shows the branch,
uncommitted files, merge conflicts, and recent commits. It also shows how far
you are ahead of or behind the remote. Pipeline reads this from your local
copy.

**Check GitHub** runs `git fetch` with your own Git credentials, only when you
choose it. For other hosts, the button names the host. It updates what
Pipeline knows about the remote and leaves your files and branches as they
are. It ignores the folder's own Git settings, as described under
[Version control](analysis-and-writing.md#version-control), where you can also
commit, push, and pull.

If a pull changes a file that an assistant edit waiting for review also
changes, accepting the edit is refused. Choose **Bring this edit up to date**
there: Git merges the pulled changes into the edit, and you review the result
before accepting it. If both changed the same lines, Pipeline shows those
places and changes nothing.

## Files

**Files** shows the attached folder as a list on the left. Click a folder to
open it and a file to read it. Type in **Find a file**, or press Command/Ctrl+P
while Files is visible, to find a file by name. Press Enter to open the first match, or
choose **Search inside files** to search its text. Use tabs or **Split pane** to
see two files, and **Hide file list** for more room. A file link can point to a
line, heading, or PDF page. Conversation links open in **Artifacts**.

Drag the file list's right edge to resize it. Its width is remembered for this
workspace. In a narrow pane, **Show file list** opens it over the editor; choosing
a file dismisses it. Widening the pane restores your usual file list layout.
The conversation starts narrower, and you can resize it or choose **Project
only** from the layout menu when you need the full editor width.

The **+** button offers **New file**, **New folder**, and **Add files**, which
act on the folder you selected. You can also drop files from your desktop onto
the list. Right-click an item, or use the **…** button on its row, to open it
to the side or in another program, **Ask about this**, or **Add to
Documents**. The same menu copies its path and offers **Rename…**, **Move…**,
and **Move to Trash** (**Move to Recycle Bin** on Windows). Right-click a folder or an empty part of the list to create
or add files there. Right-click a tab to close it, the other tabs, or the tabs
to its right. A rename or move offers **Undo**, and open tabs and unsaved
drafts follow the file. Items go to your computer's Trash and are never
deleted permanently. On Windows, a network or removable drive has no Recycle
Bin, so Pipeline says so and leaves the item in place. **Add to Documents** copies a file into [Saved versions](analysis-and-writing.md#documents-and-versions), where you can keep notes on it. File
changes wait while a response is running.

For a file larger than 64 KiB, **Ask about this** adds its path, size, and
modification time without reading the whole file. Select a passage to include
its contents in the conversation.

For a Stata or Parquet file, **Ask about this** adds the file's dictionary
instead: its variables, their labels and types, and the number of rows. When an
assistant reads such a file with its project file tool, it gets the same
dictionary. Neither includes any rows, so a file of any size works.

Files opens these types:

| Type | What you see |
| --- | --- |
| PDF | The PDF reader |
| PNG, JPEG, GIF, WebP, BMP, AVIF, SVG | The image with zoom, rotation, and its size. Rotation changes only the view |
| TIFF | The first page, reduced if it is very large |
| Excel (.xlsx, .xlsm) | A table, 200 rows at a time, with a sheet menu |
| CSV and TSV | A table of the first 100 rows, exactly as written in the file. **Load more** adds the next 100. Large files open at once, and the row total appears once you reach the end |
| Stata (.dta) | The number of observations and variables, the dataset's label, and when it was saved. **Variables** lists each variable's name, label, type, display format, and value labels. **Rows** shows the first 100 rows, with **Load more**. Cells show their value labels, and missing values show their code, such as `.a`. A long string (`strL`) shows as **Clipped**. Large files open at once |
| Parquet | The number of rows, the program that wrote the file, and each column's name and type. Rows are not shown |
| Jupyter notebooks | Cells and saved outputs. Nothing runs |
| HTML | The rendered page, with scripts and online content off |
| Word (.docx) | The text, without the page layout |
| Audio and video | A player, if your computer can decode the format |

In **Variables**, search for a Stata variable by name, label, or value label.
For example, searching for "hourly earnings" can find `w_hr`. Choose the name
to copy it, then paste it into your script. The number on the left stays the
variable's position in the file. Search covers the labels in the dictionary,
including those beyond the short preview. The viewer tells you when labels
were omitted. You can also search Parquet column names. Neither search reads
data rows.

Choose **Explore loaded rows** in a table to filter and sort a column. The
row numbers still identify the original observations. The summary and chart
use the matching rows on the current worksheet page or in the rows loaded so
far. **Load more** extends that sample. **Reset** restores the file order.
Choose a second numeric column under **Scatter against…** to plot the matching
pairs. The summary counts blanks and Stata missing codes as missing. It uses stored
numbers for the mean, sample standard deviation, range, and histogram. It
excludes clipped cells and text from these calculations. A column with no
numbers shows the most frequent values.

Other files show their size, with **Open externally** and **Show in folder**
(**Show in File Explorer** on Windows, **Show in Finder** on a Mac).
So do Stata files saved by releases before Stata 8 and Parquet files with an
encrypted or damaged footer.
A changed spreadsheet keeps its worksheet and page if both still exist. If the
worksheet was removed, Pipeline opens the first one. **Reload table**
retries a table that could not be read. Choose **Retry playback** if an audio
or video file fails to play.

Every open file has these in its **…** menu, along with **Reload**. Pipeline
will not open a program or script with **Open externally** or **Open external
editor**. On a Mac, that includes Python files. On an exFAT drive or a network
share, which can't mark a file as a program, Pipeline reads the start of the
file instead, and also won't open a file with no extension. A file in an edit
conversation's copy opens externally as a read-only snapshot, because the
conversation can still change the copy. Edit it in Pipeline instead, or use
**Show in folder**.

The editor handles LaTeX, BibTeX, Markdown, Stata, Python, R, Julia, MATLAB,
and other common languages. Markdown has **Source** and **Preview** views, and
notebooks and HTML have their own view beside **Source**. LaTeX completion
suggests labels and citation keys.

In **Files** or **Editor**, place the caret on a LaTeX reference, citation
key, included filename, or Quarto identifier. **Preview reference** (Alt+F12)
shows the source in place. **Go to definition** (F12) opens the target.
**Find uses** (Shift+F12) lists the passages that refer to it. Choose a path
to open that passage. **Back** (Alt+Left) returns to your selection.

Check **Manuscript** in the preview if the project contains several papers.
Pipeline reads the selected file, its includes and bibliographies, and the
current source, using drafts from the same working copy. It lists duplicate
definitions separately. Expand **Partial index** to see missing files,
unresolved commands, or reading limits. Navigation reads literal references
without running TeX, a model, or code in the document. The PDF beside the
source shows which build produced it.

**Save** and **Discard draft** appear once you change a file. You can also press
Command/Ctrl+S to save. **Discard draft** asks first. Unsaved drafts survive
closing a tab. Pipeline watches open files while **Files** is showing. A file
with no unsaved changes updates by itself. If you have a draft, Pipeline tells
you, and you can choose **Compare with current file** or **Reload**. Select text
and choose **Ask about selection** to ask the assistant.

You can read PDF, image, audio, and video files of any practical size, and edit
text files up to 2 MB. Larger text files open read-only, with **Load more**.
Files that aren't UTF-8 also open read-only. Files added with **Add files** can
be up to 32 MB.

### PDFs

The PDF reader has search, an outline, thumbnails, zoom, and rotation. It reads
pages as you reach them, so large PDFs open quickly. In imported papers, you can
save quotations and page regions, tied to the version you read. In **Files**,
select text in a PDF and choose **Ask about selection**. When a manuscript build has SyncTeX data, double-click its PDF to
jump to the matching source line.

When you compare two PDFs, they can scroll together or separately.
**Find changed pages** compares pages with the same number, so an inserted
page shifts every comparison after it. The reader opens PDFs up to 5,000
pages.

## Notes

**Notes** holds questions, assumptions, decisions, next steps, notation, and
handoffs. A note you add with **Add reviewed note** is accepted at once. A
note the assistant suggests waits for **Accept** or **Reject**. Accepted notes
go to future conversations unless you hide them. Each note shows whether it's
proposed, accepted, or rejected, and who created it. Keep anything you would
once have recorded as a theory note, a decision, or notation here.

### Action items

**Action items** is the project's to-do list. Type a task and choose **Add
action item**. **Start an edit** opens
[Review edits](analysis-and-writing.md#review-edits) for that item.

## Back up and share

For ongoing use across your own computers, configure
[Dropbox sync](settings.md#dropbox-sync). It shares project records, saved
documents, notes, conversations, and workspace layouts while each computer
keeps its own live database. Editable source folders and datasets use normal
Dropbox file sync; attach the local project copy on each computer. Competing
record edits are retained for review in **Settings → Data & Storage**.

Pipeline has two export formats. Each shows a preview before you save.
Exports are copies, so export again to pass on later changes.

| | Research backup (`.pwrx`) | Project package (`.pwex`) |
| --- | --- | --- |
| Use it to | Restore all your projects and conversations | Send selected research to a coauthor |
| Find it in | **Settings → Data & Storage** | **Project settings → Share project** |
| Includes | Every project and conversation, notes, documents, imported data, agent profiles, and [About you](settings.md#about-you) | The records you select and everything they refer to |
| Leaves out | Project folders, reviews, automations, Trash, and sign-ins | Conversations, sign-ins, command settings, agent profiles, About you, and raw data |
| Largest size | 2 GB | 2 GB |

Commands from any import need your approval before they run. Keep separate
backups of your project folders and datasets.

### Research backup

Open **Settings → Data & Storage**, then **Manage research data**, and choose
**Export research backup**.

A backup includes conversation working files and private project edit copies,
including changes that have not yet been captured. For conversations without a
project folder, it leaves out links, special files, unreadable files, and files
too large for a backup, and reports those omissions. An unreadable, changing,
or oversized private edit copy stops the backup so its work is not lost silently.
Private Git edit worktrees restore as ordinary edit copies; keep a separate
backup of the source repository and its history.

A backup also includes [About you](settings.md#about-you): your background,
and each paper in **Your writing** with its text. The files you added go in
last. If the backup runs out of room, Pipeline leaves some of those files out,
keeps their text, and tells you how many. Restoring never replaces About you on
the computer you restore to. A background already there is kept, and so is any
paper already in **Your writing**; the rest comes from the backup.

If a saved file is missing from your research data folder, Pipeline lists what
it affects and asks whether to back up without it. Everything else is saved.
After a restore, those items stay in your projects and show as unavailable, and
Pipeline lists them when the restore finishes.

A backup restores only into an empty research data folder:

1. Choose an empty folder under
   [Research data folder](settings.md#research-data-folder) and restart.
2. Open **Manage research data** and choose **Restore research backup**.
3. Under **Choose project folders**, point each project to its folder.
4. Sign in again, and approve and test your commands.

### Project package

To export, open **Project settings → Share project** and tick what to
include, such as **Research notes**, **Sources**, **All papers**, and
**All completed executions**. Pipeline adds anything those items refer to.
**Paper files** sends each paper's own file, so your coauthor can open its
pages and start a Review. Files over 64 MB stop the export; turn off
**Paper files** to send extracted text only. Choose **Preview package**, then
**Export package…**. Raw data files stay out of a package.

To import, choose **Inspect package…**, then
**Into a new separate project** or **Merge into this project**. If this
project imported a package from the same sender project before,
**Merge into this project** is the default, so a round trip updates your copy
instead of making a second one. Otherwise a new project is the default. For a
new project, choose **Choose project folder…** to select its folder on this
computer.
**Preview import** shows what's new, updated, identical, or in conflict.
If the package or the records it would change are different when you choose
**Import**, preview it again.
Imported command runs show their results but never run again.

Decisions stay with the person who made them. Notes and claims the sender
accepted and evidence the sender confirmed arrive as proposals marked
**Imported**. They stay out of future conversations and don't count as support
until you accept or confirm them yourself. Accepted edits arrive as history
and change nothing in your files.

Pipeline remembers the version of each item you last shared with a sender.
If only the sender changed a note or a project item, such as a task, since
then, the import takes their newer version as an update. An older or
unrecognized version that differs from yours needs review. Your old text
stays in the item's history, and the sender's decisions still arrive as
proposals.

Otherwise, when an incoming item differs from yours, Pipeline keeps your
version and lists it under **Import conflicts awaiting review**. That happens
when you changed the item yourself, when no shared version is known yet, as
with the first package back from a coauthor, and always for papers, sources,
command runs, claims, and evidence. **Compare** shows both, plus the shared
earlier version when there is one. Choose **Keep local** or
**Take imported**. A later package closes the question if both sides now
agree. If it changes the choice, review the new comparison before deciding.

**Create a review design from saved research steps**, on the same page, turns
completed action items into a draft review. Choose **Draft review**, then
**Save draft…**, and open the file in the review designer.

### Research workflow tools

**Project options → Documents** separates the primary manuscript from its
historical reference version. New captures update the primary document without
advancing the reference. Builds, reviews, working edits, and submissions retain
their own version identities.

In **Write**, select source text and choose **Ask about selected source** to add
that exact selection to an unsent conversation. Source chips can be inspected,
reclassified, or removed. Unsaved selections are labeled as drafts. In
**Responses**, create a linked task, inspect proposed edits and check receipts,
and draft a reply from an accepted change. Accepting an edit does not resolve
the original objection automatically.

In **Files**, **Run…** opens configuration over the Files pane for a supported
script. Review the program, arguments, inputs, and expected outputs before
launching. Play uses a saved profile and keeps its command review and test
requirements. **Save and run** saves your changes first and stops if the save
fails. Press Command-Shift-Enter on a Mac or Ctrl-Shift-Enter on Windows or
Linux to run the script. Choose **Detect installed tools** to pick a program.
Add any suggested output paths you want to keep, then check the list. Pipeline
can suggest literal paths in commands such as `savefig` and `graph export`.
Add paths constructed from variables yourself.

Starting a run, or choosing its status beside the file tabs, opens **Output**
below the editor. Drag the divider to resize it, switch between standard output
and errors, or inspect earlier runs of the same profile. **Stop run** requests
cancellation; collapsing or closing output leaves the run running. **Refresh**
and **Retry** reload unavailable output. Command details show the working folder,
exit status, input comparisons, and saved outputs. Input comparisons cover
declared dependencies only. The project-wide command settings remain available
from the project views menu.

**Plots** shows saved PNG, JPEG, WebP, GIF, and PDF outputs up to 32 MiB each.
Choose an earlier run to inspect its figures or use **Compare with…** to put
two figures side by side. **Enlarge plots** gives them more room.
**Export copy…** saves the selected figure. The preview uses the copy saved
with the run, even if the file has since changed.
A Python traceback can take you to the matching line in the script. For Stata,
keep the batch log among the expected outputs. Open **Stata batch log** to
read it. A link appears when the failed command matches a single line in the
do-file. Check the source if you have edited it since the run.

### Explore Python and Stata scripts

For a quick check, open a Python script or Stata do-file in **Files**. The
following commands use the text in the editor, including unsaved changes.

- **Run selection / line** runs the selected text, or the current line when
  nothing is selected. Press Command-Enter on a Mac or Ctrl-Enter elsewhere.
- **Run cell** runs the block around the cursor. Mark the start of a cell with
  `# %%` in Python or `* %%` or `// %%` in Stata. Shift-Enter runs the cell.
  Without markers, the cell spans the entire file.
- **Run clean** runs the whole editor in a fresh interpreter and closes it.

Review the code and interpreter before starting. These commands run with your
access to files and the network. Only run code you trust. Once you start a
session, further selections and cells in the same language share its variables
and run immediately. **Restart and rerun…** lets you review the selected
command and run it again with no retained variables.
**Stop session** ends the interpreter. Play asks before ending a session to
run a saved profile. A session lasts up to two hours and a command can run for
ten minutes. Pipeline ends the session if its log exceeds 64 MiB.

Choose a Python installation with Matplotlib to see plots from `plt.show()`
and open figures. In Stata, leave the graphs in memory. Pipeline previews up to
six figures per command within a 12 MiB limit. Use the command history to
compare figures or inspect the code. Interactive results stay in the current
view. Use Play with declared inputs and outputs when you need a saved record.

Use the outline to jump to a definition or press F12 on a name. In **Edit**,
choose a Stata or Parquet file under **Variable dictionary** or enter its
project path. **Complete** suggests variable and local names. Choose the issue
count to move between warnings and errors. **Format** adjusts spacing in
simple assignments and adds a final newline. You can undo it before saving.

**Project options → Git** connects an existing source folder through one active
transport. Version control can clone into an empty attached folder, add a remote
without replacing another, select its destination branch, fetch, compare, pull,
and publish. Changed destinations must be reconnected before exchange. A
destination applies to the branch you selected it on. Other branches publish
under their own names, and Pipeline won't publish a branch to a remote branch
with another name unless you select that branch as its destination.

- **Overleaf:** use an eligible Overleaf plan and native Git credentials with
  username `git`. Select the remote's existing `main` or `master` branch.
  Comments and tracked changes do not round-trip completely through Git.
- **Dropbox:** use a folder managed by the Dropbox desktop application. Keep
  files available offline. Pipeline observes local bytes; it cannot establish
  cloud upload completion. New task copies live in private app storage.
  Legacy `.pipeline-tasks` folders must be cleared or moved before connecting.
- **GitHub:** the collaboration panel uses an installed, signed-in `gh` CLI.
  Check pull requests and CI for the selected commit, import conversation
  comments or issues as local tasks, and prepare a draft pull request. Creating
  the draft is a separate publication action and requires the exact branch
  commit to exist on GitHub. CI artifacts remain on GitHub until opened there.

**Write → Citations** indexes selected BibTeX or CSL JSON files, searches by
author, title, or key, inserts a citation at the editor selection, and checks
literal TeX citation commands for missing keys. Bibliography files remain
the source of your references. The optional local Zotero preview imports selected collection
metadata with database and item versions; it does not acquire attachments or
edit the bibliography automatically.

**Project options → Milestones & checks** provides named submission snapshots
and optional local citation checks. Choose saved files, document versions, and
evidence, then edit the handoff note. Review the retained file manifest before
exporting an ordinary ZIP containing documents, evidence, a README, and hashes.
Later edits do not change a snapshot. Source-tree document references require
selecting their source files separately; unsaved buffers are excluded.

Citation checks are off by default. Enable them for a selected TeX file and
bibliographies to check after saving those files in Pipeline. Changes settle
for 500 ms and matching inputs reuse their receipt. Failures appear in
Attention; routine success stays in history. Opening a project launches
nothing. Builds, analyses, and model reviews keep their existing manual launch
and cancellation controls.

### Trash

To free space, open **Settings → Data & Storage**, then
**Disk use**, and choose **Show disk use**. Select categories, choose
**Preview deletion**, then **Move to Trash**. Reviews have their own
cleanup, described in [Settings](settings.md#storage-and-cleanup). Cleanup offers only files
nothing refers to, such as finished run files. Copies of papers sent to
Review are counted under **Review input copies** and always kept; a copy left
by a send that didn't finish can be cleaned up. **Restore** brings items back
until you choose **Empty Trash**, which deletes them permanently. A folder with
too many items to count shows its size as "at least" that amount.
