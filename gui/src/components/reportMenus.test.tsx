import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { createRef, type ComponentProps } from "react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import ReportViewer from "./ReportViewer";
import IssuesTable from "./IssuesTable";
import ProjectIssueLedgerPanel from "./ProjectIssueLedgerPanel";
import WorkspaceConversationView from "./WorkspaceConversationView";
import { preloadTranscript } from "./transcriptPreload";
import { quotedReply } from "../lib/workspaceTranscript";
import { markdownPlainText } from "../lib/markdownPlainText";
import { createStreamStore } from "../hooks/workspace/streamStore";
import type { TranscriptItem } from "../lib/workbench/sessionTypes";

const invoke = vi.hoisted(() => vi.fn());
const notify = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));
vi.mock("./DialogService", async (original) => ({
  ...(await original<typeof import("./DialogService")>()),
  notify,
}));
vi.mock("../lib/workbench/researchClient", () => ({ researchClient: {} }));

const writeText = vi.fn(async (_text: string) => undefined);
const scrollIntoView = vi.fn();
beforeEach(() => {
  vi.clearAllMocks();
  invoke.mockReset();
  Object.assign(navigator, { clipboard: { writeText } });
  Object.defineProperty(HTMLElement.prototype, "scrollIntoView", {
    configurable: true,
    value: scrollIntoView,
  });
});

/** The open menu's item labels, radio items included, in order. */
function items(menu = screen.getByRole("menu")) {
  return [...menu.querySelectorAll<HTMLElement>("[role^='menuitem']")].map(
    (item) => item.dataset.label ?? item.textContent,
  );
}
function choose(label: string) {
  const item = [
    ...screen
      .getByRole("menu")
      .querySelectorAll<HTMLElement>("[role^='menuitem']"),
  ].find((element) => element.dataset.label === label);
  if (!item) throw new Error(`No menu item ${label}`);
  fireEvent.click(item);
}
function dismiss() {
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
}

describe("report headings and contents", () => {
  const report = [
    "# Report",
    "",
    "Intro text.",
    "",
    "## Methods",
    "",
    "We used OLS.",
    "",
    "### Data",
    "",
    "A panel of firms.",
    "",
    "## Results",
    "",
    "Positive effects.",
    "",
    "## Robustness",
    "",
    "Stable.",
  ].join("\n");

  it("copies a heading's text and its section as Markdown", async () => {
    render(<ReportViewer markdown={report} />);
    const heading = screen.getByRole("heading", { name: "Methods" });
    expect(fireEvent.contextMenu(heading)).toBe(false);
    expect(items()).toEqual(["Copy heading text", "Copy section as Markdown"]);
    choose("Copy section as Markdown");
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith(
        "## Methods\n\nWe used OLS.\n\n### Data\n\nA panel of firms.",
      ),
    );
    fireEvent.contextMenu(screen.getByRole("heading", { name: "Data" }));
    choose("Copy heading text");
    await waitFor(() => expect(writeText).toHaveBeenLastCalledWith("Data"));
    expect(notify).toHaveBeenLastCalledWith("Copied heading.", "success");
  });

  it("treats a numbered finding card in the report as a heading", async () => {
    render(
      <ReportViewer
        markdown={
          "## Comments\n\n**#1. Clustering**\n\nUse firm clusters.\n\n**#2. Sample**\n\nState the years."
        }
      />,
    );
    fireEvent.contextMenu(document.querySelector(".comment-title")!);
    expect(items()).toEqual(["Copy heading text", "Copy section as Markdown"]);
    choose("Copy section as Markdown");
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith(
        "**#1. Clustering**\n\nUse firm clusters.",
      ),
    );
  });

  it("leaves plain report text to the platform", () => {
    render(<ReportViewer markdown={report} />);
    expect(fireEvent.contextMenu(screen.getByText("Positive effects."))).toBe(
      true,
    );
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("goes to a contents entry or copies its text", async () => {
    render(<ReportViewer markdown={report} />);
    const nav = screen.getByRole("navigation", { name: "Table of contents" });
    const entry = within(nav).getByRole("link", { name: "Results" });
    fireEvent.contextMenu(entry);
    expect(items()).toEqual(["Go to", "Copy heading text"]);
    choose("Go to");
    const heading = screen.getByRole("heading", { name: "Results" });
    await waitFor(() => expect(heading).toHaveFocus());
    expect(scrollIntoView.mock.contexts).toContain(heading);

    fireEvent.keyDown(entry, { key: "F10", shiftKey: true });
    choose("Copy heading text");
    await waitFor(() => expect(writeText).toHaveBeenCalledWith("Results"));
  });
});

describe("findings", () => {
  const issues = [
    {
      id: "i1",
      title: "Standard errors ignore clustering",
      severity: "high",
      section: "Results",
      body: "Cluster by firm.",
      evidence: [{ page: 3, quote: "Robust standard errors in parentheses." }],
    },
    {
      id: "i2",
      title: "Sample period unclear",
      severity: "low",
      section: "Data",
      body: "State the years.",
    },
  ];
  const loaded = async () => {
    invoke.mockImplementation((command: string) =>
      Promise.resolve(command === "get_annotations" ? "{}" : undefined),
    );
    const onOpenEvidence = vi.fn();
    render(
      <IssuesTable
        issues={issues}
        runId="run"
        onOpenEvidence={onOpenEvidence}
      />,
    );
    await waitFor(() =>
      expect(
        screen.getByRole("button", {
          name: "accept finding: Standard errors ignore clustering",
        }),
      ).toBeEnabled(),
    );
    return onOpenEvidence;
  };

  it("mirrors a card's decisions, note and evidence, and copies it", async () => {
    const onOpenEvidence = await loaded();
    const title = screen.getByText("Standard errors ignore clustering");
    fireEvent.contextMenu(title);
    expect(items()).toEqual([
      "View evidence",
      "Accept",
      "Reject",
      "Done",
      "Add a note",
      "Copy finding",
      "Copy evidence quote",
    ]);
    choose("Accept");
    expect(
      screen.getByRole("button", {
        name: "accept finding: Standard errors ignore clustering",
      }),
    ).toHaveAttribute("aria-pressed", "true");
    fireEvent.contextMenu(title);
    expect(
      within(screen.getByRole("menu")).getByRole("menuitemradio", {
        name: "Accept",
      }),
    ).toHaveAttribute("aria-checked", "true");
    choose("Copy finding");
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith(
        "## Standard errors ignore clustering _(high)_\n\nCluster by firm.\n\n**Evidence:** p. 3 (“Robust standard errors in parentheses.”)",
      ),
    );
    fireEvent.contextMenu(title);
    choose("View evidence");
    expect(onOpenEvidence).toHaveBeenCalledWith(issues[0].evidence?.[0]);
    fireEvent.contextMenu(title);
    choose("Add a note");
    await waitFor(() =>
      expect(
        screen.getByRole("textbox", {
          name: "Note for finding: Standard errors ignore clustering",
        }),
      ).toHaveFocus(),
    );
  });

  it("offers the selection's decision inside a selection", async () => {
    await loaded();
    for (const issue of issues)
      fireEvent.click(
        screen.getByRole("checkbox", {
          name: `Select finding: ${issue.title}`,
        }),
      );
    fireEvent.contextMenu(screen.getByText("Sample period unclear"));
    expect(items()).toEqual([
      "Accept 2 findings…",
      "Reject 2 findings…",
      "Mark 2 findings done…",
      "Copy 2 findings",
    ]);
    choose("Reject 2 findings…");
    expect(screen.getByRole("combobox", { name: "Bulk decision" })).toHaveValue(
      "reject",
    );
    await waitFor(() =>
      expect(
        screen.getByRole("textbox", { name: "Bulk decision rationale" }),
      ).toHaveFocus(),
    );
  });

  it("mirrors a collection ledger card's controls", async () => {
    const occurrence = {
      key: "occ",
      run_id: "run_paper",
      issue_id: "ID-1",
      observed_at: "2026-08-02T00:00:00Z",
      profile_id: "paper-review",
      profile_name: "Paper Review",
      input_name: "paper.pdf",
      step_id: "synthesis",
      step_label: "Synthesis",
      title: "Identification is unstated",
      severity: "high",
      section: "Model",
      body: "The restriction is never stated.",
      evidence: [{ page: 7, quote: "We assume exogeneity." }],
    };
    const issue = {
      id: "issue-paper",
      title: "Identification is unstated",
      severity: "high",
      section: "Model",
      status: "open",
      note: "",
      created: "2026-08-02T00:00:00Z",
      updated: "2026-08-02T00:00:00Z",
      decision_updated: "",
      occurrences: [occurrence],
    };
    const ledger = {
      schema_version: 1,
      project_id: "project",
      updated: "2026-08-10T00:00:00Z",
      warnings: [],
      issues: [issue, { ...issue, id: "other", title: "Other finding" }],
    };
    invoke.mockImplementation(() => Promise.resolve(ledger as unknown));
    const onOpenRun = vi.fn();
    render(
      <ProjectIssueLedgerPanel
        project={{
          schema_version: 1,
          id: "project",
          name: "Project",
          description: "",
          created: "2026-08-01T00:00:00Z",
          updated: "2026-08-10T00:00:00Z",
          run_ids: ["run_paper"],
        }}
        runs={[{ run_id: "run_paper", title: "Paper review" }] as never[]}
        onOpenRun={onOpenRun}
      />,
    );
    const card = await screen.findByRole("button", {
      name: "Review Identification is unstated",
    });
    fireEvent.contextMenu(card);
    expect(items()).toEqual([
      "Open report",
      "View evidence",
      "Follow report annotations",
      "Open",
      "Addressed",
      "Dismissed",
      "Regressed",
      "Add a note",
      "Copy finding",
      "Copy evidence quote",
      "Combine duplicate into…",
    ]);
    choose("View evidence");
    expect(onOpenRun).toHaveBeenCalledWith("run_paper", {
      page: 7,
      relPath: undefined,
    });
    fireEvent.contextMenu(card);
    choose("Addressed");
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("update_project_issue", {
        projectId: "project",
        issueId: "issue-paper",
        status: "addressed",
        note: "",
      }),
    );
    fireEvent.contextMenu(card);
    choose("Combine duplicate into…");
    await waitFor(() =>
      expect(screen.getByLabelText("Combine duplicate into")).toHaveFocus(),
    );
  });
});

describe("conversation messages", () => {
  const item = (
    id: string,
    text: string,
    itemKind = "agentMessage",
  ): TranscriptItem => ({
    id,
    turnId: "turn",
    providerItemId: id,
    itemKind,
    payload: { text },
    isFinal: true,
    createdAt: "2026-11-01T10:00:00Z",
    updatedAt: "2026-11-01T10:00:00Z",
  });
  const answer = [
    "The **main** estimate is in [the paper](https://example.com/paper).",
    "",
    "| Model | Effect |",
    "| --- | --- |",
    "| OLS | 0.12 |",
    "",
    "We estimate $\\beta_1$ by OLS.",
    "",
    "```r",
    "lm(y ~ x)",
    "```",
  ].join("\n");
  const onDraft = vi.fn();
  const onStop = vi.fn();
  const view = (
    props: Partial<ComponentProps<typeof WorkspaceConversationView>> = {},
  ) => {
    const renderedItems = props.renderedItems ?? [item("a1", answer)];
    return (
      <WorkspaceConversationView
        header={null}
        requests={null}
        composerMenu={null}
        contextTray={null}
        snapshot={
          {
            workspace: null,
            session: { id: "chat", workspaceId: "project", overrides: {} },
            sequence: 1,
            activeBinding: null,
            turns: [],
            items: renderedItems,
          } as never
        }
        renderedItems={renderedItems}
        totalItems={renderedItems.length}
        pendingUser={null}
        streamStore={createStreamStore()}
        selectedMessage={null}
        transcriptStart={0}
        transcriptEnd={renderedItems.length}
        transcriptRef={createRef()}
        messageRef={createRef()}
        error={null}
        draft=""
        disabled={false}
        active={false}
        submitting={false}
        contextBusy={false}
        onDraft={onDraft}
        onSend={vi.fn()}
        onStop={onStop}
        onLatest={vi.fn()}
        onEarlier={vi.fn()}
        onNewer={vi.fn()}
        followLatestRef={{ current: true }}
        {...props}
      />
    );
  };

  it("lets a table, math, code or link inside a message keep its own menu", () => {
    const { container } = render(view());
    const inner: Array<[Element, string]> = [
      [screen.getByText("0.12"), "Copy table"],
      [container.querySelector(".katex .katex-html")!, "Copy LaTeX"],
      [container.querySelector(".file-code-block pre")!, "Copy code"],
      [screen.getByRole("link", { name: "the paper" }), "Open in browser"],
    ];
    for (const [target, first] of inner) {
      expect(fireEvent.contextMenu(target)).toBe(false);
      expect(screen.getAllByRole("menu")).toHaveLength(1);
      expect(screen.getByRole("menu")).not.toHaveAccessibleName(
        "Message actions",
      );
      expect(items()[0]).toBe(first);
      dismiss();
    }
    fireEvent.contextMenu(screen.getByText(/estimate is in/));
    expect(screen.getByRole("menu")).toHaveAccessibleName("Message actions");
    expect(items()).toEqual([
      "Quote in reply",
      "Remember this decision…",
      "Copy as Markdown",
      "Copy as plain text",
    ]);
  });

  it("copies a message as Markdown or plain text, and quotes it", async () => {
    render(view());
    const message = screen.getByRole("article", { name: "ChatGPT message" });
    fireEvent.contextMenu(screen.getByText(/estimate is in/));
    choose("Copy as plain text");
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith(
        "The main estimate is in the paper.\n\nModel\tEffect\nOLS\t0.12\n\nWe estimate β_1 by OLS.\n\nlm(y ~ x)",
      ),
    );
    fireEvent.keyDown(message, { key: "ContextMenu" });
    choose("Copy as Markdown");
    await waitFor(() => expect(writeText).toHaveBeenLastCalledWith(answer));
    fireEvent.contextMenu(screen.getByText(/estimate is in/));
    choose("Quote in reply");
    expect(onDraft).toHaveBeenCalledWith(quotedReply(answer));
    fireEvent.contextMenu(screen.getByText(/estimate is in/));
    choose("Remember this decision…");
    await waitFor(() =>
      expect(
        screen.getByRole("textbox", { name: "Decision to remember" }),
      ).toHaveFocus(),
    );
  });

  it("covers a streaming reply, a message still sending and a failed turn", async () => {
    const streamStore = createStreamStore();
    const failed = {
      workspace: null,
      session: { id: "chat", overrides: {} },
      sequence: 1,
      activeBinding: null,
      items: [item("q", "Question", "userMessage")],
      turns: [
        {
          id: "turn",
          bindingId: "binding",
          clientSubmissionId: "submission",
          providerTurnId: "provider-turn",
          state: "failed",
          error: { message: "You have reached your usage limit." },
          createdAt: "2026-11-01T10:00:00Z",
          updatedAt: "2026-11-01T10:00:00Z",
          terminalAt: "2026-11-01T10:00:01Z",
        },
      ],
    } as never;
    render(
      view({
        snapshot: failed,
        renderedItems: [item("q", "Question", "userMessage")],
        pendingUser: "Try **again**",
        streamStore,
        active: true,
      }),
    );
    act(() => streamStore.set("Partial *reply*"));

    fireEvent.contextMenu(screen.getByText("Partial"));
    expect(items()).toEqual([
      "Stop response",
      "Copy as Markdown",
      "Copy as plain text",
    ]);
    choose("Stop response");
    expect(onStop).toHaveBeenCalledOnce();

    fireEvent.contextMenu(screen.getByText("Try **again**"));
    expect(items()).toEqual(["Copy as Markdown", "Copy as plain text"]);
    choose("Copy as plain text");
    await waitFor(() => expect(writeText).toHaveBeenCalledWith("Try again"));

    const failure = "The response failed: You have reached your usage limit.";
    fireEvent.contextMenu(screen.getByText(failure));
    expect(items()).toEqual(["Copy error details"]);
    choose("Copy error details");
    await waitFor(() => expect(writeText).toHaveBeenLastCalledWith(failure));
  });
});

it("reads Markdown as plain text", () => {
  expect(
    markdownPlainText(
      "# Title\n\n1. First\n2. Second\n   - nested\n\n> Quoted `code` and \\( x^2 \\)",
    ),
  ).toBe("Title\n\n1. First\n2. Second\n   - nested\n\nQuoted code and x^2");
  expect(quotedReply("One\n\nTwo")).toBe("> One\n>\n> Two\n\n");
});

beforeAll(preloadTranscript);
