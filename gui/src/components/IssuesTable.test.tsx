import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import IssuesTable from "./IssuesTable";
import * as revisions from "./report-workspace/ReportRevisions";
import { detectReportIssues } from "../lib/issues";
import type { PipelineReport } from "../lib/reviewTypes";
import findingsV2 from "../../tests/fixtures/workflow/findings-v2.json";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));

const issues = [
  {
    id: "i1",
    title: "First issue",
    severity: "high",
    section: "1",
    body: "Details",
  },
];

async function editNote() {
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: /^First issue/ }));
  await user.type(screen.getByPlaceholderText("Add a note…"), "Check");
}
describe("IssuesTable annotation lifecycle", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("ignores a stale annotation load after switching runs", async () => {
    const resolvers = new Map<string, (value: string) => void>();
    invoke.mockImplementation((command: string, args: { runId: string }) => {
      if (command !== "get_annotations") return Promise.resolve();
      return new Promise<string>((resolve) =>
        resolvers.set(args.runId, resolve),
      );
    });

    const view = render(<IssuesTable issues={issues} runId="run-a" />);
    view.rerender(<IssuesTable issues={issues} runId="run-b" />);
    await act(async () =>
      resolvers.get("run-b")?.(
        JSON.stringify({ i1: { status: "", note: "new" } }),
      ),
    );
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: /^First issue/i }));
    expect(screen.getByPlaceholderText("Add a note…")).toHaveValue("new");

    await act(async () =>
      resolvers.get("run-a")?.(
        JSON.stringify({ i1: { status: "", note: "stale" } }),
      ),
    );
    expect(screen.getByPlaceholderText("Add a note…")).toHaveValue("new");
  });

  it("flushes a dirty annotation when the component unmounts", async () => {
    invoke.mockImplementation((command: string) =>
      command === "get_annotations" ? Promise.resolve("{}") : Promise.resolve(),
    );
    const view = render(<IssuesTable issues={issues} runId="run-a" />);
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("get_annotations", {
        runId: "run-a",
      }),
    );
    await editNote();
    view.unmount();
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        "save_annotations",
        expect.objectContaining({ runId: "run-a" }),
      ),
    );
  });

  it("shows save failures and retries without losing the edit", async () => {
    let saves = 0;
    invoke.mockImplementation((command: string) => {
      if (command === "get_annotations") return Promise.resolve("{}");
      if (command === "save_annotations" && saves++ === 0) {
        return Promise.reject(new Error("disk full"));
      }
      return Promise.resolve();
    });
    render(<IssuesTable issues={issues} runId="run-a" />);
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("get_annotations", {
        runId: "run-a",
      }),
    );
    await editNote();
    expect(
      await screen.findByRole("alert", {}, { timeout: 1500 }),
    ).toHaveTextContent("disk full");

    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() =>
      expect(screen.queryByRole("alert")).not.toBeInTheDocument(),
    );
    expect(invoke).toHaveBeenLastCalledWith(
      "save_annotations",
      expect.objectContaining({
        runId: "run-a",
        content: expect.stringContaining('"note":"Check"'),
      }),
    );
  });

  it("does not let an old run's save clear the current run's persistence state", async () => {
    let finishOldSave!: () => void;
    let saveCalls = 0;
    invoke.mockImplementation((command: string, args: { runId: string }) => {
      if (command === "get_annotations") {
        return args.runId === "run-a"
          ? Promise.resolve("{}")
          : Promise.reject(new Error("run-b load failed"));
      }
      if (command === "save_annotations" && saveCalls++ === 0) {
        return new Promise<void>((resolve) => {
          finishOldSave = resolve;
        });
      }
      return Promise.resolve();
    });

    const view = render(<IssuesTable issues={issues} runId="run-a" />);
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("get_annotations", {
        runId: "run-a",
      }),
    );
    await editNote();
    await waitFor(
      () =>
        expect(invoke).toHaveBeenCalledWith(
          "save_annotations",
          expect.objectContaining({ runId: "run-a" }),
        ),
      { timeout: 1500 },
    );

    view.rerender(<IssuesTable issues={issues} runId="run-b" />);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "run-b load failed",
    );
    await act(async () => finishOldSave());

    expect(screen.getByRole("alert")).toHaveTextContent("run-b load failed");
    expect(screen.queryByText("saved ✓")).not.toBeInTheDocument();
  });

  it("accurately surfaces a findings export save failure", async () => {
    invoke.mockImplementation((command: string) =>
      command === "save_text_file"
        ? Promise.reject(new Error("dialog plugin unavailable"))
        : Promise.resolve(undefined),
    );
    const user = userEvent.setup();
    render(<IssuesTable issues={issues} runId="" />);

    await user.click(
      screen.getByRole("button", { name: "Export 1 finding with notes" }),
    );

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Couldn't export the findings.");
    expect(alert).toHaveTextContent("dialog plugin unavailable");
  });

  it("labels each quote with Pipeline's own check", async () => {
    const user = userEvent.setup();
    render(
      <IssuesTable
        issues={[
          {
            ...issues[0],
            evidence: [
              { page: 3, quote: "exists", verificationStatus: "verified" },
              { page: 4, quote: "invented", verificationStatus: "not_found" },
              { page: 5, quote: "unchecked" },
            ],
          },
        ]}
        runId=""
      />,
    );
    // The row says a quote was not found before it is opened.
    expect(
      screen.getByRole("button", { name: /^First issue/ }),
    ).toHaveTextContent("Quote not found");
    await user.click(screen.getByRole("button", { name: /^First issue/i }));
    const found = screen.getByText("Quote found");
    expect(found).toHaveAttribute("tabindex", "0");
    act(() => found.focus());
    expect(await screen.findByRole("tooltip")).toHaveTextContent(
      "not whether the finding is correct",
    );
    expect(screen.getAllByText("Quote not found")).toHaveLength(2);
    expect(screen.queryByText("Not checked")).not.toBeInTheDocument();
  });

  it("opens an evidence-linked page from an expanded issue", async () => {
    const onOpenEvidence = vi.fn();
    const user = userEvent.setup();
    render(
      <IssuesTable
        issues={[
          {
            ...issues[0],
            evidence: [
              {
                page: 7,
                nodeId: "paragraph-12",
                description: "Identification claim",
              },
            ],
          },
        ]}
        runId=""
        onOpenEvidence={onOpenEvidence}
      />,
    );
    await user.click(screen.getByRole("button", { name: /^First issue/i }));
    await user.click(
      screen.getByRole("button", { name: "View Page 7 evidence" }),
    );
    expect(onOpenEvidence).toHaveBeenCalledWith(
      {
        page: 7,
        nodeId: "paragraph-12",
        description: "Identification claim",
      },
      expect.objectContaining({ id: "i1" }),
    );
  });

  it("keeps internal identifiers out of exported findings", async () => {
    invoke.mockResolvedValueOnce("/tmp/accepted.md");
    const user = userEvent.setup();
    render(
      <IssuesTable
        issues={[
          {
            ...issues[0],
            evidence: [
              {
                page: 7,
                nodeId: "paragraph-12",
                artifactPath: "artifacts/pages/page-7.png",
                description: "Identification claim",
              },
            ],
          },
        ]}
        runId=""
      />,
    );
    await user.click(
      screen.getByRole("button", { name: "Export 1 finding with notes" }),
    );

    expect(invoke).toHaveBeenCalledWith("save_text_file", {
      suggestedName: "Pipeline findings.md",
      content: expect.stringContaining("p. 7 — Identification claim"),
    });
    const { content } = invoke.mock.calls[0][1];
    expect(content).not.toMatch(/node|artifact|page-7\.png/);
  });

  it("shows the original source path and opens its durable run artifact", async () => {
    const user = userEvent.setup();
    const onOpenEvidence = vi.fn();
    const evidence = {
      sourcePath: "chapters/model.tex",
      artifactPath: "context/source-evidence/chapters/model.tex",
      lineStart: 42,
      lineEnd: 44,
    };
    render(
      <IssuesTable
        issues={[
          {
            ...issues[0],
            title: "Source invariant",
            section: "Correctness",
            evidence: [evidence],
          },
        ]}
        runId=""
        onOpenEvidence={onOpenEvidence}
      />,
    );

    await user.click(
      screen.getByRole("button", { name: /^Source invariant/i }),
    );
    const button = screen.getByRole("button", {
      name: "View chapters/model.tex:42–44 evidence",
    });
    expect(button).toBeVisible();
    expect(
      screen.queryByText(/context\/source-evidence/),
    ).not.toBeInTheDocument();
    await user.click(button);
    expect(onOpenEvidence).toHaveBeenCalledWith(
      evidence,
      expect.objectContaining({ title: "Source invariant" }),
    );
  });
});

describe("IssuesTable sticky controls", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("keeps filters and errors on top without decision controls", async () => {
    invoke.mockImplementation((command: string) =>
      command === "save_text_file"
        ? Promise.reject(new Error("disk full"))
        : Promise.resolve(undefined),
    );
    const user = userEvent.setup();
    const many = Array.from({ length: 30 }, (_, index) => ({
      ...issues[0],
      id: `i${index + 1}`,
      title: `Issue ${index + 1}`,
    }));
    render(<IssuesTable issues={many} runId="" />);

    const toolbar = screen
      .getByRole("textbox", { name: "Search findings" })
      .closest(".sticky");
    expect(screen.queryByRole("heading", { name: /Findings/ })).toBeNull();
    expect(screen.queryByText("30 of 30")).toBeNull();
    expect(toolbar).toHaveClass("top-0");
    await user.click(
      screen.getByRole("button", { name: "Export all 30 findings with notes" }),
    );
    expect(toolbar).toContainElement(await screen.findByRole("alert"));

    expect(screen.queryByRole("checkbox")).toBeNull();
    expect(
      screen.queryByRole("combobox", { name: "Filter by decision" }),
    ).toBeNull();
    expect(
      screen.queryByRole("button", { name: /^(accept|reject|done)/i }),
    ).toBeNull();
  });
});

describe("IssuesTable outside-source evidence", () => {
  const published = detectReportIssues({
    products: {
      schema_version: 1,
      primary_step_id: "synthesis",
      findings: findingsV2.published,
    },
    step_outputs: findingsV2.step_outputs,
  } as unknown as PipelineReport)!;

  beforeEach(() => {
    invoke.mockReset();
  });

  it("links the cited URL and DOI from a real findings-v2 review", async () => {
    const user = userEvent.setup();
    render(<IssuesTable issues={published} runId="" />);
    await user.click(
      screen.getByRole("button", { name: /^The sample window/ }),
    );
    expect(
      screen.getByRole("link", { name: "https://example.org/series/gdp" }),
    ).toHaveAttribute("href", "https://example.org/series/gdp");
    expect(
      screen.getByRole("link", { name: "https://doi.org/10.1000/xyz123" }),
    ).toHaveAttribute("href", "https://doi.org/10.1000/xyz123");
    expect(screen.getByText("Example Statistics Office")).toBeVisible();
    expect(screen.getByText("Accessed 2026-10-30")).toBeVisible();
  });

  it("shows reviewers on a real findings-v2 finding and finds them by search", async () => {
    const user = userEvent.setup();
    render(<IssuesTable issues={published} runId="" />);
    await user.type(
      screen.getByRole("textbox", { name: "Search findings" }),
      "identification review",
    );
    await user.click(
      screen.getByRole("button", { name: /^The sample window/ }),
    );
    expect(
      screen.getByText("Technical review, Identification review"),
    ).toBeVisible();
  });

  it("does not link a URL that is unsafe to open", async () => {
    const user = userEvent.setup();
    render(
      <IssuesTable
        issues={[
          {
            ...issues[0],
            evidence: [{ url: "javascript:alert(1)", description: "Script" }],
          },
        ]}
        runId=""
      />,
    );
    await user.click(screen.getByRole("button", { name: /^First issue/i }));
    expect(screen.getByText("javascript:alert(1)")).toBeVisible();
    expect(screen.queryByRole("link")).not.toBeInTheDocument();
  });

  it("exports the URL and DOI with each finding", async () => {
    invoke.mockResolvedValue("/tmp/decisions.md");
    const user = userEvent.setup();
    render(<IssuesTable issues={published} runId="" />);
    await user.click(
      screen.getByRole("button", { name: "Export 1 finding with notes" }),
    );
    const { content } = invoke.mock.calls.find(
      ([command]) => command === "save_text_file",
    )![1];
    expect(content).toContain(
      "https://example.org/series/gdp, Example Statistics Office, accessed 2026-10-30",
    );
    expect(content).toContain("https://doi.org/10.1000/xyz123");
  });
});

describe("IssuesTable issue bodies", () => {
  it("renders math in titles and quotes, and nothing else", async () => {
    invoke.mockImplementation((command: string) =>
      command === "get_annotations" ? Promise.resolve("{}") : Promise.resolve(),
    );
    const { container } = render(
      <IssuesTable
        runId="run"
        issues={[
          {
            ...issues[0],
            title: "SEs for $\\hat\\beta$ in *Table 1*",
            evidence: [{ page: 2, quote: "where $x_i$ is income" }],
          },
        ]}
      />,
    );

    const title = await screen.findByRole("button", { name: /^SEs for/ });
    expect(title.querySelector(".katex")).not.toBeNull();
    expect(title).toHaveTextContent("in *Table 1*");
    expect(title).not.toHaveTextContent("$");

    await userEvent.setup().click(title);
    const quote = container.querySelector("blockquote");
    expect(quote?.querySelector(".katex")).not.toBeNull();
    expect(container.querySelector(".katex-error")).toBeNull();
  });

  it("renders math and cleans the body as the Report tab does", async () => {
    const user = userEvent.setup();
    const view = render(
      <IssuesTable
        issues={[
          {
            ...issues[0],
            body: "The estimate \\(x^2\\) and $\\hat{\\beta}_{IV}$ differ.",
          },
        ]}
        runId=""
      />,
    );
    await user.click(screen.getByRole("button", { name: /^First issue/i }));
    expect(view.container.querySelectorAll(".katex")).toHaveLength(2);
    const shown = view.container.querySelector(".issue-body")!.textContent;
    expect(shown).toContain("differ");
    expect(shown).not.toContain("$");
    expect(shown).not.toContain("\\(");
  });
});

describe("IssuesTable filters and notes", () => {
  const two = [
    issues[0],
    { ...issues[0], id: "i2", title: "Second issue", severity: "low" },
  ];
  const noted = {
    i1: { status: "", note: "Check with Ana first" },
    i2: { status: "accept", note: "Keep this one" },
  };
  const savedAnnotations = () =>
    JSON.parse(
      invoke.mock.calls.filter(
        ([command]) => command === "save_annotations",
      )[0][1].content,
    );

  beforeEach(() => {
    invoke.mockReset();
    invoke.mockImplementation((command: string) =>
      command === "get_annotations"
        ? Promise.resolve(JSON.stringify(noted))
        : Promise.resolve(),
    );
  });

  it("gives unrated issues their own filter", async () => {
    const user = userEvent.setup();
    render(
      <IssuesTable
        runId={null}
        issues={[
          { id: "a", title: "Rated", severity: "high", section: "", body: "" },
          { id: "b", title: "Blank", severity: "", section: "", body: "" },
          {
            id: "c",
            title: "Custom",
            severity: "blocker",
            section: "",
            body: "",
          },
        ]}
      />,
    );
    await user.click(
      screen.getByRole("combobox", { name: "Filter by severity" }),
    );
    expect(screen.getByRole("option", { name: /^High/ })).toHaveTextContent(
      "1 finding",
    );
    await user.click(screen.getByRole("option", { name: /^Unrated/ }));
    expect(screen.getByText("2 of 3")).toBeVisible();
    expect(screen.getByRole("button", { name: /^Blank/ })).toBeVisible();
    expect(screen.getByRole("button", { name: /^Custom/ })).toBeVisible();
    expect(
      screen.queryByRole("button", { name: /^Rated/ }),
    ).not.toBeInTheDocument();
  });

  it("offers no unrated filter when every issue has a severity", async () => {
    render(<IssuesTable runId={null} issues={issues} />);
    await userEvent
      .setup()
      .click(screen.getByRole("combobox", { name: "Filter by severity" }));
    expect(
      screen.queryByRole("option", { name: /Unrated/ }),
    ).not.toBeInTheDocument();
  });

  it("does not blame severity when a search finds nothing", async () => {
    const user = userEvent.setup();
    render(<IssuesTable runId={null} issues={issues} />);
    await user.type(
      screen.getByRole("textbox", { name: "Search findings" }),
      "nothing matches",
    );
    expect(screen.getByText("No matches.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Clear filters" }));
    expect(
      screen.getByRole("textbox", { name: "Search findings" }),
    ).toHaveValue("");
    expect(screen.getByRole("button", { name: /^First issue/ })).toBeVisible();
  });

  it("keeps a wide table in a body from widening the card", async () => {
    const user = userEvent.setup();
    const view = render(
      <IssuesTable
        runId={null}
        issues={[
          {
            id: "a",
            title: "Wide",
            severity: "high",
            section: "",
            body: "| Addressed | Remaining |\n| --- | --- |\n| one | two |",
          },
        ]}
      />,
    );
    await user.click(screen.getByRole("button", { name: /^Wide/ }));
    expect(
      view.container.querySelector("div.overflow-x-auto > table"),
    ).not.toBeNull();
  });

  it("keeps earlier decisions when a report note changes", async () => {
    const user = userEvent.setup();
    render(<IssuesTable issues={two} runId="run-a" />);
    await user.click(screen.getByRole("button", { name: /^First issue/ }));
    await user.click(screen.getByRole("button", { name: /^Second issue/ }));
    const note = (title: string) =>
      screen.getByRole("textbox", { name: `Note for finding: ${title}` });

    await user.type(note("First issue"), " (done)");
    expect(note("First issue")).toHaveValue("Check with Ana first (done)");
    expect(note("Second issue")).toHaveValue("Keep this one");

    expect(screen.getByText("Previous decision · Accepted")).toBeVisible();
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        "save_annotations",
        expect.objectContaining({ runId: "run-a" }),
      ),
    );
    expect(savedAnnotations()).toEqual({
      i1: { status: "", note: "Check with Ana first (done)" },
      i2: { status: "accept", note: "Keep this one" },
    });
  });

  it("writes earlier decisions in words on screen and in the export", async () => {
    invoke.mockImplementation((command: string) =>
      command === "get_annotations"
        ? Promise.resolve(
            JSON.stringify({
              i1: { status: "reject", note: "" },
              i2: { status: "unknown", note: "" },
            }),
          )
        : Promise.resolve("/tmp/findings.md"),
    );
    const user = userEvent.setup();
    render(<IssuesTable issues={two} runId="run-a" />);
    await user.click(
      await screen.findByRole("button", { name: /^First issue/ }),
    );
    await user.click(screen.getByRole("button", { name: /^Second issue/ }));

    expect(screen.getByText("Previous decision · Rejected")).toBeVisible();
    expect(screen.getAllByText(/Previous decision/)).toHaveLength(1);

    await waitFor(() =>
      expect(
        screen.getByRole("button", {
          name: "Export all 2 findings with notes",
        }),
      ).toBeEnabled(),
    );
    await user.click(
      screen.getByRole("button", { name: "Export all 2 findings with notes" }),
    );
    const { content } = invoke.mock.calls.find(
      ([command]) => command === "save_text_file",
    )![1];
    expect(content).toContain("**Previous decision:** Rejected");
    expect(content).not.toContain("decision:** reject");
    expect(content).not.toContain("unknown");
  });
});

describe("IssuesTable numbering and order", () => {
  const findings = [
    { id: "a", title: "Low first", severity: "low", section: "Data", body: "" },
    {
      id: "b",
      title: "High second",
      severity: "high",
      section: "Methods",
      body: "",
    },
    {
      id: "c",
      title: "Medium third",
      severity: "medium",
      section: "Data",
      body: "",
    },
  ];
  const rows = () =>
    Array.from(document.querySelectorAll<HTMLElement>("[data-review-issue]"));
  const rowText = () =>
    rows().map((row) =>
      Array.from(row.firstElementChild!.children)
        .slice(0, 2)
        .map((cell) => cell.textContent)
        .join(" "),
    );

  beforeEach(() => {
    invoke.mockReset();
  });

  it("numbers findings as the report does and keeps that order by default", () => {
    render(<IssuesTable runId={null} issues={findings} paperOrder />);
    expect(rowText()).toEqual(["#1 Low", "#2 High", "#3 Medium"]);
    expect(
      screen.getByRole("combobox", { name: "Sort findings" }),
    ).toHaveTextContent("Report order");
  });

  it("numbers by category when the report was not a ranked paper review", () => {
    render(<IssuesTable runId={null} issues={findings} />);
    expect(rowText()).toEqual(["#1 Low", "#2 Medium", "#3 High"]);
  });

  it("sorts by severity without renumbering", async () => {
    const user = userEvent.setup();
    render(<IssuesTable runId={null} issues={findings} paperOrder />);
    await user.click(screen.getByRole("combobox", { name: "Sort findings" }));
    await user.click(screen.getByRole("option", { name: "Severity" }));
    expect(rowText()).toEqual(["#2 High", "#3 Medium", "#1 Low"]);
  });

  it("shows severity as a sentence-case label", () => {
    render(<IssuesTable runId={null} issues={findings} paperOrder />);
    const label = screen.getByText("High");
    expect(label).toHaveClass("report-severity", "report-severity--high");
    expect(screen.queryByText("HIGH")).not.toBeInTheDocument();
  });
});

describe("IssuesTable triage", () => {
  const triage = [
    {
      id: "a",
      title: "Sign error",
      severity: "high",
      section: "Methods",
      body: "The sign flips.",
      evidence: [
        {
          page: 12,
          quote: "employment responds within two quarters",
          verificationStatus: "not_found" as const,
        },
      ],
    },
    {
      id: "b",
      title: "Sample window",
      severity: "medium",
      section: "Data",
      body: "Too short.",
      evidence: [
        {
          page: 3,
          quote: "from 2001",
          verificationStatus: "verified" as const,
        },
      ],
    },
    { id: "c", title: "Typo", severity: "low", section: "", body: "Minor." },
  ];
  const toggle = (title: string) =>
    screen.getByRole("button", { name: new RegExp(`^${title}`) });

  beforeEach(() => {
    invoke.mockReset();
  });

  it("moves between findings with the arrow keys and J and K", async () => {
    const user = userEvent.setup();
    render(<IssuesTable runId={null} issues={triage} paperOrder />);
    toggle("Sign error").focus();
    await user.keyboard("j");
    expect(toggle("Sample window")).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(toggle("Typo")).toHaveFocus();
    await user.keyboard("k");
    expect(toggle("Sample window")).toHaveFocus();
    const keys = screen.getByRole("button", { name: "Keyboard shortcuts" });
    expect(
      screen.queryByRole("dialog", { name: "Finding shortcuts" }),
    ).toBeNull();
    await user.click(keys);
    expect(
      screen.getByRole("dialog", { name: "Finding shortcuts" }),
    ).toHaveTextContent("evidence");
    await user.keyboard("{Escape}");
    expect(keys).toHaveFocus();
  });

  it("opens evidence with E and the note with N", async () => {
    const onOpenEvidence = vi.fn();
    const user = userEvent.setup();
    render(
      <IssuesTable
        runId={null}
        issues={triage}
        paperOrder
        onOpenEvidence={onOpenEvidence}
      />,
    );
    toggle("Sign error").focus();
    await user.keyboard("e");
    expect(onOpenEvidence).toHaveBeenCalledWith(
      triage[0].evidence![0],
      expect.objectContaining({ id: "a" }),
    );
    await user.keyboard("n");
    await waitFor(() =>
      expect(
        screen.getByRole("textbox", { name: "Note for finding: Sign error" }),
      ).toHaveFocus(),
    );
    // Typing in the note never triggers a shortcut.
    await user.keyboard("jen");
    expect(
      screen.getByRole("textbox", { name: "Note for finding: Sign error" }),
    ).toHaveValue("jen");
    expect(onOpenEvidence).toHaveBeenCalledTimes(1);
  });

  it("filters by quote check, as the header's chip asks", async () => {
    const user = userEvent.setup();
    const { rerender } = render(
      <IssuesTable runId={null} issues={triage} paperOrder />,
    );
    expect(
      screen.queryByRole("combobox", { name: "Filter by quote check" }),
    ).toBeNull();
    rerender(
      <IssuesTable
        runId={null}
        issues={triage}
        paperOrder
        quoteRequest={{ key: 1, filter: "needs" }}
      />,
    );
    expect(toggle("Sign error")).toBeVisible();
    expect(screen.queryByRole("button", { name: /^Sample window/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /^Typo/ })).toBeNull();
    expect(screen.getByText("1 of 3")).toBeVisible();
    await user.click(
      screen.getByRole("button", { name: "Remove filter: Needs checking" }),
    );
    expect(toggle("Typo")).toBeVisible();
    expect(screen.queryByText("1 of 3")).toBeNull();
    const filters = screen.getByRole("button", { name: "Filters" });
    expect(filters).toHaveFocus();
    await user.click(filters);
    await user.click(
      screen.getByRole("combobox", { name: "Filter by quote check" }),
    );
    await user.click(screen.getByRole("option", { name: /Quote found/ }));
    await user.keyboard("{Escape}");
    expect(filters).toHaveFocus();
    expect(toggle("Sample window")).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Remove filter: Quote found" }),
    ).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Clear filters" }));
    expect(toggle("Typo")).toBeVisible();
    expect(
      screen.getByRole("textbox", { name: "Search findings" }),
    ).toHaveFocus();
  });

  it("keeps active quote and project filters visible and clears them independently", async () => {
    const user = userEvent.setup();
    const linked = vi
      .spyOn(revisions, "useFindingRevisions")
      .mockReturnValue((id) => ({
        status: id === "a" ? "planned" : "new",
        title: id,
        busy: false,
      }));
    try {
      render(
        <IssuesTable
          runId={null}
          issues={triage}
          paperOrder
          quoteRequest={{ key: 1, filter: "needs" }}
        />,
      );
      await user.click(screen.getByRole("button", { name: "Filters" }));
      await user.click(
        screen.getByRole("combobox", { name: "Filter by revision status" }),
      );
      await user.click(screen.getByRole("option", { name: /Undecided/ }));
      await user.keyboard("{Escape}");
      expect(screen.getByText("0 of 3")).toBeVisible();
      expect(screen.getByText("No matches.")).toBeVisible();
      expect(
        screen.getByRole("button", { name: "Remove filter: Undecided" }),
      ).toBeVisible();
      await user.click(
        screen.getByRole("button", { name: "Remove filter: Needs checking" }),
      );
      expect(screen.getByText("2 of 3")).toBeVisible();
      expect(toggle("Sample window")).toBeVisible();
      await user.click(
        screen.getByRole("button", { name: "Remove filter: Undecided" }),
      );
      expect(toggle("Sign error")).toBeVisible();
      expect(
        screen.queryByRole("button", { name: "Clear filters" }),
      ).toBeNull();
    } finally {
      linked.mockRestore();
    }
  });

  it("finds a finding by a phrase from its quoted evidence", async () => {
    const user = userEvent.setup();
    render(<IssuesTable runId={null} issues={triage} paperOrder />);
    await user.type(
      screen.getByRole("textbox", { name: "Search findings" }),
      "within two quarters",
    );
    expect(toggle("Sign error")).toBeVisible();
    expect(screen.queryByRole("button", { name: /^Typo/ })).toBeNull();
  });

  it("says plainly when a review has no findings", () => {
    render(<IssuesTable runId={null} issues={[]} />);
    expect(screen.getByText("No findings.")).toBeVisible();
    expect(
      screen.getByText(
        "The reviewers reported no problems that passed checks.",
      ),
    ).toBeVisible();
  });

  it("shows the chosen finding beside the list on a wide report", async () => {
    const geometry = vi
      .spyOn(HTMLElement.prototype, "getBoundingClientRect")
      .mockReturnValue({
        width: 1000,
        height: 700,
        top: 0,
        left: 0,
        right: 1000,
        bottom: 700,
        x: 0,
        y: 0,
        toJSON: () => ({}),
      });
    try {
      const user = userEvent.setup();
      render(<IssuesTable runId={null} issues={triage} paperOrder />);
      const detail = screen.getByRole("region", { name: "Finding 1" });
      expect(detail).toHaveTextContent("Finding 1 of 3");
      expect(detail).toHaveTextContent("The sign flips.");
      toggle("Sign error").focus();
      await user.keyboard("{ArrowDown}");
      expect(
        screen.getByRole("region", { name: "Finding 2" }),
      ).toHaveTextContent("Too short.");
      expect(toggle("Sample window")).toHaveAttribute("aria-current", "true");
    } finally {
      geometry.mockRestore();
    }
  });
});
