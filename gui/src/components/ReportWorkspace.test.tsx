import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import ReportWorkspace from "./ReportWorkspace";
import {
  canonicalReportProblem,
  isLegacyReport,
  splitUnexpectedPreamble,
} from "../lib/reportPresentation";
import type { PipelineReport } from "../lib/reviewTypes";
import { router } from "../lib/router";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

// Lazy workspace panels can take longer than Testing Library's one-second
// default to import on busy CI runners, especially the Intel macOS runner.
const lazyPanelWait = { timeout: 5_000 };

function makeReport(): PipelineReport {
  return {
    orientation: {
      metadata: {
        title: "Monetary Policy and Networks",
        authors: [],
        date: "",
        paper_type: "theory",
      },
      sections: [],
      formal_results: [],
      tables_figures: [],
      notation: [],
      stated_contribution: "",
      key_references: [],
      extraction_quality_notes: [],
    },
    step_outputs: [
      {
        step_id: "technical",
        step_label: "Technical",
        phase: "parallel",
        agent: "codex",
        provider: "codex",
        model: "gpt-5.6-sol",
        input_tokens: 1_200,
        output_tokens: 180,
        cached_input_tokens: 900,
        raw_text: "Technical output.",
      },
    ],
    failed_steps: [],
    report_date: "2026-07-23T19:00:00Z",
    paper_hash: "abcdef1234567890",
  };
}

describe("ReportWorkspace", () => {
  beforeEach(() => {
    invoke.mockReset();
    router.init({ page: "home" });
  });

  it("opens and focuses a finding from a project search result", async () => {
    const report = makeReport();
    report.step_outputs[0].raw_text = JSON.stringify({
      issues: [
        {
          id: "linked",
          title: "Linked finding",
          severity: "high",
          body: "Specific evidence",
        },
      ],
    });
    invoke.mockImplementation(async (command: string) => {
      if (command === "get_run_report") return report;
      if (command === "get_annotations") return "{}";
      if (command === "workbench_get_workspace")
        return { id: "p", name: "Trade paper" };
      return null;
    });
    router.init({
      page: "history",
      runId: "r",
      findingId: "linked",
      projectId: "p",
    });
    render(
      <ReportWorkspace runId="r" report={report} markdown="# Saved review" />,
    );
    expect(
      await screen.findByRole("tab", { name: /Findings/ }),
    ).toHaveAttribute("aria-selected", "true");
    expect(
      await screen.findByRole(
        "button",
        { name: /Linked finding/, expanded: true },
        lazyPanelWait,
      ),
    ).toBeVisible();
    expect(
      document.querySelector('[data-review-issue="linked"]'),
    ).toHaveFocus();
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: "Trade paper" }),
    );
    expect(router.route).toEqual({
      page: "workspace",
      projectId: "p",
      surface: "project",
      destination: "overview",
    });
  });

  it("shows a saved author note as plain text in details and clears it for a different run", async () => {
    const user = userEvent.setup();
    const note = "Model assumptions\n<b>literal</b>";
    invoke.mockImplementation(
      async (command: string, args?: { runId?: string }) => {
        if (command === "get_run_manifest")
          return {
            run_id: args?.runId,
            artifacts: [],
            author_note: args?.runId === "noted" ? note : null,
          };
        if (command === "get_run_report") return makeReport();
        return null;
      },
    );
    const view = render(
      <ReportWorkspace
        runId="noted"
        report={makeReport()}
        markdown="# Review\n\nText."
      />,
    );
    await user.click(screen.getByRole("tab", { name: "Details" }));
    expect((await screen.findByText(/Model assumptions/)).textContent).toBe(
      note,
    );
    view.rerender(
      <ReportWorkspace
        runId="plain"
        report={makeReport()}
        markdown="# Review\n\nText."
      />,
    );
    await user.click(screen.getByRole("tab", { name: "Details" }));
    expect(screen.queryByText(/Model assumptions/)).not.toBeInTheDocument();
  });

  it("presents the report by default and keeps provenance in its own tab", async () => {
    const user = userEvent.setup();
    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\n## Summary\n\nText."}
        report={makeReport()}
        extractedText="Extracted paper."
        durationSecs={125}
      />,
    );

    expect(screen.getByRole("tab", { name: "Report" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(screen.getByRole("tab", { name: "Report" })).toHaveAttribute(
      "aria-controls",
      expect.stringMatching(/-panel-report$/),
    );
    expect(screen.getByRole("tab", { name: "Report" })).toHaveAttribute(
      "tabindex",
      "0",
    );
    expect(screen.getByRole("tab", { name: "Sources" })).toHaveAttribute(
      "tabindex",
      "-1",
    );
    expect(
      await screen.findByRole("tabpanel", { name: "Report" }, lazyPanelWait),
    ).toHaveAttribute("aria-labelledby", expect.stringMatching(/-tab-report$/));
    expect(screen.getByText("Monetary Policy and Networks")).toBeVisible();
    expect(screen.getByRole("tab", { name: "Details" })).toHaveAttribute(
      "aria-selected",
      "false",
    );
    expect(
      screen.queryByRole("region", { name: "Report details" }),
    ).not.toBeInTheDocument();
    expect(screen.getByText(/gpt-5\.6-sol/)).toBeVisible();
    expect(
      await screen.findByRole("heading", { name: "Referee Report" }),
    ).toBeVisible();

    await user.click(screen.getByRole("tab", { name: "Details" }));
    expect(
      await screen.findByRole("region", { name: "Report details" }),
    ).toBeVisible();
    expect(screen.getByRole("columnheader", { name: "Step" })).toBeVisible();
    expect(screen.getByRole("cell", { name: "Technical" })).toBeVisible();
    expect(screen.getAllByText("1,200")[0]).toBeVisible();
    expect(screen.getAllByText("180")[0]).toBeVisible();
    expect(screen.getAllByText("900")[0]).toBeVisible();
  });

  it("carries rounded seconds into minutes instead of displaying 60 seconds", async () => {
    const user = userEvent.setup();
    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={makeReport()}
        durationSecs={119.6}
      />,
    );

    await user.click(screen.getByRole("tab", { name: "Details" }));
    expect(screen.getAllByText("2m 0s")[0]).toBeVisible();
    expect(screen.queryByText("1m 60s")).not.toBeInTheDocument();
  });

  it("shows a separate token row for each model used by a step", async () => {
    const user = userEvent.setup();
    const report = makeReport();
    report.step_outputs[0].calls = [
      {
        provider: "codex",
        model: "gpt-5.6-sol",
        input_tokens: 700,
        output_tokens: 80,
      },
      {
        provider: "claude",
        model: "claude-opus-4-8",
        input_tokens: 500,
        output_tokens: 100,
      },
    ];

    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={report}
      />,
    );

    await user.click(screen.getByRole("tab", { name: "Details" }));
    expect(screen.getAllByRole("cell", { name: "Technical" })).toHaveLength(2);
    expect(screen.getByRole("cell", { name: "gpt-5.6-sol" })).toBeVisible();
    expect(screen.getByRole("cell", { name: "claude-opus-4-8" })).toBeVisible();
  });

  it("hides unexpected preamble by default and offers the raw output", async () => {
    const user = userEvent.setup();
    render(
      <ReportWorkspace
        markdown={
          "I will now prepare the requested report.\n\n# Referee Report\n\nBody."
        }
        report={makeReport()}
      />,
    );

    expect(
      await screen.findByRole("toolbar", { name: "Report reading options" }),
    ).toHaveTextContent("Raw output");
    expect(
      screen.queryByText("I will now prepare the requested report."),
    ).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Raw output" }));
    expect(
      screen.getByText("I will now prepare the requested report."),
    ).toBeVisible();
  });

  it("does not present a specialist analysis as the report when synthesis failed", async () => {
    const user = userEvent.setup();
    const report = makeReport();
    report.failed_steps = [
      {
        step_id: "synthesis",
        step_label: "Consolidate issues",
        phase: "sequential",
        error: "invalid terminal report",
      },
    ];

    render(
      <ReportWorkspace
        markdown={
          "# Referee Report\n\nThis is only the technical specialist analysis."
        }
        report={report}
        extractedText="Extracted paper."
      />,
    );

    expect(
      await screen.findByText("No final report was produced."),
    ).toBeVisible();
    expect(
      screen.getByText(
        /You can still read the individual reviewers’ analyses in Agent reports/i,
      ),
    ).toBeVisible();
    expect(
      screen.queryByText("This is only the technical specialist analysis."),
    ).not.toBeInTheDocument();
    expect(screen.getByText("partial report")).toBeVisible();

    await user.click(
      screen.getByRole("button", { name: "Inspect preserved outputs" }),
    );
    expect(screen.getByRole("tab", { name: "Sources" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(
      await screen.findByRole("button", { name: "Technical" }),
    ).toBeVisible();
  });

  it("limits the height of the failure details", async () => {
    const report = makeReport();
    report.failed_steps = [
      { step_id: "a", step_label: "Technical", error: "provider error body" },
    ];
    render(<ReportWorkspace markdown="# Report" report={report} />);
    const error = await screen.findByText(/provider error body/);
    expect(error.closest("ul")).toHaveClass("max-h-48", "overflow-auto");
  });

  it("labels the run's recorded time as its start", async () => {
    const user = userEvent.setup();
    render(<ReportWorkspace markdown="# Report" report={makeReport()} />);
    await user.click(await screen.findByRole("tab", { name: "Details" }));
    expect(await screen.findByText("Started")).toBeVisible();
  });

  it("quarantines an apparent refusal in a historical report", async () => {
    render(
      <ReportWorkspace
        markdown={"# Response\n\nI'm unable to provide the requested report."}
        report={makeReport()}
      />,
    );

    expect(
      await screen.findByText("No final report was produced."),
    ).toBeVisible();
    expect(
      screen.getByText(/appears to have declined the review/i),
    ).toBeVisible();
    expect(
      screen.queryByText("I'm unable to provide the requested report."),
    ).not.toBeInTheDocument();
  });

  it("treats a whitespace-only artifact as missing report content", async () => {
    render(<ReportWorkspace markdown={"  \n\t"} report={makeReport()} />);

    expect(
      await screen.findByText("No final report was produced."),
    ).toBeVisible();
    expect(screen.getByText(/report is empty/i)).toBeVisible();
  });

  it("keeps technical material behind the Sources tab", async () => {
    const user = userEvent.setup();
    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={makeReport()}
        extractedText="Extracted paper."
      />,
    );

    expect(
      screen.queryByRole("button", { name: "Extracted text" }),
    ).not.toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: "Sources" }));
    expect(
      await screen.findByRole("button", { name: "Extracted text" }),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: "Technical" })).toBeVisible();
  });

  it("activates and focuses available tabs with Arrow, Home, and End keys", async () => {
    const user = userEvent.setup();
    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={makeReport()}
        extractedText="Extracted paper."
      />,
    );

    const reportTab = screen.getByRole("tab", { name: "Report" });
    const provenanceTab = screen.getByRole("tab", { name: "Details" });
    const sourcesTab = screen.getByRole("tab", { name: "Sources" });
    reportTab.focus();

    await user.keyboard("{ArrowRight}");
    expect(sourcesTab).toHaveFocus();
    expect(sourcesTab).toHaveAttribute("aria-selected", "true");
    expect(sourcesTab).toHaveAttribute("tabindex", "0");
    expect(reportTab).toHaveAttribute("tabindex", "-1");
    expect(
      await screen.findByRole("tabpanel", { name: "Sources" }, lazyPanelWait),
    ).toHaveAttribute("id", expect.stringMatching(/-panel-sources$/));

    await user.keyboard("{ArrowRight}");
    expect(provenanceTab).toHaveFocus();
    expect(provenanceTab).toHaveAttribute("aria-selected", "true");

    await user.keyboard("{ArrowLeft}");
    expect(sourcesTab).toHaveFocus();

    await user.keyboard("{ArrowLeft}");
    expect(reportTab).toHaveFocus();

    await user.keyboard("{End}");
    expect(provenanceTab).toHaveFocus();
    await user.keyboard("{Home}");
    expect(reportTab).toHaveFocus();
  });

  it("includes a conditional Issues tab in keyboard navigation order", async () => {
    const user = userEvent.setup();
    const report = makeReport();
    report.step_outputs[0].raw_text = JSON.stringify({
      issues: [{ id: "one", title: "First issue", severity: "high" }],
    });
    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={report}
      />,
    );

    const reportTab = screen.getByRole("tab", { name: "Report" });
    const provenanceTab = screen.getByRole("tab", { name: "Details" });
    const issuesTab = screen.getByRole("tab", { name: /Findings/ });
    const sourcesTab = screen.getByRole("tab", { name: "Sources" });
    expect(issuesTab).toHaveAttribute(
      "id",
      expect.stringMatching(/-tab-issues$/),
    );
    expect(issuesTab).toHaveAttribute(
      "aria-controls",
      expect.stringMatching(/-panel-issues$/),
    );

    reportTab.focus();
    await user.keyboard("{ArrowRight}");
    expect(issuesTab).toHaveFocus();
    expect(issuesTab).toHaveAttribute("aria-selected", "true");
    expect(
      await screen.findByRole("tabpanel", { name: /Findings/ }, lazyPanelWait),
    ).toHaveAttribute("aria-labelledby", expect.stringMatching(/-tab-issues$/));

    await user.keyboard("{ArrowRight}");
    expect(sourcesTab).toHaveFocus();

    await user.keyboard("{ArrowRight}");
    expect(provenanceTab).toHaveFocus();
    expect(provenanceTab).toHaveAttribute("aria-selected", "true");

    await user.keyboard("{ArrowLeft}");
    expect(sourcesTab).toHaveFocus();
  });

  it("keeps a visited tab mounted so its reading position and settings survive tab switches", async () => {
    const user = userEvent.setup();
    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={makeReport()}
        extractedText="Extracted paper."
      />,
    );

    const body = await screen.findByText("Body.", undefined, lazyPanelWait);
    await user.click(screen.getByRole("button", { name: "Reading settings" }));
    await user.click(
      screen.getByRole("button", { name: "Increase report text size" }),
    );
    const size = screen.getByRole("button", {
      name: "Reset report text size",
    }).textContent;
    await user.keyboard("{Escape}");
    const scroller = body.closest(".overflow-y-auto") as HTMLElement;
    scroller.scrollTop = 320;
    fireEvent.scroll(scroller);

    await user.click(screen.getByRole("tab", { name: "Details" }));
    // Find and the reading settings belong to the report.
    expect(
      screen.queryByRole("button", { name: "Reading settings" }),
    ).not.toBeInTheDocument();
    // Browsers drop the offset of content hidden with display:none.
    scroller.scrollTop = 0;
    fireEvent.scroll(scroller);
    // The hidden reader's find bar must not answer Ctrl/Cmd-F.
    await user.keyboard("{Control>}f{/Control}");
    expect(
      screen.queryByRole("textbox", { name: "Find in report", hidden: true }),
    ).not.toBeInTheDocument();

    await user.click(screen.getByRole("tab", { name: "Report" }));
    await user.click(screen.getByRole("button", { name: "Reading settings" }));
    expect(
      screen.getByRole("button", { name: "Reset report text size" }),
    ).toHaveTextContent(size ?? "");
    expect(scroller).toBe(
      screen.getByText("Body.").closest(".overflow-y-auto"),
    );
    expect(scroller.scrollTop).toBe(320);
  });

  it("draws the reading controls in the tab row, not over the report", async () => {
    const user = userEvent.setup();
    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={makeReport()}
      />,
    );

    const body = await screen.findByText("Body.", undefined, lazyPanelWait);
    const content = body.closest(".report-content") as HTMLElement;
    expect(
      screen.queryByRole("button", { name: "Increase report text size" }),
    ).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Reading settings" }));
    await user.click(screen.getByRole("button", { name: "Wide text" }));
    expect(content.style.maxWidth).toBe("68em");

    await user.click(screen.getByRole("button", { name: "Find in report" }));
    expect(
      await screen.findByRole("textbox", { name: "Find in report" }),
    ).toHaveFocus();
  });

  it("leaves out the report's own title and status line, which the header shows", async () => {
    render(
      <ReportWorkspace
        markdown={
          "# Referee Report\n\n> **Status:** Completed. Coverage and limitations are reported below.\n\n> **Incomplete report.** Technical failed.\n\n---\n\n## Review team\n\nText."
        }
        report={makeReport()}
      />,
    );

    expect(
      await screen.findByRole(
        "heading",
        { name: "Review team" },
        lazyPanelWait,
      ),
    ).toBeVisible();
    expect(
      screen.queryByRole("heading", { name: "Referee Report" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByText(/Coverage and limitations/),
    ).not.toBeInTheDocument();
    expect(screen.getByText(/Technical failed/)).toBeVisible();
  });

  it("loads a historical report into the same workspace", async () => {
    invoke.mockImplementation((command: string) => {
      if (command === "get_run_report") return Promise.resolve(makeReport());
      if (command === "read_artifact") {
        return Promise.resolve({ text: "# Historical Report\n\nSaved body." });
      }
      return Promise.reject(new Error(`unexpected command: ${command}`));
    });

    render(<ReportWorkspace runId="saved_run" />);

    expect(
      await screen.findByRole("heading", { name: "Historical Report" }),
    ).toBeVisible();
    expect(invoke).toHaveBeenCalledWith("get_run_report", {
      runId: "saved_run",
    });
    expect(invoke).toHaveBeenCalledWith("read_artifact", {
      runId: "saved_run",
      relPath: "report.md",
    });
    expect(screen.getByRole("button", { name: /Export/ })).toBeVisible();
  });

  it("loads report content independently of the pending manifest and ignores stale report reads", async () => {
    let finishOldReport!: (report: PipelineReport) => void;
    let finishOldMarkdown!: (content: { text: string }) => void;
    invoke.mockImplementation(
      (command: string, args?: Record<string, unknown>) => {
        if (command === "get_run_manifest") return new Promise(() => {});
        if (command === "get_run_report") {
          return args?.runId === "old"
            ? new Promise((resolve) => {
                finishOldReport = resolve;
              })
            : Promise.resolve(makeReport());
        }
        if (command === "read_artifact") {
          return args?.runId === "old"
            ? new Promise((resolve) => {
                finishOldMarkdown = resolve;
              })
            : Promise.resolve({ text: "# Current report\n\nCurrent body." });
        }
        return Promise.reject(new Error(`unexpected command: ${command}`));
      },
    );
    const view = render(<ReportWorkspace runId="old" />);
    expect(invoke).toHaveBeenCalledWith("get_run_report", { runId: "old" });
    expect(invoke).toHaveBeenCalledWith("read_artifact", {
      runId: "old",
      relPath: "report.md",
    });
    view.rerender(<ReportWorkspace runId="current" />);
    expect(
      await screen.findByRole("heading", { name: "Current report" }),
    ).toBeVisible();
    await act(async () => {
      finishOldReport(makeReport());
      finishOldMarkdown({ text: "# Obsolete report\n\nOld body." });
    });
    expect(
      screen.getByRole("heading", { name: "Current report" }),
    ).toBeVisible();
    expect(
      screen.queryByRole("heading", { name: "Obsolete report" }),
    ).not.toBeInTheDocument();
  });

  it("keeps preserved agent reports reachable when canonical report files are malformed", async () => {
    const user = userEvent.setup();
    const responsePath =
      "artifacts/agent-responses/technical-codex-attempt-01-rejected-envelope.md";
    invoke.mockImplementation(
      (command: string, args?: Record<string, unknown>) => {
        if (command === "get_run_manifest") {
          return Promise.resolve({
            run_id: "broken_run",
            created: "2026-08-10T12:00:00Z",
            input_path: "/papers/example.pdf",
            input_mode: "document",
            profile_name: "Referee report",
            provider: "codex",
            status: "partial",
            artifacts: [
              {
                rel_path: responsePath,
                label: "Technical · Codex · Attempt 1 · Rejected envelope",
                kind: "markdown",
                bytes: 120,
                sha256: "abcdef1234567890",
                group: "agent_response",
              },
            ],
          });
        }
        if (command === "get_run_report") {
          return Promise.reject(new Error("Invalid report data"));
        }
        if (command === "read_artifact" && args?.relPath === "report.md") {
          return Promise.reject(new Error("Report artifact is malformed"));
        }
        if (command === "read_artifact" && args?.relPath === responsePath) {
          return Promise.resolve({
            kind: "markdown",
            bytes: 120,
            text: "# Useful agent report\n\nThe delimiter was missing, but the analysis survived.",
            base64: null,
            truncated: false,
            abs_path: `/runs/broken_run/${responsePath}`,
          });
        }
        if (
          command === "read_artifact" &&
          args?.relPath === "context/document.md"
        ) {
          return Promise.reject(new Error("No readable document"));
        }
        return Promise.reject(new Error(`unexpected command: ${command}`));
      },
    );

    render(<ReportWorkspace runId="broken_run" />);

    expect(await screen.findByText(/Report limitations/)).toBeVisible();
    expect(screen.getByRole("tab", { name: "Sources" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(
      screen.queryByText("Could not open this report."),
    ).not.toBeInTheDocument();
    const preserved = await screen.findByRole("button", {
      name: "Technical · Codex · Attempt 1 · Rejected envelope",
    });
    await user.click(preserved);
    expect(
      await screen.findByRole("heading", { name: "Useful agent report" }),
    ).toBeVisible();
    expect(screen.getByText(/analysis survived/)).toBeVisible();
  });

  it("keeps source bytes lazy until an artifact is selected", async () => {
    invoke.mockImplementation(
      (command: string, args?: Record<string, unknown>) => {
        if (command === "get_run_manifest") {
          return Promise.resolve({ run_id: "saved_run", artifacts: [] });
        }
        if (
          command === "read_artifact" &&
          args?.relPath === "context/document.md"
        ) {
          return Promise.resolve({
            kind: "markdown",
            bytes: 20,
            text: "# Readable document",
            base64: null,
            truncated: false,
            abs_path: "/runs/saved_run/context/document.md",
          });
        }
        return Promise.reject(new Error(`unexpected command: ${command}`));
      },
    );

    render(
      <ReportWorkspace
        runId="saved_run"
        markdown="# Report"
        report={makeReport()}
      />,
    );

    expect(invoke).toHaveBeenCalledWith("get_run_manifest", {
      runId: "saved_run",
    });
    expect(invoke).not.toHaveBeenCalledWith("read_artifact", {
      runId: "saved_run",
      relPath: "context/document.md",
    });
    await userEvent.setup().click(screen.getByRole("tab", { name: "Sources" }));
    await screen.findByText("Select a file to preview it.");
    expect(invoke).not.toHaveBeenCalledWith("read_artifact", {
      runId: "saved_run",
      relPath: "context/document.md",
    });
  });
});

describe("splitUnexpectedPreamble", () => {
  it("preserves normal reports and removes narration before the first title", () => {
    expect(
      splitUnexpectedPreamble("# Report\n\nBody.", "", true).preamble,
    ).toBe("");
    expect(
      splitUnexpectedPreamble(
        "Here is the report.\n\n# Report\n\nBody.",
        "",
        true,
      ),
    ).toEqual({
      preamble: "Here is the report.",
      clean: "# Report\n\nBody.",
    });
  });

  it("moves embedded Pipeline run metadata out of the clean report", () => {
    const markdown = [
      "# Report",
      "",
      "<!-- PIPELINE RUN DETAILS START -->",
      "**LLM**: Codex · **Model**: gpt-5.6-sol",
      "<!-- PIPELINE RUN DETAILS END -->",
      "",
      "Body.",
    ].join("\n");

    expect(splitUnexpectedPreamble(markdown, "", false).clean).toBe(
      "# Report\n\nBody.",
    );
  });

  it("replaces the duplicated paper-title masthead with the report type", () => {
    const markdown = [
      "# Monetary Policy and Networks",
      "",
      "**Authors**: Ada Economist",
      "",
      "## Errors & Inconsistencies",
      "",
      "Finding.",
    ].join("\n");

    expect(
      splitUnexpectedPreamble(markdown, "Monetary Policy and Networks", true)
        .clean,
    ).toBe("# Referee Report\n\n## Errors & Inconsistencies\n\nFinding.");
  });

  it("cleans legacy metadata and narration before the first report section", () => {
    const markdown = [
      "# Legacy Report",
      "",
      "**Authors**: A. Economist  ",
      "**Type**: theory · **Reviewed**: 2026-07-22  ",
      "**LLM**: Codex · **Model**: Automatic  ",
      "*Report generated by Pipeline*",
      "",
      "---",
      "",
      "I’ll read the prompt first, then draft the report.## Findings",
      "",
      "Substantive content.",
    ].join("\n");
    const result = splitUnexpectedPreamble(markdown, "", true);

    expect(result.preamble).toContain("I’ll read the prompt first");
    expect(result.clean).toBe(
      "# Legacy Report\n\n---\n\n## Findings\n\nSubstantive content.",
    );
    expect(result.clean).not.toContain("Report generated by Pipeline");
  });
});

describe("reports written since the quality ledger", () => {
  const report = (schema_version: number) =>
    ({
      ...makeReport(),
      quality: { schema_version, status: "done" },
    }) as PipelineReport;
  const body = [
    "# Referee Report",
    "",
    "<!-- PIPELINE RUN DETAILS START -->",
    "**LLM**: Codex",
    "<!-- PIPELINE RUN DETAILS END -->",
    "",
    "---",
    "",
    "I agree with the main conclusion of the paper.",
    "",
    "## Run summary of the regressions",
    "",
    "The results hold in every specification.",
    "",
    "<!-- PIPELINE RUN DETAILS START -->",
    "## Run summary",
    "",
    "Tokens: 100",
    "<!-- PIPELINE RUN DETAILS END -->",
  ].join("\n");

  it("keep the model's opening and every section, without run details", async () => {
    render(<ReportWorkspace markdown={body} report={report(2)} />);

    expect(
      await screen.findByText("I agree with the main conclusion of the paper."),
    ).toBeVisible();
    expect(
      screen.getByText("The results hold in every specification."),
    ).toBeVisible();
    expect(screen.queryByText("Tokens: 100")).not.toBeInTheDocument();
    expect(screen.queryByText("Model process notes")).not.toBeInTheDocument();
  });

  it("still cleans a report from before the ledger", async () => {
    render(
      <ReportWorkspace
        markdown={[
          "# Referee Report",
          "",
          "---",
          "",
          "I'll read the prompt first.",
          "",
          "## Findings",
          "",
          "Substantive content.",
          "",
          "---",
          "",
          "## Run summary",
          "",
          "Tokens: 100",
        ].join("\n")}
        report={report(0)}
      />,
    );

    expect(await screen.findByText("Substantive content.")).toBeVisible();
    expect(
      screen.getByRole("toolbar", { name: "Report reading options" }),
    ).toHaveTextContent("Raw output");
    expect(screen.queryByText("Tokens: 100")).not.toBeInTheDocument();
  });

  it("leaves the text alone when the saved report could not be loaded", () => {
    expect(isLegacyReport(null)).toBe(false);
    expect(isLegacyReport(makeReport())).toBe(true);
  });
});

describe("a report with no final text", () => {
  const refusal = "I cannot provide the requested report.";

  it.each(["done", "degraded"])(
    "does not read as completed when its stored status is %s",
    async (status) => {
      const user = userEvent.setup();
      const report = {
        ...makeReport(),
        quality: {
          schema_version: 2,
          status,
          orientation_included_bytes: 1_000,
          orientation_omitted_bytes: 0,
        },
      } as PipelineReport;
      render(<ReportWorkspace markdown={refusal} report={report} />);

      await screen.findByText("No final report was produced.");
      expect(screen.queryByText("Completed report")).not.toBeInTheDocument();
      expect(screen.getByRole("banner")).toHaveTextContent("partial report");

      await user.click(screen.getByRole("tab", { name: "Details" }));
      const details = await screen.findByRole("region", {
        name: "Report details",
      });
      expect(details).toHaveTextContent("partial report");
      expect(details).not.toHaveTextContent("Completed");
    },
  );
});

describe("a report too long to read in one piece", () => {
  const cut = "# Referee Report\n\nThe first part.";
  const whole = `${cut} The rest.\n\n## Last section\n\nThe end.`;
  const report = {
    ...makeReport(),
    quality: { schema_version: 2, status: "done" },
  } as PipelineReport;

  beforeEach(() => {
    invoke.mockReset();
    invoke.mockImplementation(async (command: string) => {
      if (command === "get_run_manifest")
        return { artifacts: [], status: "done" };
      if (command === "get_run_report") return report;
      if (command === "read_artifact")
        return { kind: "text", text: cut, truncated: true, bytes: 2_000_000 };
      if (command === "read_full_report") return whole;
      return null;
    });
  });

  async function openExports() {
    const user = userEvent.setup();
    render(<ReportWorkspace runId="saved_run" />);
    await screen.findByText(
      "The first part of this report is loaded.",
      undefined,
      lazyPanelWait,
    );
    await user.click(screen.getByRole("button", { name: "Export" }));
    return user;
  }

  it("loads the rest into the reader without exporting", async () => {
    render(<ReportWorkspace runId="saved_run" />);
    await userEvent
      .setup()
      .click(await screen.findByRole("button", { name: "Load full report" }));
    expect(
      await screen.findByRole("heading", { name: "Last section" }),
    ).toBeVisible();
    expect(
      screen.queryByText("The first part of this report is loaded."),
    ).not.toBeInTheDocument();
    expect(invoke).not.toHaveBeenCalledWith(
      "save_report_md",
      expect.anything(),
    );
  });

  it("says so, and saves the whole file as Markdown", async () => {
    const user = await openExports();
    await user.click(screen.getByRole("button", { name: "Save Markdown…" }));

    await vi.waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        "save_report_md",
        expect.objectContaining({ markdown: whole }),
      ),
    );
    expect(invoke).toHaveBeenCalledWith("read_full_report", {
      runId: "saved_run",
    });
  });

  it("prints the whole report", async () => {
    const user = await openExports();
    await user.click(screen.getByRole("button", { name: "Print…" }));

    await vi.waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        "print_report_html",
        expect.objectContaining({
          markdown: "The first part. The rest.\n\n## Last section\n\nThe end.",
        }),
      ),
    );
  });

  it("does not read the file again for a report shown in full", async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command === "get_run_manifest")
        return { artifacts: [], status: "done" };
      if (command === "get_run_report") return report;
      if (command === "read_artifact")
        return { kind: "text", text: cut, truncated: false, bytes: 40 };
      return null;
    });
    const user = userEvent.setup();
    render(<ReportWorkspace runId="saved_run" />);
    await user.click(
      await screen.findByRole("button", { name: "Export" }, lazyPanelWait),
    );
    await user.click(screen.getByRole("button", { name: "Save Markdown…" }));

    await vi.waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        "save_report_md",
        expect.objectContaining({ markdown: cut }),
      ),
    );
    expect(invoke).not.toHaveBeenCalledWith(
      "read_full_report",
      expect.anything(),
    );
    expect(
      screen.queryByText(/too long to show in full/),
    ).not.toBeInTheDocument();
  });
});

describe("canonicalReportProblem", () => {
  it("recognizes conventional final-step failures in reports saved before phases", () => {
    const report = makeReport();
    report.failed_steps = [
      {
        step_id: "editor_synthesis",
        step_label: "Consolidate issues",
        error: "missing envelope",
      },
    ];
    expect(canonicalReportProblem(report, "# Report\n\nParallel output.")).toBe(
      "failed-final-step",
    );
  });

  it("does not mistake a substantive limitation for a refusal", () => {
    expect(
      canonicalReportProblem(
        makeReport(),
        "# Report\n\nI cannot verify the standard errors from the supplied appendix.",
      ),
    ).toBeNull();
  });
});

describe("the one-row report header", () => {
  beforeEach(() => {
    invoke.mockReset();
    router.init({ page: "home" });
  });

  it("opens the report's limitations from a header chip instead of a band", async () => {
    const user = userEvent.setup();
    const report = {
      ...makeReport(),
      quality: {
        schema_version: 2,
        status: "degraded",
        partially_verified_evidence: 1,
        unverified_evidence: 1,
        limitations: ["Pipeline could not automatically check 1 citation."],
      },
    } as unknown as PipelineReport;
    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={report}
      />,
    );

    expect(
      screen.queryByRole("region", { name: "Report notices" }),
    ).not.toBeInTheDocument();
    const chip = screen.getByRole("button", { name: /2 quotes need checking/ });
    expect(chip).toHaveAttribute("aria-expanded", "false");
    await user.click(chip);
    const notices = screen.getByRole("dialog", { name: "Report limitations" });
    expect(notices).toHaveTextContent(
      "Pipeline could not automatically check 1 citation.",
    );
    expect(chip).toHaveAttribute("aria-expanded", "true");
  });

  it("keeps an incomplete report's notices in view as a band", async () => {
    const report = makeReport();
    report.failed_steps = [
      {
        step_id: "technical",
        step_label: "Technical",
        error: "The provider timed out.",
      } as NonNullable<PipelineReport["failed_steps"]>[number],
    ];
    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={report}
      />,
    );

    const band = screen.getByRole("region", { name: "Report notices" });
    expect(band).toHaveTextContent("Report limitations");
    expect(band).toHaveTextContent("Technical did not complete.");
  });

  it("keeps run details in the tab row and the title in one header row", async () => {
    render(
      <ReportWorkspace
        markdown={"# Referee Report\n\nBody."}
        report={makeReport()}
      />,
    );

    const header = screen.getByRole("banner");
    expect(
      screen.getByRole("heading", {
        level: 1,
        name: "Monetary Policy and Networks",
      }),
    ).toHaveAttribute("title", "Monetary Policy and Networks");
    expect(header).toHaveTextContent("Completed report");
    expect(header).not.toHaveTextContent("gpt-5.6-sol");
    const tabRow = screen.getByRole("tablist", { name: "Report workspace" });
    expect(tabRow).toHaveTextContent("gpt-5.6-sol");
  });

  it("offers Automate follow-up from the more actions menu", async () => {
    const user = userEvent.setup();
    invoke.mockImplementation(async (command: string) => {
      if (command === "get_run_manifest")
        return {
          run_id: "r",
          input_path: "/papers/networks.pdf",
          artifacts: [],
        };
      if (command === "get_run_report") return makeReport();
      return null;
    });
    render(
      <ReportWorkspace
        runId="r"
        report={makeReport()}
        markdown={"# Referee Report\n\nBody."}
      />,
    );

    await user.click(
      await screen.findByRole("button", { name: "More report actions" }),
    );
    await user.click(
      screen.getByRole("menuitem", { name: /Automate follow-up/ }),
    );
    expect(router.route).toEqual({
      page: "tasks",
      automatePath: "/papers/networks.pdf",
    });
  });
});
