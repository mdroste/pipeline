# Changelog

Changes in each Pipeline release, newest first. Development before the first
public release was not tracked as a stable release series.

## 1.9.0 — 2026-12-30

- Add reference papers, appendices, scripts, or folders of code under
  **Optional documents** in **New review**. **Details** shows which steps
  can read them. Change access in the **Workflow designer**, or use
  `--attach` to supply files on the command line.
- See what each provider allows when you first open Pipeline. A **Welcome** card
  shows that ChatGPT and Claude work with your plan or an API key and Gemini with
  an API key only. **Settings → Advanced → Diagnostics → Welcome card** shows it
  again.
- Confirm a notice before Pipeline uses a Claude plan. Anthropic's terms likely
  allow this use but don't say so for Pipeline, and Anthropic can change them or
  restrict an account at any time. If you already use a Claude plan, Pipeline
  asks once when it opens; until you choose **I understand**, reviews,
  conversations, automations, and `pipeline-cli` stop before anything is sent to
  Claude. Console billing and API keys aren't affected.
- Tell why a paragraph reads as AI from what is wrong with its writing. Each
  paragraph in a **Deslopify** report now has two lines: **Reads as AI** gives
  the reader's reason, and **Sentences** says how many sentences to edit, **No
  habits found**, or **Not checked**. Reports you already have show the same.
- Open a paragraph of a **Deslopify** report in your LaTeX with **Open in
  Files**. It finds the paragraph in the project's paper, or in a file the paper
  includes, and opens that file at the line, for a review of a PDF as well as of
  LaTeX. If the text has changed since, it opens the closest paragraph and says
  so.
- See where the suggestions are in a **Deslopify** report. The table counts the
  sentences to edit in each section, and a line under it says how many
  paragraphs had their sentences checked.
- Get suggestions for the whole paper. **Deslopify** checked the sentences of
  only the first 40 paragraphs that read as AI, so a long paper had none past
  its first sections. It now checks every one, up to 300. A review of a paper
  that mostly reads as AI takes longer and uses more than it did. A report you
  already have keeps what it checked.
- Follow a reason that names another paragraph. It used to show the reader's
  own numbering, such as “P5”, and now links to that edit or names its page.
- Stop calling a paragraph AI when the reader takes it for your own. **Deslopify**
  marked some of these because their score was just over the line. New reviews
  leave them out; a report you already have keeps its verdicts.
- Find the models you already have. **Settings → Models** now lists what you
  downloaded with Ollama and LM Studio, with each model's size and whether it uses
  tools and reads images. Choose one without typing an address, start the app from
  the same place, and use models from both apps in one review.
- Run a model without another app, on a Mac with Apple silicon or on Linux.
  **Set up** downloads the engine once. It also runs the models already in LM
  Studio's folder.
- Get a model from Hugging Face. **Get a model…** searches it or takes a link,
  suggests a version that fits your computer, and can pause and resume the
  download. **Check this model** tries whether it can find a fact, use a tool,
  and keep a format.
- Keep a local model from freezing your computer. Pipeline measures a model it runs
  itself before loading it, refuses one there is no room for, and unloads it when
  other apps need the memory.
- Load an LM Studio model with room for a whole paper. **Context size** now applies
  to LM Studio too.
- Wait less for a review on a local model. Reviewers now share one reading of your
  document instead of each reading it again. In a test with ten reviewers, 85% of
  the text was reused. Steps take turns, and waiting no longer uses up their time.
- See about how long a local review will take before you start it, and whether the
  document is too long for the model. Pipeline learns the model's speed as you use
  it, and can keep your computer awake during the review.
- Choose **Ask before changes** with an API or local model. It asks before each
  command and before each change to your project's own files.
- Add to a reply while an API or local model works. **Send now** used to wait for
  the reply to end.
- Continue a long conversation with an API or local model without losing its start.
  The model summarizes the older messages when they no longer fit, and the file
  names, links, and DOIs in them are kept exactly.
- Get more from local models in conversations. They can run commands in a
  conversation with no project, small slips in a tool call are corrected, and a
  model that repeats one call is asked for its answer.
- Manage local models from the command line with `pipeline-cli models`.
- Type in long conversations without delay, and follow long answers smoothly while
  they arrive. Typing no longer redraws the conversation, and only the newest part
  of an answer is laid out again.
- Open review history faster. Pipeline reads only the reviews that changed since you
  last opened it.
- Use less memory in long conversations. Pipeline opens the newest 12 messages
  instead of 50 and shows earlier ones as you scroll up. What you are reading
  stays in place when new messages arrive.
- Download a smaller app. Installers are about 6 MB smaller on Windows, Linux,
  and Macs with Apple silicon, and about 3 MB smaller on Intel Macs.
- Free memory between reviews. The ChatGPT process for reviews stops after five
  minutes without use and starts again when needed.
- See why something failed in automations and settings, where some messages said
  only "[object Object]".
- Rerun a review that has to be planned again and see all of its usage. The planning
  calls were left out.
- Keep a review's plan when you stop it just before its first step.
- On Windows, get a message when a file can't go to the Recycle Bin. It used to be
  deleted for good.

## 1.8.5 — 2026-12-24

- Update the page reader in the **Full Parser** to llama.cpp 1.2.0, which prepares
  page images the way the model expects and no longer fails a page over one
  unreadable character. On a Mac or Linux, an installed parser keeps working until
  you choose **Update** in **Settings → Reviews → PDF extraction**. The update is
  about 20 MB and keeps your model files.
- Keep PDFs on your computer when the installed **Full Parser** is damaged or
  incomplete. **Automatic** used to send them to your model as if the parser had
  never been installed. The review now stops, and **Settings → Reviews → PDF
  extraction** shows the parser as **Damaged** with a **Repair** button.
- Show what the assistant may really do under the message box. New conversations
  could say **Work freely** or **Ask before changes** while the assistant could
  only read, until you opened **Access**.
- Put your own plans first in a project's **Next step**. It now shows a next step
  you saved and your action items, and no longer offers a note the assistant
  suggested as something to do.
- Clear a finished next step, or any saved note that no longer holds, with **Mark
  no longer current**.
- Open a finished automation in **History**, where it is listed. It used to open
  beside “No automations running.”
- See reviews waiting their turn on the **Activity** page, which the sidebar now
  marks while it is open.
- Keep a project's tabs and conversation working when one of its views can't be
  shown.
- Name the window after the report you have open, and use the same status word in
  a report as in **Review history**, such as **Finished**.
- Fix **Got it** doing nothing in the note about your ChatGPT plan when you sign
  in from **Get started**. Questions and notifications that appear over other
  windows, such as search and project settings, had the same problem.
- Open the ChatGPT sign-in page again if your browser starts without it. Firefox
  could lose the page when it installed an update as it opened.
- See which paragraphs of your draft read as AI with **Deslopify**. It now judges
  every paragraph, where it used to list sentences and miss most of the rest. The
  report counts them by section, and **Paper** shows them shaded in your text.
- Know whether the model can tell. Each Deslopify review also gives it passages
  written by people and by AI. If it gets too many wrong, the review gives no
  verdicts and asks you to choose a stronger model.
- Start with **Cuts**, one list of the sentences you can delete, or rewrite a
  paragraph yourself. **Write my own** opens the whole paragraph with the numbers,
  citations, and formulas it has to keep, and ticks each off as you write.
  Suggested wording is labeled **Written by AI**.
- Rewrite a paragraph in the LaTeX of your project. After a review of a PDF,
  choose **Use LaTeX from a project…**, and **Write my own** opens the paragraph
  as your file has it. **Apply to LaTeX…** puts your wording in and lists any
  citation, number, or formula it no longer has.
- Fix **Apply to LaTeX…** changing the wrong one of two identical sentences, and
  leaving the footnote of a sentence you cut on the sentence before it.
- See why a sentence needs work from a shorter list of habits, such as a caveat
  that changes nothing or a sentence that repeats another page.
- Get suggestions closer to your own voice. **Match my writing** starts with your
  oldest marked papers. Without any, it follows only the paragraphs of your draft
  that have no clear signs of AI.
- Go back to your own words. Add an **Earlier draft** to a Deslopify review, and a
  paragraph that was written over offers the version it replaced.
- Compare the verdicts with Pangram's. After a **Pangram Check** of the same file,
  **Paper** can show Pangram's label on each paragraph.
- Disclose the AI wording you use. **Details** counts the sentences that have it
  and drafts one you can copy into your paper.
- Follow a Deslopify review in three steps instead of eight. Each row of a
  running review says what it covers, such as **Sentences 1–12**, in place of
  “Item 001”.
- Fix reviews on a local or custom server that could finish without opening your
  document. Current versions of llama.cpp refused a setting Pipeline sent, and
  Pipeline then took away the model's access to files and carried on. The model
  could make up its answer, and the report was still marked complete. Steps now
  keep that access, and stop with a reason if the server refuses it.
- Stop Ollama from silently dropping the start of a long document. A review could
  be written from its last pages, or from none of it. Reviews now stop and give
  both lengths, and conversations leave out their oldest parts instead. Choose how
  much Ollama reads at once with **Context size** in **Settings → Models**.
- See what a local model can do before you choose it. The model lists say whether it
  uses tools and reads images, how large it is, and whether Ollama would send your
  text to another computer.
- Choose a thinking level for Gemini and local models in **New review** and in
  **Review models**. Changing the model no longer drops the level.
- Say in the report when a local model never opened the document it was given.
- Find a local model by its name without `:latest`, and work with servers that
  leave out parts of a tool call.
- Choose when an automation starts from one row: **Now**, **Once**, **Repeat**, or
  **After an event**. The hourly, daily, weekday, and weekly choices are under
  **Repeat**. The list of automations now filters by a project you pick, instead of
  text you type.
- Give a project's page more room. The section's name no longer repeats beside its
  tabs, and lines that restated a tab are gone.
- Keep a button's tooltip off the menu it opens, and drop the empty band under the
  messages you send.
- See each report under its workflow's name, such as **Grant Proposal Review**.
  Every saved and exported report was titled "Referee Report". Reports you
  already have keep their title.
- Read a custom workflow's scores and checklists as headings and tables. A final
  step that answered in fields put raw JSON in the report.
- Find a workflow's own report at the start of **Word** and **HTML** exports,
  before its findings. **Revision Response Check** put its table of referee
  comments last, and HTML folded it away. Word also lists findings from most to
  least serious without repeating category headings.
- Ask before Pipeline's own tools edit, create, or download a project file when
  **Access** is **Ask before changes** and **File changes** is **Direct edits**.
  The request shows the change, and nothing is written until you choose **Allow
  once**. A message you queue now follows the same **Access** as one you send.
- See everything sent with a message in **What the assistant sees**: your
  background, conventions, and writing, and only the tools that are on.
- Get asked before quitting stops running reviews, conversations, automations, or
  local jobs, or discards a review you're setting up. ⌘Q on a Mac used to skip
  the question even with unsaved changes.
- Close the open file or conversation tab with ⌘W, or Ctrl+W on Windows and
  Linux. With no tab open, Pipeline hides its window or asks before it quits.
- Find reviews that were waiting when Pipeline closed listed at the next start,
  with **Set up again** for each.
- Stop F5 and Ctrl+R from reloading Pipeline on Windows and Linux, which lost
  whatever a page had not saved.
- Stop **Pull**, branch switches, and **Abort** before they write over files Git
  isn't tracking. Pipeline names the files so you can move them first. **Abort**
  also stops before it deletes new files you staged, or edits made during a
  rebase.
- Keep each branch's remote destination to that branch. A draft could be
  published to a remote you had chosen for another branch. With more than one
  remote, Pipeline asks where a new branch should go.
- List a branch once for each remote that has it, and follow the one you choose.
- Keep files you unchecked for a commit, and your unsent commit message, after
  Pipeline restarts. An unchecked file also stays out when it is renamed or
  moved outside Pipeline.
- Fix a save, commit, or connection sometimes being refused because another
  operation was in progress when none was.
- Save a draft as a new file when the file you were editing was moved or deleted.
  Every button offered there used to fail.
- Fix a new review finding taking over an unrelated earlier one on the **Revision
  list**, with its decision and note. Lists already mixed this way are separated
  when the match is clear.
- Fix research backups stopping at a file name Windows can't use, or at an edit
  accepted only in part. Pipeline leaves such files out and names them.
- Leave a cut out of **Apply to LaTeX** when the sentence's citation or index entry
  would pass to the sentence before it, and never change a similar sentence when
  the right one is gone.
- Keep wording typed under **Write my own** when you change the filter, decide
  another mark, or leave the review.
- Send queued messages when the response completes, even if you've opened another
  conversation or page. Several go out one at a time, what you're typing stays as
  it is, and a message that couldn't be sent says why.
- Keep the other conversation's draft when you queue a message and switch away
  before it is saved.
- Hold queued messages whenever you choose **Stop**, even if the response finishes
  at the same moment.
- Stop an automation for you when a step's answer was cut off by a limit, instead
  of passing it on as finished.
- Show the assistant your folder as it is now. An Edit conversation used to keep
  reading the project as it was when its review copy was made.
- Accept an edit one file at a time. The other files stay ready to accept.
- Keep working when a project holds links, online-only files, or files over
  32 MB. The review copy leaves them out, and **Assistant edits** lists them.
- Keep automations set to **Review copy** out of your project folder. Each
  scheduled run keeps its edits in a copy of its own for you to review, and
  accepting or discarding edits no longer stops the automations that use the
  conversation.
- List your own saves under **Your saves** in **Assistant edits**, with **Undo**,
  instead of as assistant edits in **Journal**, Overview, and **Action items**.
- Offer **Retry**, **Change model**, and **Open model settings** after a failed
  Claude Code or API response, and in conversations with more than one response.
- Show the new version of an open file in **Artifacts** when the assistant changes
  it, and open links to files in a project's other folders.
- End a long response with a summary of what remains instead of failing at a
  limit.
- Let the assistant run a command you have tested by its script's path, and say
  when a changed script needs your approval.
- Say when a conversation's folder isn't on this computer instead of working in an
  empty one.
- Keep a file's own line endings in assistant edits and in text you paste.
- Stop marking a table behind its script for good after you commit a script that
  gave the same result, and mark it behind when you pull a coauthor's change to
  the script. When times can't tell, such as in a new clone, the project map says
  **Not compared**.
- Read papers that use `subfiles`, tables shown through a macro, `restatable`
  statements, and numbers written as mathematics in the project map.
- Compare a changed number with its own panel's cell in a table with panels.
- Recognize more ways to write a table or figure in Stata, R, and Python, and list
  only files a script writes under “Outputs the paper does not show.”
- Stop taking a response letter or an old draft as the paper.
- Stop reporting references in commented-out text, labels with an option, and
  Quarto panel references as undefined.
- Check citations in Quarto and Markdown papers, and keep checking when one entry
  in a `.bib` file is flawed.
- Count every changed file in “Since your last visit,” and leave out older
  uncommitted work after **Mark seen**.
- Show Stata dates as dates, and open CSV files separated by semicolons or tabs in
  columns.
- Refuse a paid Pangram Check when a two-column PDF's columns were mixed together.
  Word footnotes are now sent on their own, and text in table cells is left out.
- Typeset formulas from Full Parser documents in exported PDFs, and keep their
  backslashes in Word and web exports.
- Accept a correct quotation that runs over a page break.
- Recognize headings in Word documents made in other languages, list each Word
  table once, and list figures and tables of papers with multi-line equations.
- Find phrases that cross a line when you search a document.
- Prepare a review of a project document that is a LaTeX folder. It always failed.
- Keep comments with a file you rename, and list comments made on an earlier PDF
  after a new build.
- Keep a review's finished steps when you resume it after an update, except
  Pipeline checks that changed and the steps after them. Pipeline names any steps
  it must run again and asks first.
- Offer **Resume unfinished steps** and **Open saved outputs** as soon as a review
  fails or is stopped, and still say why it failed after a restart.
- Use both reports when two models' reports can't be combined, and say so.
- Wait out a brief rate limit while a review is planned, and leave paused PDF
  parsing out of a review's time limit.
- Count every file a LaTeX project includes in a review's estimate, and warn when
  a review may need more requests than your model-call limit.
- Compare a report only with an earlier draft reviewed by the same workflow, and
  find it for project documents too.
- Keep every document of the latest batch on **Batch reviews**, failed ones too.
- Make `pipeline-cli batch` wait while a review runs in the app.
- Send each review step a thinking level its model offers instead of failing.
- Keep permission for automations when you sign in to ChatGPT again. Reviews and
  automations wait for a sign-in left open in the browser.
- Name the reason a LaTeX build failed, including errors in the bibliography or a
  package, and settle citations in one build with XeLaTeX and LuaLaTeX.
- Build papers with EPS figures. TeX may run only its own short list of
  converters.
- Keep a Files session's variables when you choose **Stop** in Python. Stata can't
  do this, so its button says **Stop session**.
- Run do-files that contain `macro drop _all` or `log close _all`, or have a space
  in their name.
- Run the whole command with **Run selection / line**, including lines continued
  with `///`, and work inside loops and functions.
- Import modules beside a Python script in Files, and show output as it is
  printed.
- Open a script's saved command with **Run…** instead of adding a second one, and
  delete commands you no longer need.
- Continue **Bring N up to date** when one script writes the next one's input, and
  stop if anything else changes a file after you review the plan.
- Notice changes for “When files change” schedules on any page and with the
  window closed.
- Save, accept edits, and commit while Pipeline checks the project folder. These
  could be refused for a moment.
- Stop downloading online-only Dropbox, iCloud, or OneDrive files when a project's
  folder is checked.
- Send a follow-up set for later on time, even if you used the conversation
  meanwhile or added a note.
- Try an automation's step again by itself when ChatGPT couldn't be reached.
- List automations waiting for your answer under **Needs you**, and keep
  investigations and discoveries paused when you pause them.
- Run the first items of **For each item** up to its maximum and say how many were
  left out.
- Ask for the inputs an imported automation's prompts use, and ask before you
  leave a schedule with unsaved changes.
- Sync file locks between your computers. Settings lists the research that stays
  on one computer.
- Stop syncing with **Stop syncing on this computer…**, for a changed Dropbox
  account or a deleted sync folder, and join again later.
- Keep projects and conversations usable while a large library syncs.
- Remove a folder from a project on every computer once the edits waiting there
  are settled, and keep both computers working when they added the same folder.
- Choose **Delete here too** when a conversation was deleted on another computer.
- Keep your Dashboard when you move the research data folder.
- Leave papers dated in the future out of **New papers** and **Citations**.
  **Citations** follows your 400 most cited works instead of your 50 newest.
- Include all of a project's folders in **Code runs**, **Commits**, **Weekly
  review**, and **Needs attention**.
- Keep search fast with tens of thousands of project files.
- Add references imported from Zotero to the end of your `.bib` file, skipping
  ones already there.
- Show the newer text of a note changed elsewhere before you replace it.
- Keep the minimize, maximize, and close buttons working on Windows while a dialog
  is open, and bring back the open window when you start Pipeline again on Windows
  or Linux.

## 1.8.4 — 2026-12-22

- Connect your ChatGPT plan with **Continue with ChatGPT**, OpenAI's own sign-in
  for apps. **Everyone who uses ChatGPT in Pipeline needs to sign in again once.**
  Conversations stay, and each one's next message starts from its saved history.
- See and limit how much of your ChatGPT plan Pipeline uses with **Manage usage**,
  which opens ChatGPT's settings. ChatGPT no longer tells Pipeline how much is
  left, so the percentages and reset times are gone.
- Choose whether automations may use your ChatGPT plan while you're away. Pipeline
  asks the first time you start one.
- Run reviews on your ChatGPT plan by default when it's connected. They used
  Claude until you chose a default model. A default you chose stays as it is.
- Use less of your ChatGPT plan on a review. Reviewers that start from the same
  document load it once and share that copy, and a small slip in a reviewer's
  answer is corrected in place instead of repeating the whole call.
- Stay within eight model calls at once across all reviews and automations. One
  review could make up to 20, and a higher saved limit becomes eight. Messages
  you send never wait.
- Keep **Dropbox sync** current without choosing **Sync now**. Pipeline syncs
  when it opens, after each response, when you hide its window, and when you
  quit. It no longer stops syncing while the cursor is in a text field, and a
  message you send during a sync waits for it instead of being refused.
- See how current your other computers are under **Dropbox sync**: when each was
  last up to date, and what is still arriving.
- Combine changes made on two computers to different parts of the same record,
  such as a note pinned on one and edited on the other. Changes to the same part
  still wait for you to choose.
- Keep the date a project or conversation last changed when it syncs. Every
  synced conversation looked as if it had just been used. Update Pipeline on
  each computer that shares a sync folder.
- Keep scheduled automations going after a brief failure. Pipeline tries a
  failed paper search again, and waits for a usage limit to reset, instead of
  stopping until you step in. **If a run fails** lets a schedule start its next
  run anyway.
- Manage schedules in place. **Run now** starts a run at once, **Edit** changes
  a schedule's steps and limits as well as its timing, and **Last run** opens
  past runs. **Run again** repeats a finished automation.
- Revise a LaTeX paper in LaTeX with **Review and revise**. The assistant edits
  the paper's own files, and its changes wait in **Assistant edits**. It used
  to return the paper as Markdown. **Save a version** and **Run a review** also
  take a LaTeX paper with the files it includes.
- Choose a check by name in **Custom steps**, and give a step its own **Model**
  and **Thinking**. A review step pointed at a file no longer fails.
- Find an automation's reply under **Results**, and its name in notices.
- Get relevant results from web search with API keys and local models. Bing
  answered most research questions with unrelated pages, so Pipeline no longer
  uses it. With an OpenAI API key, OpenAI searches the web for about one cent a
  search. Local servers, and Anthropic and Gemini API conversations, search
  papers through OpenAlex, not the whole web. Claude Code conversations use
  Claude's own search. Conversations with web search on start their next message
  from the saved history.
- Keep a project's paper, code, and data in different folders. Add them under
  **Project settings → Folders**, and choose one at the top of **Files** and
  **Changes**. Each conversation changes files in the folder you choose under
  **Works in** and reads the others. A table beside the paper is tied to the
  script in the code folder that writes it.
- Ask about earlier work in a project. The assistant can search the project's
  other conversations and the findings of its saved reviews, and says where an
  answer came from.
- Get marks on sentences that sound like AI from **Deslopify**, in place of a
  copyedit. Each mark shows the words that give the sentence away and up to
  three other ways to put it. Choose one, write your own, or keep yours. The
  report opens on the strongest marks and counts them by section.
  **Apply to LaTeX…** and the manuscript exports use the wording you chose.
  Earlier Deslopify reviews open as they did.
- See which passages of a paper Pangram labels as AI with **Pangram Check**, a new
  workflow under **New review**. It uses your own Pangram API key and credits,
  shows the price before anything is sent, and marks the passages in the paper.
- Run a workflow made only of Pipeline checks without connecting a model. Its
  reviews used to make one model call to read the document first.

## 1.8.3 — 2026-12-21

- Find your way around a review's **Sources**. It opens on the paper, with its
  figures and tables in galleries, one row for each reviewer, and every saved
  file in one list. Each figure appears whole, with its number, title, notes,
  and page, instead of as numbered pieces. Earlier reviews open the same way.
- Keep figure and table captions in the text reviewers read when the Full
  Parser reads a PDF. Captions that looked like page headers were left out,
  and chart panels could follow the wrong heading. Reviewers can also open
  each figure and table as one image.
- Add a message to a response while it runs. Queue it, then choose **Send
  now**, and ChatGPT or Claude Code reads it at its next step instead of after
  the response ends.
- Use the newest OpenAI, Claude, and Gemini models automatically with an API
  key. Pipeline follows the provider's own list, so a new release no longer
  needs an update.
- Read files, search the web, and run commands with GPT-6 and other recent
  models over the **OpenAI API** connection. OpenAI no longer accepts tools
  together with thinking in the request format Pipeline used. You can also
  choose every thinking level each model offers.
- Correct API cost estimates, which counted Opus at three to four times its
  price and had no price for Fable or GPT-6. Cost limits use the corrected
  prices and the higher rates some models charge for long prompts.
- Search the full text of arXiv papers in **Contribution & Literature** and
  **Literature Positioning Scan** with recent ChatGPT models. A related
  result is often mentioned only in the body of a paper.
- Warn before a Claude sign-in ends, from ten days ahead, so scheduled
  automations don't stop overnight.
- Ask about a Claude Code command that **Automatic review** can't check. Claude
  refused these, and Pipeline showed the finished answer as a failed response.
- Read a **Deslopify** report as a list of edits. Each shows the passage with
  its changes marked, its page, and a short reason, and you can **Accept** or
  **Skip** it. Passages wrap instead of scrolling sideways. Sentences your
  document repeats word for word come first, and the editors' instructions and
  caveats moved to **Details**. Earlier Deslopify reviews open the same way.
- Find prose that sounds like a language model with **Deslopify**. It now looks
  for denials of things nobody claimed, defensive caveats, abstract jargon,
  packed sentences, and nine other patterns, and labels each edit with one. It
  no longer suggests general copyedits, so a sentence that is only long or
  formal stays as it is.
- Get Deslopify edits for the whole document. Separate editors take the
  abstract, introduction, and conclusion, the body, and the exhibits and
  appendices. A search of the text points them to repeated sentences, sentences
  with several signs of model-written prose, and signs your document overuses.
  A small slip in an editor's answer no longer repeats the whole call.
- Use the Deslopify edits you accept. **Apply to LaTeX…** in the report works
  them into a project's LaTeX, even when you reviewed the PDF, and opens them
  under **Changes → Assistant edits** for you to accept. Citations,
  cross-references, and formulas stay as you wrote them. **Export** can also
  put the edits on a copy of your Word document or PDF as comments or
  highlights.
- Switch to the LaTeX file in one step when you choose a PDF for Deslopify and
  its LaTeX is in the same folder.
- Follow a running review in a simpler step list, with one row and one time
  per step. Optional steps your document doesn't need are no longer listed as
  skipped.
- Start the **Revision Response Check** report with a table of every referee
  comment and its status, followed by the concerns still open. The report used
  to list only the problems.
- Find a thesis's chapters before **Thesis Chapter Review** reads them. It
  took the first 20 `.tex` files in the folder, which could all be tables. A
  thesis with no chapter it can read no longer reads as completed. If you
  added either workflow from the gallery, add it again to get the new version.
- Show each finding's severity and its **Evidence** in the report for every
  review that lists its findings there, including **Grant Proposal Review** and
  the gallery reviews. Only Paper Review and Slide Review did. The findings of
  **Paper and Code Check** now appear in its contents too. Reports you already
  have open the same way.
- List findings from the most to the least serious in every review. Grouping by
  category could put a medium finding above a high one. Each finding now shows
  its category as a label, and **By topic** in the contents groups them.
  Exports print the severity and category with each title. Reports you already
  have keep their order and numbers.
- List the findings of **Paper and Code Check** in the contents of its PDF.
- Title a failed check in **Replication Package Readiness** with the problem,
  such as "Code uses absolute paths". The titles stated the requirement, so a
  failure read as a pass.
- Accept a reference that leaves out the subtitle in **Reference Check**. It
  was reported as a different work, or as not found, and a retraction of the
  cited work was not stated plainly.
- Show one **Help** topic at a time beside a short list of topics, as Settings
  does. Starting a review and reading its report are one topic, the names of
  pages in the text open them, and search opens the closest match. Several
  instructions named controls that had moved or been renamed.
- Read a project's **Checks** more easily. Marks line up with the first line
  of each check, checks that need a look stand out, and choosing a file's name
  opens it. The list of tables and programs opens as a table, and slides use
  the same rows as the checks.
- Arrange a **Dashboard** view by dragging. **Customize** resizes each section
  by its edges, lists every section you can add, and keeps the view tabs in
  reach until you choose **Save layout**. The keyboard can do all of it.
- Add ten sections to **Dashboard**: **Paper pipeline**, **Writing progress**,
  **Reading queue**, **Tasks**, **Citations**, **New papers**, **Deadlines**,
  **Code runs**, **Quick capture**, and **Weekly review**. They can draw on
  Zotero, Todoist, Trello, OpenAlex, and arXiv. The assistant can rank new
  papers or write the weekly review on a schedule you set up.
- Set up a review in one column. **New review** starts with your default model,
  and **Add a model** gives a second opinion or splits the stages between
  models. Saved steps are called a **Workflow** everywhere.
- Delete a finished or stopped automation with **Delete…**. Files it delivered,
  reviews it ran, and its project stay.
- See which automations need you from the sidebar. **Automations** opens to
  **All automations**, **Schedules**, and up to three that are **Underway**.
  **Reviews** now holds **Review history** and **Designer**.
- Read what went wrong when a pull or push fails, with a button for the fix
  when there is one, including Bitbucket's move to a new SSH address.
- Shorten the **Get started** guide. It explains a row only when something
  needs a choice or a fix, and lists the research tools it found with their
  versions and locations.

## 1.8.2 — 2026-12-18

- Go back and forward with ⌘[ and ⌘] on macOS, Alt+← and Alt+→ on Windows
  and Linux, or the mouse's side buttons. Inside a project, the sidebar
  lists the project's most recent conversations under its sections, with
  **Show all**. **Projects → Unfiled conversations** lists conversations
  outside any project.
- Show each project section's own views in the project header, the same way
  on every section. **Changes** offers **Assistant edits**, **Your changes**
  and **History**. **Notes** is one list with search and the filters
  **Current**, **Suggested**, **All** and **No longer current**. Project pages
  show one description and one main action.
- Show what the assistant is doing while it works, and fold a summary of the
  files it read, the commands it ran and the files it edited above each
  answer. Draw tables in answers with borders and let wide ones scroll. Ask
  approval questions in plain words and list the access a request needs, with
  the raw request under **Show details**.
- Use the same status words for reviews everywhere: Queued, Running, Paused,
  Finished, Partial result, Failed and Stopped. Name review stages for what
  they do, from **Reading the document** to **Report ready**. Show a stopped
  step as stopped, not failed.
- Give automations the same status on Dashboard and **Automations**. Filter
  active automations by **Needs you**, **Running**, **Waiting or paused** and
  **Ready to start**, and history by **Finished**, **Stopped**, **Failed** and
  **Limit reached**. Show the starting choice as each automation's type, and
  call investigations and discoveries by those names.
- Fix **See an example review**, which could stop at **Open a finding** on
  wide windows. The example now matches a real Paper Review. Setup shows the
  default PDF reader, model list and specialist range. The report opens when
  the review finishes, without a list of reviewers at the top, and each
  finding has its three parts.
- Open a finding's evidence beside it on wide windows, with the quoted
  passage highlighted, and return from **Sources** with **Back to finding**.
  Number findings as the report does, sort them by **Report order** or
  **Severity**, and show severity in the reader. Underline links in reports.
- Show one connection status everywhere: Connected, Sign-in needed, API key
  needed, Problem or Not checked. **Get started** signs in to ChatGPT, checks
  Claude and saves API keys in place. The Settings section for calendars and
  issue lists is now **Dashboard sources**.
- Use the system monospace font for code, one frame for dialogs, and the app's
  own surface colors throughout dark mode. Label every field in the custom
  recipe editor.
- Keep the sidebar to places: **Reviews** holds **Review history**,
  **Collections** and **Designer**, and **Automations** is one row. The strip
  at the top of the window shows where you are, and the window title follows
  the page. App-wide notices share one banner that shows the most urgent; the
  rest wait under **Notices** in **Activity**. Search finds settings, filters
  by type and lists recent places. Press ⌘N for a new conversation and ⌘, for
  Settings (Ctrl on Windows and Linux).
- Start a review from one screen. The bar at the bottom of **New review**
  shows the estimate, models and limits beside **Start review**, and
  **Details** opens the full preview. Several documents start a batch there,
  and the **Batch** page follows its progress. Opening a design in the
  designer or **Design gallery** no longer changes the next review until you
  choose **Use for a new review**.
- Show **Review history** as a table with status filters and counts, an
  optional **Usage** column, and Trash in the **…** menu. A failed review
  offers one action and recovery steps in **Now**. Saved model outputs are
  **Saved outputs** everywhere, and a review's log is its **Activity log**.
- Triage findings from a list with a detail pane. Move with the arrow keys or
  J and K, open evidence with E, and write a note with N. In a project, add a
  finding to the revision list with A or dismiss it with D. Filter by severity, revision
  status and quote check. Report tables keep their header case and
  right-align numbers, paragraphs are no longer justified, and lines are
  shorter. Exported files share one naming scheme.
- Show approval requests in the conversation, under the answer that asked.
  Press Enter while the assistant responds to queue a message, then edit,
  remove or send it from the list above the message box. One **Access**
  control sets **Read only**, **Ask before changes**, **Automatic review** or
  **Work freely**. Failed answers offer **Retry**, **Copy details** or a fix
  for the cause. Long conversations load as you scroll. Recipes are now
  **Guided tasks**. ChatGPT answers name the model that wrote them, as Claude
  answers do.
- Lead each project's **Overview** with its status and one **Next step**,
  then short sections whose **See all** opens the matching view. **Project
  settings** is one page with **General**, **Commands** and **Sharing**. The
  project switcher lists pinned projects first, searches, and offers **New
  project…**. Version control status reads in plain words, and **Documents**
  lists the project's documents in a table.
- Build every automation in one layout, **Where**, **What**, **When** and
  **Limits**, then review it before **Start automation**. Show how often a
  schedule repeats, group **Active** by what needs you, ask before **Stop**,
  and list each automation's **Results**, with identifiers under **Technical
  details**. **Dashboard** uses the standard page header and status labels.
- Group Settings into **Models**, **Reviews**, **Data & Storage**,
  **Advanced** and **About Pipeline**, and shorten **Get started** to two
  steps. Call the local PDF parser **Full Parser** everywhere. Confirmation
  dialogs name their action, and the error screen offers **Retry** and a way
  back. A review call's saved record opens in its folder from the recovery
  notice.
- List **New review** first under **Reviews** in the sidebar. Home leads with
  where you left off and offers **Start a conversation**, **Review a
  document**, **Open a project** and **Automate work**. In a conversation, Esc
  stops the response and the Up arrow brings back your last message; ⌘/ opens
  the shortcut list. API key fields link to each provider's key page and ask
  before removing a key.
- Show an export's progress and result once, in one card with **Show in
  folder**. On **New review**, a step's details open in place. **Compare**
  shows the AI comparison first. Dashboard views are always tabs, and a
  discovery is named by the first line of its topic.
- Use one focus ring, one set of corner radii and type sizes, and shared
  dropdowns, checkboxes, switches, text fields, tabs, notices and empty states
  across the app. Loading and empty states say what they are for, dates read
  the same everywhere, and screen readers hear new pages and finished
  replies.
- Keep notes and evidence in standalone reviews. In a project, add findings
  to a **Revision list**, discuss them, or request proposed changes in a
  review copy. Each project document keeps one revision list. Moving a report
  to Trash, clearing old reports under history limits, restoring a report, or
  linking it to a saved document keeps your decisions and notes. A finding
  stays on the list while its report is in Trash.
- Check Paper Review comments against the paper in groups and rank the
  findings. Show four steps in the preview and the running review, and
  **Time and usage by step** in Details, including steps that failed. If one
  checking group fails, stop the others.
- Pause and resume PaddleOCR parsing without losing progress.
- Rename and delete projects. **Delete project…** moves a project to
  **Deleted projects**, asks you to stop running responses and local jobs
  first, and pauses its scheduled automations. A deleted project opened
  another way offers **Restore**.
- Limit Claude Code reviews to the files each step was given. Sign-in folders
  and Pipeline's own key and settings stay unreadable. Settings and the guides
  say that the **Terminal sign-in (older)** review connection can read other
  files.
- Stop an automation from sending the local model server's key to an older
  server address. Automations and queued re-runs that don't use the local
  server keep running after it changes. Keep **When files change**
  automations from restarting themselves from their own output. ChatGPT steps
  follow the conversation's tool approvals setting, with **Auto** run as
  **Sandbox only**.
- Ask which `.tex` file to review when a LaTeX folder holds several
  documents, and name the chosen file in the report. Match author names with
  particles and suffixes, recover DOIs broken across lines, accept long PDFs
  for model-based extraction, and name figure crops after the right figure.
- Treat runs imported from a coauthor's project package as checks run on
  another computer. They no longer support an empirical claim's checked
  output in research automations.
- Let a waiting Files interpreter session leave conversations, assistant
  edits, locks, builds and profile runs free. **Change folder** waits for
  running work. Show why a local job failed Pipeline's checks, and dismiss
  jobs whose outcome is unknown.
- List import conflicts by name with a side-by-side comparison, and mark an
  incoming copy older than the one you last received. Finish a research backup
  when one conversation file has a name Windows can't hold. Keep conversations
  available during a large first Dropbox upload.
- Keep the sidebar and **Go to Home** when a page fails to display, and open
  Home at the next launch. Load recent projects when Pipeline starts on
  Dashboard or Settings. Stop the automation builder from reporting unsaved
  changes it doesn't have.
- Read long calendar histories in Dashboard, keep the project chosen for a
  meeting brief, and show "Unavailable project" for deleted projects.
- Keep conversations loaded with **Load more** when a response finishes, and
  keep them on screen when loading more fails. Count each finding once on a
  project's **Overview**, the way its **Revision list** shows it.
- Put a file back when saving it in a review copy fails or Pipeline stops
  partway through the save. A message that fails to send leaves the
  conversation as it was. **Discard** names every copy it couldn't move to
  the Trash, and on Windows checks for a Recycle Bin before it changes
  anything.
- Stop commands an assistant left running when a ChatGPT conversation's
  Codex process exits or crashes, and when a local job's script finishes.
- Restore a backup only into a research data folder with no saved
  preferences, Dropbox sync connection, or files in Trash. Leave out of
  backups and synced source folders any names a Mac treats as the same file.
- Keep experiment grids small: each attempt keeps the end of its output, and
  the full run stays in **Local jobs**. A Review that goes over its output
  limit in one step finishes with the other steps' results.
- Project packages and backups made by this version use a newer data format.
  Pipeline 1.8.1 and earlier cannot import or restore them.
- Respond faster. Setup checks reuse the shell environment read moments
  earlier, and new conversations skip a repeated Codex version check. When
  you return to the app, Dashboard rereads Git history at most once a minute
  and usage limits every five minutes. Long answers keep typing and **Stop**
  responsive while they stream. Reviews render page images in parallel and
  preview only the pages they read. A running script is followed without
  rereading every run.

## 1.8.1 — 2026-12-13

- Add **Dashboard** with saved views of projects, conversations, action items,
  and automations. Connect calendars and GitHub issues for a read-only view
  of meetings and open issues alongside project work.
- Browse Paper Review findings by priority or topic. Open **Evidence** to
  see sources and contributing reviewers. **Reviewer comments** shows how
  the review combined, revised, or excluded individual comments.
- Raise document read limits and let researchers adjust them in **Settings →
  Reviews**. Check long lists of findings in smaller groups and flag missing
  visual checks for manual review. Reviews continue through clarification
  requests without choosing an answer for the researcher.
- Offer an update to PaddleOCR-VL 1.8 for the **Full Parser**. Pipeline
  keeps version 1.6 until it verifies the new installation.

## 1.8.0 — 2026-12-12

- Add **Voice chat** to conversations on macOS. Speak a question, hear the
  reply, and ask a follow-up. Your Mac transcribes each question on the
  device. Pipeline sends the text to the selected assistant.
- Keep the recipient with a conversation draft. Asking the primary model to
  respond leaves the draft in place. Stopping a turn during setup prevents
  the message from going out.
- Preserve edits made in other windows when saving review decisions and
  settings. Warn before leaving unsaved collection notes or restarting with
  local jobs still running. Stop a backup restore if new work has appeared.
- Keep manuscript sections separate from bibliographies with the same name,
  check all listed bibliographies, and require a closer match before showing
  a retraction. Recheck evidence after changes arrive through sync.
- Rebuild a review plan when its inputs change. Keep partial results when
  planning reaches the budget. Track local and paid requests separately and
  skip tool calls from incomplete replies.
- Let researchers save files locked against assistant edits. Keep manual
  tasks open when sending a message and avoid attributing a table to an
  unrelated script with a similar output name.

- Follow manuscript references in **Files** and **Editor**. Preview equations,
  citations, and included files, find uses, and return to your selection.
  In **Overview**, trace a changed assumption through the results that cite it.
  Proofs edited at the same time still appear for rereading.
- Search Stata variable names, labels, and value labels or Parquet column
  names without reading rows. Choose a name to copy it.
- Recognize named estimates in Stata `esttab` and `estout` exports in both
  the project map and the replication package check.

- Add a second model to a conversation. **Second opinion**, under the latest
  answer, asks a model from another connection to check it: a verdict, what
  it checked and where, and what it did not check. Start a message with **@**
  to address the second model, or **Both** for two answers written without
  sight of each other. The second model reads the conversation and project
  files and cannot change them. Choose it, with its own model and thinking
  level, under **Second model** in the model selector. Select a passage in an
  answer to ask about that passage alone.
- Make the built-in review designs read-only. **Duplicate to edit** copies one,
  and changes made in the designer save as a new design, so a built-in always
  runs as shipped and picks up each release's improvements. Edits saved into a
  built-in by an earlier release move to a copy named "… (customized)", which
  stays active if the built-in was. Removes **Reset to defaults**, which
  replaced a custom design with Paper Review's steps.
- Retire Paper Review (Fast). Its ID now runs Paper Review; a customized copy
  stays as an ordinary design.
- Rename Declaude to Deslopify. Its ID, `declaude`, is unchanged.
- Show where the paper stands on a project's Overview: its sections, tables,
  and figures, read from the paper and code in the folder. The paper can be
  LaTeX, Quarto, R Markdown, or Word. **Tables & figures**
  ties each one to the script line that writes it and says when it is older
  than its code or data. **Checks** lists undefined references, numbers in the
  text whose table cell changed, and replication-package gaps, and fills in
  the README's list of tables and programs.
- Say what changed since your last visit, by who changed it, and name each
  change by section, table, and figure. Coauthors' commits, commits on the
  remote branch not merged yet, your runs, and the assistant's work each get a
  line. The
  Paper card marks the sections that changed. **File by file** lists each
  change and what follows from it, such as tables now behind a changed script.
- Add **Overview → Journal**, the project's history by day from Git and
  Pipeline's records, with filters, search, the decisions kept, and what is
  left open.
- Replace **Resume** with **Pick up** tiles for the last conversation, place in
  the code, and place in the paper.
- Add Ask, opened with Command/Ctrl+J in a project. Type `@` to mention a
  section, table, figure, or file and attach what Pipeline read about it. Ask
  also suggests questions drawn from where the project stands.
- Add **Flow** to **Tables & figures**: data, code, tables and figures, and the
  paper in four lanes, with a selection's inputs and dependents highlighted.
- Add **Bring N up to date**, which lists the scripts to rerun for stale
  tables and figures, in order, with each command. Nothing runs until you
  review the plan and choose **Run**.
- Add **Compare with earlier copy** for a table or figure, read from Git.
- Add **Theory** and **Responses** cards to the Overview. Theory marks proofs
  to reread after a statement they rely on changed. Responses shows which
  referee comments have no reply and where each change landed.
- On **Checks**, watch a check to hear when it stops holding, see whether
  slides show the paper's current tables and figures, and write a project map
  for coding assistants into `AGENTS.md` on request.
- Draft a session note from a day in the Journal and save it to Notes.
- Open a project's Overview without a layout switch. On the first visit it
  says it is reading the folder until the paper's map arrives, without waiting
  for the checks. On a return it shows the last reading at once and reads the
  folder again behind it.
- Put a project area's tabs in the desk toolbar, beside the project's name,
  and start the Overview at the paper's status line. The tab row and the
  repeated project name no longer take two rows above the page.
- List a coauthor's commit under **Since your last visit** when it reaches
  your computer. A commit made before your visit and pulled after it was left
  out, and a merge could hide its changes. Names follow the repository's
  `.mailmap`, and commits you pushed from another computer show as yours.
- Keep Pipeline's generated program folder out of commits made from a terminal
  or another Git program, not only those made in Pipeline.
- Write the `AGENTS.md` project map without a date, so two coauthors writing
  it from the same files make no change.
- Remove a Git edit copy's worktree entry and `codex/` branch with the copy.
- Ask before Dropbox sync joins a folder that already holds a library, and say
  that sync is for your own computers, not for sharing with a coauthor.
- Take a coauthor's change to a note or project item from their package
  without asking when you had not changed it since their last package. A
  change on both sides is still listed for review. A package from a project
  you imported from before merges into your copy by default instead of making
  a second one. Taking back a note your coauthor had accepted no longer marks
  it as imported twice, which listed it for review again on the next import.
- Add **Bring this edit up to date** where accepting an assistant edit is
  refused because the file changed in your folder, such as with a pull. Git
  merges those changes into the edit for you to review before accepting.
  Where both changed the same lines, it shows them and changes nothing.
- Read Quarto, R Markdown, and Word papers on the Overview, **Tables &
  figures**, **Flow**, and **Checks**. A Quarto or R Markdown chunk that
  makes a table or figure is its script, and a render older than its source
  puts its tables and figures behind. A picture in a Word paper is matched to
  the file that made it by its bytes, and an outdated copy is marked **Older
  than its file**. Word's tracked changes and comments appear under **Since
  your last visit**.
- Add **Paper and Code Check** to the review gallery. It takes the paper and
  the code folder, ties each table and figure to the script that writes it,
  and compares the paper's notes and text with the code. It checks the sample,
  standard errors and clustering, fixed effects and controls, variable
  definitions, the estimator, weights, and the number of observations. The report starts
  with a coverage table that marks every link a model made, and each finding
  quotes both the paper and the code, with the file and line.
- Let conversations respond at the same time. Each conversation runs one
  response at a time, on any provider, and no longer waits for another
  conversation or an automation. Stop, approvals, and **All activity** follow
  each conversation, and an automation's step holds only its own
  conversation.
- Start an automation when something happens in a project: after a build or a
  run, when files matching a pattern change, or when **Check GitHub**, **Check
  for updates**, or **Pull** brings new commits. Events close together start
  one run, and its steps read what happened as `{{input:event}}`.
- Search conversation messages with Command/Ctrl+K. **Messages** results show
  your messages and the assistant's answers around the phrase, with who wrote
  them, the conversation, its project, and the date. Opening one scrolls the
  conversation to that message.
- Open Stata (`.dta`) files in **Files** with their variables, value labels,
  and pages of rows, and Parquet files with their columns, without loading the
  data. The assistant's file tool, **Ask about this**, and `@` mentions in Ask
  get a data file's dictionary instead of its rows.
- Add `pipeline-cli project status`, `checks`, and `map`, which print what a
  project's Overview reads from a folder, with no Pipeline data needed.
  `checks` exits with status 3 when a check needs a look, so a CI job can fail
  on it.

## 1.7.1 — 2026-12-03

- Review batches before queueing them, choose the model for AI comparisons,
  and search older project conversations directly.
- Make navigation, search, notifications, Activity, menus, and the console
  consistent across the app, and let comparisons stack or sit side by side.
- Fix Dropbox sync records that could stick, keep deleted conversations as one
  review item, and restore their messages when kept.
- Stop sending a follow-up twice or losing it when the send is refused, and
  settle follow-ups that finished.
- Price images and PDFs as providers bill them, keep usage from failed calls,
  and return the allowance of a request that never reached the provider.
- Ask the model for a final answer at the tool limit instead of discarding the
  call, and treat refusals and context overflows as failures.
- Keep typed text when changing an automation's starting point, a workflow's
  extraction, or an assistant's settings, and keep stale file drafts visible.
- Remember the PDF reading position across rebuilds, and keep the live console
  on its current page when following stops.
- Skip online-only cloud files in file search, and keep project text searches
  and reviews from reading them.
- Roll back a failed change acceptance at once, and name a file that another
  program holds open.
- Bound reference lists at appendix headings, read author-year lists
  correctly, and match Paddle figure crops by name.
- Leave a bad image out of a Word or PowerPoint file instead of failing it,
  and keep Word table cells whole.
- Resume paused GPU model downloads, reuse installed models that match their
  pins, and fall back to the processor when the GPU runtime is outdated.
- Fix many smaller errors in runs, exports, restores, imports, version
  control, monitors, and the command line.

## 1.7.0 — 2026-12-01

- Update cookie and URL dependencies to include their latest security fixes.

- Add Dropbox folder sync for project records and conversations, with
  conflict review and local file recovery.
- Bring project files, conversations, and changes into one workspace, with
  project shortcuts and a dock for active runs.
- Keep saved review responses and session output in the review console.
- Preserve edits made while settings save, and keep conversation tabs open
  when their drafts cannot be saved.
- Recover moved edit copies and remove settled copies to unblock backups.
- Improve review cancellation, provider authentication retries, cost previews,
  PDF extraction retries, and LaTeX slide attachments.
- Keep Dropbox sync file publication compatible with filesystems that lack
  exclusive renames, while refusing conflicting existing contents.
- Keep verbose command results available to assistants, and stop cancelled
  jobs that never started from claiming existing files as their outputs.
- Release review subprocess ownership when a call is dropped or cancelled,
  and let large document structure indexes use readable detail pages.
- Retry temporary research automation polling failures without stopping the
  active action. Asking about a large file captures its metadata.
- Preserve response drafts when returning to their tab. Share file edits
  between editors immediately and save recovery copies after typing pauses.
## 1.6.0 — 2026-11-27

- Add **Settings → About you**: a background note that assistants receive in
  every project, and **Your writing**, past papers and style notes the Writing
  profile follows. **Draft from my papers** drafts style notes from your
  marked examples. Turn it off for a project under **Project settings →
  Assistants**.
- Replace the built-in agent profiles with **Default**, **Research**,
  **Writing**, and **Data & code**. Conversations that used a retired profile
  keep working. Write field conventions once per project under **Field and
  conventions**.
- Set **Read only** or **Allow edits** for a whole project, including when
  you create it.
- Add **Match my writing** to Declaude reviews, so suggested replacement text
  follows your style.
- Dock the conversation left, right, or below the project, with open
  conversations as tabs. The message box shows the model, thinking level, and
  tool approvals as separate selectors; a setting brings back the single menu.
- Split the Files editor into two panes, and run a project script from its
  tab with its saved run profile.
- Make saved reports smaller: large files are compressed, page images that
  the PDF recreates are dropped, and identical files are stored once. Reports
  in Trash are deleted after 30 days, and History shows how much space Trash
  uses.
- Research backups now include About you and use format version 4, which
  earlier versions can't restore.
- Show Windows paths without their `\\?\` prefix, and match dark-theme colors
  across the app.

## 1.5.6 — 2026-11-26

- Show file text in the Files editor again. The installed app's security
  policy blocked the editor's styles, so source files showed only their line
  numbers.
- Leave agent worktrees, such as `.claude/worktrees`, and other nested Git
  worktrees out of a project's file list. Files skipped because the list ran
  out of hashing space now say so, instead of being reported as large files.

## 1.5.5 — 2026-11-26

- Stop sandboxed commands from reading folders outside the project through a
  `.git` or `.gitconfig` link. Commands that run inside Pipeline's data folder
  can no longer read its saved keys or research records.
- Find a project's Python environment from its `pyvenv.cfg` file without
  starting programs from the project folder.

- Publish a branch under its own name unless you chose a destination for that
  branch. Open files from an edit conversation's copy in other apps as
  read-only snapshots.
- Let reviews use the PDF parser while graphics card support downloads. Setup
  pauses and resumes later.
- Search a project's papers, sources, and notes before its conversations and
  records.
- Keep Pipeline checks and Declaude editing stages working when you add review
  models.

- Give document bundle preparation the full review step time limit. PDF
  extraction uses its own time limit, now defaulting to 45 minutes.

- Fix graphics card support installation in Windows development builds when
  the matching Pipeline release does not yet contain the optional runtime.

- Install, repair, or remove the optional terminal command from Advanced & About
  settings. Share the desktop engine through a small launcher while keeping
  existing CLI command paths working. Trim unused Windows Poppler libraries
  and fix the language-data layout for CJK PDF extraction.

- Download Windows graphics card recognition through the engine installer
  instead of including its runtime in every desktop installation. Set it up
  automatically for supported Full Parser users, preserve GPU opt-outs, and
  reuse downloaded models when repairing or upgrading the graphics runtime.

- Choose Inter, Instrument Sans, IBM Plex Sans, or Source Sans 3 with Source
  Serif 4 in Appearance settings. Fonts are bundled for offline use, and the
  selected typeface is restored at startup.

- Start Full Parser PDF extraction sooner by verifying its runtime once per
  document instead of three times.
- Keep report images loaded while other reviews run, and update the Markdown
  preview beside the editor when typing pauses instead of on every keystroke.
- List automations and tasks newest first without sorting their whole history.
- Stop keeping a copy of the project file list each time a project is checked
  for changes, and remove the copies already kept. Delete conversations and
  show automation progress faster with new project storage indexes.

- Reduce repeated reads when opening project overviews and review history.
  Keep database operations responsive while checking folders or opening files.

- Enforce Windows file read boundaries for ChatGPT conversations and reviews
  with Codex's MXC sandbox, while retaining project-local instructions.
- Upgrade project storage to accept integration, submission, citation-check,
  and captured-context records while preserving existing records and history.

## 1.5.3 — 2026-11-17

- Give Declaude descriptive editing-stage names, preserve exact quoted text,
  check overlapping and dependent edits, and build reports from individually
  accepted replacements. Strengthen its checks for meaning and qualifications.

- Open the Review designer on the execution overview. Choose any stage, including
  disabled reviewers, in the stage picker. The header starts with the full active review name.

- Tighten Settings spacing, group related controls, and align headings and fields.
  Use text-only Settings navigation with search at the top of its sidebar.

- Fold the main sidebar while Settings is open and restore its previous state
  when you leave.
- Set the default review step time limit to 45 minutes and offer a 120-minute option.
- Keep default models, review-stage models, and the backup provider together
  under **Settings → Models**.

- Rename **Connections** to **Models** in Settings and setup.
- Match the settings search header to the page's gray background in light mode.

## 1.5.2 — 2026-11-16

- Allow setup to complete when either ChatGPT or Claude is connected, and
  check that the selected provider is ready before starting a review.
- Improve settings buttons, navigation, and search contrast in dark mode,
  and shorten settings descriptions.
- Track multiple documents per project, including paper drafts, slide decks,
  appendices, response letters, and other document types. Choose documents for editing,
  building, and review.
- Add a standalone Windows network harness for command-isolation experiments.

## 1.5.0 — 2026-11-15

- Improve native command isolation and manuscript TeX workflows.
- Update HTML sanitization and bundled SQLite to address dependency advisories.

## 1.4.6 — 2026-11-11

- Simplify provider descriptions in **Get started with Pipeline** by removing
  repeated Conversations and Reviews labels.

- Streamline manuscript build review and keep PDF previews updating while the
  development window is in the background. Populate the file switcher for new
  projects and support PDF previews with a custom development server.

- Detect local TeX installations in Projects, remember manuscript build choices,
  discover local dependencies before each build, and save manuscript drafts
  before opening the build review and refreshing the PDF preview.

- Simplify Projects around choosing or creating a project, with compact rows,
  search, and pins. Keep conversations available under **Browse chats**.

- Open existing automation stores created by Pipeline 1.4.5 and preserve saved
  tasks when upgrading older stores.

- Replace the downloaded Node command runtime with native Rust commands and a
  filtered network proxy. Keep restricted file access, allowed sites, bounded
  output, and cancellation. Add PowerShell commands on supported Windows 11
  systems alongside Bash on macOS and Linux.

- Start Linux commands in folders without `.env` without creating files there.
  Keep protected files hidden if they appear while a command runs, using the
  system FUSE interface and a private filesystem view.

- Fix Windows command startup when protected credential folders are absent,
  launch child programs with the Windows environment they need, preserve command
  exit codes, and keep child commands in the selected project folder.
  Restore restricted command internet access with a temporary firewall guard.
  Windows asks for administrator approval on first use after opening Pipeline;
  the app and commands keep their ordinary permissions. Preserve restrictions
  after guard failure and clean up processes before releasing the proxy.

- Align shared buttons, fields, status labels, menus, and page headers across
  both themes. Keep help visible inside dialogs, support keyboard navigation
  in the designer's tabs and export menu, and adapt setup forms to narrow panes.

- Keep selected review exports inside the saved run, reject special files that
  could stall an export, and stop copying a file if its size changes. Restore
  backups when project folders swap locations, and read declared UTF-16 web text
  correctly. Fix opening the data folder and browser print report on Linux, and
  normalize custom data-folder paths before opening Explorer on Windows.

- Remove Browser interaction and its Chromium download. Web search, public page
  reading, and native PDF export remain available.

- Save review reports directly with **Save as PDF…**, including typeset equations
  and page numbers. Export uses native PDF printing on macOS, Windows, and Linux,
  works offline, and needs no browser download.
  **Print…** remains a separate choice.

- Rename the preparation stage **Document bundle preparation**. Automatic
  reviews start with relevant reviewer candidates and can look up more roles
  and supporting passages together. Save the document bundle before choosing
  reviewers, and include declared supporting inputs in planning.

- Bring regular and research automation setup into one **New automation**
  chooser. Both builders use the full page width, compact settings tabs, and
  a persistent preview button.
- List regular automations, investigations, and discovery together under
  **Active** and **History**, with type labels in place of a separate Research tab.

- Shorten the sidebar label to **Automations** and make the sidebar narrower
  by default.

- Typeset common mathematical notation in older review reports, including Greek
  letters, accents, and scripts. Keep currency amounts as text and require
  explicit math formatting in newly generated reviews.

- Render PowerPoint and Beamer sources to PDF for visual slide review, retaining
  the PDF, page images, and conversion log with the report. Windows Beamer
  compilation uses installed native TeX Live or MiKTeX.

- Stop **Paper Review**, **Paper Review (Fast)**, and **Slide Review** before
  assigning reviewers when the document type cannot be identified, and explain why.
- Accept PowerPoint `.pptx` and Beamer `.tex` decks in **Slide Review**, with
  slide-order text, separate speaker notes, images, and source-frame references.

- Make **New review** more compact, with a smaller header, simpler cards,
  and a prominent **Preview** button beside the setup choices.
- Reorganize projects around **Overview**, **Paper**, **Files**, **Reviews**,
  **Changes**, and **Notes**. The Overview suggests next steps based on the
  paper's stage, and the project list can sort by deadline.
- Show the models selected for each review stage before launch, and offer PDF
  extraction options in review setup.
- Apply review limits to document preparation as well as review steps. When a
  limit interrupts preparation, the partial report explains what is missing.
- Update report exports, project attachments, and automation setup and recovery.

## 1.4.5 — 2026-11-06

- Review recovery preserves published partial reports. Regenerated reviews use
  the approved design even if a different design becomes active while queued.
  Word exports include revision comparisons and protect the original manuscript.

- A new chat started from selected sources opens with read-only access. Project
  navigation checks unsaved file drafts before leaving the editor. Analysis
  comparisons and source passages follow the selected results and documents.

- **Review and revise** keeps instructions for existing manuscripts. A failed
  revision can accept corrected text before retrying. Research discovery keeps
  attachment paths in exported manuscripts.

- Dark mode uses softer charcoal surfaces. **New review** has quieter step
  cards and shows a single input picker when starting another review.

- Research automations and Research discovery distinguish a delivered draft
  from a claim supported by inspected evidence. Researchers can inspect open
  objections and accept an assessment for a specific round or paper version.

- Automations recover saved action results without repeating work, enforce group
  deadlines and step timeouts, and can share one API allowance across Reviews
  and retries. Research discovery previews the actions needed to reach the
  requested shortlist and papers.

- Research discovery shows a live activity feed, last-activity time, current-step
  elapsed time, and individual idea-agent status. Open proposals and papers
  refresh as assessments, drafts, and reviews arrive.

- The **Review designer** groups steps under neutral phase headings. Select a
  step name to edit it, use its switch to enable it, or open **•••** for more actions.

- **Automations**, the sidebar, and the review editor use neutral light-mode
  controls and selections. **Home** keeps its color splash, and green still
  marks statuses such as completed reviews.

- **Projects** opens the project list. A searchable switcher and eight named
  views sit below the current project. **Chats** holds its conversations;
  **Project tools** lists every view, including specialized research tools.

- Printed reports keep currency amounts as text and fit wide equations to the
  page without shrinking the surrounding report.

- Review reports and findings use consistent LaTeX instructions. Common bare
  mathematical notation in saved reports is also typeset in the report viewer.
- The conversation model picker uses compact model rows, search for longer
  lists, and dropdowns for the connection and thinking level. Account and usage
  details expand on demand.

- Write keeps the selected copy aligned with the open file and protects newer
  edits during Discard. File drafts are retained before quit and update restart;
  a storage failure keeps Pipeline open so the files can be saved.
- Queued re-runs protect their source reports from retention cleanup. Review
  progress survives a late queue response, and failed report reads offer retry
  and access to the saved report.
- Review estimates follow each agent's model selection and the model used to
  combine results, including a separate combine call for each repeated item.
- Resizing panels remains usable when local storage is unavailable. Reloading
  media retries playback. Changed spreadsheets keep a valid worksheet and page
  or open the first available one.
- Project overviews find their automation results even when other projects have
  more recent activity.

## 1.4.4 — 2026-11-05

- Add an optional **Note from the author** when setting up a review. Every
  review agent receives it, and it stays with the saved run, preview, and report.
  The CLI accepts `--author-note` for `run`, `check`, and `batch`.
- **Projects** brings projects and chats together, with search, **No project**
  and **Archived** filters, and controls to move chats between projects.
- Review setup groups document, design, and model choices more clearly, with
  updated model menus and dropdowns.
- Pipeline opens **Home** at startup by default. Choose **Continue where I left
  off** in Settings to reopen the last project, conversation, or review.
- Closing Pipeline protects active work and handles shutdown more reliably.
  Windows and Linux include window controls in the app's title bar.
- Improve project archive portability, manuscript source paths, saved settings,
  process cleanup, and review recovery and budget handling across platforms.

## 1.4.3 — 2026-11-04

- **New review → Models for this review** chooses one model, with its thinking
  level, for the whole review. Orientation, parallel and sequential steps,
  combining results, LLM PDF extraction, and revision comparison all use it.
  Stages that Settings or the workflow assign to another model are listed
  under it, and **Use the review model for everything** switches them for that
  review. `pipeline-cli run` and `batch` accept `--model` and
  `--model-everywhere`.
- Pipeline no longer shows a bare "default" model. Menus, Settings, the
  console, and saved reports name the model and who chose it, for example
  "Opus 5.5 (Claude Code's choice)". The console warns when a CLI uses a
  different model than expected.
- **Settings → Model defaults** starts with the default review model, then
  second-opinion models for parallel steps. Stages with their own model are
  grouped under **Stage exceptions**.
- The **Review overview** is a numbered timeline. Step 1, **Prepare document
  bundle**, holds Extract and Orient. Each later number is a group of steps
  that run at the same time. Review steps show their agents, web search,
  fan-out, and run conditions.
- Review progress uses the same numbers and names as the overview. Steps that
  run one after another each get their own row, titled with the step's name.

## 1.4.2 — 2026-11-02

- Conversations, reviews, and automations recover more reliably after interruptions.
  Failed attempts keep their files available for inspection, and review limits
  are reported more clearly.
- Files preserve drafts through renames, handle external changes more carefully,
  and give clearer errors when a preview or file operation fails.
- Browser tools handle redirects, request limits, and cancellation more reliably.
- PDF extraction handles blank pages, concurrent reviews, and recognition failures
  more clearly. Word imports preserve more symbols and report unsupported content.
- Settings, saved credentials, version control, and report exports handle errors
  more consistently.
- Update errors for read-only locations explain how to retry. On macOS, the
  message directs you to move Pipeline to Applications and reopen it there.
- macOS release builds default to building signed and notarized installers for
  both Apple Silicon and Intel.
- ChatGPT connections require Codex 0.165.0 or newer. Older versions show an
  upgrade message before sign-in instead of failing on the review configuration.

## 1.4.1 — 2026-11-01

- On Windows, the PaddleOCR-VL Full Parser can read pages with your graphics
  card. Install **Graphics card recognition** in **Settings → Reviews** after
  the Full Parser. It works with NVIDIA, AMD, and Intel graphics, downloads
  about 1.9 GB, and comes with **Use graphics card** under **Advanced parser
  settings** to turn it off. If your graphics card runs out of memory, the
  review stops and shows the error.
- On Windows, the Full Parser now asks for 4 processor cores when it reads pages
  on the processor. To change that, use **Processor cores** under **Advanced
  parser settings**.
- The Windows installer is a little larger because it includes the signed
  graphics card tools.

## 1.4.0 — 2026-11-01

- Projects have a **Version control** tab under **Library**. See what changed
  in each file, commit, switch branches, browse history, and undo an unpushed
  commit. Push and pull to GitHub, Bitbucket, or any Git host with your
  computer's Git sign-in, open pull requests, and resolve merge conflicts by
  choosing a version. Pipeline warns about files over 100 MB and sends discarded
  changes to the Trash.
- Pipeline no longer reopens on **Settings** or **Help**, including after an
  in-app update. If you last used either one, it opens **Home**. Your last
  project, conversation, or review still reopens as before.
- **New chat** on **Home** now starts a new conversation. Before, it opened your
  latest conversation, or left the message box greyed out if you had none. The
  conversation page also offers **New conversation** whenever none is open.
- On Mac, **View → Hide Sidebar** folds the sidebar, like the button at its top.
  Control+Command+S does the same.
- The **Get started** guide no longer asks what you work with. It opens on
  **Connections**, and **Next steps** shows the same suggestions to everyone.
- A conversation with no project can now create and change files. It has a
  private working folder that lasts as long as the conversation, and
  **Reveal working files** in its actions menu opens it.
- **Files** now has a folder tree. You can create, rename, move, and add files
  there, send items to the Trash, and search inside files. Renames can be
  undone, and open tabs and drafts follow the file.
- **Files** opens more types: TIFF, Excel, Jupyter notebooks, rendered HTML,
  Word text, audio, and video. Images have zoom and rotation.
- **Files** no longer shows Stata files, which are usually too large to read there.
  They show their size, with **Open externally** and **Reveal in folder**. Saved
  datasets keep their previews.
- Large PDFs, images, and media now open in **Files** without the 32 MB limit.
- Open files update when they change on disk. If you have a draft, Pipeline
  tells you and keeps it.
- **Files** has a cleaner design. One search box replaces the two finders, and
  file actions moved into a **+** button and a menu on each row. **Save** appears
  once you change a file. You can hide the file list, and code colors are easier
  to read in dark mode.
- Code now has the same colors in the editor, previews, and changes, and more of
  it is colored: more Stata commands and macros, C types, and HTML tags. `.htm`
  and `.ltx` files are recognized, and C++ files now have colors in the editor.
- The source editor no longer loses characters when you type quickly. This
  affected **Files** and **Manuscript**.
- Double-clicking a build's PDF, **Find line in PDF**, and error links now work
  when the manuscript builds in a subfolder.
- **Manuscript** is now a writing page. It opens your main TeX file by itself,
  **Build** suggests the settings, and each finished build opens beside the
  source without an extra step.
- Project pages show their main views as tabs, with the rest under **More**.
  Pages open on your work, and setup forms are folded until you need them.
- In the sidebar, the project's name now switches projects and opens
  **Project settings**.
- Dark mode is now neutral gray. Buttons, selected items, and page backgrounds
  no longer have a green tint, and green is kept for status, such as a finished
  step or an installed tool.
- **Open externally** works again for files in a project and in reviews. It
  now declines programs and scripts. Files in excluded folders no longer look
  editable.
- Pipeline stays smoother during long sessions. A streaming response, typing,
  and a running review no longer redraw the whole window, and switching between
  conversations keeps the model list. The window opens sooner with a long review
  history. Long API responses, file open, search, and git refreshes are faster,
  and returning to the app no longer adds to a project's saved data.
- Long conversations open much faster. A conversation now shows its latest 50
  messages, and **Show earlier messages** brings in the rest.
- Returning to Pipeline no longer reads the whole project folder. It now compares
  each file's size and modified time. **Refresh file list** still reads every
  file.
- Research automations and research discovery can send their conversation turns
  again. Before this, every run stopped at its first step.
- Research discovery shows **Needs attention** with a **Retry** button, and
  **Retry** works after a failed turn. Quitting or restarting during a step no
  longer ends the run: reopen Pipeline and choose **Retry**. A run that has ended
  for review shows **Stopped: needs review**.
- Schedules keep running through ordinary project activity and app updates. If a
  conversation's access, research profile, or folder changes, choose **Use
  current conversation settings** on the schedule to accept the change.
- **Review and revise** saves only the assistant's final answer to `paper.md`, not
  its progress messages.
- Opening a folder no longer runs programs named in that folder's own Git
  settings, such as filters, hooks, signature checks, or SSH commands. **Check
  GitHub**, **Check for updates**, and the fetch step of **Pull** ignore those
  settings too. **Commit**, **Push**, and the merge step of **Pull** still use
  them. If a repository needs its own connection setting, such as an SSH command
  for a second account, these checks can fail. The error names the setting, and
  `git fetch` in a terminal still works. They also no longer fetch a remote that's
  a group of remotes or that uses a Git helper program. Use a terminal for those.
- Pipeline refuses to open programs from reviews, conversation links, and **Open
  external editor**, including files marked executable, and points you to the
  file's folder. More Windows and Mac program types are recognized, including
  Python files on a Mac.
- **Load more** on a large text file no longer freezes the app.
- Files you uncheck in **Changes** stay unchecked after you visit **History** or
  choose **Open in Files**, so they can't slip back into a commit.
- Stopping a review now stops parallel reviewers, merges, and model-based PDF
  extraction, including their running processes. Stopping a single running step
  works, usage totals and limits count parallel calls, and these calls appear in
  `run.log`. Two reviews running at once can no longer stop each other's
  processes.
- Folder reviews, including **Replication Package Readiness**, no longer fail at
  launch on large packages, Git repositories, symbolic links, or folders with
  many files. The review reads a private copy, the preview and `check` warn when
  files won't fit, and the log lists everything left out.
- Word documents no longer lose paragraphs after a table with an empty last cell,
  or text after a text box, and text box contents appear once.
- The Reference check now finds bibliographies in Word documents and PDF text,
  and says so when it finds none.
- LaTeX papers with an embedded bibliography, a `.bbl` file, or a `.bib` file that
  can't be fully read no longer get false reports of undefined citations. Large
  and Latin-1 `.bib` files are now read.
- Word comments can be added to earlier reviews after an extraction update, and a
  file that really changed is still refused. An older review with no captured
  copy of the file can still get this refusal.
- Reports no longer lose text between unspaced inequalities such as `if N<T and
  T>0`, in prose or in math.
- Negative values now save correctly in **Manual value** and unit conversions.
- Turning off or removing a step in the review designer no longer leaves hidden
  dependencies that block **Save**. If another step runs once for each item in
  that step's results, the designer says so and asks you to change it first.
- Project views show new command profiles, saved plans, results, and sources when
  you return to them, and your unsaved form entries stay in place.
- In **Review edits** you can accept selected changes from a file more than once.
  The diff shrinks, a confirmation appears beside the button, and finished files
  leave the list. Undo restores what you accepted.
- API conversations with **Internet access for commands** on and **Allowed command
  sites** blank no longer run commands. List the sites you need. ChatGPT and
  Claude Code conversations still treat blank as public internet.
- The conversation browser checks every redirect, so a public page can't send it
  to a private or local address. Links that redirect to another site, such as DOI
  links, open at the real address. Images, scripts, and other parts of a page
  that redirect to a different site don't load.
- ChatGPT conversations keep working after you rename or move their project
  folder.
- Conversations on API or Claude Code connections, and ChatGPT conversations that
  start on a new thread, no longer lose earlier messages after long runs of tool
  activity.
- Anthropic API conversations no longer fail when the assistant uses a tool with
  no inputs, such as listing project files.
- API replies can run much longer. A reply that still hits the model's limit stays
  in the conversation with a clear message.
- Sending a message while another conversation or an automation is running no
  longer hangs. The message stays in the box, and a notice names what's running
  with a button to open it.
- A response waiting for your approval now shows a notice on every page, and the
  Activity row opens that conversation.
- Leaving a conversation just after sending no longer puts the message back in the
  box, so it can't be sent twice. If it wasn't sent, it comes back with an
  explanation.
- Moving or copying your research data folder no longer breaks your stored files.
  Pipeline updates their locations when it opens. If any file is missing, Pipeline
  keeps all your research files and explains why, rather than calling them unused.
  Temporary command files and database backups can still be removed.
- If a saved file is missing, **Export research backup** names what's affected and
  lets you back up everything else. Restoring that backup lists what was left out,
  and those items stay in your projects marked unavailable. A backup that could
  never be restored is no longer written.
- Commands can use input files of any size. Files over the limit keep their hash
  but aren't saved. Declared outputs over 200 MiB are listed as not kept, and the
  run keeps its logs and real result. Input problems now say what's wrong, such as
  not found, a link, or unreadable.
- Restoring a backup refuses any file whose database contains objects Pipeline
  didn't create, so a crafted backup can't keep saved approvals.
- **Files** now opens CSV and TSV files as a table of the first 100 rows,
  exactly as written in the file. **Load more** adds the next 100 below them,
  and large files open at once.
- The table shows the row total only once you reach the end of the file, and
  marks any cell too long to show in full as **Clipped**.
- **Resume** now always runs the review design saved with that run, even if you
  have since selected another. **Regenerate** does the same, and picks up your
  edits only when that design is the one selected now.
- **Resume** and **Regenerate** now work for reviews with a secret variable:
  Pipeline asks for the value again and never saves it. Variables added to a
  review design since the run now use their defaults.
- Long scanned documents with many extraction notes no longer fail at the
  orientation step after three paid attempts.
- Exhausted OpenAI and Gemini credit is now recognized as a usage limit, so
  **Continue after an account usage limit** runs instead of showing "Rate
  limited".
- When the final step fails and a review design names no final step, the report
  now says **Final report unavailable** instead of showing one reviewer's
  analysis.
- Reports no longer lose an opening paragraph that begins with phrases such as
  "Looking at" or "Here are".
- Opening Review history and using **Resume** no longer fail or skip interrupted
  runs when the history is large.
- ChatGPT reviews no longer stop after a few hundred Paper Reviews. Pipeline now
  clears old saved call records on its own.
- The Batch panel now shows a document as failed when any of its steps failed,
  including when all of them did, instead of done.
- A step that runs past its time limit on Claude Code or Codex now says it timed
  out, instead of suggesting the system killed it, and Pipeline no longer starts
  another call in that moment.
- LaTeX files that aren't UTF-8 can now be reviewed. Pipeline reads them as
  Windows-1252 and adds a quality note.
- LaTeX projects over 512 files or 256 MB no longer stop the review. Figures
  past the limit are left out and listed in the quality notes.
- **Stop** and the message box no longer stay locked on a ChatGPT response that
  ended when Pipeline quit or updated. Reopening the conversation marks that
  response as interrupted, or shows how it really ended.
- A ChatGPT conversation whose first message failed can be used again. The next
  message continues on a new thread that carries the conversation's history,
  instead of failing with "no rollout found".
- A ChatGPT conversation now keeps its thread after a reconnect, so the next
  message no longer loses earlier tool output and reasoning.
- API conversations no longer stop after one hour while a tool runs. Long
  research runs keep going, with one hour of model time and four hours of tool
  time per response.
- Claude conversations no longer time out because of long commands. Command time
  now counts toward the four-hour tool allowance, not the 15 minutes of model
  time.
- When Claude can't start, for example after its sign-in expires, Pipeline now
  says **Message not sent** and restores your draft, instead of saying it could
  not confirm delivery.
- A wrong tool call no longer ends an API or Claude response. The assistant sees
  the error and can correct itself.
- **Approval requested** now shows any extra file or network access that **Allow
  once** would grant. **Allow once** is hidden when Pipeline can't describe the
  access or the request doesn't offer it.
- Projects with more than 500 conversations no longer hide the older ones. Use
  **Show older conversations** in the sidebar, and **Search** and
  **Conversations** now cover them all.
- On Windows, a slow WSL start no longer sends Claude conversations down the
  wrong sign-in path. Pipeline waits longer and then asks you to try again.
- **Restore research backup** now moves command folders, run receipts, and saved
  plans with each project you point to a new folder, so commands can be approved
  again and result checks keep working. A project restored without a folder asks
  you to attach one.
- **Project package** imports no longer carry the sender's decisions. Notes and
  claims they accepted and evidence they confirmed arrive as proposals marked
  **Imported**, stay out of future conversations, and don't count as support
  until you accept or confirm them. Imported command runs say they didn't happen
  on your computer.
- **Paper files** replaces **Compiled PDFs** when you share a project, and is on
  by default. Your coauthor gets each paper's own file, so PDF pages, the
  captured file, and Reviews work after import. A file over 64 MB stops the
  export and is named; turn off **Paper files** to send extracted text only.
- **Project package** exports now include every selected source and paper, not
  only the newest 500. A selection over the 5,000-item limit is refused with a
  count of what it holds.
- **Claims & evidence**: comparing results no longer marks stale evidence as
  current, and a comparison must use results from the run the evidence points
  at. A passing check keeps your confirmation; a failing one replaces it so you
  can see it.
- **Claims & evidence** and **Overview**: an accepted claim now counts as
  supported only by a current link you confirmed or a check passed. A model's
  suggestion or a failed check no longer hides the warning.
- **Export research backup** no longer stores a copy of every PDF page the
  assistant reads in the database, and older copies are left out of backups, so
  a long reading history can't push a backup over its size limit.
- **Disk use** now opens however many files a conversation folder holds. Sizes
  it can't finish counting show as "at least", and cleanup still works for
  temporary command files.
- **Export research backup** no longer fails because of conversation working
  files. Files that are unreadable, change during the backup, or don't fit are
  left out and reported.
- **Local jobs**: A running command no longer locks the whole project. Commands
  in the same project now wait in line and run one at a time. Saving,
  annotating, creating tasks, and accepting edits keep working, and only the
  files the job reads or writes are held back, with a message that names the
  job.
- **Accepted file** checks no longer fail while a command is running.
- **latexmk** rebuilds where nothing changed now count as finished, with the PDF
  attached. If a real input change leaves an output unwritten, the run still
  fails, and **Local jobs** names the output.
- **Review edits**: A conversation's old working copy is removed from the
  project folder when the next message replaces it. Copies with edits you
  haven't accepted or reviewed stay, and **Undo** still works.
- **Saving on exFAT and network drives**: Saves, accepted edits, and Undo now
  work on drives without hard links, and they still never overwrite another
  edit.
- **Stored text and datasets**: Pipeline now writes these files in one step, so
  a full disk or a crash can't leave a cut-off copy. A cut-off copy left by an
  earlier version is repaired the next time the same content is imported.
- **Papers**: Importing a file that matches an earlier revision now selects that
  revision, applies the new title and role, and marks evidence on the other
  revisions as out of date.
- **LaTeX folder imports** now read Latin-1 files. Files that can't be read, or
  that don't fit the 16 MB text limit, are named in the import's quality notes,
  and the paper shows as partial instead of complete. Partial papers can still
  be attached.
- **Excel**: Comma and Currency columns are no longer listed as date columns,
  and accounting styles now show their real format.
- **Excel**: In the file viewer, blank rows no longer shift later rows up on
  pages after the 25th row.
- **CSV and TSV**: Imports now work up to the stated limits of 32 MB, one
  million rows, and 2,000 columns, without the hidden two-million-cell cap.
- **Experiments**: A specification grid left with an unknown run after a forced
  quit can now be cancelled. **Continue without this run** keeps that run as
  unknown and pauses at the next specification.
- **Automations:** One automation that can't be saved or read no longer stops
  every other automation. A research automation that outgrows its record limit
  now goes to **Needs attention** on its own.
- **Automations:** A long reply now reaches the next step, even after more than
  100 progress messages. A reply over 512 KiB fails the step with a clear
  message, and the complete reply stays in its conversation.
- **Research automations:** The challenge step no longer stops on a large
  **Additional review** or many sources.
- **Research automations:** A long question in Chinese, Japanese, or Korean no
  longer stops the automation from starting that investigation.
- **Research discovery:** A finished run no longer ends blocked at its last step
  because of an unsent draft or a change in research context in the project
  conversation.
- **Research discovery:** A step that reaches its time limit no longer ends the
  run. Pipeline waits for it to stop, then offers **Retry**.
- **Research discovery:** **Choose projects to develop** now waits as long as
  you need, and **Finish within (hours)** doesn't count that time.
- **Automations:** A step waiting for a free slot in a Side by side automation,
  and a waiting research automation, no longer fill **Activity log** with
  repeated entries or cause "changed; reload" errors.
- **Scheduled automations:** Each scheduled run now keeps the original
  conversation's selected sources.
- **Scheduled automations:** The **Scheduled** tab now shows **Waiting for the
  previous run** with **Open previous run**, instead of a past run time.
- **Scheduled automations:** **Delete schedule** stops future runs and keeps
  past runs in **History**.
- **Automations:** Finished runs now leave **History** 30 days after they end,
  once you've opened them or if they saved no result. Their saved files go too,
  and their scheduled conversations move to the archive. A result you haven't
  opened stays.
- **Wait for input:** Past its deadline, an automation still takes your input
  and continues with a new deadline. **Retry unfinished actions** does the same,
  and the form is hidden when a run can't take input.
- **Research automations:** **Retry interrupted action** no longer charges the
  time Pipeline was closed, so a restart can't use up the budget.
- **Research automations:** **Check saved results and update status** now
  settles a step lost in a restart and says what it found.
- **Research automations:** Retry errors now use plain language.
- **Files** no longer replaces text you type while it checks a changed file.
  Your draft stays, and the tab tells you the file changed on disk.
- **Files** checks folders less often on a busy machine. It stops re-listing
  them while a response is streaming, waits for a slow folder to finish before
  checking again, and no longer ties up conversations and saves on a slow
  network folder.
- A PDF keeps working when a sync client or a branch switch touches it without
  changing it, and you keep your place.
- A tab whose file is gone now closes with a readable message. A file that can't
  be read says so instead of staying on "Opening…". Any retained draft is kept.
- **Move to Trash** on a folder closes every tab inside it.
- Drafts in tabs you haven't opened since restarting now follow a **Rename** or
  **Move**, including when a parent folder moves.
- A file that disappears and comes back, as with a rebuild, a branch switch, or
  a restore from the Trash, is watched again and reloads.
- A CSV or note that starts with "BM", such as a column named `BMI`, no longer
  opens as a broken image.
- **Rename** and **Move** now work for files on exFAT drives and on network
  shares without hard links, and still refuse to replace an existing file.
- On Windows, **Move to Trash** and **Discard changes** refuse on a network or
  removable drive, which has no Recycle Bin, and leave the file in place.
- On Windows, **Open externally** and **Reveal in folder** now work for project
  files, conversation files, and the manuscript's external editor.
- **Open externally** refuses more file types that could run or install
  something, including `.iso`, `.vhd`, and `.inf` files and Windows app
  packages. **Reveal in folder** still works for them.
- **Load more** text from one file no longer appears in the next file, or in a
  newer version of the same file.
- Choosing a found location under **Find between source and PDF** now opens that
  file at that line, so the file menu and the editor agree.
- **Keep this branch's version** and **Keep incoming version** now ask first and
  move your current copy of the file to the Trash, so a hand merge is never
  overwritten by one click.
- **Version control** no longer mistakes new files such as `Final Summary.docx`
  or `Table S1.tex` for submodules, so **Open in Files** and **Discard changes**
  stay available for them.
- **Version control** keeps your commit message when you change tabs or choose
  **Open in Files**. A running push or pull keeps its **Stop** button, and a
  failure that happens while you are away is waiting when you return.
- Choices on **Version control** that change files now wait while a response is
  running, as they do in **Files**, and while a local job is running, naming the
  job. A commit that leaves out the job's files still goes ahead. If a file has
  an unsaved draft, Pipeline asks first, because Git uses the saved copy.
- A repository whose remote is a shared-drive path or another address Pipeline
  can't shorten now shows **Push**, **Pull**, and **Check for updates** instead
  of **Connect remote**.
- When **Publish branch** is refused because the remote already has commits, the
  message now says what you can do: connect an empty repository with **Change
  remote…**, or combine the two from a terminal. A refused **Push** now says to
  check for updates first, so **Pull** appears.
- On a Mac without developer tools, **Version control** now says Git isn't
  installed instead of "Git can't read this folder", and stops raising the
  system install dialog on every refresh.
- **Chat only** layout: file links in a reply, **Open** on a source chip, and
  **Review edits** now bring the project pane into view instead of opening
  behind the chat.
- Opening an empty project during a running response no longer leaves the old
  prompt, partial reply, or "is working…" status on that project's page. The
  response keeps running in its own conversation.
- Returning to a running conversation now shows your message once and the whole
  reply so far, including what arrived while you were away.
- Pipeline now reopens the project, conversation, and project view you were last
  in, even when you moved there from inside the project page.
- A failed model or thinking save no longer stops you leaving the conversation.
  The **Model and thinking** chip goes back to the saved choice, so selecting
  the same model again retries the save.
- Opening a conversation from Home, Search, or **Conversations** can no longer
  leave the sidebar saying "No conversations yet."
- Changing the selected review now shows **Checking system** in the sidebar
  while the check runs, not a false **Setup needed**.
- Importing a paper, accepting a note, creating an outline, or merging records
  from another project now updates **Documents**, **Action items**, and the
  **Overview** straight away.
- **Search & collections** keeps your results when the index changes and tells
  you to search again, instead of clearing the list when you come back to the
  window.
- **Command settings** has a **Time limit (seconds)** field, shows the limit in
  **Review command before running**, and lets you **Edit** a saved profile. New
  commands still default to 300 seconds, and the longest allowed is 7,200.
- **Tables & figures** now accepts a **Python script** profile for figures and
  lists only profiles that start Python, including a project `.venv`
  interpreter.
- **Preview review of selected passages**, the impulse-response **Numeric
  series** list, and **Add exact source** show each passage's quote or series
  name instead of the same label on every row.
- A paper opened from **Search & collections**, a source chip, or the
  **Overview** no longer starts with a stray "Page null region" bar or an old
  passage from another document. Closing a comparison also forgets its position.
- **Open exact passage** in **Result links** now opens the saved passage, and
  citation buttons in **Citation-key navigation** open the manuscript at that
  citation.
- The red project error can now be dismissed. It clears when you start another
  action or change views, and a possible duplicate source now shows as a notice,
  not an error.
- Failed actions in project views show the real message instead of "[object
  Object]", and a failed reload on **Specification grids** can no longer take
  down the project view.
- A refused save in **Theory** and similar long pages now scrolls its message
  into view, and save confirmations appear next to the section you saved.
- **Discard this edit**, **cancel** on a running grid, and **Combine** on a
  finding now ask first and say what is lost.
- Choosing another record in **Response matrix**, **Theory**, **Literature**, or
  **Experiment** now asks before replacing text you haven't saved.
- **Focused re-review** now appears in **Responses** without ticking the
  findings import box.
- **Create action item** keeps you in the reader and offers a link to **Action
  items**. **Propose revision** goes to **Review edits**.
- **Reviews & findings** has a **Track findings** action that starts **Findings
  across reviews** for this project and adds later reviews to it.
- **Add new version** now works from an earlier version, and says why if that
  version's paper is gone.
- **Use this check's results as the Review's findings** no longer adds a format
  the save refuses, so a Pipeline check can publish findings and the review
  designer saves. In **Schemas**, a Pipeline check now reads **Pipeline writes
  this result**, with nothing to edit.
- Choosing **After dependencies (sequential)** for a step with several agents or
  **Run once for each item** now says what will change, keeps the first agent,
  and turns the repeat off, so the review saves. **Run once for each item** is
  unavailable on a sequential step and explains why.
- A long step name now produces a step that saves, and step names stop at 200
  characters. An imported step whose name matches an existing step gets a short
  numbered id.
- **Schemas** now accepts Pipeline's own findings format, so **Use findings
  schema** can be edited and the Grant Proposal Review formats can be changed.
  Reviews that follow Pipeline's current findings format now show **Structure**
  and **Example response**.
- The **Issues** tab now shows **Reviewers:** for Paper, Slide, and Grant
  reviews, and the search box finds a reviewer by name.
- **Evidence** on an issue now shows the web link or DOI of an outside source,
  with its publisher and access date, and **Export all decisions** includes
  them.
- An evidence link to a source file now opens the file at the cited line instead
  of the top.
- **Apply decision** no longer replaces a note: the rationale is added after it.
  It changes only the issues your filters are showing, and it says how many
  changed and how many hidden issues it left alone.
- **Review history** now updates when a review fails or is cancelled, so the row
  stops showing "running" and **Resume** becomes available. Reviews that start
  while the page is open now appear without choosing **Refresh**.
- **Sources** now lists `findings.json` and named products under **Findings and
  products**. Any file in a group Pipeline doesn't recognize appears under
  **Other files** instead of being hidden.
- The prompt editor no longer warns about `{var:…}`, `{input:…}`, and `{item}`,
  or about `{orientation}` and the other placeholders in a parallel step.
  Parallel steps now offer **Insert** chips.
- **Browse…** and **Choose…** for an extra input now follow that input's allowed
  file types, and offer Markdown and text files when none are set, so a rubric
  in `.md` can be picked.
- Issue text and **Compare findings with AI** now show equations and clean
  formatting the way the **Report** tab does.
- Installers now include `THIRD_PARTY_LIBRARIES.txt`, which lists the Rust and
  JavaScript libraries in the app with their licenses and license text.
  **Third-party notices** also name the math fonts, PDF fonts, and PDF decoders
  the app includes.
- The **Privacy** page now describes **Version control**: Pipeline commits,
  merges, and pushes only when you choose to, and **Push** and **Publish
  branch** send your commits to your Git host. It also says when browser and
  command software download.
- The guides now give the real path to **Web search**, **Browser interaction**,
  and command internet settings: **Assistant settings → Manage agent profiles… →
  Access & inheritance**.
- The **Analyze** guide now says that commands the assistant started stop with
  its turn. Only commands you start yourself keep running when you stop the
  assistant.
- The command-line guide now shows step settings and analyzer steps that pass
  `workflow validate`.
- **Reference check:** A reference is reported as retracted only when its
  Crossref record is confirmed to be the cited work. If the record may be a
  different paper or another version, the finding says the retraction could not
  be confirmed.
- **Reference check:** When Crossref lists a journal article and a working paper
  with the same title, the check now picks the one that fits the reference, so
  the cited version's retraction status is the one looked up.
- **Reference check:** The check no longer looks clean when lookups don't
  finish. If Crossref can't be reached, you keep the results that need no
  network, and a finding says which online checks did not run. It also reports
  how many references went unchecked after a partial outage or past the limit,
  along with failed retraction lookups, partial matches, and malformed DOIs,
  including those in Word and PDF bibliographies.
- **Reference check:** Authors with accented names, such as Müller, Sørensen,
  and García, now match Crossref however the bibliography spells them. Style
  commands, macro definitions, and commented-out citations are no longer
  reported as missing citation keys.
- **Replication package check:** **Files read by code** no longer flags files
  found through `../` paths, files the package writes itself, or log and output
  files. If a package is too large to list in full, the check says so instead of
  reporting files as missing.
- **Replication package check:** Random seed warnings no longer appear for
  `e(sample)`, a variable named `sample`, `default_rng(SEED)`, or Julia's
  `seed!(1)`. README keywords match whole words, so "programs" no longer counts
  as a mention of RAM.
- **Replication package check:** LaTeX strings passed to `esttab` are no longer
  reported as backslash paths, and paths inside Stata `/* */` comments are no
  longer reported as hard-coded.
- **Export as HTML** and Word exports: Equations now keep their exact LaTeX
  source in HTML, Word reports, Word comments, and PDF notes.
- **Shareable report:** `report.md` now holds only verified findings, as the
  package says. In **Custom selection…**, the report is labelled **Full report ·
  Includes unverified findings** and asks for confirmation.
- **Settings backup:** Restoring a backup now brings back the default model,
  Review limits, and the other saved settings. API keys and connection modes
  stay as they are on this computer, and settings an older backup never recorded
  are left unchanged.
- **Saved reviews:** A custom review that fails current checks now stays in the
  list, marked **(needs repair)** with the reason. You can open it, fix it,
  export it, and keep it in backups.
- **Saved reviews:** Older review files now read the paper and earlier reports
  as they were designed to, instead of running with nothing to read. A file that
  can't be converted safely is refused with a clear message.
- **History**: A Review that was force-quit before its document was saved, or
  just after its report was saved, no longer stays marked as running forever. It
  now shows as interrupted, so it can be renamed or moved to Trash.
- **History**: Runs are ordered by when they actually started, so a
  daylight-saving or time-zone change no longer puts them out of order. The same
  order decides which runs automatic history limits remove and which earlier
  report a revision comparison uses.
- **Regenerate**: A cancelled or failed Review can now be regenerated while
  another Review is running, instead of failing with "This run predates re-run
  support". Real problems, such as a report over the size limit, now show their
  own message.
- **Resume**: Steps that depend on a skipped step are now reused instead of
  running again at full cost, including after a Review was interrupted.
- **Automatic history limits**: With several Reviews running, these limits no
  longer move a Review that just finished, or a run being re-run from, to Trash.
- **Saved runs**: A very large report or page image that a Review already saved
  is no longer deleted when the Review finishes.
- **Folder Reviews**: An unchanged folder now keeps the same fingerprint from
  one Review to the next, so it is recognized as the same input.
- **Report header**: **LLM**, **Model**, and **Effort** now show what actually
  ran. A Review that used more than one shows "Mixed; see run summary".
- **Supporting files**: When a step's file selection matches more than 500
  files, the step and the log now say the list is incomplete.
- **Multi-agent steps**: If a merge stops unexpectedly, the step now keeps each
  agent's output instead of silently losing them.
- **Revision comparison**: The comparison no longer resubmits a request after an
  uncertain provider result or a sign-in or capability error.
- **Shared context**: The cache warm-up no longer counts as failed when a
  reasoning model reaches its small output limit, so OpenAI Reviews keep their
  prompt cache routing for the whole run.
- The assistant can now read web pages in older encodings such as ISO-8859-1 and
  Windows-1252, which are common on university and statistics sites. These pages
  used to be rejected as binary files.
- Quitting or restarting for an update now stops a running ChatGPT response
  cleanly, so a running command no longer outlasts Pipeline.
- Deleting or moving a conversation while a response runs elsewhere now tells
  you to wait for that response or stop it, instead of mentioning private
  storage.
- An approval is no longer lost when a response produces a burst of activity,
  and the open conversation catches up by itself after live updates are missed.
- A message sent with ChatGPT no longer erases text you typed while it was
  sending, and it no longer returns as a draft that could be sent twice.
- A ChatGPT response no longer waits forever on a request Pipeline can't answer.
  Pipeline now refuses the request at once and the response continues.
- **Sign out** of ChatGPT now also removes the older Conversation and Review
  sign-in files that the shared account was copied from.
- Browser setup in Assistant settings now starts the browser once. If Windows or
  security software blocks it, setup says so instead of reporting ready.
- A Claude message is now saved before its turn starts, so pressing **Stop**
  right after sending can't lose it.
- Slow local models can now answer for as long as their reply keeps arriving. A
  model that goes silent for 10 minutes is now reported as silent, not as a
  dropped connection.
- **Git worktree** task copies no longer fail when your shell prints text at
  startup, such as a greeting or `conda` notes.
- If a **Git worktree** or local task copy can't finish, Pipeline now removes
  the folder and branch it had started.
- CSV files that end in blank lines now import, a file with an uneven row names
  that row, and a file not saved as UTF-8 tells you how to re-save it.
- A failed `.pwex` import into a new project no longer leaves an empty project
  behind.
- Older open import conflicts stay listed, **Keep local** isn't asked again for
  the same two versions, and **Take imported** refuses an imported copy with no
  content.
- A `.pwex` package can no longer store a file under a name that doesn't match
  its contents.
- A command that never started is now recorded as `failed`, not as an unknown
  outcome.
- Follow-up messages marked `attention` now have **Dismiss**, which ends the
  message without resending it and frees its place in the queue.
- **Refresh** no longer fails when a file disappears mid-scan or a subfolder
  can't be read, and missing files leave the list after being reported once.
- Exported transcripts now label replies **Assistant** instead of **ChatGPT**,
  whichever system wrote them.
- A BibTeX field with a stray quote now gives an error naming the field, instead
  of failing with "Database worker ended".
- Comparing a run's results with themselves can no longer pass as a check, and a
  passing check restores a confirmation that a failed check had replaced.
- Staging a publication into a copy with a job running now refuses before
  writing any file.
- If an acceptance of selected changes was interrupted, the message now says to
  choose **Undo** under **Accepted edits**, instead of reporting an external
  change.
- **Maximum reviews** now gets enough actions for every review you allow, so
  **Review and revise** reaches the review limit you set instead of stopping
  early for attention. The automation guide now gives the correct **Action
  limit** of 1,024.
- Research discovery and research automation exports, new project names, and
  error messages now use the names shown on screen. Exports save as
  `research-discovery` and `research-automation`.
- After **Check saved results and update status** recovers a delivered result,
  the next conversation step runs without asking for **Use current conversation
  context**, unless the conversation's settings really changed.
- A step that runs out of time now says "This step reached its time limit"
  rather than reporting that it was stopped.
- Evidence previews now show text for files over 128 KiB that were cut inside a
  character, such as Chinese or Japanese text.
- Research discovery can keep a longer paper history by saving older manuscript
  versions in their files. **Earlier manuscript versions** and the ZIP export
  still show them in full.
- **Stop** now works on an automation that has reached its context budget.
- Automations no longer loses its list when the run you last had open was
  cleaned up. The page shows the list without that run.
- A Review used by an automation is no longer held back from cleanup if Pipeline
  quit just after saving the step, or if history cleanup ran while another
  Review was in progress.
- **Version control**: A push that fails because of a connection timeout now
  says Pipeline could not reach the remote, instead of saying Git took too long.
  A hook that prints unusual characters no longer hides Git's error message.
- **Version control**: A file whose only change is its permissions, or a rename
  with unchanged contents, now says so instead of showing "No changes to show."
- **Files**: Adding a file that already exists, or choosing **New file** with a
  name in use, now says "Already exists" and names the path.
- **Files**: Renaming a file to change only the case of an accented first
  letter, such as `École.tex` to `école.tex`, now works on Mac and Windows.
- **Files**: A folder with more than 5,000 items now lists every subfolder
  first, and an open subfolder shows "First 5,000 items". The notice now
  explains what is missing and no longer suggests a filter that couldn't reach
  it.
- **Files**: `.gitignore`, `README`, `Makefile`, and similar common files can
  now be edited, as can `.htm` and `.ltx` files.
- **Files**: **Load more** no longer repeats or skips text in a large file,
  including files that aren't UTF-8.
- **Reviews**: Images in a Review's rendered Markdown no longer push an open PDF
  out of its viewer, so its pages keep loading.
- **Reviews**: Bare `\input table1` lines in a LaTeX project are now read and
  warned about like `\input{table1}`, and images placed with `\includegraphics*`
  now stay linked to their figures.
- **Reviews**: Word comments and PDF notes no longer show raw Markdown such as
  `**bold**` for structured findings.
- **Reviews**: **Print** no longer stalls on a report with a dollar sign
  followed later by a backslash and an accented character.
- **Reviews**: Saved reports now get a file's usual permissions, so colleagues
  can open them in a shared folder, and a report that replaces another keeps
  that file's permissions.
- **Reviews**: An unreadable configuration from a very old version no longer
  stops Pipeline from starting, and it is kept in the profiles archive instead
  of being deleted.
- **Show earlier messages**: a conversation whose newest saved page holds only
  tool activity no longer shows "What are you working on?" above older messages.
  Pipeline reads back until it reaches a message.
- A conversation that could not be refreshed now keeps "Could not refresh the
  conversation. Showing the saved transcript" on screen, and "Could not load the
  conversation list" no longer vanishes. An error now leaves with the
  conversation it belonged to.
- Opening a conversation while a response finishes in the one you left no longer
  leaves the new conversation blank.
- A message reopened just as it was acknowledged no longer returns to the
  message box, where it could be sent twice. A send that ended without reaching
  the assistant keeps the message box locked until your saved text can be read
  back. If it can't, Pipeline says so, and opening the conversation again
  returns it.
- Opening a conversation from Search, **Conversations**, or the sidebar no
  longer resets that project's tab or changes the layout of the project you
  left. A conversation hidden by **Project only** now opens in view.
- Opening an archived or older conversation in another project now keeps that
  conversation on screen instead of switching to the first one in the list.
- The sidebar's **Conversations** section now keeps up with new conversations,
  titles, renames, and deletions. Opening one that is gone shows a message and
  refreshes the list.
- **New conversation**: answering **Cancel** when asked to discard unsaved work
  no longer leaves an empty conversation behind.
- The message box now keeps your cursor through a response, and takes it when a
  conversation opens, so you can keep typing without clicking back.
- Footnote links now go to the note in their own message.
- If one source can't be read, the other source chips keep their names, and that
  chip says "(could not be read)" in place of an error each time the
  conversation opens.
- Assistant questions that allow a free-text answer now offer **Other…** with a
  field to type in. **Submit** stays unavailable until every question has an
  answer.
- **Move to project…** now holds keyboard focus inside the dialog and returns it
  when the dialog closes.
- Cmd/Ctrl+K no longer opens Search behind a confirmation. Pressing Escape to
  cancel an input-method composition no longer closes the dialog it is typed in.
- Failed file links and **Conversation titles** saves now show the actual reason
  instead of "[object Object]".
- Review settings keep autosaving after a failed save: changing a value back and
  making the same edit again now saves it, and the sidebar no longer stays on
  **Saving…**.
- ChatGPT sign-in, **Sign out**, and **Models & usage** errors stay on screen
  until you try another action instead of vanishing within five seconds.
- The **Reviews connection** settings search result is hidden when OpenAI uses
  an API key, since that control only exists with a subscription.
- Moving to another Settings section through a link or the sidebar while an API
  key is half typed now asks first, and stays put if you decline.
- The review console now shrinks with the window and always leaves room for the
  review above it.
- Long dropdown lists open with the current choice in view.
- Help popups inside subsection headings no longer appear in capitals.
- After one finished report fails to display, other finished reports open
  normally without needing **Try Again**.
- When something you are tracking changes, Pipeline now shows a notification
  that names the project, with **View changes**, instead of a card that covered
  the message box until dismissed.
- **Install update**, **Restart now**, **Show earlier messages**, and the newer
  messages button are readable in dark mode.
- Long file paths now wrap inside notifications and dialogs, and a notification
  stays while your pointer or keyboard focus is on it.
- Conversation labels now say **New conversation**, **Conversation only**, and
  **Project + conversation**, and the project header reads "1 request needs
  attention".
- **Dependencies** now talks about running a review rather than "this workflow".
- Deleting a conversation now warns about "provider history" rather than
  "ChatGPT history", which was wrong for Claude and API conversations.
- The context view now points to **+ (Add to message)**, and **Recent
  responses** shows plain states and readable times.
- **Help** now uses the standard page layout, with a page title and a short
  description.
- **Escape** in a field on a project page no longer jumps to the Overview.
- Links such as **Next: …** on Projects now land on the page they name, even if
  a research item was left open there.
- **Other review collections** buttons open the collection they name.
- **More results** keeps using the search that produced the list, and **Papers &
  sources** clears search hits when you choose another paper.
- **Export** on the response letter disappears once a saved reply, the
  selection, or the format changes, so an old preview can't be exported.
- **Save link** now records the sources you chose even if **Refresh sources and
  impact** reorders the list, and it won't save a source that has left the
  conversation.
- Dataset and source titles taken from a file on Windows now use the file name,
  not the full path.
- Search no longer keeps checking the index while its page is hidden. A failed
  check now says so and tries again.
- Row actions such as **Edit / checks**, **Revise definition**, **Edit as new
  version**, **Preview local rows** and **Review exact plan** now bring the form
  or preview into view.
- **Next source segment** opens each segment at the top and stops at the end of
  the source.
- **Review collections** starts each collection at the top, and a long **Trash**
  list scrolls on its own.
- Specification grids have **Remove factor**, plainly named controls, and only
  the controls that apply to the grid's state.
- **Reading inbox** shows how many items are hidden and adds **Show older**.
- Disabled buttons in **Saved analysis plans**, **Import a data dictionary** and
  **Create review brief** now say what they need, and the dictionary import has
  its own title field.
- The toolchain list under **Local commands** no longer offers a personal shell
  alias. Choose Stata and enter its command under **Advanced argv**.
- The **Drafts & templates** hint now points to **Open externally** under
  **Files**.
- A source, document or project that fails to open now says so and offers **Try
  again**. **Findings across reviews** no longer claims there is nothing to show
  after a failed sync, and filters reset for each collection.
- Pages now use plain labels for stored values such as note types, evidence
  checks and source types, and names such as **Enable importing review
  findings**, **Draft review** and **All review types**. A queued run is no
  longer coloured as a failure.
- Research panel fields now have names that screen readers can announce.
- Warnings and errors that were hard to read in dark mode now use the theme's
  colours.
- A failed job or build list now shows its message instead of "[object Object]".
- **Sources**: An evidence link to a page with no saved image now says "Page 412
  has no saved image." instead of opening an empty panel. When a review saved no
  page images, its page citations are plain text, and a saved report opened
  without a run says when a cited page is missing from the extracted text.
- **Sources**: An evidence link now shows the cited page or file even if you
  left **Open in file tabs** on.
- **Issues**: Issues with no severity, or an unusual one, now have an
  **Unrated** filter. When filters hide everything, the list says "No issues
  match these filters."
- **Issues** and **Compare reports**: Wide tables and long links stay inside
  their cards instead of pushing the page sideways.
- **Compare reports**: **Export diff…** and **Compare findings with AI** are off
  when a report could not be opened, and **Export diff…** is off when neither
  report has any output. A step output that contains a code block now exports as
  one intact block.
- **Report details**: The field that showed when a run began is now labelled
  **Started**. It was labelled "Completed".
- **Export**: The **Export** menu and the custom selection close on Escape or a
  click elsewhere, and the menu works with arrow keys. The package result floats
  over the report and has a dismiss button, so it no longer takes height from
  the header.
- **Report**: A jump from **Contents** or an issue no longer lands under the
  text-size toolbar. **Show failure details** now scrolls instead of pushing the
  report off the screen. Long text wraps inside the report.
- **Sources**: In a report with no saved run, the source list scrolls and each
  source opens at the top.
- **CSV previews**: A table that cannot be shown, such as one with 60 or more
  columns or a stray quote, now shows its text under the notice.
- **Progress**: A stage in which a reviewer failed now shows as failed, not with
  a green check, and screen readers announce it.
- **Report options**: A long form now scrolls, so the title and **Continue**
  stay on screen.
- **Designer**: Clearing a step's JSON schema no longer switches the step to
  Markdown or stops its findings. Use **Return to Markdown output** for that.
- **Designer**: The provider schema preview disappears when you edit the schema,
  and a slow preview can no longer appear under another step.
- **Designer**: Values in **Run only if…** and **Max items** are now read when
  you leave the field, so typing `1.05` or retyping `50` works. A quoted value
  such as `"5"` stays text.
- **Designer**: Discarded edits are no longer offered back on your next visit,
  and switching to a review with a saved draft now offers that draft instead of
  deleting it.
- **Designer**: The overview no longer counts Pipeline checks as provider calls,
  and a step that repeats over an earlier result now names that step.
- **Designer**: In dark mode, section headers no longer show through each other,
  and the **Export** list and bottom buttons are readable.
- **Reviews**: The app now uses one vocabulary for saved reviews, in the
  designer, progress, and export messages. **Start review** is the button in
  both the sidebar and the preview, and the Export menu's archive is the
  **complete archive** in every message.
- **Specialist findings**: The readable form of a specialist's findings now
  keeps cited URLs and DOIs.
- **`pipeline-cli run`** exits with code 2 for a missing input, an unknown
  profile, or an undeclared `--var`, as **`check`** does, so a script can tell
  bad input from a failed run. **`profiles show`** also exits 2 for an unknown
  profile.
- `pipeline-cli --help` and `pipeline-cli help batch` say runs are saved in your
  research data folder, not always in `~/.pipeline/`.
- **Help** explains that **Start review** opens the preview, and that you choose
  **Start review** again to begin.
- **Overview** and the project file list: a folder that can't be read, such as
  an offline cloud folder or an unmounted drive, now keeps its files as they
  were and is reported as not read. Its files no longer show as missing, then
  changed, then added.
- **Check saved results and update status**: a recovered result now continues
  the automation only if nothing else changed while the app was closed. If
  research settings changed too, the next step asks you to review the new
  context.
- Word comments and PDF notes keep text in angle brackets, such as `<treated>`
  or `n<N>`, in a finding's problem, consequence, and recommended action.
- The review progress view keeps an earlier failed reviewer marked as failed
  after you stop the run later on, and only the stage you stopped reads
  cancelled. Screen readers now hear every failed stage.
- The assistant is told when a web page's text may not be exact. A page that
  names no encoding stays readable when it contains one bad byte, instead of
  having its accented characters garbled.
- Model discovery stops after 15 seconds when a provider sends its model list
  very slowly.
- File search in a project folder now stops at its time limit even inside one
  very large folder, and the search result shows it was cut short. Listing a
  very large folder on a slow drive also stops looking for more folders after a
  few seconds and shows **First 5,000 items**.
- Browser setup on Linux now says when the system does not allow the browser's
  sandbox, instead of pointing at security software.

## 1.3.2 — 2026-10-31

- The sidebar is simpler. **Home**, **Conversations**, **Projects**, **Reviews**,
  and **Automations** now sit in one list, and each opens what it holds when you
  need it. **History** and **Designer** moved inside **Reviews**. One **New**
  button starts a conversation, review, project, or automation.
- A project's areas and conversations now appear in the sidebar when you open
  it. They replace the panel behind the project name. **Switch project** moves
  to another project.
- **Activity** at the bottom of the sidebar collects running and queued reviews,
  conversations waiting for approval, and automation updates.
- **Conversations** is a new page that lists every conversation, with or without
  a project.
- Command/Ctrl+K and **Search** now find projects, conversations, reviews,
  automations, and project views from anywhere in the app.
- The sidebar folds to icons instead of hiding, and does so by itself in
  narrower windows.
- **Settings → Connections** now has one **Default model**: a provider, model,
  and thinking level for reviews and new conversations. It replaces **Preferred
  provider**. Each review stage follows it, and a stage you changed can go back
  to it. A new conversation copies it when it starts, so existing conversations
  keep their provider. Until you choose a default, new conversations start on
  ChatGPT as before.
- A usage-limit backup that isn't connected no longer stops reviews from
  starting. The run preview warns you instead, and Pipeline now suggests a
  connected provider when you turn the backup on.
- Provider menus and buttons show which connections aren't ready, so you can see
  the problem before a review won't start.
- **New review** now shows the providers a workflow will really use, including
  when it sets its own or its steps differ, and it hides **Parallel agents** for
  workflows with no parallel steps. Model menus there stay readable instead of
  shrinking to "Prov". The run preview names each provider instead of saying
  "default provider".
- The review designer shows ChatGPT and Gemini by name, and Review settings show
  a saved model role by its real name.
- Settings is tighter and quieter. Rows take less height, **Connections** shows
  each provider's status beside its name, and API keys save from one line.
  **Reviews** execution settings now use the same rows as the rest of Settings.
- The layout model for the PaddleOCR-VL Full Parser now downloads from Hugging
  Face, which fixes installs that crawled at a few dozen KB/s. If Hugging Face
  can't supply it, Pipeline uses the same model from PaddlePaddle's own server.
- **Projects**, **Activity**, and the workflow gallery now look like
  **Automations**, with the same heading, toolbar, and rows. Automations no
  longer shows "PIPELINE" above its title, because the sidebar already shows the
  name.
- Switching between light and dark now fades the whole window at once. Text used
  to change at different speeds and could flicker.
- Settings now uses plainer wording throughout, and storage categories have
  names you can read. Several controls were renamed: **Simultaneous Reviews** is
  now **Reviews at once**, **Review cleanup…** is **Preview cleanup…**,
  **Automatic revision reconciliation** is **Compare with the previous report**,
  and **Restore archive** is **Restore research backup**. Settings search still
  finds the old names.
- On Windows, choosing **Subscription** or **API** under **Connection mode** in
  Settings no longer pushes the window contents up and leaves an empty space
  below them.

## 1.3.1 — 2026-10-31

- The PaddleOCR-VL Full Parser installs on Windows with Smart App Control on, as
  long as Windows allows its Python tools. New Windows installs read pages with
  PaddlePaddle directly and no longer download `llama.cpp`. This runs on the
  processor, so it's slower and needs about 6 GB of free memory, or about 10 GB
  for a few seconds as it starts. Long papers get more time to finish, and
  existing Windows installs keep working as they are.
- On Windows, the separate title bar is gone. The sidebar reaches the top of the
  window, and the minimize, maximize, and close buttons sit in the top-right
  corner. Drag the top of the window to move it.
- A button at the top of the sidebar hides it, so a page can use the full width
  of the window. A dot on the button shows when something is running or needs
  your attention. Pipeline remembers your choice.
- **See an example review** now opens the real report screen on a finished
  review of an invented paper, with the report, report details, issues, and each
  reviewer's output. Its paper and comments are rewritten, and page links in its
  evidence open the cited page.
- The text of each issue is easier to read. It was shown in pale gray.
- Issues name their reviewers in plain words and have **Accept**, **Reject**,
  and **Done** buttons in place of symbols.
- A report is no longer called "degraded" because of a misquotation or a retry
  that succeeded. It shows as **Completed report**, with a note such as "2 quotes
  need checking". **Completed with limitations** now means that part of the
  document may be incomplete. Review history and exports use the same wording,
  and saved reports keep the text they were written with.
- Automations no longer run extra reviews or revisions because of a misquotation
  or a retry that succeeded. A review still counts as incomplete if part of the
  document may be missing or a comment needs manual review.
- The macOS and Windows installers have a new look. On macOS, the disk image
  opens straight to a window showing where to drag Pipeline, with no license
  agreement first. On Windows, the installer uses the system font, shows the
  Pipeline logo, and has fewer steps.
- Pipeline checks for updates every time it starts, rather than once a day. To
  turn this off, clear **Check automatically** in the update banner or use the
  setting under **Advanced & About**.
- **Install update** now installs a new version from inside Pipeline. It
  downloads while you keep working, waits for you to choose **Restart now**, and
  warns you first if restarting would stop running work. Versions before 1.3.1
  need to download the installer one last time.

## 1.3.0 — 2026-10-30

- Installing the PaddleOCR-VL Full Parser works again. In 1.2.5 and 1.2.6 the
  install stopped with `HTTP 302 Found`.
- Engine installs show each step, a progress bar, the download size, speed, and
  time left. The installer log moved behind **Show details**.
- Engine downloads survive dropped connections: they reconnect and continue from
  the last byte received. If one source for Python tools fails, they use the
  other.
- PDF Reviews keep reference lists as structured entries. The PaddleOCR-VL Full
  Parser previously lost them during layout analysis, so reference pages fell
  back to plain page text, and entries on the page where the list began could
  be dropped without warning. Reviews extract these PDFs again automatically.
- PDF Reviews no longer read made-up numbers from plots. When the PaddleOCR-VL
  Full Parser mistook a plot for a picture, it could write out a table of values
  the plot does not print, and Reviews treated that table as text from the paper.
  That output now stays out of the document, and quotes from it no longer verify.
  The figure keeps its image, with a note to read it from there. Text in real
  pictures, such as a scanned press release, is unchanged, though a picture of a
  real table is occasionally treated the same way. Reviews extract these PDFs
  again automatically.
- Pages that hold only figures keep their chart images instead of being replaced
  with rearranged label text.
- Text between math inequalities such as `ρ < 0` and `ρ > 0` is no longer removed
  from extracted blocks.
- The PaddleOCR-VL full parser keeps more captions, table notes, and equation
  labels. Its layout confidence threshold now defaults to 0.30, and a saved
  0.50 moves to 0.30 once. Other saved values stay as they are, and you can
  choose 0.50 again in Settings. Each paper is parsed again on its next run.
- Reviews now warn when a page without figures recognizes less than 80 percent of
  the text in the PDF.
- **Quality and limitations** lists each extraction note once.
- Evidence marked **Not checkable** no longer makes a Review Degraded, and
  **Quality and limitations** counts it separately.
- A quote from an outside source is marked **Not checkable** instead of **Quote
  not found** when its evidence names a URL or DOI.

## 1.2.6 — 2026-10-30

- Conversation command and browser setup uses a managed runtime, with automatic
  downloads, progress, cancellation, and retry. A separate Node.js installation
  is not required.
- Edit conversations prepare working copies automatically and collect changes
  for **Review edits**. Accept, discard, conflict checks, and undo remain
  available. **Direct edits** supports configured research commands and projects
  that are too large to copy.
- Keep the README title unversioned while checking the version badge against
  the application version.
- Clarify conversation file editing, internet settings, and command setup in
  the README and connection guide.

## 1.2.5 — 2026-10-30

- ChatGPT keeps recent conversation history when settings, project moves, or
  recovery require a new native thread. Research automations recognize final
  structured answers from Claude Code and API connections after tool updates.
- Automations require refreshed context after a connection change and stop
  before sending a prompt when cancelled during setup.
- Web page reads preserve paragraphs, lists, and table columns. Release
  qualification binds evidence to the candidate version and each platform's
  installer name and checksum.

- Connection names and model information are shared across reviews and
  conversations. Gemini review steps apply the selected thinking level,
  and Anthropic review steps use the model's listed thinking options.

- Declaude reviews formulaic prose with one to three topic reviewers and
  produces a Markdown report with original passages, suggested replacements,
  and explanations suited to the document's audience and style.

- Reviews support web search and public page reads through OpenAI API and
  local/custom servers with tool-capable models. Search follows each step's
  access setting, time limit, and cancellation.

- Conversations support OpenAI, Anthropic, and Gemini API keys, plus local or
  custom OpenAI-compatible servers. Choose the connection and model in the
  conversation picker; enabled project and research tools use the same access
  settings as subscription conversations.
- API conversations stream replies, offer model-specific thinking controls,
  and support web search and an optional sandboxed command engine on macOS
  and Linux. Automations keep saved model choices, and discovery authors can
  edit their isolated paper folders through project file tools.

## 1.2.2 — 2026-10-29

- Correct Windows release verification for installation paths with mixed separators.

## 1.2.1 — 2026-10-29

- Windows release builds sign the application and installer with Azure Artifact
  Signing and verify the installed files before uploading the release.

## 1.2.0 — 2026-10-29

### Added

- ChatGPT and Claude conversations share recoverable file creation, public page
  reads and downloads, and optional browser interaction. Assistant settings
  separately control web search, command internet access, allowed command sites,
  and browser interaction. Commands can write inside isolated working copies.
- Claude can use the command sandbox inside a configured WSL2 distribution on
  Windows. Usage reports for both providers are saved per account and show
  their reporting time and separate usage windows.

- Reviews check every quoted passage against your document or the cited source
  file and label it **Quote found**, **Partial match**, **Quote not found**, or
  **Not checkable**. The quality summary counts each label. **Quote found**
  means the passage is where the comment says; whether the comment is right is
  still your call.
- The review designer can add **Pipeline checks**, steps Pipeline runs itself
  without a model. **Reference check** reports undefined citation keys,
  duplicates, and malformed DOIs. With lookups on, it checks each reference in
  Crossref for missing records, mismatched details, other versions,
  retractions, expressions of concern, and corrections. **Replication package
  check** reads a package folder against data-editor requirements without
  running it. The gallery templates **Reference Check** and **Replication
  Package Readiness** use these checks, and older versions of Pipeline refuse
  workflow files that contain them.
- The review preview estimates model calls, tokens, and cost at API list
  prices. **Settings → Reviews → Review limits** caps cost, calls, or time per
  review. At a limit, running steps finish, later steps are marked stopped, and
  the partial report is saved. The CLI's `run` and `batch` accept `--max-cost`,
  `--max-calls`, and `--max-minutes`, and `check` prints the estimate.
- Export a review as an offline HTML file or a Word document. You can also
  export a copy of the reviewed `.docx` or PDF with each finding added as a
  comment or highlight on the passage it quotes. The original file is
  unchanged, and findings that can't be placed are listed separately.
- Local checks can run Stata do-files with an installed Stata on macOS,
  Windows, and Linux, and a shell alias such as `stata` still works. New check
  types for R, Python, Julia, Jupyter notebooks, and Quarto or R Markdown
  record the runtime version and lockfile hashes and leave notebooks unchanged.
  **Detect installed tools** finds Stata, R, Python, Julia, Quarto, Jupyter,
  and MATLAB without installing anything or starting licensed software.
- **Data & samples** imports Stata `.dta` files (Stata 8 and later) and Excel
  `.xlsx` worksheets with their variable labels, value labels, and formats.
  Stata extended missing values stay separate codes, and Stata files up to 2 GB
  can be catalogued without keeping a copy.
- New downloads from DBnomics (IMF, OECD, Eurostat, ECB, central banks, and
  more) and the World Bank need no key and record each dataset's license,
  required notice, and suggested citation. FRED data shows the notice its API
  terms require, with a link to the terms.
- A **Get started** guide opens on a new installation. It shows which model
  connections are ready, checks this computer for Stata, R, Python, Jupyter,
  Julia, Quarto, and MATLAB, and suggests a first step for your kind of work.
  It changes no settings; reopen it from Home or **Settings → General → Guided
  setup**.
- **See an example Review** shows sample findings, evidence, and quote checks
  on a fictional paper, without calling a model or adding to review history.
- An optional **Crossref contact email** in the **Reading inbox** sends your
  own address with literature lookups, never a shared one.
- New built-in **Slide Review** (`slide-review`) uses Paper Review's reviewers
  on a slide deck exported as PDF and cites slides by page number. **Paper
  Review** also recognizes a deck and applies the same guidance.
- Project conversations can use **Claude Code** with your own Claude
  subscription, chosen per conversation in the **Model and thinking** picker.
  Existing conversations stay on ChatGPT. The picker shows your latest Claude
  usage, and new Claude conversations are titled automatically.
- Claude can use the project context, the research tools you turned on, and
  the project's files. Edits need the **Allow edits** access mode. On macOS and Linux
  it can run shell commands in a sandbox that reads the project but can't
  change it or reach the network.
- On Windows, projects can use working copies, and you can accept edits in
  **Review edits**.

### Changed

- Updated dependencies used for document rendering, downloads, encrypted
  connections, and archive handling to address security advisories.

- Automatic Paper Review (Full) is now **Paper Review** (`auto-paper-review`),
  and Automatic Paper Review (Quick) is now **Paper Review (Fast)**
  (`auto-paper-review-fast`). Your copies and edits move over on first launch
  and keep any custom name. Automations and scripts that use `auto-review` or
  `auto-review-quick` keep working.
- Reviews queue instead of blocking. **Settings → Reviews → Simultaneous
  Reviews** sets how many run at once (default 2, at most 4). The sidebar lists
  running, queued, and recent reviews with their stage and elapsed time, and a
  footer indicator shows active reviews from any page.
- Selecting several documents in **New review**, or re-running from
  **History**, queues one review each. Each review keeps its own log and token
  totals, and cancelling one never stops another. Batches, automations, and
  history purges still run alone.
- Pipeline checks for updates about once a day while it runs, not only at
  startup, and the banner's **Download** button opens the installer for your
  computer. Turn this off with **Check for updates automatically** in
  **Settings → Advanced & About**. If GitHub limits a shared network, Pipeline
  waits as long as GitHub asks.
- The review designer's workflow graph runs top to bottom, frames parallel
  stages together, and wraps wide stages onto new rows.
- Labels, help text, and messages are clearer throughout the app. Saved
  settings and behavior are unchanged.
- The README and public guides are rewritten in plain language. The privacy
  and security pages cover the shared ChatGPT sign-in, the recoverable Trash,
  and current release checks.

### Fixed

- In the review designer, **Restore adaptive router prompt & schema** restores
  the open built-in's own version. It no longer removes **Paper Review
  (Fast)**'s limit of two method reviewers, and **Slide Review** keeps its
  slide-deck setup.
- The automation builder's **Action limit** goes up to 1,024 actions, the
  limit Pipeline accepts when it checks an automation. It previously stopped
  at 64.

### Security

- Before Claude subscription calls, Pipeline confirms that Claude Code is
  signed in to a Claude subscription: once per review and before each
  conversation turn. These calls ignore API keys inherited from your
  environment and never fall back to a saved API key. API mode stays a separate
  choice for reviews.

## 1.1.1 — 2026-10-22

### Added

- Reviews accept Markdown and plain-text files, including drafts written by
  research automations.

### Changed

- Permission requests in conversations show the full access requested, the
  working folder, and how long the permission lasts.

### Fixed

- Failed approvals refresh pending requests and can't be answered twice.
  Discarding an unreadable API key keeps unsaved settings, and a late new
  conversation no longer overrides where you navigated.
- Feedback validation keeps findings past its call limit. Merges keep every
  original finding and its decision, even after a usage-limit fallback.
- Cancelling an experiment as it starts works reliably, and recovery records
  the exact plan or settings that were tested. Replication packages keep
  executable permissions without letting files run.
- A failed computation can't complete a research automation, and a failed
  automation turn can be retried instead of being marked unknown.
- Conversations no longer hang on shutdown or while answering a permission
  request. `pipeline-cli` exits with an error when it can't write its output,
  but stays quiet when the output pipe closes.
- LaTeX extraction follows `\subfile`, `\import`, and includes with extra
  spaces, and attaches figures only when a label or page matches. Word
  extraction keeps tabs, breaks, special characters, and whole equations, and
  notes any equation too large to keep.
- The installed `pipeline-cli` finds its bundled PDF tools. Research commands
  find programs on your PATH consistently, including Windows `.exe` LaTeX
  engines.
- Project Markdown previews show images and follow absolute links within the
  project folder, including on Windows.
- Automation deadlines use the chosen date's daylight-saving offset and reject
  local times that don't exist.
- Both conversation **Stop** controls and **Export conversation** report
  failures and allow a retry. A finished export shows where it was saved.

### Security

- Prompt placeholders are filled once, so placeholder text quoted in a document
  can't reveal other inputs or variables.
- Excluded sources stay hidden from the assistant's tools, including cached
  reads.
- On Windows, project file reads can't escape the opened folder through
  junctions. Mixed-case names and Windows path aliases can't bypass file-access
  rules or excluded folders.

## 1.1.0 — 2026-10-15

### Changed

- Automation step IDs can't be `done`, `enter`, or a plain number, which caused
  steps to be skipped. Upgraded installations get the current Grant Review
  suite.

### Fixed

- A message rejected after sending returns to the composer instead of being
  erased. Reconnected conversations keep their message order, keep up with
  automation turns, and unlock the composer when the connection drops.
- With a custom data folder, opening History or a project during a review no
  longer marks it interrupted or lets it be deleted. Restoring a review from
  Trash works on Windows default storage and symlinked data folders.
- Re-running or resuming a review whose source is over 50 MB or 500 files no
  longer fails its integrity check.
- Parallel review steps on ChatGPT recover when the connection lags during a
  tool call. Steps that continue a Claude CLI session can write supporting
  files again.
- Quality reports count only real retries, so steps that succeed first time
  aren't labeled degraded.
- An invalid built-in workflow no longer blocks every launch, and resetting it
  repairs it. Settings backups from 0.9.x import again, and an API key that
  can't be decrypted can be discarded in Settings.
- Staged LaTeX projects keep figures found through `\graphicspath` or in
  chapter files.
- Cancelling PaddleOCR-VL verification no longer blocks the next run, and
  reinstalling a current parser no longer rebuilds it.
- Importing the same Zotero item or findings into a second project no longer
  overwrites the first project's record. Items imported by 1.0.2 and earlier
  aren't duplicated on re-import.
- Commands that start `/bin/zsh`, including Stata, work when `~/.zshrc` or
  `pyvenv.cfg` is a symlink.
- Saving a file in a folder that task capture skips, such as `node_modules`, is
  refused instead of deleting the original on acceptance.
- In Sources, clicking another page after opening a citation no longer jumps
  back.
- Research discovery runs ask for attention and offer **Retry** instead of
  stopping as blocked when a conversation or setting changes or one turn fails.
- Research automation retries work after you steer the planner. Long check
  instructions and `{{input:…}}` text in research content no longer block
  results.
- A review that finished while its automation lost track of it can be
  reconciled instead of re-run. Automations waiting for a slot log the wait
  once, not every two seconds.
- The manuscript reader counts the last PDF page, and plain editor saves no
  longer leave a task and a copy folder behind.
- Project packages (`.pwex`) re-import without false evidence conflicts and
  include every selected note and retired claim.
- Paper and project search handle single-line files and punctuation-only query
  words.
- `pipeline-cli` exits cleanly on a closed pipe, accepts a bare `.tex` name,
  and resolves relative input paths so the app can file those runs under a
  project.

### Security

- Research backups (`.pwrx`) and project packages (`.pwex`) reject entries
  whose stated size doesn't match, so a crafted file can't fill the disk or
  memory. Restores reject references outside the research store.
- Steps that continue a Codex CLI session set their own sandbox and approval
  policy instead of inheriting your global Codex settings.
- The file viewer no longer offers to open programs written during a review,
  such as `.exe` or `.dmg` files.

## 1.0.2 — 2026-10-08

First stable release, with installers for macOS (Apple Silicon and Intel),
Windows x86-64, and Linux x86-64. The `v1.0.0` and `v1.0.1` tags were never
released because a complete set of installers couldn't be built from them.

### Added

- Projects, where you work in ChatGPT conversations alongside your reviews.
  Conversations have streamed replies, approvals, saved drafts, recovery after a crash, and model,
  effort, and usage controls.
- Optional research tools for papers and sources, local LaTeX and Stata runs,
  results, research notes, and claims with evidence you confirm. Project tools
  cover manuscript builds, referee responses, experiments, literature, and a
  **Theory** panel that keeps numerical checks separate from proofs.
- Project packages (`.pwex`) share chosen research items with a coauthor,
  without conversations, credentials, or command settings, and show conflicts
  on import. Research backups (`.pwrx`) restore a whole store.
- A storage report previews cleanup you can undo. A project can export a draft
  workflow or send a fixed copy of a paper to a new review.
- **Agent profiles** are searchable built-in and custom profiles with editable
  system prompts and tools, plus writing, code review, and economics research
  starters. A profile can add to or replace Codex's base prompt.
- Projects in a Git repository show the branch, uncommitted work, recent
  commits, and commits waiting on the remote. Pipeline fetches with your own
  credentials only when you ask, and never commits, merges, or pushes.
- LaTeX extraction reads files the project references up to three folders
  above the selection, such as `\input{../output/numbers.tex}`, and notes each
  one.

### Changed

- Reviews and conversations share one ChatGPT sign-in and model list. Existing
  sign-ins move over when that's unambiguous, you choose between conflicting
  accounts in Settings, and account changes wait for active work.
- The composer is rebuilt. One picker sets model and thinking and shows your
  remaining usage, Send and Stop share a button, and the **+** menu adds files,
  a project document, or an automation. Attached sources appear as chips with
  roles such as "Main paper".
- **Projects** opens a searchable index with pins, recent activity, and links
  to conversations. A new project can start with a conversation, and Home opens
  straight to its action cards.
- Project overviews report the paper's state: version, last build, open and
  regressed findings, numbers and claims that no longer match results, pending
  decisions, and changes since your last visit. Setup controls and an optional
  target date are in **Project settings**.
- Settings has seven searchable categories and separate conversation and
  review connections. New preferences cover text size, editor wrapping,
  spacing, message shortcuts, startup, and notifications with optional sound.
- Auto Paper Review is the default and replaces Paper Review (Full) and Paper
  Review (Quick). Retired profiles and your edits are archived in
  `~/.pipeline/profiles/.retired-builtins/`, and their step prompts stay in
  the workflow editor.
- Research backups (`.pwrx` format 2) include conversation working files, and
  older versions can't read them. Backups leave out external project folders,
  review and automation history, Trash, and credentials.
- Google models run only through the Gemini API with a Google API key.
  Workflows that name `gemini` must switch to `antigravity`, and the `pro`,
  `flash`, and `flash-lite` aliases no longer work.
- macOS builds from source can be unsigned for local use. Official releases
  are signed.

### Fixed

- On Windows, conversations can read project files, and Windows backups pass
  their integrity check.
- Opened from the Dock or a desktop launcher on macOS and Linux, Pipeline finds
  command-line tools more reliably, including with fish, csh, tcsh, nushell,
  and shells that print startup messages.
- A provider CLI that crashes or runs out of memory is reported as a retryable
  failure, not "Pipeline cancelled".
- One unreadable file no longer stops a folder input, and folders with
  multi-gigabyte data files run.
- PDF extraction works despite denied macOS folder permissions, reports
  encrypted PDFs, retries failed chunks, accepts PDFs up to 256 MB, and opens
  OneDrive placeholders on Windows. Provider limits (100 pages or 24 MB) are
  stated up front.
- Steps fall back to ordinary calls when shared context or a shared Claude
  session is unavailable, instead of failing the review.
- Auto Paper Review rejects a folder chosen as a source tree and resumes after
  the reviewer count changes. The results view no longer crashes when a
  paper's authors are missing.
- The dependency check requires every provider a workflow uses.
- Finished parallel steps are saved as each completes, and retention can't
  delete a just-finished review. Windows builds support long paths.
- LaTeX extraction skips commented-out and circular `\input{}` lines and notes
  unreadable includes instead of dropping chapters.
- A PaddleOCR-VL install survives an unrelated review finishing or being
  cancelled.
- Workflow drafts survive a damaged recovery cache, and moving between projects
  or automations protects unsaved work.

### Security

- Updated rustls and several development dependencies to patched versions.

## 0.9.0 — 2026-08-10

### Added

- **Paper Review (Auto)** reads the paper, picks one or two subject reviewers
  and up to four method reviewers from a catalog covering 29 disciplines, and
  checks every combined comment against the paper. It also identifies the kind
  of paper, such as a replication or null result, so reviewers judge it on its
  own terms.
- Projects group related runs and revisions, with an issue list that tracks
  issues, decisions, and regressions across runs and exports to Markdown.
- A run preview shows the timeline, provider and file access, and expected
  model work before launch.
- Issue cards link their evidence to pages and files in the run.
- A Workflow Gallery offers editable templates for revision responses,
  literature positioning, thesis chapters, and rubric-based review.
- Settings and workflows warn about unsaved changes, and deleting stored data
  previews what will be removed.
- Supported-platform and maintenance policies, contribution guidelines, and
  issue forms.

### Changed

- Local OCR uses PaddleOCR-VL Full Parser only, and settings that chose the
  fast Q8 extractor switch automatically.
- The source-build CLI can pick a workflow per run and install, repair, or
  uninstall the PaddleOCR bundle.
- Update checks offer stable releases only. The main window has a minimum
  size, and the Windows installer includes WebView2 and refuses downgrades.

### Fixed

- A PaddleOCR-VL parser installed by an older version keeps working after an
  update.
- Unsupported inputs fail before the run, and readiness checks include the
  exact PDF tools each extraction method needs.
- Stopping a folder watch shows at once. Readable text is kept when a provider
  can't accept a large structured bundle.
- Saved-run export is complete and all-or-nothing, with a new destination each
  time.
- Math renders offline, PDF printing waits for fonts, and saves handle edits
  made during a save.

### Security

- Models see only a private copy of the selected document, and LaTeX projects
  expose only the files the document uses.
- Re-runs recheck saved inputs and the run budget before contacting a model.
  The app console shows at most 16 KB of each request.
- Added a data-sharing notice before each run, privacy documentation, and a
  private vulnerability-reporting policy.
- Updated frontend dependencies to clear every npm audit finding.
- Each installer is built from a verified tag and comes with a SHA-256
  checksum, a GitHub build attestation, and software bills of materials.
