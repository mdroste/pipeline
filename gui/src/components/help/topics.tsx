// What the Help page says. The guide walks through Pipeline in the order a
// researcher meets it; the reference holds what they look up later.
import type { ReactNode } from "react";
import type { IconName } from "../../ui/icons";
import { REPORT_WORKSPACE_TABS } from "../../lib/productMetadata";
import { workspaceSections } from "../../lib/workspaceNavigation";
import { SHORTCUT_KEYS, comboLabel } from "../app/shortcuts";
import {
  Code,
  ExternalLink,
  Go,
  GoRow,
  Keys,
  Label,
  MOD,
  Note,
  Option,
  Options,
  Path,
  Points,
  Steps,
  Subhead,
  Terms,
  useHelp,
} from "./parts";

export interface HelpTopic {
  id: string;
  title: string;
  icon: IconName;
  /** One line under the title: the guide's lede, or the reference row's hint. */
  summary: ReactNode;
  Body: () => ReactNode;
}

export const PRIVACY_URL =
  "https://github.com/mdroste/pipeline/blob/main/PRIVACY.md";
export const ISSUES_URL = "https://github.com/mdroste/pipeline/issues";

/** Listed until `list_profiles` answers; its results reuse these descriptions. */
export const BUILTIN_REVIEWS = [
  {
    id: "auto-paper-review",
    name: "Paper Review",
    description:
      "Assesses the argument, presentation, and contribution. It adds subject and method specialists, checks their comments against the paper, and ranks the findings.",
  },
  {
    id: "slide-review",
    name: "Slide Review",
    description:
      "Reviews a presentation’s argument, figures, readability, and slide order. Comments cite slide numbers.",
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
      "Finds formulaic prose and suggests replacements that fit the document's subject, audience, and style.",
  },
];

// --- Guide ---------------------------------------------------------------

function SetupBody() {
  const { goSettings, openPdfSettings } = useHelp();
  const open =
    goSettings && ((target: string) => () => goSettings("providers", target));
  return (
    <>
      <Options>
        <Option
          title="ChatGPT plan"
          action={
            <Go
              label="Open ChatGPT account"
              onClick={open?.("workspace-provider")}
            />
          }
        >
          Install the Codex command-line tool, then choose{" "}
          <Label>Sign in to ChatGPT</Label>.
        </Option>
        <Option
          title="Claude plan"
          action={
            <Go
              label="Open Anthropic connection"
              onClick={open?.("anthropic-provider")}
            />
          }
        >
          Install Claude Code and run <Code>claude auth login</Code> in a
          terminal. For reviews, choose{" "}
          <Label>Claude Code · Subscription</Label> on the{" "}
          <Label>Anthropic</Label> card.
        </Option>
        <Option
          title="API key"
          tag="Billed per call"
          action={
            <Go
              label="Open model settings"
              onClick={goSettings && (() => goSettings("providers"))}
            />
          }
        >
          Paste a key from OpenAI, Anthropic, or Google. The provider bills you
          for each call.
        </Option>
        <Option
          title="Local server"
          action={
            <Go label="Open Local server" onClick={open?.("local-provider")} />
          }
        >
          Enter the address of a server such as Ollama or LM Studio.
        </Option>
      </Options>
      <Note
        icon="file"
        action={<Go label="Install in Settings" onClick={openPdfSettings} />}
      >
        <p>
          <strong className="help-ui">Recommended: the Full Parser.</strong> It
          reads PDFs on your computer and keeps reading order, equations, and
          tables. It needs about 4 GB of disk space and no model calls.
        </p>
      </Note>
      <p>
        When setup is complete, the bottom of the sidebar reads{" "}
        <Label>System ready</Label>. Until then, it shows{" "}
        <Label>Setup needed</Label>. Select it to see what’s missing.
      </p>
    </>
  );
}

function ReviewBody() {
  const { go, builtinReviews } = useHelp();
  return (
    <>
      <Steps
        items={[
          {
            title: "Add your document",
            body: (
              <>
                Choose <Path items={["Reviews", "New review"]} /> in the
                sidebar, or <Label>Review a document</Label> on Home. Add a PDF,
                Word, PowerPoint, or LaTeX file, or a LaTeX project folder.
              </>
            ),
          },
          {
            title: "Pick a review design",
            body: (
              <>
                <Label>Paper Review</Label> reads the paper first, then adds
                subject and method specialists to fit it.
              </>
            ),
          },
          {
            title: "Say what matters most",
            body: (
              <>
                <Label>Additional instructions</Label> is optional. Use it to
                point the reviewers at what you care about.
              </>
            ),
          },
          {
            title: "Preview, then start",
            body: (
              <>
                <Label>Preview</Label> shows each step, its model, the expected
                usage, and what it can read. Choose <Label>Start review</Label>{" "}
                when it looks right.
              </>
            ),
          },
        ]}
      />
      <p>
        Reviews run in the background while you work. <Label>Activity</Label>,
        at the bottom of the sidebar, lists running and queued reviews. To
        review several documents, select several files, or choose a folder and
        then <Label>Several documents</Label>. Each document gets its own
        report.
      </p>
      <Subhead>Review designs</Subhead>
      <Terms items={builtinReviews} />
      <p>
        The <Label>Gallery</Label> has more, such as Reference Check and Thesis
        Chapter Review.
      </p>
      <GoRow>
        <Go label="Start a review" onClick={go && (() => go("main"))} />
      </GoRow>
    </>
  );
}

function ReportBody() {
  const { go } = useHelp();
  return (
    <>
      <Terms
        items={REPORT_WORKSPACE_TABS.map((tab) => ({
          name: tab.label,
          description: tab.description,
        }))}
      />
      <Subhead>Quote checks</Subhead>
      <p>
        Pipeline looks up every quoted passage in your document and marks it{" "}
        <Label>Quote found</Label>, <Label>Partial match</Label>,{" "}
        <Label>Quote not found</Label>, or <Label>Not checkable</Label>. A found
        quote confirms the passage, not the reasoning behind the comment.
      </p>
      <Subhead>Share and revisit</Subhead>
      <p>
        <Label>Export</Label> saves the report as PDF, HTML, or Word. For Word
        and PDF inputs, <Label>Word with comments on the original</Label> and{" "}
        <Label>PDF with highlights</Label> mark each finding on a copy of your
        document. <Label>Shareable report</Label> leaves out your source
        documents, raw model responses, and unverified findings.
      </p>
      <p>
        <Path items={["Reviews", "Review history"]} /> lists every report.{" "}
        <Label>Resume</Label> continues an interrupted review,{" "}
        <Label>Regenerate</Label> runs it again, and <Label>Compare</Label>{" "}
        shows two reports side by side. <Label>Collections</Label> group reports
        on successive drafts and track their findings. Deleted reports stay in
        Trash for 30 days.
      </p>
      <GoRow>
        <Go label="Open Review history" onClick={go && (() => go("history"))} />
      </GoRow>
    </>
  );
}

function ProjectsBody() {
  const { go } = useHelp();
  return (
    <>
      <Steps
        items={[
          {
            title: "Create the project",
            body: (
              <>
                Choose <Path items={["Projects", "All projects"]} />, then{" "}
                <Label>New project</Label>. To start from a research folder or
                Git repository you already have, choose{" "}
                <Label>Open folder</Label>.
              </>
            ),
          },
          {
            title: "Choose what assistants may do",
            body: (
              <>
                <Label>Read only</Label> lets them read the folder.{" "}
                <Label>Allow edits</Label> lets them create and change files.
                Keep the folder in Git or Dropbox so you can undo any change.
              </>
            ),
          },
          {
            title: "Work in its areas",
            body: (
              <Terms
                items={workspaceSections.map((section) => ({
                  name: section.label,
                  description: section.description,
                }))}
              />
            ),
          },
        ]}
      />
      <p>
        By default, assistants edit a separate copy of your files. Your folder
        changes only when you accept their edits under{" "}
        <Path items={["Changes", "Assistant edits"]} />. <Label>Changes</Label>{" "}
        also commits, pushes, and pulls with Git when you choose to.
      </p>
      <GoRow>
        <Go label="Open Projects" onClick={go && (() => go("project-index"))} />
      </GoRow>
    </>
  );
}

function ConversationsBody() {
  return (
    <Points
      items={[
        {
          lead: "Pick the model.",
          body: (
            <>
              The selectors below the message box set the provider, model, and
              thinking level. The conversation remembers them.
            </>
          ),
        },
        {
          lead: "Share material.",
          body: (
            <>
              Select a document or file and choose{" "}
              <Label>Add to conversation</Label>. A document reaches the
              assistant only when you add it or one of its tools reads it.
            </>
          ),
        },
        {
          lead: "Set its role and access.",
          body: (
            <>
              <Label>Assistant settings</Label>, the gear below the message box,
              picks a profile (Default, Research, Writing, or Data & code) and
              whether the assistant may edit files.
            </>
          ),
        },
        {
          lead: "Give it context.",
          body: (
            <>
              Your background from <Path items={["Settings", "About you"]} />{" "}
              goes with every conversation, and accepted notes go with every
              conversation in their project.
            </>
          ),
        },
        {
          lead: "Keep several open.",
          body: (
            <>
              Each conversation gets a tab. A reply keeps running when you
              switch to another.
            </>
          ),
        },
      ]}
    />
  );
}

const AUTOMATION_STARTS = [
  [
    "Review and revise",
    "Draft or load a paper, review it, and revise within your limits.",
  ],
  [
    "Follow up",
    "Continue a conversation now, later, or on a recurring schedule.",
  ],
  [
    "Investigate a question",
    "Investigate a research question and review the findings in repeated rounds.",
  ],
  [
    "Discover research projects",
    "Explore a topic, compare proposals, and develop selected papers.",
  ],
  [
    "Wait for input",
    "Ask for missing information, then continue the conversation.",
  ],
  [
    "Custom steps",
    "Build your own sequence of assistant work, reviews, and checks.",
  ],
] as const;

function AutomationsBody() {
  const { go } = useHelp();
  return (
    <>
      <Terms
        items={AUTOMATION_STARTS.map(([name, description]) => ({
          name,
          description,
        }))}
      />
      <p>
        Under <Label>When</Label>, run it <Label>Now</Label>,{" "}
        <Label>Later</Label>, <Label>At an interval</Label>, or{" "}
        <Label>On a schedule</Label>. <Label>When something happens</Label>{" "}
        starts it after a build, a run, a file change, or new commits in the
        project. Automations run while Pipeline is open and the computer is
        awake. To keep them going after you close the window, turn on{" "}
        <Label>Keep running when the window closes</Label> on the Automations
        page.
      </p>
      <GoRow>
        <Go label="Open Automations" onClick={go && (() => go("tasks"))} />
      </GoRow>
    </>
  );
}

export const GUIDE: HelpTopic[] = [
  {
    id: "setup",
    title: "Connect a model",
    icon: "settings",
    summary: (
      <>
        Pipeline sends your requests to an AI provider you choose. Add at least
        one in <Path items={["Settings", "Models"]} />.
      </>
    ),
    Body: SetupBody,
  },
  {
    id: "review",
    title: "Review a draft",
    icon: "review",
    summary:
      "Several AI reviewers read your document. Pipeline checks their comments against your text and ranks the findings.",
    Body: ReviewBody,
  },
  {
    id: "report",
    title: "Read the report",
    icon: "result",
    summary:
      "The report opens when the review finishes. You can trace every comment to the reviewer who wrote it and the passage it cites.",
    Body: ReportBody,
  },
  {
    id: "projects",
    title: "Organize a project",
    icon: "project",
    summary:
      "A project keeps a paper together with its folder, documents, notes, and conversations.",
    Body: ProjectsBody,
  },
  {
    id: "conversations",
    title: "Work with the assistant",
    icon: "assistant",
    summary: (
      <>
        A conversation is a chat with an AI assistant, in a project or on its
        own. Start one with <Path items={["New", "New conversation"]} /> at the
        top of the sidebar.
      </>
    ),
    Body: ConversationsBody,
  },
  {
    id: "automations",
    title: "Automate repeated work",
    icon: "tasks",
    summary: (
      <>
        An automation runs steps for you: conversation turns, reviews, checks,
        and pauses for your input. Start one with{" "}
        <Path items={["Automations", "New automation"]} />.
      </>
    ),
    Body: AutomationsBody,
  },
];

// --- Reference -----------------------------------------------------------

function DesignerBody() {
  const { go } = useHelp();
  return (
    <>
      <p>
        The <Label>Review designer</Label> edits review designs. Start from a
        built-in design or one from the <Label>Gallery</Label>, then:
      </p>
      <ul className="help-checklist">
        <li>Add, remove, reorder, or rewrite steps</li>
        <li>Choose what each step can read</li>
        <li>
          Pick a model for each step, or run one step with several models and
          merge the results
        </li>
        <li>Turn on web search for a step</li>
        <li>Run a step only under set conditions, or repeat it across files</li>
        <li>Ask for values before a review starts</li>
        <li>Import and export designs as files</li>
      </ul>
      <p>
        Steps that don't depend on each other run at the same time.{" "}
        <Label>Pipeline check</Label> steps run without a model: one checks
        references against Crossref, another checks a replication package.
      </p>
      <GoRow>
        <Go
          label="Open Review designer"
          onClick={go && (() => go("pipeline"))}
        />
        <Go label="Open Gallery" onClick={go && (() => go("gallery"))} />
      </GoRow>
    </>
  );
}

function DocumentsBody() {
  return (
    <>
      <p>
        Pipeline turns each document into text before the reviewers read it.
        LaTeX and Word files are read directly, so equations and tables come
        through intact. For PDFs, choose a method under{" "}
        <Path items={["Settings", "Reviews", "PDF extraction"]} />, or change it
        for one review.
      </p>
      <Options columns={3}>
        <Option title="Full Parser" tag="On this computer">
          Keeps reading order, headings, equations, and tables, even across
          pages. About 4 GB to install.
        </Option>
        <Option title="Selected model" tag="Uses your provider">
          Your model reads the PDF a few pages at a time. Each call counts
          toward your usage.
        </Option>
        <Option title="pdftotext" tag="Built in">
          The fastest method. It flattens the layout and usually loses
          equations.
        </Option>
      </Options>
      <p>
        <Label>Automatic</Label>, the default, uses the Full Parser when it's
        installed and your selected model otherwise. If extraction fails, the
        review stops and shows the error.
      </p>
    </>
  );
}

function ShortcutsBody() {
  return (
    <dl className="help-shortcuts">
      {(
        [
          [
            SHORTCUT_KEYS.search,
            "Search projects, conversations, reviews, documents, notes, findings, files, and settings",
          ],
          [
            SHORTCUT_KEYS.newConversation,
            "Start a new conversation, in the open project if there is one",
          ],
          [SHORTCUT_KEYS.settings, "Open Settings"],
          [SHORTCUT_KEYS.shortcuts, "Show these keyboard shortcuts"],
          [SHORTCUT_KEYS.toggleSidebar, "Collapse or expand the sidebar"],
          [
            SHORTCUT_KEYS.back,
            "Go back to the previous place, like your mouse's back button. In a text field or editor, the key stays with the field.",
          ],
          [SHORTCUT_KEYS.forward, "Go forward again after going back"],
          [[MOD, "F"], "Find text in a report, PDF, or notebook"],
          [[MOD, "P"], "Find a file by name in Files"],
          [
            [MOD, "J"],
            "In a project, ask a question; type @ to mention a table, section, or file",
          ],
          [[MOD, "S"], "Save the open file"],
          [
            ["Enter"],
            <>
              Send a message. <Path items={["Settings", "Conversations"]} /> can
              switch this to {comboLabel(["mod", "enter"])}.
            </>,
          ],
          [["Esc"], "Stop the response while the message box has focus"],
          [
            ["↑"],
            "In an empty message box, bring back your last message to edit",
          ],
          [
            ["Shift", "F10"],
            "Open the actions menu of the focused row, tab, or card. Right-click does the same.",
          ],
        ] as const
      ).map(([keys, description]) => (
        <div key={keys.join("+")} className="help-shortcut">
          <dt>
            <Keys keys={[...keys]} />
          </dt>
          <dd>{description}</dd>
        </div>
      ))}
    </dl>
  );
}

function BackupBody() {
  return (
    <>
      <Terms
        items={[
          {
            name: "Research backup",
            description: (
              <>
                Every project and conversation in one file. Open{" "}
                <Path
                  items={["Settings", "Data & Storage", "Manage research data"]}
                />{" "}
                and choose <Label>Export research backup</Label>. It leaves out
                project folders, reviews, automations, and sign-ins.
              </>
            ),
          },
          {
            name: "Project package",
            description: (
              <>
                Selected research for a coauthor. Open{" "}
                <Path items={["Project settings", "Sharing"]} />.
              </>
            ),
          },
          {
            name: "Dropbox sync",
            description: (
              <>
                Keeps projects, notes, and conversations in step across your own
                computers. Set it up in{" "}
                <Path items={["Settings", "Data & Storage"]} />.
              </>
            ),
          },
        ]}
      />
      <p>Keep your own backups of project folders and data files.</p>
    </>
  );
}

function PrivacyBody() {
  return (
    <>
      <ul className="help-bullets">
        <li>
          Your research is saved on this computer. Pipeline has no account or
          cloud storage, and it collects no analytics.
        </li>
        <li>
          Reports, source documents, and logs are in{" "}
          <Code>~/.pipeline/runs/</Code>. Conversations, research records, and
          attachments are in <Code>~/.pipeline/workbench/</Code>. If you chose
          another research data folder, both are there instead.
        </li>
        <li>
          A conversation sends your messages, recent history, and any material
          you add or an allowed tool reads to the provider you chose.
        </li>
        <li>
          A review step sends its prompt and the material it can read to that
          step's provider. The preview shows what each step can read.
        </li>
        <li>
          With web search on, queries go to your provider's search tool or to
          Bing. They can include terms from your paper, even when the model runs
          on your computer.
        </li>
        <li>
          Your provider's plan and data-use terms apply to everything it
          receives. Saved API keys are encrypted.
        </li>
      </ul>
      <ExternalLink url={PRIVACY_URL}>Full privacy details</ExternalLink>
    </>
  );
}

function TroubleshootingBody() {
  return (
    <dl className="help-fixes">
      {(
        [
          [
            <>
              The sidebar shows <Label>Setup needed</Label>
            </>,
            "Select it to see what's missing.",
          ],
          [
            "A provider fails",
            <>
              Choose <Label>Check connection</Label> on its card in{" "}
              <Path items={["Settings", "Models"]} />.
            </>,
          ],
          [
            "A review step fails",
            <>
              Select the step to read its log. Once the report opens, the log is
              on the <Label>Activity log</Label> tab.
            </>,
          ],
          [
            "A PDF reads badly",
            <>
              Check the extracted text under <Label>Sources</Label>. Use the
              LaTeX source or another PDF method, then run the review again.
            </>,
          ],
          [
            "Something else",
            <ExternalLink url={ISSUES_URL}>
              Report a problem on GitHub
            </ExternalLink>,
          ],
        ] as const
      ).map(([problem, fix], index) => (
        <div key={index} className="help-fix">
          <dt>{problem}</dt>
          <dd>{fix}</dd>
        </div>
      ))}
    </dl>
  );
}

export const REFERENCE: HelpTopic[] = [
  {
    id: "designer",
    title: "Customize a review",
    icon: "designer",
    summary: "Change steps, prompts, models, and what each step reads.",
    Body: DesignerBody,
  },
  {
    id: "documents",
    title: "How Pipeline reads documents",
    icon: "file",
    summary: "LaTeX, Word, and three ways to read a PDF.",
    Body: DocumentsBody,
  },
  {
    id: "shortcuts",
    title: "Search and shortcuts",
    icon: "search",
    summary: "Find anything, and the keys worth knowing.",
    Body: ShortcutsBody,
  },
  {
    id: "backup",
    title: "Back up and share",
    icon: "archive",
    summary: "Backups, packages for coauthors, and Dropbox sync.",
    Body: BackupBody,
  },
  {
    id: "privacy",
    title: "Data & privacy",
    icon: "info",
    summary: "What stays on this computer and what goes to your provider.",
    Body: PrivacyBody,
  },
  {
    id: "troubleshooting",
    title: "Troubleshooting",
    icon: "warning",
    summary: "What to do when something doesn't work.",
    Body: TroubleshootingBody,
  },
];
