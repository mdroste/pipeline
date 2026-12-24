# Models

Pipeline sends your prompts to an AI provider that you connect. Set up at
least one connection under **Settings → Models**, or in the first step of the
[Get started guide](settings.md#startup).

## Choose a connection

| Connection | What you need | Conversations | Reviews | Web search in reviews |
| --- | --- | --- | --- | --- |
| ChatGPT | A ChatGPT plan and the [Codex](https://github.com/openai/codex) command-line tool | Yes | Yes | Yes |
| Claude Code | A Claude Pro, Max, Ultra, Team, or Enterprise plan and [Claude Code](https://code.claude.com/docs/en/setup) | Yes | Yes | Yes |
| Claude Code (API) | Claude Code signed in to an Anthropic Console account | Yes | Yes | Yes |
| OpenAI API | An OpenAI API key | Yes | Yes | Yes |
| Anthropic API | An Anthropic API key | Yes | Yes | Yes |
| Google Gemini API | A Gemini API key | Yes | Yes | Yes |
| Local or custom server | The address of an OpenAI-compatible server | Yes | Yes | Yes |

Every conversation connection can use web search with a model that supports
tool calls. Turn on **Web search** in
**Assistant settings → Manage assistant profiles… → Access & inheritance**. The table’s last
column applies to reviews, where you enable search on individual steps.

Each conversation remembers its provider. New conversations start on your
[default model](settings.md#default-model), or on ChatGPT until you choose one.
Switching providers gives the next provider recent conversation history. Automations use the conversation’s provider and saved model unless
a step selects another model.

In a conversation, open the model picker beside the message field. Choose a
connection from the dropdown at the top, then select a model. Longer lists
include **Search models**. Point to a model or use the arrow keys to read its
description. Choose an effort level from **Thinking**. For ChatGPT, **Manage
usage** opens your usage in ChatGPT. For Claude, expand **Claude usage** for its
usage reports.

ChatGPT and Claude Code use your subscription. If you're signed out,
Pipeline asks you to sign in again instead of switching to an API key.

## Web search in reviews

In the **Workflow designer**, select a step and turn on **Web search**.
For a local/custom server, choose a model that can use tools.

With a ChatGPT plan, OpenAI searches the web, and each search counts toward
your plan's limits. Pipeline then reads the pages a reviewer opens. If a site
refuses, OpenAI reads the page instead.

With an OpenAI API key, OpenAI also searches the web. It charges your key about
one cent for each search. Pipeline's cost estimates and cost limits don't include
this fee.

A local or custom server searches papers through
[OpenAlex](https://openalex.org), an open index of scholarly work, not the whole
web. You don't need an account, but everyone on your network shares about 100 free
searches a day. For about 1,000 a day of your own,
[connect OpenAlex](projects.md#connect-a-calendar-or-issue-list) with a free key.
OpenAlex receives the search words, which can include terms from your paper. A
local model needs internet access for these searches.

For both, Pipeline reads the public HTML or text pages the model opens, and sends
the results and page text to the model.

Each model call can search eight times and read sixteen pages, with
1 MB of returned web content in total. Search follows the step's time limit
and stops when you cancel the step or review. Private network pages and
website sign-ins are unavailable through these review tools.

If a provider rejects a request with search enabled, for example because the
model or your organization doesn't offer web search, the step stops instead of
running without search. Choose another model or turn off **Web search** for
that step. If one search fails with an OpenAI API key or a local server, the model
is told and the step continues. Pipeline doesn't try another search service. The
run log shows search errors.
Check the cited pages before relying on a review's claims.

## Connect ChatGPT

1. Install version 0.165.0 or newer of the Codex command-line tool.
2. Open **Settings → Models → OpenAI**. Under **ChatGPT account**,
   choose **Continue with ChatGPT**. In your browser, sign in and allow Pipeline
   to use your ChatGPT plan.
3. For reviews, choose **ChatGPT account** under **Connection** on the same card.
   If OpenAI is your default provider, change **Connection** under **Default model**.
   For a conversation, choose **ChatGPT** in the conversation's model picker.

One sign-in covers both conversations and reviews. **Models** lists the models
your plan offers. **Manage usage** opens ChatGPT's settings, where you can see
how much of your plan Pipeline has used and set a limit for it. ChatGPT doesn't
tell Pipeline how much is left or when a limit resets.

Signing in shares your name, email address, and profile picture with Pipeline.
It doesn't share your ChatGPT conversations.

ChatGPT Go, Plus, Pro, and Business plans can be used in connected apps. An
administrator can turn this off for a workspace. If your account is refused, use
another account or an [API key](#add-an-api-key).

If Pipeline says it can't use your plan yet, plan use was left off when you
signed in. Choose **Turn on plan use** to change that.

The first time you start an automation, Pipeline asks whether automations may
use your plan while you're away. If you choose **Not now**, automations that need
ChatGPT stop and ask for your attention. To allow it later, open **More account
actions** (**⋯**) and choose **Allow automations**.

Pipeline keeps its own ChatGPT sign-in. Signing in with `codex login` in a
terminal doesn't connect Pipeline, so sign in inside Pipeline even if Codex
already works in your terminal. For troubleshooting reviews only, **Advanced
connection settings → Reviews connection → Terminal sign-in (older)** uses your
terminal's account instead. The terminal sign-in can read files outside a
review's selected folders, anywhere your account can, so use it only with
documents you trust.

### Change or disconnect the account

Open **More account actions** (**⋯**) on the same panel and choose **Use
another account** or **Sign out**. Accounts you've used before are listed there
too. The change applies to conversations and reviews together. Wait for running
conversations and reviews to finish first, because Pipeline can't change the
account while it's in use.

You can also disconnect Pipeline in ChatGPT under **Settings → Security and
login → Sign in with ChatGPT**.

The sign-in stays on this computer. It isn't included in backups or project
packages, and it doesn't move when you change the research data folder.

If you signed in with Pipeline 1.8.3 or earlier, sign in again. Your conversations
stay, and the next message in each one starts from Pipeline's saved history.

### Recover an interrupted review

If a ChatGPT review call is cut off, for example by a lost connection,
Pipeline may not know whether ChatGPT finished it. It doesn't resend the call,
and it won't start new ChatGPT reviews until you resolve it under **Settings →
Models → OpenAI → Reviews**:

- **Check saved result** looks up what ChatGPT recorded for that call, shows
  it, and saves a copy. The text isn't added to the interrupted review. If
  ChatGPT finished the call, this also closes the record. If the call is still
  running, check again later. **Show saved record** shows where the record is
  saved, with **Copy path** and a button that opens its folder. Reviewers that
  share one copy of a document leave nothing to check, so choose **Continue
  without it** for those.
- **Continue without it** closes the record so you can run reviews again.

The interrupted call still counts against your plan.

## Connect Claude Code

1. Install Claude Code using
   [Anthropic's instructions](https://code.claude.com/docs/en/setup).
2. In a terminal, run `claude auth login` and sign in with your Claude
   subscription account.
3. For reviews, open **Settings → Models → Anthropic** and choose
   **Claude Code · Subscription** under **Connection**. If Anthropic is your
   default provider, change **Connection** under **Default model**.
4. For a conversation, choose **Claude Code** in the conversation's model
   picker, then pick a model and a **Thinking** level.

Claude Code handles its own sign-in, and Pipeline never reads your Claude
credentials. Pipeline checks the selected billing mode before every Claude
process, including review calls, titles, and idea generation. Subscription
mode accepts only a Claude subscription. If the sign-in is missing, changed
to an API account, or cannot be verified, the request stops. Saved API keys
and API-billed backup providers cannot take over a subscription request.

Subscription use counts against your Claude plan, including any extra usage
you've turned on in your Claude account.

A Claude sign-in lasts for a limited time. From ten days before it ends,
Pipeline shows the date in a notification, on the **Anthropic** card, and on
the **Schedules** page. Run `claude auth login` again before then, or
reviews, conversations, and automations that use Claude will stop.

### Use Claude Code with API billing

Run `claude auth login --console` in a terminal to sign in to Anthropic
Console through Claude Code. Choose **Claude Code · Console billing** in the Anthropic
settings for reviews, or **Claude Code (API)** in a conversation's model
picker. On Windows, sign in inside WSL too if the conversation uses WSL.
Claude Code owns this login; Pipeline does not pass it the API key saved in
Settings. **Direct API · API key** and the **Anthropic API** conversation connection
continue to use that saved key.

This connection currently accepts the Console login that saves an API key
inside Claude Code. If the native login offers a choice, choose **Create an
API key**. Keyless Console profiles and cloud-provider logins are not yet
supported; an unrecognized login stops before a prompt is sent.

This mode bills your Console account separately from a Claude subscription.
An existing conversation keeps its saved connection even when you change the
review default. To switch billing for that conversation, change its connection
in the model picker. If Claude Code is signed into the wrong account type, sign in
again with the intended type before sending a request.

Claude Code can make multiple API calls inside one agent turn. Pipeline cannot
yet limit that loop's cost, so reviews and automations
with a dollar budget stop before starting a Claude Code API request. Use
**Direct API · API key** when you need Pipeline's estimated dollar budget. Call and
time limits still apply to native Claude Code runs.

### What Claude can do in a conversation

Claude uses the assistant instructions, selected project context, and research
tools enabled for the conversation. File, web, and command access use the same
settings as ChatGPT; see [Conversation access](#conversation-access).

On macOS, Claude uses the system command sandbox. On Linux, install
`bubblewrap` and `socat` to enable shell commands. On Windows, follow
[Claude shell on Windows](#claude-shell-on-windows).

**Claude usage** in the model picker shows saved reports for your current
account, including separate hourly and weekly windows when Claude reports
them. Each report shows its time. Reports survive app restarts. After a window
resets, Pipeline asks for a fresh report instead of displaying the old balance.
The first report arrives with a Claude reply. Other Claude sessions may have
used more since the displayed report.

Pipeline titles a new Claude conversation with one extra call to the
cheapest available model using the same billing mode, using short excerpts of the first message and
reply. Turn this off with **Name new conversations automatically** under
**Settings → Conversations**.

Each turn includes your most recent messages, up to about 20,000 words. Older
messages stay in the conversation but aren't sent.

Stopping a turn stops Claude and any research jobs it started. A turn
interrupted by quitting Pipeline stays in the history and isn't sent again.

## Conversation access

These settings apply to every conversation provider. In a conversation, open
**Assistant settings**, choose **Manage assistant profiles…**, and then choose
**Access & inheritance**. Each setting has a column for **Built-in**, **Global**,
**Project** (this project), and **This conversation**. A column overrides the
ones to its left.

**Access** below the message box sets the same choice for this conversation:
**Read only** reads, and its other choices allow edits. **Assistant settings**
shows the current access. **Assistants** in **Project settings** sets it for
the project.

| Setting | What it permits |
| --- | --- |
| **Access mode → Read only** | Read project files and explain findings. |
| **Access mode → Allow edits** | Create and edit project files using the method selected under **File changes**. |
| **File changes → Review copy** | Prepare a separate copy automatically when you send a message. Review changes before copying them into your project. |
| **File changes → Direct edits** | Edit the project directly with changes you can undo, and use configured research commands. General commands can only read project files. |
| **Internet access for commands** | Let commands reach the internet, for example to download data or install packages. |
| **Allowed command sites** | Restrict command internet access to listed domains, separated by commas. For example, `pypi.org, *.pythonhosted.org`. In ChatGPT and Claude Code conversations, blank means public internet. API and local or custom server conversations need at least one site: while **Internet access for commands** is on and this is blank, commands don't run. |
| **Web search** | Search the web and read public pages. With **Allow edits** and a project, download files into new project paths. |

The assistant checks that a file has not changed since it read it before
saving an edit. Creating a file never replaces an existing one. Changes in
the main project appear in **Assistant edits** and can be undone.

**Review copy** is the default for Edit conversations. Pipeline prepares the
copy before your message starts and keeps it for subsequent messages in the
same conversation. It collects changes when the assistant finishes or stops.
Open [Assistant edits](analysis-and-writing.md#assistant-edits) to accept or discard
them, including files created by commands. After you settle the copy, your next
message prepares a fresh one from the project. Conversation history stays available.

Copies exclude Git metadata, build output, caches, and dependency folders.
Each file must fit within 32 MB, and the copy within 256 MB and 5,000 files.
If a project cannot be copied completely, select files in **Assistant edits**,
exclude large data folders in **Project settings**, or choose **Direct edits**.
Accept or discard an existing copy before switching to direct edits.
Automations and conversations started from **Assistant edits** keep their chosen file scope.

In a ChatGPT conversation, OpenAI searches the web, and each search counts
toward your plan's limits. With an OpenAI API key, OpenAI also searches, and
charges your key about one cent for each search. Claude Code uses its own search.
Anthropic API, Gemini API, and local or custom server conversations search papers
through OpenAlex, not the whole web, as
[local servers do in reviews](#web-search-in-reviews). Read the original pages
before relying on search results.

Turning on **Web search** lets the assistant find and read public pages.
**Internet access for commands** controls command access separately.
For API and local or custom server conversations on Windows, the first networked
command after opening Pipeline asks for administrator approval for a temporary
firewall guard. Pipeline and its commands keep their ordinary permissions.
Declining approval prevents that command from running. Web search and page
reading remain available.
**Allowed command sites** applies to commands; it does not restrict web search
or page reading. Web downloads are limited to 32 MB per file. Pipeline keeps
the source URL, retrieval time, and file fingerprint with the download result.
Web page reads return up to 128 KB of text from a response of up to 2 MB.
These web tools accept public HTTP and HTTPS addresses on standard ports.

For pages that require signing in or interacting with a website, use your
browser and bring downloaded material into the project.

## Claude shell on Windows

Install [WSL2](https://learn.microsoft.com/windows/wsl/install) and set the
Linux distribution you want to use as the default. Inside that distribution,
install Python 3, `bubblewrap`, `socat`, and Claude Code. Make `claude` available
in `~/.local/bin`, `/usr/local/bin`, or `/usr/bin`. Sign in there with
`claude auth login`; this sign-in is separate from native Windows Claude Code.

Pipeline uses the default WSL2 distribution when these dependencies are ready.
It maps the project and working-copy folders into Linux and uses the same
access settings as on macOS and Linux. Windows projects must be accessible
from that distribution. Native Windows research commands in **Project settings → Commands**
continue to run on Windows. Without WSL2, Claude retains project and research
tools but has no shell.

## Provider terms

Anthropic lets a product run the unmodified Claude Code tool when:

- each user signs in and pays under their own Anthropic agreement;
- the product's developer accepts Anthropic's Commercial Terms;
- the tool and its sign-in methods are left intact; and
- the product never collects or passes on subscription credentials.

Pipeline runs the published tool and uses Anthropic's own sign-in. It accepts a
Claude subscription or a Console sign-in, and not Claude Code's other sign-in
methods. Anthropic hasn't endorsed Pipeline. See
[Anthropic's product-hosting and authentication guidance](https://code.claude.com/docs/en/legal-and-compliance#can-customers-offer-claude-code-in-their-products).

OpenAI lets free, open-source apps that run on your computer use your ChatGPT
plan through **Sign in with ChatGPT**, once you allow it. Pipeline signs in under
its own name, uses the plan only for your work in Pipeline, and keeps the sign-in
on your computer. OpenAI hasn't endorsed Pipeline. See
[OpenAI's Sign in with ChatGPT terms](https://openai.com/policies/sign-in-with-chatgpt-terms/).

## Add an API key

API keys work for conversations and reviews. The provider bills you for each call.

| Provider | Where | Field |
| --- | --- | --- |
| OpenAI | **OpenAI** card, under **Connection**, choose **OpenAI API** | **OpenAI API key** |
| Anthropic | **Anthropic** card, under **Connection**, choose **Direct API · API key** | **Claude API key** |
| Google | **Google** card | **Gemini API key** |

For your default provider, select the connection under **Default model**;
the provider card links back to that field. Enter the key, then choose **Save**.
**Get an API key** below the field opens the provider's page for creating one.
To remove a saved key, choose **Edit**, then **Remove**, and confirm with
**Remove key**. Pipeline stores keys encrypted on this
computer; see [Privacy](../PRIVACY.md). In a conversation, open the model picker
and choose **OpenAI API**, **Anthropic API**, or **Gemini API**. Review access
settings do not change an existing conversation’s connection. Gemini always uses
an API key.

Until you choose a model, a key uses the newest model in its tier that the
provider lists for that key: Sol for OpenAI, Sonnet for Anthropic, and Flash
for Gemini. The list refreshes once a day, so new releases are used without a
Pipeline update. To stay on one version, choose it under **Default model**.
Some Claude models require your organization to allow 30-day data retention; if
a request is refused for that reason, choose an earlier model.

Pipeline asks OpenAI not to save API responses to your account. OpenAI's own
data retention rules still apply.

## Use a local or custom server

Pipeline can use models that already run on your computer, or any server that
supports OpenAI-compatible chat completions. Both are on the **Local models** card
in **Settings → Models**.

### Models on this computer

**On this computer** lists the models you have downloaded with
[Ollama](https://ollama.com) and [LM Studio](https://lmstudio.ai), whether each can
use tools and read images, how much text it can read, and its size. Choose one to
use it. The model lists for conversations and reviews then include every model of
an app that is running, with the app's name when there is more than one.

- **Start Ollama** or **Start LM Studio** opens an app that isn't running.
  Pipeline never opens one on its own, and opening it loads no model. On Linux,
  start Ollama yourself. If you have LM Studio's Bionic app instead, its models
  are listed under LM Studio, and the button opens Bionic.
- **Hugging Face folder** lists GGUF models that other tools have downloaded.
  Pipeline can't run these files by itself. Import one into LM Studio to use it.
- **Context size** sets how much text the model reads at once. Without it, the app
  decides, and its own setting can be as low as 4,096 tokens, about seven pages. A
  larger size needs more memory, so go up one step at a time.

Pipeline reads the description at the start of each model file and never changes,
moves, or deletes another app's files. Looking for models sends nothing over the
internet.

With a **Context size**, Pipeline asks LM Studio to load the model with that much
room. It unloads that model after ten unused minutes, when you quit, or before it
loads another. It never unloads a model you loaded in LM Studio, and uses it with
the size you gave it there.

### How long a local review takes

A model on your computer works on one review step at a time, and the others wait
their turn. Waiting doesn't count toward a step's time limit. Steps that read the
same document follow one another, so the model reads it once instead of once for
each reviewer. vLLM and SGLang are built for several calls and get up to four at
once.

After you have used a model, **New review** shows about how long the review will
take, based on the model's own speed on your computer. It also tells you beforehand
if the document is too long for the model, or if the review may take more than two
hours. A step gets more time than your limit when its model is known to need it, up
to four hours.

Turn on **Keep this computer awake during local reviews** if a review should go on
while you're away. The screen can still turn off. Closing a laptop's lid still puts
it to sleep.

### Connect a server

For llama.cpp, vLLM, or a server on another computer, use **Connect a server** on
the same card:

1. Enter the **Server URL**, such as `http://localhost:8080/v1` for llama.cpp.
2. Add a key under **Local API key** if the server needs one. If you turned on
   authentication in LM Studio, enter its URL and key here too.
3. Choose a **Model** from the list the server reports.

A saved key belongs to its server and is never sent to another one, including the
apps on your computer. Changing the **Server URL** removes the key, so Pipeline
asks first, and you can then add a key for the new server.

### What a model can do

For a conversation, choose **Local / custom** in the model picker. Choose a
listed model or enter its name under **Model ID**. A name such as `qwen3.6` finds
the model Ollama lists as `qwen3.6:latest`.

Point to a model in the list to see what the server says about it: whether it uses
tools and reads images, how much it reads at once, and its size. **Thinking**
offers the levels the server lists. Ollama can also list models that run on
someone else's servers. Their description says that your text leaves this computer.

Reviews need a model that can use tools, because most steps open the document
themselves. If the server refuses, the step stops and says so rather than
answering without the document. If a model could have opened its document and
didn't, the report is marked **Completed with limitations** and names the step.

A review step also stops when its text is longer than the model can read at
once. A conversation leaves out older tool results and messages instead, and
keeps your question and instructions whole. Raise **Context size** for Ollama and
LM Studio. Other servers have a setting of their own. If a server reads clearly
less than Pipeline sent, Pipeline doesn't use its answer.

Calls go to the app you chose or the address you entered. They stay on your
computer only if that server runs the model on your computer. Use HTTP for a server
on this computer and HTTPS for a remote server. Model requirements are described below.

## API conversations

API conversations use your assistant instructions and recent history. They can
use enabled project, research, web search, and page-reading tools when the model
supports function calling. Paper images require a model that accepts images.

In a conversation with no project, OpenAI, Anthropic, and Gemini models can run
commands in the conversation's [private working folder](projects.md#work-with-files-outside-a-project).
**Local / custom** models get commands there once you choose **Allow edits** or
enable a tool. Until then they can chat without function calling.

Commands are included with Pipeline and work offline. They run in Bash on macOS
and Linux, and PowerShell on Windows. Pipeline restricts access to the selected
folder and a temporary folder, and limits commands to two minutes.

Linux needs `bubblewrap` and access to `/dev/fuse` for protected file access.
Some systems also require an administrator to permit user namespaces for Pipeline.
Command internet access also needs `slirp4netns`,
`iproute2`, `iptables`, and `util-linux`. Windows needs an updated Windows 11
installation with native ProcessContainer support. **Access & inheritance**
shows whether commands are available. Unsupported systems can still use
research commands configured in [Command settings](analysis-and-writing.md#command-settings).

Commands follow **Internet access for commands** and **Allowed command sites**.
API and local models need named sites when command internet access is enabled.
Direct connections outside those sites are blocked.

With **Access mode → Allow edits** and **File changes → Review copy**, commands can change
files in the automatically prepared copy. **Direct edits** uses Pipeline's
file tools for changes to the main project and lets you undo those changes.

Replies stream as they arrive; a custom server that returns a complete reply
shows it when the call finishes. Available **Thinking** choices depend on the
model. **Stop** ends the local wait and cancels running tools; the server may
still finish and charge for an accepted request. Pipeline does not resend
interrupted calls automatically.

See [Automations](automations.md) for scheduled turns and research discovery
using the same connection.

Automatic conversation titles use an extra call to the same API model. Turn
this off with **Name new conversations automatically** under **Settings →
Conversations**.

## Usage and cost

- **Subscriptions:** use counts against your plan's limits. The model picker
  shows Claude's usage reports and links to ChatGPT's usage page.
- **API keys:** the provider charges for each call. A review's preview
  estimates calls, tokens, and list-price cost. See
  [estimated use and limits](reviews.md#estimated-use-and-limits).
- **Account limits during a review:** turn on **Continue after an account usage
  limit** under **Settings → Reviews → Review models** to retry a call once
  with a backup provider you choose. Otherwise the call fails when the limit
  is reached. A Claude subscription call switches only to a ChatGPT account
  backup, never to an API key or a local server.

## If a connection fails

Each provider card in **Settings → Models** shows its status: **Connected**,
**Sign-in needed**, **API key needed**, **Problem**, or **Not checked**. The
OpenAI card's status follows the ChatGPT account. Choose **Check connection**
on the provider's card and read the message. For common problems, see
[Support](../.github/SUPPORT.md#common-problems).
