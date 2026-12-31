# Projects and conversations

A project keeps papers, slide decks, other documents, files, notes, and conversations together. This guide covers projects, conversations, and the **Overview**,
**Files**, and **Notes** areas. [Write and review](analysis-and-writing.md)
covers **Documents**, **Reviews**, and **Changes**.

Choose **Explore an example project** in **Help**, or under **New to
Pipeline?** at the bottom of **Home**, for a guided walkthrough using the
fictional Port Harlan paper from the example review. Try the
project controls, edit sample notes, and track action items without a model
connection. Sample changes are discarded when you close the example.

Right-click a row, tab, or card for its actions. The menu matches its **…**
button and adds items to copy its name, path, or text. Right-click a project in
the sidebar or on **Projects** to open it, go to one of its sections, copy its
folder path, or pin it. To open the same menu from the keyboard, press the menu
key or Shift+F10 on a focused row. Text fields and selected text keep your
computer's own menu.

## Dashboard

Choose **Dashboard** below **Home** to work across projects. Start with **Today**
for open decisions, your schedule, conversations, and action items. **Recent work**
shows local commits, usage, conversations, and automations. **Automations**
shows what needs you, your automations, and your schedule. Saved views keep their names and sizes. A new **Today** fits its sections to their contents until you customize the layout.

The page header holds **Customize** and **⋯**. The view
names sit below the header as tabs, with the project selector beside them.
Select **All projects** to narrow the current view to a project. Choose
**Customize** to include several projects. **Follow view** keeps a
section on that selection. Choose a project on an individual section to keep it
there as you change the view. **⋯** holds **Show sources**, **Refresh**,
**Duplicate view**, and **New view**. When a source can't be read, a
**Sources** button beside the tabs says how many need attention.

### Make a view

Choose **Customize** to arrange the current view, or **⋯ → New view** or
**⋯ → Duplicate view** to start another. The view tabs stay visible, so you can
arrange several views before you save.

Drag a section to move it. The other sections make room as you drag. Drag a
side edge to make a section half or full width, the bottom edge to make it one,
two, or three rows tall, or the corner for both. Taller sections list more
items. Each section keeps the size you give it.

The panel beside the layout has three tabs. **Section** sets the selected
section's projects, size, and position, and holds **Remove section**. **Add
section** lists every section and adds the one you choose after the selected
section. You can add the same section twice. For example, put
**Conversations** for one paper beside **Conversations** set to **Unfiled**.
**View** holds the name, the view's projects, **Duplicate view**, and
**Restore starter layout** or **Delete view**. With a keyboard, use the size
buttons, **Earlier**, and **Later** in **Section**, or focus a section's resize
handle and press the arrow keys.

Choose **Save layout** to keep your changes or **Cancel** to discard them.
Removing a section leaves its contents in the project.

Choose **⋯ → Add this list to Dashboard** to save the current search and filters
from **All projects → Conversations**, or **Active** or **History** in
**Automations**. In **Notes → Action items**, choose
**⋯ → Add this list to Dashboard**. The list
appears at the top of the last view you used and includes new matches as they
arrive.

### Plan your work

- **Needs you** includes interrupted edits, suggested notes, action items
  pinned for today, and automations waiting for a decision. Automation rows
  show the same status words as **Automations** and when they last changed.
  Choose a shortlist to open the discovery run and choose projects to develop.
- **Action items** uses the same list as **Notes → Action items**. Choose
  **Add action item** and select its project. Check an item to complete it.
  The clock lets you set a due date and reserve work time separately.
- In **Schedule**, choose **Add meeting** and select a project. Open the
  meeting to see recent commits, open items, and the last conversation.
  For a recurring calendar event, Pipeline uses the previous meeting when
  available. Otherwise it shows the past week.
- **Commits** shows local history from each of a project's folders. Select a
  commit to see changed paths.
  Choosing a file opens the current copy. Use **Changes** for version control.
- **Usage** shows Claude's reported limits, a link to your usage in ChatGPT, and
  reported token totals from saved reviews.
  These figures cover all projects even when the view shows one paper.

### More sections

- **Papers by stage** lists each project's paper as **Drafting**,
  **Submitted**, **Under review**, **Revise and resubmit**, or **Accepted**.
  Choose a paper, or **Add paper**, to set its stage, journal, submitted
  date, and revision due date. These details belong to the project. The
  revision date also appears in **Schedule** and **Deadlines**.
- **Writing progress** shows the words added to each project's paper by day,
  counted each time Pipeline reads the project. Set **Daily goal** in
  **Customize** to see a streak.
- **Reading queue** lists papers waiting in each project's reading inbox.
  Choose **Mark read** or **Exclude**. Choose a **Zotero** library or
  collection in **Customize** to add your newest Zotero items. In Zotero, turn
  on **Allow other applications on this computer to communicate with Zotero**.
- **Todoist and Trello** lists open Todoist tasks and Trello cards from
  connected sources.
- **Citations** lists papers from the last 90 days that cite your work, from a
  connected OpenAlex source. **New** marks papers you haven't seen.
- **New papers** lists arXiv papers from the last 30 days that match the
  section's **Search terms**, and OpenAlex papers when OpenAlex is connected.
  Papers dated in the future are left out until their date.
- **Deadlines** lists your own dates, such as grants, submissions, referee
  reports, and teaching, with action-item due dates and revision dates.
  Choose **Add deadline**.
- **Code runs** lists the latest Stata, R, and Python runs in each of a
  project's folders, failures first.
- **Quick capture** files a next step, question, decision, or action item in a
  project.
- **Weekly review** shows the last seven days of work in each project.

**New papers** offers **Rank weekly with the assistant**, and **Weekly review**
offers **Write a weekly review with the assistant**. Each sets up a weekly
automation in a conversation you choose. It spends from that conversation's
account or API connection, up to a set cap, and appears in **Automations**,
where you can change or delete it. If no new ranking arrives for ten days,
**New papers** goes back to its own search.

Views, meeting times, work blocks, deadlines, and due dates stay on this
computer for the selected research data folder, and moving that folder keeps
them. They are separate from project exports.
To open Dashboard at launch, see [Startup](settings.md#startup).

### Connect a calendar or issue list

Open **Dashboard → ⋯ → Show sources** or **Settings → Dashboard sources**. If you
already have a source, choose **Add source**. Pick the method that fits your source.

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
- **Todoist** needs your API token from **Settings → Integrations →
  Developer** in Todoist. Choose **Load projects**, then a project or
  **All tasks**.
- **Trello board** needs an API key from Trello's Power-Up admin portal and a
  token you allow for it. Choose **Load boards**, then a board. A Trello
  calendar link still adds due dates to **Schedule**.
- **OpenAlex** needs a free API key from your OpenAlex account. Enter your ORCID
  or name, choose **Find author**, then your author record for **Citations**.
  Choose **Paper searches only** to use the key for **New papers** alone.
  [Paper searches in conversations and reviews](connections.md#web-search-in-reviews)
  use the key either way.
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
views or removing a section leaves your connections intact. When adding another
source, you can select an existing account to reuse its permissions.

**Schedule** shows events for the next 60 days. Open an event to link its
series to a project for meeting preparation. Pipeline keeps this choice with
the connection. Choose **Remove series link** to use the calendar’s project
again. **Action items** shows recent open GitHub issues. Choose an issue to
open it on GitHub.

Connections are read-only. Pipeline fetches events and issues when you open
Dashboard and keeps the results in memory. It refreshes every 15 minutes by
default while Dashboard is open. Choose **⋯ → Refresh** for an immediate check.
If a source holds more than Pipeline reads, its row under **Sources** says
**Incomplete list**.
If a calendar exceeds 5 MB, try a smaller calendar.

Choose **Manage** to see when a source was last refreshed and what it holds, or
to change the refresh interval, project, privacy options, or link. Leave **Replace link** empty to keep the current address. If access
expires, choose **Reconnect GitHub** or **Reconnect Google** and sign in again.
Choose **Save changes**. To remove a connection and its project links, choose
**Disconnect**, then **Disconnect source**. Other connections using that
account keep working. Revoke access at the provider to stop access for the
entire account.

## Create a project

In the sidebar, choose **Projects → All projects**, then **New project**.
Choose a folder and enter a name.
Every new project needs a folder; an existing local Git repository works too.
You can also choose an initial document and its type: **Paper**, **Slides**,
**Appendix**, **Response letter**, or **Other**. Under **File changes
allowed**, choose **No** to let assistants only read the folder, or **Yes** to
let them create and change files. Before allowing edits, make sure the folder
is backed up, for example with Git or Dropbox, so you can undo any changes an
assistant makes. Then choose **Create project**.

To start from an existing research folder or local Git repository, choose
**Open folder…** in the **⋯** menu on **All projects**.
**Discover outputs** looks for papers and presentations when you connect the folder.
Review the selected files, adjust their titles or types, then add them together.
A matching compiled PDF appears beneath its source. Two talks in different folders
stay separate even if both use the filename `main.tex`. Archived drafts and
unmatched PDFs are available under **Other possible outputs**. To scan again
after adding a new talk, open **Documents** and choose
**More actions → Discover outputs…**.

To protect a talk and its compiled PDF together, choose **Assistant locks…** on
its row in **Discover outputs**, or in its
**Documents** menu. Review the paths and choose **Lock both files**.
For talks already imported, open the list in **Documents** (**All documents**
while reading) and choose **More actions → Lock several documents…**.
Choose **Archived only**
to narrow the list to archived documents. When connecting a folder, the same
bulk action is available in **Discover outputs**.
Filter to **Slides** and search by venue, folder, or title. Check individual talks
or select all matches, then choose **Lock files** (the button shows the number
of new locks). The list includes talks already in Documents. You can protect
an old talk while leaving it unchecked for import.

To protect an individual file or a whole folder of raw data, right-click its file or folder in **Files**
and choose **Lock for assistants**. The row’s **…** menu offers the same action.
Use Ctrl-click (Command-click on Mac) to add or remove individual files and
folders, or Shift-click to select a range. Right-click any selected row and choose
**Lock selected for assistants** or **Unlock selected for assistants**.
Unlocking affects only the entries you selected. A locked parent folder you did
not select keeps protecting its contents, and files with their own locks stay protected
when you unlock only their folder.

A padlock beside the name in the tree or search results shows the file is protected.
Hover over it to see which folder supplies an inherited lock. Locking a folder
protects its current and future contents. You can still edit the files. To lift a lock, use the same menu or
open **Assistant locks** in the project's folder settings. While locks
are active, assistants use their file tools to edit unlocked paths. Their shell
commands have read-only project access, and you can launch processing jobs yourself.

A folder lets you browse and edit files, run your own code, and see Git
status. Git is optional. Projects saved by an older version without a folder
keep their conversations, notes, and documents. Attach their folder in
**Project settings**. You can change a project's folder there too. If setup
stops after the project is created, choose
**Retry** to finish the same project.

In the sidebar, click **Projects**, **Reviews**, or **Automations** to show
or hide its choices while staying on the current page. Under **Projects**,
**Recent** lists your three most recently active projects. Choose **Projects →
All projects** to see them all, the most recently active first. Search
by project name, project context, or folder. Choose a project to open its
**Overview**. To open another section, right-click the project and choose
**Go to**. Choose the pin at the end of a project's row to keep the project at
the top, under **Pinned**, on this computer. Choose it again to return the
project to **Recently active**. An interrupted edit that needs recovery also appears on
the row.

### Use several folders

A project can keep its paper, code, and data in different folders, such as an
Overleaf copy, a GitHub repository, and a data folder. Open **Project settings**
and choose **Add folder…** under **Folders**. A project can have up to eight.
A folder can belong to one project, and one folder of a project can't be inside
another.

The folder you created the project with is its main folder. Documents, builds,
action items, the Journal, and automations use it, so make it the paper's
folder. In the others you can browse and edit files, run scripts, review the
assistant's edits, and commit, push, and pull. Choose the folder at the top of
**Files** or **Changes**. **Settings** beside a folder's name in **Project
settings** holds its assistant locks, the paths to leave out, and its version
control connection.

Each conversation changes files in one folder and reads the others. Choose the
folder under **Works in**, below the message box. Accept or discard the
conversation's changes before you move it to another folder. A path that starts
with `@` and a folder's name, such as `@code/do/tables.do`, is in that folder.
Links to such files open in **Artifacts**, where you can read them.

If the folder under **Works in** isn't on this computer, for example after
Dropbox sync brought the project here, the selector shows a warning and messages
aren't sent. Choose **Go to Project settings** there to say where the folder is,
or work in another folder.

Pipeline reads all the folders together. **Tables and figures** ties a table beside
the paper to the script in the code folder that writes it, and **Reviews** lists
reviews of files in any of them. The main folder's paper is the project's paper.
If the main folder has none, Pipeline looks in the others.

To take a folder out, choose **⋯ → Remove from project…**. Its files stay where
they are, and its edit history returns if you add it again under the same name.
With [Dropbox sync](settings.md#dropbox-sync), it is taken out on your other
computers too.

### Rename or remove a project

In **Projects → All projects**, right-click a project and choose **Rename…**.
Enter the new name and choose **Rename**. You can also choose **Rename project…**
in **Project settings**. The folder on disk keeps its name.

To remove a project, right-click it in **All projects**, choose **Move to Trash…**,
then confirm with **Move to Trash**. Pipeline keeps the project and its conversations
in **Trash** and leaves the files on disk untouched. Stop any running
answer or local job in the project first. The project's scheduled automations
are paused; resume them on the Automations page after you restore the project.
To bring it back, expand **Trash** in **All projects** and choose
**Restore**. If you open the project another way, for example with Back,
Pipeline shows that it is in Trash and offers **Restore**. You can't send messages
there until you restore it.

### Navigate a project

The strip at the top of the window shows where you are, such as the project
and its section. Choose **Reviews → Review history** in the sidebar to see
reviews across projects, or **Reviews → Workflow designer** to edit workflows.
Start a review from **New → New review**.

The sidebar follows the window: it folds to icons when the window is narrow
and shows labels when it's wide. Choose the button at the top left, or press
Control+Command+S on a Mac or Ctrl+Alt+S on Windows and Linux, to fold or
unfold it until the window next crosses that width. To keep one layout, choose
**Expanded** or **Icons** under **Settings → General → Appearance →
Sidebar**. Folded to icons, the sidebar keeps the open project's sections one
click away, in the same order and with the same names as the expanded sidebar,
and **Projects** opens the full project navigation.

The expanded sidebar lists the project's sections, then **Conversations** with
its three most recent conversations. The open conversation is always listed and
highlighted. Choose **+** beside **Conversations** to start one, or **All conversations**
to see the full list.

To retrace your steps across pages, projects, and reviews, press Command+[ and
Command+] on a Mac, or Alt+Left and Alt+Right on Windows and Linux. Your
mouse's back and forward buttons work too. On a Mac, **View → Back** and
**View → Forward** do the same. In a text field or editor, these keys stay with
the field.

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

Choose an area in the sidebar. The desk toolbar shows the area's views as tabs. **Overview** has **Summary**,
**Checks**, and **Journal**. **Documents** has **Documents**, **Editor**, and
**Tables and figures**. **Reviews** has **Reviews and findings**, **Responses**,
and **New review**. **Changes** has **Assistant edits**, **Your
changes**, and **History**. **Notes** has **Notes** and **Action items**.
**Files** and **Conversations** have one view each. In **Files**, the
**Conversation** and **View** controls sit in the window title bar.
**Project settings** has
**General**, **Commands**, and **Sharing**. A view's main action, such
as **New review**, sits at the top right of its page.

Choose the project's name in the sidebar to switch projects, rename the project,
or open **Project settings**. If the sidebar is collapsed or the name has
scrolled out of view, open the project menu in the desk toolbar. In **Files**,
use the folder button next to **Conversation** in the title bar. Pinned
projects come first, followed by recent projects. With more than eight projects,
type a name or folder in **Search projects…**. **New project** starts another
project.

Press Command/Ctrl+K, or choose **Search** in the sidebar, to find any project,
conversation, message, review, automation, document, note, finding, file,
setting, or page. Before you type, it lists your recent work. Choose a type,
such as **Documents** or **Settings**, to narrow the results. In a project,
**This project** keeps results to that project; turn it off to search all of
them.
Notes and saved findings are searchable by their text. Enter at least two
characters to search the current captured versions of documents, text files
in project folders, and conversation messages. Content search matches the
phrase you type. Results show
the surrounding text, project, and document version or file path; opening one
takes you to its passage, page, or line. Current files are searched even when
they are absent from the saved file list. Search reads local text and does not
start extraction, reviews, or models.

Press Command+/ on a Mac or Ctrl+/ on Windows and Linux to see every keyboard
shortcut in **Help → Keyboard shortcuts**.

**Messages** results come from your messages and the assistant's answers in
conversations. Each shows the surrounding text, who wrote it, the
conversation, its project, and the date. Opening one scrolls the conversation
to that message and marks it for a moment. **All projects** includes
conversations with no project.

Coverage reports missing captured text, unavailable folders, skipped files,
and search limits. **Search details** beside the search field says what was
searched. **Show more passages** expands document results;
narrow the phrase when a document or folder reaches its limit. Findings
initially cover the newest 50 reviews, and **Show more findings** includes
more. Messages are searched in the newest conversations first, and **Show
more messages** reads further back.
**Show more automations** includes additional saved step automations.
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
from **New → New conversation** in the sidebar, or press Command+N on a Mac or
Ctrl+N on Windows and Linux. Outside a project, **New →
New conversation** starts one with no project. Once you have one, **Projects →
Unfiled conversations** lists them. Choose **All projects → Conversations** to see conversations across projects.
Use **New conversation** there to start a conversation without a project. Search conversations or use
the **Unfiled** and **Archived** filters. Choose a chat to resume it, or its project name to open the project.
In a row's **⋯** menu, **Move to project…** adds a standalone chat to a project;
**Change project…** lets you move it elsewhere or choose **Unfiled** to remove
its project.
The transcript stays with the conversation. Choose **All conversations** under a project's
conversations in the sidebar to search its conversations, open **Archived**,
or **Show older conversations**. A conversation joins these lists once you send
it a message or leave an unsent draft; one you only opened stays out of them. A chat’s actions menu offers rename, move,
archive, restore, and delete. Choose **Find conversation**, the search button
above a conversation, to search your conversations and open another. While a conversation with no project is open, the sidebar
lists conversations under **Unfiled conversations**.

Each conversation you open gets a tab above its messages. Choose a tab to
switch conversations, drag tabs to reorder them, or close a tab to put the
conversation away. Command+W on a Mac, or Ctrl+W on Windows and Linux, closes
the open tab. Closing a tab deletes nothing; reopen the conversation with
**Find conversation** or from the conversation list. An answer keeps running when you
switch to another tab. Each project remembers its open tabs.

While the assistant works, a line under your message says what it is doing:
**Thinking…** at first, then steps such as "Reading analysis/main.do",
"Running a command", or "Searching the web". When the answer arrives, a folded
line above it sums up the work, for example **Worked for 1m 12s · read 3 files
· ran 1 command · edited 2 files**. Open it to see each file read, command run,
and file changed. An answer that used no tools has no such line. If you stop
the assistant before it answers, the line stays under your message.

Right-click a conversation in a list, in the sidebar, or on its tab to rename,
move, export, archive, or delete it, or to copy its title. The open
conversation's menu has the same actions. A tab's menu also closes it, the
other tabs, or the tabs to its right.

Each message has small buttons below it, always in the same order. **Copy**
and **Quote in reply** come first, then **Second opinion** or the second
model's own actions. **More** copies the message as plain text and, under an
answer in a project, has **Remember this decision**. They show when you point
at or tab to a message, and stay in view under the latest answer. **Edit and send again**,
under your last message, puts it back in the message box; with the message
box empty, the Up arrow key does the same. Right-click a message for the same
actions. A table, equation, code block, or link inside a message has its own
copy menu.

Each answer is labeled with the model family that wrote it, such as
**Claude** or **ChatGPT**, followed by the model that wrote it, for example
**Claude · Opus** or **ChatGPT · GPT-5.5**. Older ChatGPT answers that didn't
record their model show only the family. The label is the same while the answer streams
and after it is saved.

A long conversation loads earlier messages as you scroll up, and newer ones
again as you scroll back down. While you read earlier messages, **Jump to
latest**, the round button above the message box, returns to the newest
message. A dot on it means new text arrived since you scrolled up.

If an answer fails, a line under it says why. **Retry** sends your last
message again, and only when you choose it. **Copy error details**
copies the reason. When you've reached a usage limit, **Change model** opens the model
selector; when you're signed out, **Open model settings** opens **Settings →
Models**.

One message can use Pipeline's tools for files, commands and the web up to 64
times, and its tools for papers, notes and other project records up to 64 times. It
can also take up to 100 calls to the model on an API or local connection, and up to
400 tool requests with Claude Code. At a limit, the assistant says what it did and
what remains. Send another message to continue. An automation stops for you when a
step reaches the limit of 100 or 400, so a partial answer isn't passed on.

A new conversation offers a few starting points, such as
**Summarize the main paper**. Choosing one puts it in
the message box; nothing is sent until you send it.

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
Pipeline reads the completed answer aloud, then listens for your next question.

- **Mute mic** discards the question in progress. Choose **Resume** to speak again.
- **Skip answer** stops playback and opens the microphone for your next question.
- **End voice chat** or Escape turns off voice chat. Switching conversations
  also ends it. Use **Stop** to stop an answer still in progress.

Keep each question under 55 seconds. For long answers, Pipeline reads the
opening aloud and shows the full text in the conversation. Voice chat
requires on-device speech recognition for your Mac’s language.

### Work with files outside a project

A conversation with no project folder has its own private working folder. The
assistant can create and change scripts, data, and other files there, and they
stay available in later messages. This works under **Read only** too, because
the folder holds only what the conversation made. Commands can't read the rest
of your home folder or the drives you connect.

API and local models need general commands for this, which run on
macOS, Windows 11, or Linux with `bubblewrap`. A local model also has to be one that
can use tools. See [API conversations](connections.md#api-conversations).

**Artifacts** lists the files in the conversation's working folder. Deleting
the conversation deletes its folder. **Move to project…** leaves the files in
that folder, and the conversation works in the project instead. A conversation
that uses an assistant profile or guided task made for its current project can't
move until you switch it to a built-in or shared one, or turn off the guided
task.

In a conversation with a project folder, **Artifacts** lists local files linked
by the assistant. Choose **Find files in earlier messages** to look farther back.
Use **Source** to read Markdown with syntax highlighting, or **Preview** to read
the rendered document. Scripts open in the source viewer. Choose **Edit**
to change a supported text file up to 2 MB, then choose **Save**. When the
conversation uses a review copy, saves go to that copy. For files in the
project folder, **More actions → Open in Files** opens the full editor.

For a Python script or Stata do-file, choose **Run** and review the working
folder before starting. Save any edits first. The script runs with your local
file access, and its output appears in the pane. Choose **Stop** to cancel.
Runs time out after 10 minutes. Recent output stays available while Pipeline
is open.

Choose **More actions → Open a copy with…** to pick an editor or runner on
your computer. The app receives a temporary copy with the original filename.
Use **Save As** in that app to keep changes.

### Choose a model

Below the message box, the model selector shows the model and its thinking
level, for example **GPT-5.5 · Medium**. Open it to choose **ChatGPT plan**,
**Claude plan**, **Claude Code with Console billing**, **OpenAI API key**,
**Anthropic API key**, **Gemini API key**, or **Local or custom server** under
**Connection**, then a model.
**Automatic** uses the connection’s default. API and local connections also
accept a name under **Model ID**. **Thinking**, in the same menu, shows the
levels available for the selected model.

The conversation remembers your choice. Switching providers keeps recent
history available to the next provider. For ChatGPT, the model selector also
links to your usage in ChatGPT. See [Models](connections.md)
for sign-in, keys, local servers, and command setup.

**Access**, beside it, sets what the assistant may do in this conversation:

| Access | What the assistant does |
| --- | --- |
| **Read only** | Reads project files and asks before anything else. |
| **Ask before changes** | Asks before changing project files or running commands you haven't tested. Edits to a review copy aren't asked about, because you review them afterwards. |
| **Automatic review** | Edits files without asking. ChatGPT or Claude reviews requests to run commands and allows the ones it judges safe. |
| **Work freely** | Edits files and runs allowed commands without asking. |

API and local connections have no reviewer, so they leave out **Automatic review**.
Under **Read only** they don't ask, because their commands can't change your project.
The conversation saves your choice for future messages. Until you choose, it follows
the project's access; **Use the project’s access** in the same menu goes back to it.

Under **Ask before changes**, what happens to an edit depends on where it
goes, which [File changes](connections.md#conversation-access) sets:

- An edit to a review copy isn't asked about. Your files change when you accept
  it. ChatGPT may still ask first when it uses its own editing tool.
- An edit to the project itself, as with **Direct edits**, waits for you. So
  does each new file and each file saved from the web. The request shows the
  file and the lines that would change, or a new file's text. Nothing is
  written until you choose **Allow once**. If the file changes before you
  answer, the edit is refused. Stopping the answer, changing **Access**, or
  quitting Pipeline withdraws the request.

Two things don't ask. Commands you have
[tested for the project](analysis-and-writing.md#command-settings) run when the
assistant needs them. [Automations](automations.md) have nobody to ask, so they
edit files without asking.

When a command offers **Always allow in this conversation**, that choice also
approves matching requests later in the same conversation. Changes to files are
always asked about one at a time. Use **Clear saved approvals** under **Access**
to remove those choices.

If **Automatic review** can't check a Claude Code command in a conversation,
Pipeline asks you about it. That choice covers the one command, so **Always
allow in this conversation** isn't offered.

To keep the provider, model, thinking, and access in one menu, turn on
**Settings → Conversations → Use one menu for model settings**.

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
  to the conversation's own model again. Once a second model is chosen, the
  **@** button in the composer offers the same choice. The draft keeps its address when you reopen the
  conversation or when a send fails. If the model could not be saved, choose it again before
  sending.
- With **Both**, the conversation's model answers first. The second model then
  answers the same message without seeing that answer. Keep the conversation
  open until the first answer finishes. If Pipeline cannot identify the
  original question in the saved conversation, it stops the second send.
- Under a second opinion, **Reply to …** addresses your next message to the
  second model, and **Have … respond** asks the conversation's model to accept
  or dispute each point and revise its answer. This leaves your draft and its
  address in place.

The second model's messages carry its name and a rule at the left. It reads
the conversation and can open project files, but it cannot change them,
whatever the conversation's **Access**. In a conversation without a
project folder, it shares the conversation's working folder. Both models see
every message in the conversation, each labeled with the model that wrote it.

When the conversation's model is **ChatGPT**, its next message after the
second model has answered starts from Pipeline's saved history instead of
resuming ChatGPT's own thread, as it does after a provider switch.

### Add sources

A document reaches the assistant only when you add it as a source or an
enabled tool reads it. Select an item and choose **Add to conversation**.
Adding a source sends nothing until your next message.

From the message box, choose **+** → **A document in this project…**.
**Add** attaches that version of a document. **Send with every
message** sends a document's latest version with each message, in place of the
project's main document.

Sources appear as chips above the message. Choose a chip to set its role:
**Main paper**, **Source**, **Data dictionary**, **Earlier draft**,
**Referee report**, **Result**, or **Supporting material**. A conversation
holds up to 12 sources, with one main paper. To see the tools, instructions,
and sources Pipeline gives the assistant, choose **What the assistant sees** in
the conversation menu.

### Look back at earlier work

In a project, the assistant can search the project's other conversations and the
findings of its saved reviews, with your notes on them. Ask in your own words,
such as "What did we decide about clustering?" The assistant looks when a
question refers to earlier work, and you can tell it to. It says which
conversation or review an answer came from.

It never sees another project's conversations, archived conversations, or
conversations outside a project. What was said before is not a decision. Save
decisions you want every conversation to follow as [notes](#notes).

### Set assistant instructions

Open **Assistant settings** from the conversation menu. On **Profile**, choose
an **Assistant profile** for the kind of work the conversation is for:

- **Default** adds nothing to the assistant's usual behavior.
- **Research** helps sharpen questions, design analyses, interpret results,
  and plan next steps. It can suggest notes and sources for you to review.
- **Writing** drafts, edits, and revises the manuscript and referee
  responses. It follows your style notes and examples from
  [About you](settings.md#how-assistants-use-your-writing) once you add some.
- **Data & code** writes and checks analysis and replication code. Where it can
  change files, it can also run commands you have tested, by the path of their
  script. After a script changes, approve its command again before it can run.

For a structured check, such as an empirical results audit, a theory audit, or
a literature review, choose a guided task on the **Guided tasks** tab instead.
The literature review also needs a source to check: use **Add document** to add
at least one besides the paper itself.
If the guided task suggests different access, Pipeline asks before switching
the conversation to it, and **Turn off guided task** puts back the access you
had before.
In a project, every profile can read and search the project's papers and
sources, and a paper you attach is sent with your messages.

**Access** below the message box sets this conversation's access: **Read
only**, **Ask before changes**, **Automatic review**, or **Work freely**.
To change it for every conversation in the project, open **Project settings**
and choose under **Assistants**. Conversations pick up the project's choice
with their next message, unless they set their own **Access**.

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
API and local models have none, so Pipeline supplies its own. It asks them to look
before they answer, change only what you asked for, and check their work. Every
built-in profile keeps the base prompt and adds its own
instructions. Pipeline also adds its project instructions, which tell the
assistant to cite what it has read and never to invent sources, data, or
checks.

**Manage assistant profiles…** opens the profile editor:

- Built-in profiles are read-only. Choose **Duplicate profile** to make your
  own copy.
- On **System prompt**, keep the provider's base prompt or choose
  **Replace base prompt**. **Additional instructions** are added either way.
- On **Tools and context**, choose which Pipeline tools the profile can use.
- On **Access**, set file changes, web search, and command internet access.
- **What the assistant receives** shows the tools and instructions that go with
  your next message.

Editing a custom profile changes every conversation that uses it, starting
with the next message. These settings apply to every connection.
[Conversation access](connections.md#conversation-access) explains file access,
web search and commands.

Answers stream as the assistant works. Choose **Stop**, or press Escape in the
message box, to interrupt the answer and its tools. API billing after an interruption is explained under
[API conversations](connections.md#api-conversations).

Each conversation runs one answer at a time, and conversations run side by
side. You can send in one conversation while others are responding, and an
automation working in another conversation never holds yours. Each tab and the
conversation list mark the conversations that are responding, **Activity**
lists every answer that's running, and **Stop** stops only the conversation
you're in.

If an automation is still running in the conversation, a message you send
isn't sent: it stays in the message box, and a notice says what's running.

When the assistant needs your approval, the request appears in the
conversation under the message that asked. If you've scrolled away,
**1 approval waiting · Review** above the message box brings you back to it.
An answer in another conversation that needs your approval shows a notice
wherever you are in the app, one for each conversation that's waiting.

### Queue your next message

While the assistant works, type a follow-up and choose **Queue** or press
your send shortcut. **Stop** remains available for the current answer.
The follow-up waits above the message box,
marked **Queued, sends when … finishes**, and goes out once when the answer
completes, even if you've opened another conversation or page. Several messages
go out one at a time, in order. Each uses the model you queued it with and the
conversation's current access, and leaves what you're typing alone.

If the answer fails or you stop it, the messages stay queued: choose
**Send now** when you're ready, and the others follow. Messages also stay queued
when you quit Pipeline, and wait for **Send now** the next time. A message that
couldn't be sent says why. **Edit** puts it back in the message box, and
**Remove** takes it out of the queue. If you move the conversation to another
project or connection, choose **Edit** to send its queued messages there. A
message for the second model can't be queued; send it once the answer finishes.

To keep a message for later while no answer is running, choose **+**, then
**Queue without sending**. The message leaves the message box and waits until you
choose **Send now**.

To correct or add to work already under way, choose **Send now** while the
answer runs. The message joins that answer, and the assistant reads it at
its next step, such as when a command finishes. If you stop the answer first,
the message stays in the conversation and the assistant reads it with your
next one.

You can queue up to 20 messages. The **⋯** menu beside each one has **Move up**
and **Move down**, copies its text, and opens its **Details…**. If your sources
or settings change while a message waits, choose
**Review sources before sending…** once the answer finishes. It shows what
changed, and **Update message** saves the current sources and settings with the
message without sending it. If Pipeline can't tell whether a message was sent,
it's marked **Not confirmed**. **Check message status** in its **⋯** menu looks
again, and **Dismiss** ends it without resending.

**Queue history** in the conversation menu lists the messages that have left the
queue, with whether each was sent and whether its answer finished.

### Start fresh with selected sources

In a project conversation, choose **New conversation with these sources…** in the
conversation menu, clear the sources you don't need, and choose
**Start conversation**. The new conversation starts without the chat history or
edit permission.

## Overview

**Overview** is the same page in every project. At the top, a status line says
where the paper stands, and the research question sits under it. **Edit**
beside the question opens the project's context. **Add** adds a
**Document…**, a **LaTeX folder…**, a **Note**, or an **Action item**, and a
**Project folder…** when none is attached. **Ask** starts a conversation, and
the settings button opens **Project settings**.

The page starts with the one thing to do next, with a button to do it.
Anything blocking your work comes first, then items you pinned, edits to
review, the latest **Next step** note you saved, and your action items. After
those come tables and figures that are out of date and the conversation or
file you left off. When nothing is waiting, it is what the project still
lacks, such as a folder or a document. Notes the assistant suggests wait under
**Needs you**. When you finish a saved next step, choose **Open note**,
then **Mark no longer current**. The sections below appear
as the project grows. Each shows a few rows. Choose **Show more** to expand a list in place or a named link such as **All responses** to open that view. For a LaTeX, Quarto, R Markdown or Word paper,
Pipeline reads the status from the attached folder.

| Section | What it shows |
| --- | --- |
| Status line | The paper's main file, when it was last built, its pages and words, and how many references are undefined and how many numbers need checking. Each count opens **Checks**. A Quarto or R Markdown paper was last rendered; a Word paper was last saved, by whom, as its document properties say. Without a paper, the main document and when it was saved. The menu beside it reads, edits, or compares the document |
| **Needs you** | Blockers, proposed decisions, and open action items after the next step. **Show more** lists every item with a search, including items set aside for later |
| **Pick up** | Return to a conversation, a saved version, your last place in the code or paper, or another saved document. **Show more** expands a mixed list in place. **All conversations** opens the project’s conversations |
| **Paper** | The paper's sections, those with open items first. Open a section at its first line, or at the start of the document for Word. Each lists its changes and open items, such as a table behind its code |
| **Tables and figures** | Shown while one needs a look. Those come first, each with its state and the script line that writes it |
| **Checks** | Shown while a check needs a look. Those come first, then the checks that hold |
| **Responses** | Shown while a referee comment has no reply. Those come first, then the rest |
| **Theory** | For a paper with theorems, lemmas, propositions, or assumptions: results, with proofs to reread first. **Open theory** opens the full theory view, with **Trace dependencies** and **Ask which steps depend on it** |
| **Since your last visit** | Changes by coauthor, section, table or figure, including commits waiting to merge. **Show more** lists each change, who made it, and **Summarize in a paragraph**. For Word papers, Pipeline uses the authors recorded for tracked changes and comments |
| Footer | Version control in plain words, such as **All changes saved to version history** or **3 changes not yet saved**, and whether the shared copy has new commits. Choose it to open **Changes → Your changes**. **Check GitHub for updates** checks the remote. **Builds and reviews** and **Action items** sit beside it |

Use an attention item's menu to **Pin for today** or choose **Later · 24 hours**.
A deferred item returns after 24 hours or when its source revision changes.
Blockers cannot be deferred. Ordinary uncommitted work stays in the footer.

A project saved with an Overview layout from an earlier version opens this
page too.

**Project context** holds the notes that describe the project, in the same list
as the Notes view. **In context** shows them together. The other filters keep
other notes within reach without losing unsaved edits. **Add to project
context** in a note's menu chooses what it holds.
**Hide from the assistant** keeps a note out of conversations. **Remember this
decision**, in an answer's **More** menu, lets you edit a proposed note before
saving it. The note ends with the name of the conversation it came from.

**Builds and reviews → Sources and freshness** explains scope, last load time,
partial results, and unavailable sources, with independent refresh buttons.
Build results belong to the document recorded in their receipt. Review coverage
uses matching content identity, not import dates. Local Git checks never fetch
from a remote; use **Check GitHub for updates** in the footer to check it.

In the full list, **What changed** lists each change with the lines Git counted and what follows
from it. A changed script names the tables and figures it writes, which are now
behind it; a rewritten table names any number in the text that no longer
matches. Commits waiting on the remote branch come first, with **Compare in
version control**. **Summarize in a paragraph** starts a conversation with the
changes as an unsent draft, asking for a summary that cites its sources; nothing
is sent until you send it. Without Git, the list shows the folder's changed
files instead.

**Theory** reads statements from the paper's theorem environments, including
ones defined with `\newtheorem`. A proof belongs to the statement its title or
the heading above it names, or else to the statement before it. Under a heading
that names none, a proof is left out. A statement uses another when it or its
proof cites that one's label. In **Trace dependencies**, choose an assumption or
definition to see a shortest chain of citations to each result that depends
on it. Choose a chain to open the result. The chains describe the saved
source. If an assumption changed, the card still suggests rereading the
affected proofs, even those marked **Proof edited**. You decide whether the
edits address the change.

**Mark seen**, or **Mark these changes seen** in the full list, advances the
activity baseline. Uncommitted work from before then is not listed again until
you change it. Returning to a project or leaving it open does not
acknowledge changes.

A commit counts from when it reached your computer, not from its own date. A
coauthor's commit made before your last visit and pulled after it is listed as
new. Names come through the repository's `.mailmap`, so a coauthor who commits
from two addresses appears once. Commits waiting on the remote that you pushed
from another computer are listed as yours.

Files and the Editor share unsaved source text for the same file and working copy.
Saved snapshots and isolated edit copies stay separate. In the Editor, choose
**Show review findings** to keep feedback visible; select source text
and choose **Ask about selected source** to carry that passage to a conversation.

### What Pipeline reads from the folder

Pipeline reads the paper and the code in the attached folder to work out how
they fit together. Nothing is run, no model is called, and nothing in the
folder is changed. You don't enter any of it.

- **The paper** is the main file and the files it includes. Pipeline reads
  its sections, labels, references, tables, figures, and notes such as `TODO`.
  When the project has a saved build, its main file is the paper, in any format.
  Otherwise Pipeline takes a LaTeX paper first, then a Quarto or R Markdown
  paper, then a Word document. Among LaTeX papers, letters, responses to
  referees, and files in folders such as `archive` or `old` come last. Then a
  main file near the top of the folder comes first, by a name such as `main` or
  `paper` and by its length with the files it includes. Among Word documents, a
  name such as `paper`, `manuscript`, `main`, or `draft` comes first, then the
  one changed last.
  - **LaTeX:** the files the main file includes with `\input`, `\include`, or
    `\subfile`, or through a macro of the paper that stands for one of these.
    Text in a `comment` environment or after `\iffalse` is left out.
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
| **Not compared** | Pipeline can't tell whether the file is current, or which file the paper shows. The file's times don't say, some of the folder was not read, or a Word picture is stored at another size or in another format than its file |

A table or figure made by a chunk is as new as the paper's last render. It is
behind when the paper or the data its code reads changed after that render.

Pipeline compares times, not contents: when each file last changed on this
computer. A script you pull from a coauthor puts the tables you made before the
pull behind. A script that changed without changing its results also puts its
tables and figures behind, until you run it again.

A new clone, a switch of branches, and a discarded edit give files new times
though nothing in them changed, so Pipeline also asks Git. A table committed
together with its script, or on top of it, is **Current** until the script
changes again. After a new clone, a table that was not is **Not compared**,
because Git keeps no record of a run that gave the same result. So are files
from a downloaded archive that all have one time.

Pipeline does not follow notebooks or paths a script builds while it runs.
**Map coverage**, under each list, says what was read.

**Numbers in the text.** Pipeline remembers the last few versions of each
generated table. A number in the paper's text that equals a table cell is tied
to that cell, whether it is typed as text or as mathematics, as in `$-0.062$`.
If the cell later changes and the text does not, the number appears under
**Numbers that match a cell** for that table, with the cell's new value.
When panels repeat a row's name, the row is named with its panel. Choose **Dismiss** when the match was a coincidence. These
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
command. The map also tries to match its destination to a file, with the
extension the command adds when you leave it out.

Choose a check to see each file and line behind it. Choose a file's name to
open it there, or **Show** to open the table or figure.

`pipeline-cli project checks` runs the same checks from a terminal or a CI job;
see [Check a project folder](cli.md#check-a-project-folder).

**List of tables and programs**, the last row under **Replication package**,
is the table a replication README carries, filled in from the paper and the
code. Choose it to see the table; **Copy as Markdown** copies it. A dash, or a
blank in the copied table, means no script was found that writes the file.

To watch a check, point to it and choose the eye. When a watched check stops
holding, the Checks view and the Overview say so, with when it changed, until
you choose **Got it**. Watched checks are kept on this computer.

**Slides** holds each slide deck's tables and figures against the paper's. It
flags a slide that shows a stale table or figure or a file missing from the
folder. It also flags another version of a file the paper shows, such as
`fig1_v2.pdf` where the paper shows `fig1.pdf`.

**How Pipeline reads this folder** shows which files it took as the paper,
slides, code, outputs, and data. Beside it,
**Write a map for coding assistants** shows a short block for `AGENTS.md`,
which Claude Code, Codex, and similar assistants read first. The block names
the paper, the code, how to build, and which script writes each table and
figure. Nothing is
written until you choose **Write to AGENTS.md**. The block sits between marker
comments; writing it again replaces only that block. **Copy instead** copies
it.

**Research checks** compares the citation keys in your LaTeX, Quarto, or
Markdown files with your bibliographies. The row shows the last result.
**Check saved files now** checks again, and **Check settings** opens
**Project settings**, where you choose the files and see past results.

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
**Guided tasks** starts a guided task's instructions. A question opens as a draft in a
new conversation; nothing is sent until you send it.

### Project settings

Open **Project settings** from the settings button on **Overview**, or from
the project's name in the sidebar or desk toolbar. It is one page with three
tabs. **General** holds the project's settings in this order:

- **Assistants** sets whether assistants may change files, field and conventions, and use of About
  you for every conversation in the project. See
  [Set assistant instructions](#set-assistant-instructions).
- **Documents** has **Add document** and **Import LaTeX folder**, also under
  **Add** on **Overview**, and selects an optional main paper and reference
  version. Each document has its own current version and history in
  **Documents**. A reference version that is no longer listed with its
  document is named by the date it was saved.
- **Folder and exclusions** has **Attach folder**, **Refresh file list**,
  **Check for changes every 30 seconds**, and
  **Folders and files to leave out**. **Refresh file list** reads every file.
  The 30-second check, and the check when you return to Pipeline, compare each
  file's size and modified time. Online-only files from Dropbox, iCloud, or
  OneDrive are listed but not downloaded.
- **Version control** connects the folder to a remote and shows its status.
  See [Version control status](#version-control-status).
- **Snapshots** saves named versions of the project, and **Citation check**
  sets up the check of your citation keys. See
  [Snapshots and the citation check](#snapshots-and-the-citation-check).
- **Earlier records** appears in a project that has some. See
  [Earlier records](#earlier-records).

**Commands** and **Sharing** are covered under
[Command settings](analysis-and-writing.md#command-settings) and
[Share project](#share-project).

An older project with no folder and no paper has a shorter Overview: the
project context, conversations, anything that needs you, and **Add** to import a document or
attach a folder. Narrow windows, enlarged text, and long notes can scroll so
content stays readable.

### Earlier records

Earlier versions of Pipeline had separate views for theory notes, experiments,
literature notes, claims and evidence, decisions, symbols, datasets, tables
and figures, and other structured records. Those views are gone, but their
records stay in Pipeline, in backups, and in project packages.

**Earlier records** in **Project settings** lists what the project holds.
Choose **Export as Markdown…** and pick a folder, such as the project folder.
Pipeline writes a new **Earlier research records** folder there, with
a `README.md` and one Markdown file per kind of record. Exporting again writes
a second folder and never replaces files.

Abandoned theory approaches, with the reason you gave, become accepted
decision notes in the project context, so the assistant still knows what didn't
work. This happens by itself when Pipeline starts. Decisions were already
saved as notes.

### Version control status

When the folder is in a Git repository, **Version control** in
**Project settings** shows the branch, uncommitted files, merge conflicts,
and recent commits. It also shows how far you are ahead of or behind the
remote. Pipeline reads this from your local copy. The Overview footer says the
same in plain words.

**Check GitHub for updates** runs `git fetch` with your own Git credentials,
only when you choose it. For other hosts, the button names the host. It
updates what Pipeline knows about the remote and leaves your files and
branches as they are. It ignores the folder's own Git settings, as described
under [Version control](analysis-and-writing.md#version-control), where you can
also commit, push, and pull.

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
see two files, and **Hide file list** for more room. Command/Ctrl+W closes the
open file's tab. When no tab is open, it closes the window. Closing the window quits
Pipeline unless **Keep running when the window closes** is on under
[Automations](automations.md#keep-pipeline-running), so this key asks before it quits. A file link can point to a
line, heading, or PDF page. Conversation links open in **Artifacts**.

Drag the file list's right edge to resize it. Its width is remembered for this
workspace. In a narrow pane, **Files** shows the searchable list whenever no
file is open. Once you open a file, **Show file list** opens the list over the
editor. Choosing another file dismisses it. Widening the pane restores your
usual file list layout.
The conversation starts narrower, and you can resize it or choose **Project
only** from the layout menu when you need the full editor width.

The **+** button offers **New file…**, **New folder…**, and **Add files…**, which
act on the folder you selected. You can also drop files from your desktop onto
the list. Right-click an item, or use the **…** button on its row, to open it
to the side or in another program, **Ask** about it, or **Add to
Documents**. The same menu copies its path and offers **Rename…**, **Move…**,
and **Move to Trash…** (**Move to Recycle Bin…** on Windows). Right-click a folder or an empty part of the list to create
or add files there. Right-click a tab to close it, the other tabs, or the tabs
to its right, or to go to the **Previous file** or **Next file** you visited.
Control+Command+Left and Control+Command+Right on a Mac, or Alt+Left and
Alt+Right on Windows and Linux, do the same from anywhere in **Files** except a
text field. A rename or move offers **Undo**, and open tabs and unsaved
drafts follow the file. Items go to your computer's Trash and are never
deleted permanently. On Windows, a network or removable drive has no Recycle
Bin, so Pipeline says so and leaves the item in place. **Add to Documents** copies a file into [Saved versions](analysis-and-writing.md#documents-and-versions), where you can keep notes on it. File
changes wait while an answer is running.

For a file larger than 64 KiB, **Ask** adds its path, size, and
modification time without reading the whole file. Select a passage to include
its contents in the conversation.

For a Stata or Parquet file, **Ask** adds the file's dictionary
instead: its variables, their labels and types, and the number of rows. When an
assistant reads such a file with its project file tool, it gets the same
dictionary. Neither includes any rows, so a file of any size works.

Files opens these types:

| Type | What you see |
| --- | --- |
| PDF | The PDF reader |
| PNG, JPEG, GIF, WebP, BMP, AVIF, SVG | The image with zoom and its size. **More actions** has **Rotate clockwise**, which changes only the view |
| TIFF | The first page, reduced if it is very large |
| Excel (.xlsx, .xlsm) | A table, 200 rows at a time, with a sheet menu |
| CSV and TSV | A table of the first 100 rows, exactly as written in the file. A CSV file may separate its columns with commas, semicolons, or tabs. **Show more** adds the next 100. Large files open at once, and the row total appears once you reach the end |
| Stata (.dta) | The number of observations and variables, the dataset's label, and when it was saved. **Variables** lists each variable's name, label, type, display format, and value labels. **Rows** shows the first 100 rows, with **Show more**. Cells show their value labels, dates show as dates, such as `01jan2020`, and missing values show their code, such as `.a`. A long string (`strL`) shows as **Clipped**. Large files open at once |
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
far. **Show more** extends that sample. **Reset** restores the file order.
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
worksheet was removed, Pipeline opens the first one. **Retry** reads a table
again when it couldn't be read, and plays an audio or video file again when it
fails.

Every open file has these in its **…** menu, along with **Reload**. Pipeline
will not open a program or script with **Open externally**.
On a Mac, that includes Python files. On an exFAT drive or a network
share, which can't mark a file as a program, Pipeline reads the start of the
file instead, and also won't open a file with no extension. A file in an edit
conversation's copy opens externally as a read-only snapshot, because the
conversation can still change the copy. Edit it in Pipeline instead, or use
**Show in folder**.

The editor handles LaTeX, BibTeX, Markdown, Stata, Python, R, Julia, MATLAB,
and other common languages. To color a file as another language, choose it under
**Language** in the **…** menu, which also has **Wrap lines**. Markdown has **Source** and **Preview** views, and
notebooks and HTML have their own view beside **Source**. LaTeX completion
suggests labels and citation keys.

In **Files** or **Editor**, right-click a LaTeX reference, citation key,
included filename, or Quarto identifier. **Preview reference** (Alt+F12)
shows the source in place. **Go to definition** (F12) opens the target.
**Find uses** (Shift+F12) lists the passages that refer to it. The **…** menu
has the same three for the reference at the caret. Choose a path to open that
passage. Control+Command+Left on a Mac, or Alt+Left on Windows and Linux,
returns to your selection.

Check **Manuscript** in the preview if the project contains several papers.
Pipeline reads the selected file, its includes and bibliographies, and the
current source, using drafts from the same working copy. It lists duplicate
definitions separately. Expand **Partial index** to see missing files,
unresolved commands, or reading limits. Navigation reads literal references
without running TeX, a model, or code in the document. The PDF beside the
source shows which build produced it.

**Save** and **Discard draft…** appear once you change a file. You can also press
Command/Ctrl+S to save. **Changes** lists the lines your draft removes and adds,
marked **−** and **+**, with the lines around them. Unsaved drafts survive
closing a tab. Pipeline watches open files while **Files** is showing. A file
with no unsaved changes updates by itself. If you have a draft, Pipeline tells
you, and you can choose **Compare with current file** or **Reload**. If the file
was moved or deleted, choose **Save as a new file…** to keep your draft under
its old name or another one, or **Discard draft…**. Select text and choose
**Ask** to ask the assistant.

You can read PDF, image, audio, and video files of any practical size, and edit
text files up to 2 MB. Larger text files open read-only, with **Show more**.
Files that aren't UTF-8 also open read-only. Files added with **Add files…** can
be up to 32 MB.

### PDFs

The PDF reader has search, an outline, thumbnails, and zoom. **Rotate
clockwise** and **Select region** are under **More actions**, as is **Show pages
as images** for an imported paper. The reader loads pages as you reach them, so
large PDFs open quickly. In imported papers, you can save quotations and page
regions, tied to the version you read. In **Files**,
select text in a PDF and choose **Ask**. When a manuscript build has SyncTeX data, double-click its PDF to
jump to the matching source line.

When you compare two PDFs, they can scroll together or separately.
**Find changed pages** compares pages with the same number, so an inserted
page shifts every comparison after it. The reader opens PDFs up to 5,000
pages.

## Notes

**Notes** holds questions, assumptions, decisions, next steps, notation, and
handoffs. The Notes view and the project's context, opened with **Edit**
beside the research question on the Overview, show the same list with the
same controls. Search the notes, or choose **Current**, **Suggested**,
**All**, or **No longer current**. The project's context also has
**In context**. A note you add with **Add note** is saved at once. A note the
assistant suggests waits for **Accept** or **Decline**. Choose **Edit** to
change a saved note. If a filter hides your edit, use **Clear filters** to
find it again.

Open **Note actions** or right-click a saved note. **Add to project
context** makes it part of the project's context. **Hide from the assistant** keeps it out of future
conversations. If a note no longer holds, choose **Mark no longer current**.
**Make current again** brings it back. Keep
anything you would once have recorded as a theory note, a decision, or
notation here.

### Action items

**Action items** is the project's to-do list. Choose **Add action item**,
describe the task and choose **Save action item**. **Cancel** discards the
draft, including any intended outputs and checks. **Start an edit** opens
[Assistant edits](analysis-and-writing.md#assistant-edits) for that item.

## Back up and share

For ongoing use across your own computers, configure
[Dropbox sync](settings.md#dropbox-sync). It shares project records, saved
documents, notes, conversations, and window layouts while each computer
keeps its own live database. Editable source folders and datasets use normal
Dropbox file sync; attach the local project copy on each computer. Competing
record edits are retained for review in **Settings → Data and storage**.

Pipeline has two export formats. Each shows a preview before you save.
Exports are copies, so export again to pass on later changes.

| | Research backup (`.pwrx`) | Shared project (`.pwex`) |
| --- | --- | --- |
| Use it to | Restore all your projects and conversations | Send selected research to a coauthor |
| Find it in | **Settings → Data and storage** | **Project settings → Sharing** |
| Includes | Every project and conversation, notes, documents, imported data, assistant profiles, and [About you](settings.md#about-you) | The records you select and everything they refer to |
| Leaves out | Project folders, reviews, automations, Trash, and sign-ins | Conversations, sign-ins, command settings, assistant profiles, About you, and raw data |
| Largest size | 2 GB | 2 GB |

Commands from any import need your approval before they run. Keep separate
backups of your project folders and datasets.

### Research backup

Open **Settings → Data and storage** and choose **Back up research data…**.

A backup includes conversation working files and private project edit copies,
including changes that have not yet been captured. For conversations without a
project folder, it leaves out links, special files, unreadable files, and files
too large for a backup.

A backup also leaves out files whose names Windows can't use, such as a name
with a colon or a question mark, and files whose names differ from another
file only by letter case. When the backup finishes, Pipeline lists what it left
out and why:

- **Files in a conversation:** ask the assistant in that conversation to rename
  them, then back up again.
- **Files in a document you added as a folder:** the rest of the document still
  opens after a restore. A document that loses every file shows as unavailable.
  Keep your own copies. If nothing in the folder has changed since, adding it
  again after the restore brings the files back. If anything has changed, only
  the newly added copy is complete.
- **A finished edit whose copy holds such a file:** the copy is left out. This
  includes an edit where you accepted only some of the files. What you accepted,
  the history, and **Undo** stay in the backup. Changes you didn't accept are
  there only in the history, and files the assistant wrote after the last check
  for changes are not in the backup.

An unfinished edit whose copy holds such a file stops the backup, because a
missing file would look like one the edit deleted. The message names the
project, the edit, and the file. Rename the file in your project folder, accept
or discard the edit under **Changes → Assistant edits**, then back up again. If
the project is in **Trash**, restore it first. An
unreadable, changing, or oversized edit copy also stops the backup, so its work
is not lost silently.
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

A backup restores only into an empty research data folder, one with no
projects, conversations (including deleted ones), saved settings, or files in
Trash under **Disk use**:

1. Choose an empty folder under
   [Research data folder](settings.md#research-data-folder) and restart.
2. In **Settings → Data and storage**, choose **Restore research backup…**.
3. Under **Choose project folders**, point each project to its folder.
4. Sign in again, and approve and test your commands.

If you chose a different folder for a project, open **Verify the new folder**
on an accepted or interrupted edit. Check the folder and the list of affected
files, then choose **Confirm and verify folder**. Pipeline checks the files
without changing them. If they match the saved edit, you can use **Undo** or
recover the interrupted edit.

### Share project

To export, open **Project settings → Sharing** and tick what to
include: **Notes and sources**, **Papers and reviews**, **Results**, and
**Edits**. To pick single kinds, such as **Research notes** or
**All completed runs**, open **Choose individual items**. Completed runs are
left out until you tick them. Pipeline adds anything those items refer to.
**Paper files** sends each paper's own file, so your coauthor can open its
pages and start a Review. Files over 64 MB stop the export; turn off
**Paper files** to send extracted text only. Choose **Preview package**, then
**Export package…**. Raw data files stay out of a package.

To import, choose **Inspect package…**, then
**Into a new separate project** or **Merge into this project**. If this
project imported a package from the same sender project before,
**Merge into this project** is the default, so a round trip updates your copy
instead of making a second one. That includes a package sent from another of
the sender's computers. Otherwise a new project is the default. For a
new project, choose **Choose project folder…** to select a folder on this
computer that no other project uses. After the import, choose
**Open “name”** to go to the new project. If you use Dropbox sync, import the
package on one computer only, and sync brings the project to the others.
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
version and lists it by name under **Import conflicts awaiting review**. That
happens when you changed the item yourself, when no shared version is known
yet, as with the first package back from a coauthor, and always for papers,
sources, command runs, claims, and evidence. Each question says which case
applies, and an incoming copy older than the one you last received from that
sender is marked as older. **Compare** shows the fields that differ, side by
side. Choose **Keep mine** or **Use theirs**; using an older copy asks
you to confirm first. Papers, sources, command runs, claims, and evidence
can't be replaced, so they offer only **Keep mine**. Earlier decisions are
folded away under **Earlier import decisions**. A later package closes the
question if both sides now agree. If it changes the choice, review the new
comparison before deciding.

**Create a workflow from saved research steps**, on the same page, turns
completed action items into a draft workflow. Choose **Draft workflow**, then
**Save draft…**, and open the file in the workflow designer.

### Research workflow tools

**Project settings → Documents** separates the primary manuscript from its
historical reference version. New captures update the primary document without
advancing the reference. Builds, reviews, working edits, and submissions retain
their own version identities.

In **Editor**, select source text and choose **Ask about selected source** to add
that exact selection to an unsent conversation. Source chips can be inspected,
reclassified, or removed. Unsaved selections are labeled as drafts. In
**Responses**, create a linked action item, inspect proposed edits and check receipts,
and draft a reply from an accepted change. Accepting an edit does not resolve
the original objection automatically.

In **Files**, open a supported script and choose **Run options → Run settings…**
to review the program, arguments, inputs, and expected outputs. **New command**
adds another one. **Run** uses the saved command and keeps its
review and test requirements. When several commands run the same script,
**Run** uses the one you tested last. **Save and run** saves your changes first
and stops if the save fails. Press Command-Shift-Enter on a Mac or Ctrl-Shift-Enter on Windows or
Linux to run the script. Choose **Detect installed tools** to pick a program.
Add any suggested output paths you want to keep, then check the list. Pipeline
can suggest literal paths in commands such as `savefig` and `graph export`.
Add paths constructed from variables yourself.

Starting a run, or choosing its status beside the file tabs, opens **Output**
below the editor. Drag the divider to resize it, switch between standard output
and errors, or inspect earlier runs of the same command. **Stop run** requests
cancellation; collapsing or closing output leaves the run running. **Refresh**
and **Retry** reload unavailable output. Command details show the working folder,
exit status, input comparisons, and saved outputs. Input comparisons cover
declared dependencies only. The project-wide command settings remain available
from the project views menu.

**Plots** shows saved PNG, JPEG, WebP, GIF, and PDF outputs up to 32 MiB each.
Choose an earlier run to inspect its figures or use **Compare with…** to put
two figures side by side; **No comparison** in the same menu shows one again.
**Enlarge plots** gives them more room.
**Export copy…** saves the selected figure. The preview uses the copy saved
with the run, even if the file has since changed.
A Python traceback can take you to the matching line in the script. For Stata,
keep the batch log among the expected outputs. Open **Stata batch log** to
read it. A link appears when the failed command matches a single line in the
do-file. Check the source if you have edited it since the run.

### Explore Python and Stata scripts

For a quick check, open a Python script or Stata do-file in **Files**. The
commands under **Run options** use the text in the editor, including unsaved changes.

- **Run selection / line** runs the selected text, or the command at the cursor
  when nothing is selected, including the lines it continues on. Press
  Command-Enter on a Mac or Ctrl-Enter elsewhere.
- **Run cell** runs the block around the cursor. Mark the start of a cell with
  `# %%` in Python or `* %%` or `// %%` in Stata. Shift-Enter runs the cell.
  Without markers, the cell spans the entire file.
- **Run clean** runs the whole editor in a fresh interpreter and closes it.

Review the code and interpreter before starting. These commands run with your
access to files and the network. Only run code you trust. Once Python or Stata
has started, further selections and cells in the same language share its
variables and run immediately. **More → Restart and rerun…** lets you review the
selected command and run it again from a fresh start.

The results bar below the editor appears once a command has run. While a
command runs it says **Running…**. In Python, **Stop** ends the command and
keeps the variables. If Python doesn't respond within five seconds, it stops too.
Stata can't keep its data when a command is stopped, so **Stop** also stops Stata.
Between commands the bar says **Variables kept from the last run**. **More →
Start fresh** discards the variables, so the next command starts anew. **More →
Earlier commands** opens the result of an earlier command, and **Clear results**
empties that list. While Python or Stata waits for its next
command, saved commands, builds, conversations, and assistant edits in the
project can run as usual; only a command that is still running holds them back.
Python and Stata stay open for up to two hours, and a command can run for ten
minutes. Pipeline stops them if the log exceeds 64 MiB.

**Automatic Python 3** uses the first `python3` on your `PATH`, as a terminal
does. Choose a Python installation with Matplotlib to see plots from `plt.show()`
and open figures. In Stata, leave the graphs in memory. Pipeline previews up to
six figures per command within a 12 MiB limit. Use **Earlier commands** to
compare figures or inspect the code. Interactive results stay in the current
view. Use **Run** with declared inputs and outputs when you need a saved record.

Use the outline to jump to a definition or press F12 on a name. In **Tools**,
choose a Stata or Parquet file under **Variable dictionary** or enter its
project path. **Complete** suggests variable and local names. Choose the issue
count to move between warnings and errors. **Format** adjusts spacing in
simple assignments and adds a final newline. You can undo it before saving.

**Project settings → Version control** connects an existing source folder through one active
transport. Version control can clone into an empty attached folder, add a remote
without replacing another, choose the branch on the remote, fetch, compare, pull,
and publish. The remote and its branch apply only to the branch you chose them
on, and each branch keeps its own. Other branches use the
remote they already follow and publish under their own names. A new branch
follows no remote. If the repository has only one, the branch publishes there.
If it has several, the page shows **No remote chosen**, and Pipeline publishes
nothing until you choose one with **Choose remote**, or later with **Remotes…**
in the **…** menu. Pipeline won't publish a branch
to a remote branch with another name unless you choose that branch there. If you
change the remote or remote branch of the branch you connected, or the connected remote's address, reconnect before you pull or
publish.

- **Overleaf:** use an eligible Overleaf plan and native Git credentials with
  username `git`. Select the remote's existing `main` or `master` branch.
  Comments and tracked changes do not round-trip completely through Git.
- **Dropbox:** use a folder managed by the Dropbox desktop application. Keep
  files available offline. Pipeline observes local bytes; it cannot establish
  cloud upload completion. New task copies live in private app storage.
  Legacy `.pipeline-tasks` folders must be cleared or moved before connecting.
- **GitHub:** **Pull requests and checks…** in the **…** menu uses an
  installed, signed-in `gh` CLI. It lists pull requests and check results for
  the selected commit, adds conversation comments or issues as action items, and
  prepares a draft pull request. Creating
  the draft is a separate publication action and requires the exact branch
  commit to exist on GitHub. CI artifacts remain on GitHub until opened there.

The **Citations** tab beside the Editor's source indexes selected BibTeX or CSL
JSON files, searches by author, title, or key, inserts a citation at the editor
selection, and checks LaTeX citation commands, and in Quarto and Markdown files
citations such as `[@key]`, for missing keys. An entry that can't be read is left
out and listed with its line. Bibliography files remain the source of your
references. **Import references from Zotero** reads a
collection from the Zotero app on this computer. Choose the references, then
choose **Add selected to** your `.bib` file. They go at the end of the file.
References that are already there are skipped, and nothing else in the file
changes. Attachments aren't downloaded.

### Snapshots and the citation check

**Snapshots** in **Project settings** saves a named version of the project, such
as a journal submission. Under **New snapshot**, choose saved files, document
versions, and evidence, then edit the handoff note. **Show saved snapshots**
lists the ones you have. Read a snapshot's file list before exporting it as an
ordinary ZIP containing documents, evidence, a README, and hashes.
Later edits do not change a snapshot. Source-tree document references require
selecting their source files separately; unsaved buffers are excluded.

**Citation check** is off by default. Choose a TeX file and its bibliographies,
and turn on **Check after saving one of these files in Pipeline**. Changes settle
for 500 ms and matching inputs reuse their receipt. Failures appear in
Attention; routine success stays in history. Opening a project launches
nothing. Builds, analyses, and model reviews keep their existing manual launch
and cancellation controls.

### Trash

To free space, open **Settings → Data and storage**, then
**Disk use**, and choose **Show disk use**. Select categories, choose
**Preview deletion**, then **Move to Trash**. Reviews have their own
cleanup, described in [Settings](settings.md#storage-and-cleanup). Cleanup offers only files
nothing refers to, such as finished run files. Copies of papers sent to
Review are counted under **Review input copies** and always kept; a copy left
by a send that didn't finish can be cleaned up. **Restore** brings items back
until you choose **Empty Trash**, which deletes them permanently. A folder with
too many items to count shows its size as "at least" that amount.
