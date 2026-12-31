// What Help says, one topic per page. Names of controls match the app, so
// check them against the interface when either changes.
import type { ReactNode } from "react";
import Button from "../../ui/Button";
import ExternalLink from "../../ui/ExternalLink";
import { ACCESS_LEVELS, FILE_CHANGES_ALLOWED } from "../../lib/assistantAccess";
import { REPORT_WORKSPACE_TABS } from "../../lib/productMetadata";
import type { HelpSection } from "../../lib/router";
import { workspaceSections } from "../../lib/workspaceNavigation";
import { MOD, SHORTCUT_KEYS, comboLabel } from "../app/shortcuts";
import { Code, Keys, Label, Place, Terms, useHelp } from "./parts";

export interface HelpTopic {
  id: HelpSection;
  title: string;
  Body: () => ReactNode;
}

const PRIVACY_URL = "https://github.com/mdroste/pipeline/blob/main/PRIVACY.md";
const ISSUES_URL = "https://github.com/mdroste/pipeline/issues";

/** Listed until `list_profiles` answers; its results reuse these descriptions. */
export const BUILTIN_REVIEWS = [
  {
    id: "auto-paper-review",
    name: "Paper Review",
    description:
      "Assesses the argument, presentation, and contribution. It adds subject and method specialists to suit the paper.",
  },
  {
    id: "slide-review",
    name: "Slide Review",
    description:
      "Assesses the argument, figures, readability, and slide order. Comments cite slide numbers.",
  },
  {
    id: "grant-review",
    name: "Grant Proposal Review",
    description:
      "Assesses aims, feasibility, consistency, and how well the proposal reads for a panel.",
  },
  {
    id: "declaude",
    name: "Deslopify",
    description:
      "Finds the paragraphs that read as AI, and offers ways to cut or reword them.",
  },
  {
    id: "pangram-check",
    name: "Pangram Check",
    description:
      "Shows which passages Pangram labels as AI. It uses your own Pangram account and credits.",
  },
];

/** `open("page")`, or nothing where Help can't navigate. */
function useOpen() {
  const { go, goSettings } = useHelp();
  return {
    page: (page: Parameters<NonNullable<typeof go>>[0]) =>
      go && (() => go(page)),
    settings: (section: string, target?: string) =>
      goSettings && (() => goSettings(section, target)),
  };
}

function SetupBody() {
  const { openPdfSettings, startTour } = useHelp();
  const open = useOpen();
  const connection = (name: string, target?: string) => (
    <Place name={name} onOpen={open.settings("providers", target)} />
  );
  return (
    <>
      <p>
        Pipeline needs at least one AI model. The setup guide helps you connect
        one, or you can do it in {connection("Settings › Models")}.
      </p>
      <Button variant="primary" onClick={() => startTour("setup")}>
        Set up Pipeline
      </Button>

      <h2>Ways to connect a model</h2>
      <Terms
        items={[
          {
            name: "ChatGPT plan",
            label: connection("ChatGPT plan", "workspace-provider"),
            description: (
              <>
                Install the Codex command-line tool, then choose{" "}
                <Label>Continue with ChatGPT</Label>.
              </>
            ),
          },
          {
            name: "Claude plan",
            label: connection("Claude plan", "anthropic-provider"),
            description: (
              <>
                Install Claude Code and run <Code>claude auth login</Code> in a
                terminal. Then confirm the Claude plan notice on the Claude
                card.
              </>
            ),
          },
          {
            name: "API key",
            label: connection("API key", "openai-provider"),
            description:
              "Paste a key from OpenAI, Anthropic, or Google. The provider bills you for each call.",
          },
          {
            name: "Local models",
            label: connection("Local models", "local-provider"),
            description:
              "Choose a model you downloaded with Ollama or LM Studio, get one from Hugging Face, or enter a server’s address.",
          },
        ]}
      />
      <p>
        The sidebar shows <Label>Tools ready</Label> when the general check
        passes. Each review checks the connections it needs before it starts.
      </p>

      <h2>If you review PDFs</h2>
      <p>
        Install the <Place name="Full Parser" onOpen={openPdfSettings} />. It
        reads PDFs on this computer and keeps equations, tables, and reading
        order. It needs about 4 GB of disk space.
      </p>

      <h2>Try an example</h2>
      <p>These work without a model.</p>
      <Terms
        items={[
          {
            name: "Example review",
            label: (
              <Place
                name="See an example review"
                onOpen={() => startTour("example")}
              />
            ),
            description: "Follow an invented paper from setup to findings.",
          },
          {
            name: "Example project",
            label: (
              <Place
                name="Explore an example project"
                onOpen={() => startTour("project-example")}
              />
            ),
            description:
              "Open a sample project with notes, action items, and a review.",
          },
        ]}
      />
    </>
  );
}

function ReviewsBody() {
  const { showTopic } = useHelp();
  const open = useOpen();
  return (
    <>
      <p>
        In a review, several AI reviewers read your draft. Pipeline checks their
        comments against your text and ranks what they found.
      </p>

      <h2>Start a review</h2>
      <ol>
        <li>
          Open <Place name="New › New review" onOpen={open.page("main")} /> and
          add a PDF, Word, PowerPoint, or LaTeX file, or a LaTeX folder.
        </li>
        <li>
          Use <Label>Additional instructions</Label> to tell the reviewers what
          to focus on, if you like.
        </li>
        <li>
          Choose a workflow and a model.{" "}
          <Place name="Workflows" onOpen={() => showTopic("workflows")} />{" "}
          describes each one.
        </li>
        <li>
          Check the estimated use, then choose <Label>Start review</Label>.{" "}
          <Label>Details</Label> lists every step and what it can read.
        </li>
      </ol>
      <p>
        Reviews run in the background. To review several documents, select
        several files, or choose a folder and then{" "}
        <Label>Several documents</Label>. Each gets its own report.
      </p>

      <h2>Read the report</h2>
      <p>The report opens when the review finishes. It has these tabs:</p>
      <Terms
        items={REPORT_WORKSPACE_TABS.map((tab) => ({
          name: tab.label,
          description: tab.description,
        }))}
      />
      <p>
        Pipeline looks up every quote in your document. If a finding is marked{" "}
        <Label>Quote: not found</Label>, check the source before you rely on it.
      </p>

      <h2>Share and compare</h2>
      <p>
        <Label>Export</Label> saves the report as PDF, Word, or HTML. If you
        reviewed a PDF or Word file, it can also mark each finding on a copy of
        that file. For a coauthor, choose <Label>Share findings</Label>, which
        leaves out your source files and unverified findings.
      </p>
      <p>
        <Place name="Reviews › Review history" onOpen={open.page("history")} />{" "}
        lists every report. <Label>Compare</Label> shows two side by side, and{" "}
        <Label>Resume</Label> continues a review that was interrupted. To group
        the reports on successive drafts, open <Label>Review collections</Label>{" "}
        from the ⋯ menu. Deleted reports stay in Trash for 30 days.
      </p>
    </>
  );
}

function WorkflowsBody() {
  const { builtinReviews } = useHelp();
  const open = useOpen();
  return (
    <>
      <p>A workflow is the set of steps a review runs.</p>
      <Terms items={builtinReviews} />
      <p>
        The <Place name="Workflow gallery" onOpen={open.page("gallery")} /> has
        more, including Reference Check and Thesis Chapter Review.
      </p>

      <h2>Edit your draft with Deslopify</h2>
      <p>
        Deslopify gives each paragraph of 40 words or more a verdict,{" "}
        <Label>Reads as AI</Label> or <Label>No clear signs</Label>. A verdict
        is one model’s reading. It can’t show who wrote a passage, and light
        editing by AI usually can’t be seen.
      </p>
      <p>
        Each paragraph that reads as AI says why under{" "}
        <Label>Reads as AI</Label>. <Label>Sentences</Label> is a separate check
        of its writing. A paragraph can read as AI and have no sentence to edit.
        You can choose:
      </p>
      <Terms
        items={[
          {
            name: "Cut",
            description: "Deletes a sentence that no fact goes with.",
          },
          {
            name: "Use",
            description:
              "Puts in the suggested wording beside it, which AI wrote.",
          },
          {
            name: "Write my own",
            description:
              "Opens the paragraph, with a list of the numbers, citations, and formulas to keep.",
          },
          {
            name: "Keep mine",
            description: "Leaves the paragraph as it is.",
          },
          {
            name: "Open in Files",
            description:
              "Opens the paragraph in your project’s LaTeX, at its line, or the closest one if the text has changed.",
          },
        ]}
      />
      <p>
        To use your choices, open <Label>Apply to LaTeX…</Label> or{" "}
        <Label>Export</Label>. If you use suggested wording,{" "}
        <Label>Details</Label> drafts a sentence that discloses it.
      </p>

      <h2>Make your own</h2>
      <p>
        Open a workflow in the{" "}
        <Place name="Workflow designer" onOpen={open.page("pipeline")} /> and
        choose <Label>More workflow actions → Duplicate to edit…</Label>. In
        your copy, you can
      </p>
      <ul>
        <li>Add, remove, reorder, or rewrite steps</li>
        <li>
          Choose each step’s model, what it can read, and whether it can search
          the web
        </li>
        <li>Run one step with several models and merge the results</li>
        <li>Run a step only under set conditions, or once for each file</li>
        <li>Ask for values before a review starts</li>
        <li>
          Add a <Label>Pipeline check</Label>, which checks references or a
          replication package without a model
        </li>
      </ul>
      <p>
        <Label>Export</Label> saves a workflow as a file you can share.
      </p>
    </>
  );
}

function PdfsBody() {
  const { openPdfSettings } = useHelp();
  const open = useOpen();
  return (
    <>
      <p>
        Pipeline converts a PDF to text before the reviewers read it. If you
        have the LaTeX or Word source, review that instead. Pipeline reads it
        directly, so equations and tables come through intact.
      </p>
      <Terms
        items={[
          {
            name: "Automatic",
            description:
              "Uses the Full Parser if it’s installed, and otherwise your model. This is the default.",
          },
          {
            name: "Full Parser",
            description: (
              <>
                Runs on this computer. Keeps reading order, headings, equations,
                and tables.{" "}
                {openPdfSettings && (
                  <Place name="Install it" onOpen={openPdfSettings} />
                )}
              </>
            ),
          },
          {
            name: "Your model",
            description:
              "Your model reads the PDF a few pages at a time. This adds to your usage.",
          },
          {
            name: "Text layer",
            description:
              "The fastest method. It loses the page layout and usually loses equations.",
          },
        ]}
      />
      <p>
        Set the default in{" "}
        <Place
          name="Settings › Reviews › PDF reading"
          onOpen={open.settings("workflow", "workflow-extraction")}
        />
        . To change it for one review, use <Label>Read this PDF with</Label>{" "}
        under <Label>More options</Label> on New review.
      </p>
      <p>
        To see the text your reviewers saw, open <Label>Sources</Label> in the
        report.
      </p>
    </>
  );
}

function ProjectsBody() {
  const open = useOpen();
  return (
    <>
      <p>
        A project keeps a paper’s files, notes, reviews and conversations
        together.
      </p>

      <h2>Create a project</h2>
      <p>
        In{" "}
        <Place
          name="Projects › All projects"
          onOpen={open.page("project-index")}
        />
        , choose <Label>New project</Label> and pick a folder. If you already
        have a research folder or Git repository, choose{" "}
        <Label>Open folder…</Label> in the ⋯ menu.
      </p>
      <p>
        Assistants can read the folder. To let them change files too, set{" "}
        <Label>{FILE_CHANGES_ALLOWED}</Label> to <Label>Yes</Label>. They work
        on a separate copy by default, and your folder changes when you accept
        their edits under <Label>Changes › Assistant edits</Label>.
      </p>

      <h2>What’s in a project</h2>
      <Terms
        items={workspaceSections.map((section) => ({
          name: section.label,
          description: section.description,
        }))}
      />
    </>
  );
}

function ConversationsBody() {
  const open = useOpen();
  return (
    <>
      <p>
        A conversation is a chat with an AI assistant, in a project or on its
        own. Start one with <Label>New › New conversation</Label>.
      </p>
      <Terms
        items={[
          {
            name: "Model",
            description:
              "Choose the model and thinking level below the message box. The conversation remembers them.",
          },
          {
            name: "Access",
            description: (
              <>
                The menu beside the model sets what the assistant may do, from{" "}
                <Label>{ACCESS_LEVELS.read}</Label> to{" "}
                <Label>{ACCESS_LEVELS.free}</Label>.
              </>
            ),
          },
          {
            name: "Sources",
            description: (
              <>
                Choose <Label>Add to conversation</Label> on a document or file.
                The assistant sees a document only when you add it or one of its
                tools reads it.
              </>
            ),
          },
          {
            name: "Profile",
            description: (
              <>
                <Label>Assistant settings</Label> in the conversation menu has
                profiles for research, writing, and data work.
              </>
            ),
          },
          {
            name: "Background",
            description: (
              <>
                The assistant gets your background from{" "}
                <Place
                  name="Settings › About you"
                  onOpen={open.settings("about")}
                />{" "}
                and, in a project, its saved notes.
              </>
            ),
          },
        ]}
      />
      <p>An answer keeps running when you switch to another conversation.</p>
    </>
  );
}

const AUTOMATION_STARTS = [
  ["Review and revise", "Reviews a paper and revises it within your limits."],
  ["Follow up", "Continues a conversation now, later, or on a schedule."],
  [
    "Investigate a question",
    "Researches a question and reviews its findings in rounds.",
  ],
  [
    "Discover research ideas",
    "Explores a topic, compares ideas, and develops the ones you pick into papers.",
  ],
  ["Wait for input", "Asks you for something, then continues."],
  [
    "Custom steps",
    "Runs your own sequence of messages, reviews, and commands.",
  ],
] as const;

function AutomationsBody() {
  const open = useOpen();
  return (
    <>
      <p>
        An automation runs conversations and reviews for you. Choose{" "}
        <Label>New automation</Label> in{" "}
        <Place name="Automations" onOpen={open.page("tasks")} />, then pick a
        starting point.
      </p>
      <Terms
        items={AUTOMATION_STARTS.map(([name, description]) => ({
          name,
          description,
        }))}
      />

      <h2>When it runs</h2>
      <p>
        Choose <Label>Now</Label>, <Label>Once</Label>, <Label>Repeat</Label>,
        or <Label>After an event</Label>, such as a build, a file change, or new
        commits in the project.
      </p>
      <p>
        Automations run while Pipeline is open and the computer is awake. To let
        them run after you close the window, turn on{" "}
        <Label>Keep running when the window closes</Label> in the ⋯ menu on
        Automations.
      </p>
    </>
  );
}

type Shortcut = readonly [description: ReactNode, keys: readonly string[]];

function Shortcuts({ items }: { items: readonly Shortcut[] }) {
  return (
    <dl className="help-shortcuts">
      {items.map(([description, keys]) => (
        <div key={keys.join("+")}>
          <dt>{description}</dt>
          <dd>
            <Keys keys={keys} />
          </dd>
        </div>
      ))}
    </dl>
  );
}

function ShortcutsBody() {
  const open = useOpen();
  return (
    <>
      <h2>Anywhere</h2>
      <Shortcuts
        items={[
          ["Search everything", SHORTCUT_KEYS.search],
          ["New conversation", SHORTCUT_KEYS.newConversation],
          ["Settings", SHORTCUT_KEYS.settings],
          [
            "Close the open tab, or the window when no tab is open",
            SHORTCUT_KEYS.closeTab,
          ],
          ["Keyboard shortcuts", SHORTCUT_KEYS.shortcuts],
          ["Collapse or expand the sidebar", SHORTCUT_KEYS.toggleSidebar],
          ["Back", SHORTCUT_KEYS.back],
          ["Forward", SHORTCUT_KEYS.forward],
          ["Actions for the focused row, tab, or card", ["Shift", "F10"]],
        ]}
      />
      <h2>Projects and documents</h2>
      <Shortcuts
        items={[
          ["Find text in a report, PDF, or notebook", [MOD, "F"]],
          ["Find a file by name in Files", [MOD, "P"]],
          ["Previous file in Files", SHORTCUT_KEYS.previousFile],
          ["Next file in Files", SHORTCUT_KEYS.nextFile],
          ["Ask a question about the project", [MOD, "J"]],
          ["Save the open file", [MOD, "S"]],
        ]}
      />
      <h2>Conversations</h2>
      <Shortcuts
        items={[
          ["Send a message", ["Enter"]],
          ["Stop the answer", ["Esc"]],
          ["Edit your last message, from an empty message box", ["↑"]],
        ]}
      />
      <p>
        To send with {comboLabel(["mod", "enter"])} instead, go to{" "}
        <Place
          name="Settings › Conversations"
          onOpen={open.settings("conversations")}
        />
        .
      </p>
    </>
  );
}

function BackupBody() {
  const open = useOpen();
  const storage = (
    <Place
      name="Settings › Data and storage"
      onOpen={open.settings("storage")}
    />
  );
  return (
    <>
      <Terms
        items={[
          {
            name: "Research backup",
            description: (
              <>
                Saves every project and conversation in one file. In {storage},
                choose <Label>Back up research data…</Label>. It leaves out
                project folders, reviews, automations, Trash, and sign-ins.
              </>
            ),
          },
          {
            name: "Share project",
            description: (
              <>
                Sends the research you select to a coauthor. Open{" "}
                <Label>Project settings › Sharing</Label>.
              </>
            ),
          },
          {
            name: "Dropbox sync",
            description: (
              <>
                Keeps projects, notes, and conversations current across your own
                computers. Set it up in {storage}.
              </>
            ),
          },
        ]}
      />
      <p>Back up your project folders and data files separately.</p>

      <h2>Sync with Dropbox</h2>
      <ul>
        <li>
          Use the Dropbox desktop app. Pipeline makes a folder called Pipeline
          Sync inside the one you choose. Make it available offline.
        </li>
        <li>
          On another computer, wait until Dropbox shows Pipeline Sync. Then
          choose the same Dropbox folder.
        </li>
        <li>
          Sync is for your own computers. Pipeline Sync holds your whole
          library, including the text of your research and conversations. To
          work with a coauthor, use Git or <Label>Share project</Label>.
        </li>
        <li>
          Project folders don’t sync. Keep them in Dropbox or Git, and attach
          each computer’s copy in <Label>Project settings</Label>.
        </li>
        <li>Let Dropbox finish uploading before you switch computers.</li>
        <li>
          Changes to different parts of a record combine. Changes to the same
          part, and permanent deletions, wait for you to choose.
        </li>
        <li>
          To hide something on every computer, move the project to Trash or
          archive the conversation.
        </li>
        <li>
          Saved documents can hold files up to 256 MB each. Anything that can’t
          sync is listed under pending records.
        </li>
        <li>
          If you move or rename your Dropbox folder, choose{" "}
          <Label>Reconnect folder…</Label> under <Label>Manage sync</Label>.
        </li>
        <li>Use the same version of Pipeline on every computer.</li>
      </ul>

      <h2>Where Pipeline saves your work</h2>
      <Terms
        items={[
          {
            name: "Reviews",
            description: <Code>~/.pipeline/runs/</Code>,
          },
          {
            name: "Projects and conversations",
            description: <Code>~/.pipeline/workbench/</Code>,
          },
        ]}
      />
      <p>
        If you chose another research data folder, both folders are there
        instead.
      </p>
    </>
  );
}

function PrivacyBody() {
  return (
    <>
      <p>
        Your research is saved on this computer. Pipeline has no accounts, cloud
        storage, or analytics. It sends material only to the model providers and
        search services you use.
      </p>
      <Terms
        items={[
          {
            name: "Conversations",
            description:
              "Your messages, recent history, background, and any material you add or an allowed tool reads.",
          },
          {
            name: "Reviews",
            description: (
              <>
                Each step sends its prompt and the material it can read.{" "}
                <Label>Details</Label> on New review shows what that is.
              </>
            ),
          },
          {
            name: "Web search",
            description:
              "Queries go to your provider’s search tool or to OpenAlex, an index of papers. They can include terms from your paper, even when the model runs on your computer.",
          },
        ]}
      />
      <p>
        Your provider’s plan and data-use terms apply to what it receives. Saved
        API keys are encrypted.
      </p>
      <p>
        <ExternalLink url={PRIVACY_URL} className="help-link">
          Full privacy details
        </ExternalLink>
      </p>
    </>
  );
}

function TroubleshootingBody() {
  const { showTopic } = useHelp();
  const open = useOpen();
  return (
    <Terms
      items={[
        {
          name: "Setup needed",
          description: "Select it in the sidebar to see what’s missing.",
        },
        {
          name: "A connection fails",
          description: (
            <>
              Choose <Label>Check connection</Label> on its card in{" "}
              <Place
                name="Settings › Models"
                onOpen={open.settings("providers")}
              />
              .
            </>
          ),
        },
        {
          name: "A review step fails",
          description: (
            <>
              Select the step to read its log. To continue the review, choose{" "}
              <Label>Resume unfinished steps</Label> at the top.
            </>
          ),
        },
        {
          name: "A PDF reads badly",
          description: (
            <>
              Review the LaTeX or Word source instead, or choose another{" "}
              <Place name="PDF reading" onOpen={() => showTopic("documents")} />{" "}
              method and run the review again.
            </>
          ),
        },
        {
          name: "Something else",
          description: (
            <ExternalLink url={ISSUES_URL} className="help-link">
              Report a problem on GitHub
            </ExternalLink>
          ),
        },
      ]}
    />
  );
}

/** The contents, in two groups: how things work, then what people look up. */
export const TOPIC_GROUPS: readonly (readonly HelpTopic[])[] = [
  [
    { id: "setup", title: "Getting started", Body: SetupBody },
    { id: "reviews", title: "Reviews", Body: ReviewsBody },
    { id: "workflows", title: "Workflows", Body: WorkflowsBody },
    { id: "documents", title: "PDF reading", Body: PdfsBody },
    { id: "projects", title: "Projects", Body: ProjectsBody },
    { id: "conversations", title: "Conversations", Body: ConversationsBody },
    { id: "automations", title: "Automations", Body: AutomationsBody },
  ],
  [
    { id: "shortcuts", title: "Keyboard shortcuts", Body: ShortcutsBody },
    { id: "backup", title: "Storage and backup", Body: BackupBody },
    { id: "privacy", title: "Data and privacy", Body: PrivacyBody },
    {
      id: "troubleshooting",
      title: "Troubleshooting",
      Body: TroubleshootingBody,
    },
  ],
];

export const TOPICS: readonly HelpTopic[] = TOPIC_GROUPS.flat();
