# Settings

Open **Settings** to change connections, model defaults, appearance, storage,
and notifications. Search at the top of the Settings sidebar to find a setting
by name or purpose.

Press Command+, on a Mac or Ctrl+, on Windows and Linux to open Settings. To
jump to one setting from anywhere, press Command/Ctrl+K and type its name.

| Section | What you can change |
| --- | --- |
| General | Theme, text size, spacing, editor font and wrapping, startup page, the setup guide, and the Welcome card |
| Models | Your default model, ChatGPT sign-in, Claude, API keys, and local model servers. See [Models](connections.md) |
| About you | Your background, which assistants receive in every project, your past writing, and style notes |
| Conversations | Answer bubbles, send shortcut, model settings in one menu or separate selectors, and automatic conversation titles |
| Reviews | Review models and the backup provider, calls and reviews at once, review limits, timeouts, retries, comparison with the previous report, PDF reading, your Pangram account, and review history |
| Dashboard sources | [Dashboard calendars, GitHub issues, Todoist, Trello, and OpenAlex](projects.md#connect-a-calendar-or-issue-list), project links, refresh intervals, and privacy |
| Data and storage | Research data folder, Dropbox sync, backups, disk use, cleanup, and Trash |
| Notifications | Completion, failure, and attention notices, desktop notifications, and sound |
| Advanced | Logging, research tools found on this computer, and command-line tools |
| About Pipeline | App version, updates, and licenses |

## Save changes

Assistant answers appear in softly shaded bubbles by default. Turn off
**Settings → Conversations → Show answer bubbles** for an open layout. This
preference saves on your device and applies immediately to saved and streaming
answers, including second opinions.

Most settings save as soon as you change them. API keys need **Save**,
**Cancel** discards an unsaved key, and **Remove** deletes a saved one. Your
background in **About you** needs **Save background**. A status
note appears beside each setting you change. If you leave a section with unsaved
edits, Pipeline asks **Discard unsaved changes?** first; choose **Keep editing**
to stay. Saving a preference leaves changes to other
settings in another window intact. If the local server address has changed,
reopen Settings and check the address before saving its key.

Review defaults apply to reviews you start afterward. **New review** starts
with them, including any models you set for single stages, and you can change
them there for one review. A running review keeps the settings it started
with.

Choose each conversation’s provider, model, and thinking level with the
selectors below its message box. **Assistant settings → Manage assistant
profiles… → Access** controls tools and file access, including
command setup. See
[Conversation access](connections.md#conversation-access).

## About you

**Settings → About you** holds what assistants know about you in every project.

**Background** is a short note in your own words: your field, the kind of work
you do, who you write for, and standing preferences such as spelling or
software. It can be up to 4 KiB, about 4,000 characters. Choose
**Save background** to keep it.

Pipeline sends your background with every conversation, in or outside a
project, on every connection and with every assistant profile, starting with the
conversation's next message. Reviews don't receive it. After a change, each
conversation's next message starts a new assistant session, which keeps the
conversation's history. An automation that continues a conversation stops
once, until you review the new context.

A project's [Field and conventions](projects.md#set-assistant-instructions)
adds to your background, and assistants follow the project where the two
differ. To leave your background out of one project, open **Project settings**
and turn off **Use About you in this project** under **Assistants**. To see what
an assistant receives, choose **What the assistant sees** in the conversation
menu.

**Your writing** keeps finished papers, grant proposals, and referee responses
as examples of how you write. Choose **Add paper…** and select PDF, Word, TeX,
Markdown, or text files. Pipeline copies each file and reads its text, and
holds up to 20. Set an item's title, kind, and year in its row. **Remove**
deletes Pipeline's copy and leaves your own file alone.

**Use as style example** marks a paper for assistants to learn your voice from.
New papers are marked when Pipeline can read their text. A paper without
readable text, such as a scanned PDF, can't be an example. Papers that aren't
marked stay on your computer.

**Style notes** describe how you write, in instructions an assistant can
follow: sentence length, person and tense, how you state results, how you
hedge, and words to avoid. They can be up to 4 KiB. Choose **Save style notes**
to keep them.

**Draft from my papers** asks your default model to describe your style from
the papers marked as style examples. It sends the opening of up to four of
them, about 12,000 characters each, and nothing else: no titles, background,
or project material. The draft appears below your notes and replaces nothing.
Choose **Use draft** to put it in the field, edit it if you like, and then
choose **Save style notes**, or choose **Discard**. Drafting takes one model
call on the connection new conversations use, or ChatGPT if you haven't chosen
a default model.

### How assistants use your writing

The **Writing** assistant profile uses your style notes and examples whenever you
have added some. Other profiles use them only if you turn on **Your writing**
under **Assistant settings → Manage assistant profiles… → Tools and context**. A copy
of the Writing profile has it turned on. With such a profile, **Assistant
settings** says what it's using from About you, or suggests adding some. Choose
**×** to hide the suggestion on this computer.

With Your writing, each message carries your style notes and up to three
passages of about 3,000 characters from your examples. A passage starts at a
paper's introduction when Pipeline finds one. Passages from your papers come
first, newest first. To put your grant proposals first in a project, open
**Project settings → Assistants** and choose **Grant proposals** under
**Start with**. The choice appears once a grant proposal in **Your writing** is
marked **Use as style example**. The assistant can also list
your examples and read more of one when a task calls for it. A local or custom
server receives the passages but not that reading tool.

Assistants are told to use your writing for voice, structure, and conventions
only, and never to cite it or take facts or results from it. Turning off
**Use About you in this project** leaves out your writing as well as your
background. Reviews receive your writing only with Deslopify and
[Match my writing](reviews.md#match-my-writing), and never your background.

About you is saved as plain files in the `researcher` folder inside your
[research data folder](#research-data-folder): `about.md` holds your
background, `style.md` your style notes, and `writing` your papers.
**Open folder** shows it. The folder
moves with your research data folder, and a
[research backup](projects.md#research-backup) includes it.

## Default model

**Settings → Models → Default model** sets one provider, connection, model, and
thinking level for reviews and new conversations.

Choose **Claude**, **ChatGPT**, **Gemini**, or **Local models** under
**Provider**. For Claude, **Connection** offers **Claude plan**,
**Claude Code with Console billing**, and **Anthropic API key**. ChatGPT offers
**ChatGPT plan** and **OpenAI API key**. The line below the field says who bills
an API connection. **Set up connection** opens the provider's setup.

- **New review** uses it for the whole review, including reading the PDF with your model.
  Stages with their own model under **Settings → Reviews → Review models**
  start with that model instead. See
  [Choose models for this review](reviews.md#choose-models-for-this-review).
- A new conversation copies it when it starts. Changing the default leaves
  existing conversations as they are, and you can change any conversation with
  the selectors below its message box.
- Automations keep the provider and model of the conversation they came from.

Until you choose a default, new conversations start on ChatGPT. Reviews use your
ChatGPT plan if it's connected, and Claude otherwise. To set a thinking level,
choose a model first. The connection list says what a connection that isn't
ready still needs, such as **Sign-in needed** or **API key needed**.

**Settings → Reviews → Step time limit** defaults to 45 minutes per model
call, including reading the document. Choose a limit from 10 to 120
minutes. **Reviews → PDF reading → Extraction time limit** separately
controls PDF reading, including retries, and defaults to 45 minutes. Choose
a limit from 5 to 120 minutes. Saved limits are preserved when you upgrade.

Under **Settings → Reviews → Document read limits**, set **Reads per call**
and **Reads per validation call** separately. These allowances apply to
Pipeline's reader. See [Estimated use and limits](reviews.md#estimated-use-and-limits)
for how the reader counts pages and how to check unresolved findings.

## Appearance and keyboard

By default, Pipeline follows your system theme, uses 100% text size and
comfortable spacing, and shows the editor in a 13-pixel font without
wrapping. You can also adjust the open editor or report without changing the
default.

In **General → Appearance**, use the **System**, **Light**, or
**Dark** buttons for the default colors. Choose **Custom** to show the color
scheme selector without changing your current appearance. **System**, **Light**,
and **Dark** remain at the top of the list, with custom schemes below.
**Harbor** uses cool slate and ocean blue, **Parchment** uses warm paper and
amber, and **Iris** uses violet and plum. **Grove** adds sage and forest green,
**Ember** adds warm ash and copper, and **Lagoon** adds sea glass and teal.
Every custom scheme has light and dark variants. Selecting a theme applies its mode
and palette together, including matching editor colors, and saves it on this
device. **System** follows your device’s light or dark appearance using the
original Pipeline colors.

**Spacing** adjusts the room between controls and sections. Control labels
keep the same text size in **Comfortable** and **Compact**. Use
**Interface text size** to enlarge both text and spacing.

**Typeface** chooses Inter (the default), Instrument Sans, IBM Plex Sans, or
Source Sans 3 + Source Serif 4. The Source pairing uses sans-serif text for
the interface and serif text for reports. Changes apply immediately and are
saved on this device. All four choices work offline, including italics and
their supported character sets. Code editors and mathematical notation keep
their specialized fonts.

Drag the sidebar's right edge to adjust its width. Pipeline remembers the
width you choose. Double-click the edge to restore the compact default width.
**Sidebar** chooses **Automatic**, **Expanded**, or **Icons**. **Automatic**
folds the sidebar to icons in a narrow window; the sidebar button changes it
only until the window next crosses that width.

Enter sends a message. If you prefer, choose Command+Enter on macOS or
Ctrl+Enter on Windows and Linux.

### Startup

At startup, Pipeline opens **Home** by default. Choose **General → Startup →
Show Dashboard** to start with your last [Dashboard](projects.md#dashboard) view. To reopen your last project,
conversation, or review, choose **Continue where I left off** under
**General → Startup**. With that setting, **Settings** and **Help** still return
to **Home** on the next launch. If a page could not be displayed, the next launch
opens **Home** instead of that page.
The first time you open Pipeline, a **Welcome** card shows which ways of
connecting each provider allows: your plan or an API key for ChatGPT and Claude,
and an API key only for Gemini. It also holds the
[Claude plan notice](connections.md#connect-claude-code), which you can leave for
later. **Get started** on the card opens the guide. To see the card again, choose
**General → Startup → Welcome card → Show again**.

**General → Startup → Setup guide → Open**, or **Set up Pipeline** in **Help**,
reopens the **Get started** guide. Home offers **Set up Pipeline** too, at the top while
tools that reviews need are missing and otherwise at the bottom of the page.
It has two steps, and each step's name shows when it is done.

**Connect a model** works without leaving the guide. Choose **Continue with
ChatGPT**, check a Claude Code sign-in made in Terminal with **Check again**, or
choose **Add a key** to save an API key. A saved key counts as connected only
after **Verify API keys** reaches the provider. A signed-in Claude plan shows
**Confirmation needed** until you choose **Review notice** and then
**I understand**. **Try an example first** opens the example review.

**Setup summary** shows **Model access**, **PDF reading**, and **Optional tools**
separately. **Tools ready** in the sidebar refers only to the tool check.
You can install the Full Parser in place or
open **PDF reading settings**. **Details** lists the TeX, Stata, R, Python, and other
tools that projects can run. The step ends with the example review and example
project. Apart from the ChatGPT sign-in, API keys, and the Claude plan notice,
the guide doesn't change your settings.

## Local PDF parser and graphics cards

In **Reviews → PDF reading**, install the **Full Parser** to read PDFs on
this computer. It uses PaddleOCR-VL 1.8, with PP-DocLayoutV4 to detect page
layout.

If you have 1.6, you can keep using it, choose **Uninstall**, or select **Update to 1.8.0**.
Pipeline keeps 1.6 until it verifies the new installation.

On a Mac or Linux, **Update** appears when a newer page reader is available. The
parser keeps working until you choose it. The update is about 20 MB and keeps
your model files. Pipeline reads a PDF again the next time you review it.

On supported 64-bit Windows systems, Pipeline
automatically downloads graphics card support and its recognition model after
the parser is installed. This can add up to 2 GB to the download. Existing
parser users receive the same setup after upgrading Pipeline.

**Full Parser tuning → Use graphics card** is on by default. Turn it
off before installation to use the processor. Unsupported graphics cards and
failed optional downloads leave the CPU parser installed. Settings shows the
setup result and offers **Install** or **Repair** to retry. Cancelled setup and
uninstalled graphics support stay paused until you install it again. Automatic
setup waits while reviews use the parser, and pauses if a review needs the
parser during a download. It resumes about 15 minutes later.

Graphics support is used only for the Full Parser's page recognition on Windows.
Page layout remains on the processor. PDF viewing, Poppler extraction, and cloud
models do not need it. Removing the Full Parser removes its managed graphics
runtime and models too.

## Research data folder

Pipeline keeps your research in `~/.pipeline/` unless you choose another
folder:

1. Open **Settings → Data and storage → Research data folder**.
2. Choose an existing folder set aside for Pipeline.
3. Quit and reopen Pipeline.

If the folder already holds Pipeline data, the app opens it. If it's empty,
Pipeline starts a new, separate library there. **Use default folder** switches
back to `~/.pipeline/` at the next launch. **Open current folder** shows the
folder in use.

The research data folder holds conversations, imported documents, notes,
results, reviews, annotations, saved workflows, automations, and their logs.
Your manuscripts and datasets stay in your own project folders.

Some files always stay in `~/.pipeline/` on this computer: device settings,
API keys, provider sign-ins, installed parsers and caches.

**Choosing a folder doesn't move your existing data.** To get back to earlier
work, choose the previous folder and restart. To move projects and
conversations to another computer, use Dropbox sync, a research backup, or a project package.
Reviews and automations aren't included. See
[Back up and share](projects.md#back-up-and-share).

If you moved or copied a folder, choose it here and Pipeline updates its saved
file locations when it opens. If any files didn't come across, **Disk use**
keeps every research file until they're back. Temporary command files and
database backups can still be removed.

Private edit copies keep their directory identity after a rename. After copying
the data folder to a different location, open the project's **Edits**, select
each retained edit, and choose **Recover the edit’s copy…**. Inspect its files before
accepting changes and rerun its checks. Recovered Git working copies become
ordinary isolated copies; your original repository stays unchanged. A replaced
folder at its original location cannot be recovered this way.

If a finished or discarded edit prevents a backup because its copy
contains unsupported or oversized files, choose **Delete the edit’s copy…** under
**Changes → Assistant edits**. Confirm only after saving any files you still need. This deletes that
private copy, including uncaptured files; saved snapshots and Undo remain.

Keep this live data folder local to one computer. Use **Dropbox sync** below
for ongoing sharing between computers. If the data folder goes missing, for example because an external drive is
unplugged, Pipeline shows an error. Reconnect the drive or choose another
folder, then restart.

## Dropbox sync

Use **Settings → Data and storage → Dropbox sync** on each computer:

1. Install and sign in to the Dropbox desktop app. Make the chosen folder
   available offline on each computer.
2. Enter a recognizable computer name, then choose **Enable Dropbox sync…**.
3. Select the same Dropbox folder on every computer. Pipeline creates a
   separate `Pipeline Sync` subfolder; you can select that subfolder directly.
   On a second computer, wait until Dropbox shows `Pipeline Sync` there first.
4. Wait for Dropbox to finish uploading before you switch computers.

Each computer keeps its own live research database. Pipeline exchanges verified
revisions and saved document contents through the selected folder. **Last
synced** is when Pipeline last read and wrote that folder. Check upload and
download progress in Dropbox.

Pipeline syncs when it opens, after each response, when you hide its window,
and when you quit. It also syncs every 30 seconds while its window is visible.
It waits for a pause in your typing, for an open dialog to close, and for
running responses and local research jobs to finish. You can keep working
while files are read from and written to Dropbox. The step between them, which
combines the changes, is short, and a message you send during it goes out when
it ends. **Sync now** syncs at once, and **Pause sync** pauses this computer
only.

**Your other computers** says how current each one is. **Up to date as of**
means that everything the other computer had sent by then is here. If you worked
there later than that, your newest changes haven't reached this computer yet.
Pipeline also says how many changes are still arriving, and how many of this
computer's changes the other one hadn't received when it last synced. For a
computer you no longer use, choose **Forget…**. What it sent stays.

Sync includes projects, saved documents, notes, action items, bibliography
records, [assistant locks](projects.md#files), conversation metadata, completed
conversation history, and window layouts. Locking or unlocking a file for
assistants applies on every computer. If you unlock a file on one computer and
lock it on another before they sync, it stays locked. Keep editable
source files and datasets in ordinary Dropbox project folders, separate from
`Pipeline Sync`, and attach each local copy in Project settings. Imported projects initially have no attached source folder. A project's
other folders arrive by name; choose where each one is on this computer.

Sign-ins, API keys, tool permissions, execution profiles, running jobs, provider
sessions, automations, private edit copies, unsent messages, and unsaved file
buffers stay local.

So does some research. Comments on passages and PDFs, claims and evidence,
command results and their figures, project snapshots, each project's **Field
and conventions**, assistant profiles, **About you**, and files made in a
conversation without a project are only on the computer where you made them. A
[research backup](projects.md#research-backup) includes them.

Continuing a synced conversation starts a local provider session with the saved
conversation history. Choose the local model and project permissions before
running work on another computer.

Incoming changes show a notice; reopen the project to load them. Projects and
conversations keep the date they last changed, on whichever computer that was.
**Resume where you left off** adopts another computer's open files, conversation
tabs, and window layout. File panes inside conversations, runs, and tasks stay on each
computer, and a layout too large to sync is trimmed rather than blocking sync.
**Restore previous window layout** brings back your own layout without changing
research records or local file drafts.

Changes to different records combine automatically. So do changes to different
parts of the same project, conversation, document, note, or source, such as a
note you pinned on one computer and edited on another. Project settings combine
one setting at a time. Two changes to the same part appear under **Sync
conflicts**, and so does a note accepted on one computer and edited on another.
Expand a record and compare the versions, then choose **Keep mine**, or
**Use theirs** beside a version from another computer. **Open full record**
shows the rest of a long version, and **Copy details** copies all of it. Earlier
versions remain in sync history. A choice is rejected if the record changes again before it is applied. Permanent
deletions never erase another computer's research automatically. A conversation
deleted on another computer also appears there: choose **Keep mine** to
bring it back everywhere, or **Delete here too**. To hide a project everywhere, use **Move to Trash**;
to hide a conversation, use **Archive**.

A folder removed from a project on one computer is removed on the others. If a
computer still has assistant edits to review in it, the folder stays there until
you accept or discard them, and sync says so. If two computers each added the
same folder, the project lists it twice. Remove either entry, and each computer
keeps using its own copy.

Missing files, incomplete history, and failed checksums leave affected data
pending. Retry after Dropbox finishes downloading. Do not edit or prune the
files inside `Pipeline Sync`. Saved documents and LaTeX source folders sync
file by file, up to 256 MiB per file; each revision is limited to 8 MiB. A
record that can't be copied, or a damaged file in the sync folder, is listed
under pending records while everything else keeps syncing. Each pass copies up
to 256 MiB of new files into the sync folder and reads up to 256 MiB of new
revisions. A large first upload, or joining a large library, takes several
passes. The sync folder keeps every revision. Past 100,000 revisions, a
computer forgets the older versions of records it has fully synced; they stay
in the folder for your other computers. Sync files contain readable
research and conversation text.

Sync is for your own computers. It knows computers, not people, and it carries
your whole library, so don't share its folder with a coauthor: their
projects and conversations would merge with yours on both computers. To work
with a coauthor, share the project folder through Git, or send a
[shared project](projects.md#share-project). When you choose a folder that
already holds a library, Pipeline asks before joining it.

Use the same version of Pipeline on every computer that shares a sync folder.
An older version stops with a message asking you to update Pipeline on both
computers.

If you move or rename your Dropbox folder, open **Manage sync**, choose
**Reconnect folder…**, and select its new location. Pipeline accepts the folder only if it holds this
computer's sync library. If two computers upgraded the same library before
Dropbox finished syncing, they may disagree about its identity. Once Dropbox
has caught up, choose **Reconnect folder…**. Pipeline checks for shared
history. Choose **Reconnect my library** only if you recognize the folder.

To use another Dropbox account, or if `Pipeline Sync` was deleted or belongs to
another library, open **Manage sync** and choose
**Stop syncing on this computer…**. Your projects and
conversations stay on this computer, and the folder stays in Dropbox. Then
enable sync again and choose the folder. Records that are the same on both sides
combine, and records that differ are shown for you to review.

Research backups omit the sync connection and device identity. After restoring
a backup, set up sync again and review any differences.

## Storage and cleanup

The storage report under **Data and storage → Disk use** shows what uses disk
space. Check it before you change retention or clean up. Report limits are
under **Reviews → Review history**.

Retention limits save when you press Enter or leave the field. Enter `0` for
no limit. Press Escape to restore the saved value.

The report limit keeps the newest reports. Older completed reports move to
Trash. Reports that are pinned, annotated, in a project, or not completed
never move, so they can keep History above the limit.

**Preview cleanup…** shows which reports will move to Trash. Confirm to apply
it. You can restore items from Trash, or delete them permanently once you no
longer need them.

Reports in Trash still use disk space. The figure beside the **Review history**
title shows how much, after the space reports in History use. Pipeline deletes a
report permanently once it has been in Trash for 30 days.

## Notifications

Pipeline shows notices in the app when work finishes, fails, or needs your
attention. Desktop notifications and sound are off until you turn them on.
Turning on desktop notifications asks your operating system for permission.
You can also hide notices while Pipeline is in front.

**Test completion notification** shows a sample using your current settings.
Notices never include manuscript text, prompts, account details, or private
file paths.

Notices and scheduled work need Pipeline to be running. To keep it going
after you close the window, turn on **Keep running when the window closes** on
the **Automations** page. Pipeline won't wake a sleeping computer.

## Command-line tools

Under **Advanced → Command-line tools**, choose **Install command** to
use Pipeline from a terminal or script. This optional launcher uses the installed
app's engine and PDF tools, without another download. Settings shows commands
to try it and enable `pipeline-cli` in your terminal. Add `~/.pipeline/bin` to
your user `PATH` to keep it available in future terminals.

Choose **Repair command** after moving the app if the command stops working.
**Uninstall command** removes the user launcher and keeps your data, models,
and the existing command inside the app. See [Command line](cli.md) for examples.

## Updates

An installed release checks GitHub for a newer version each time it starts, and
about once a day while it stays open. When one is available, a banner names it
and offers:

- **Install**, which downloads the update while you keep working;
- **Release notes**, which opens the release notes; and
- **Dismiss**, which hides the banner until the next version.

When the download finishes, choose **Restart now** to install the update. Pipeline
warns you first if restarting would discard unsaved changes or stop a running
review, conversation, automation, or local job. Choose **Dismiss** to keep working, and
Pipeline offers the update again the next time it starts.

On macOS, your computer may ask for an administrator password if your account
can't change the Applications folder. On Windows, a small installer window shows
its progress, and then Pipeline reopens.

If Pipeline can't install an update, the banner says why and offers **Retry**
and **Download instead**, which opens the installer for your computer in your
browser.

On macOS, if an update reports a read-only location, quit Pipeline and use Finder
to move Pipeline.app to Applications. If it's on a disk image, copy it to
Applications and eject the disk image. Reopen Pipeline from Applications and try
the update again.

To stop the checks, turn off **Check for updates automatically** under
**About Pipeline**. **Check for updates** there checks right away. Each check
sends GitHub your IP address and app version, and nothing about your research.
Copies built from source check only when you ask, and you update them by
downloading the installer.
