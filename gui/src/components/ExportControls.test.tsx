import { describe, it, expect, vi, beforeEach } from "vitest";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import ExportControls from "./ExportControls";
import IssuesTable from "./IssuesTable";
import type { PipelineReport } from "../lib/reviewTypes";

const openDialog = vi.hoisted(() => vi.fn());
const invoke = vi.hoisted(() => vi.fn());
const confirmDialog = vi.hoisted(() => vi.fn());
const notify = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: openDialog }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke,
  Channel: class {
    onmessage = (_message: unknown) => {};
  },
}));
vi.mock("./DialogService", () => ({ confirmDialog, notify }));

const fakeReport: PipelineReport = {
  orientation: {},
  step_outputs: [],
  report_date: "2026-08-23",
  paper_hash: "abc",
};

async function openMenu() {
  await userEvent.setup().click(screen.getByRole("button", { name: "Export" }));
}

describe("ExportControls", () => {
  beforeEach(() => {
    openDialog.mockReset();
    invoke.mockReset();
    confirmDialog.mockReset();
    notify.mockReset();
  });

  it("offers direct PDF saving separately from printing", async () => {
    render(<ExportControls markdown="# report" />);
    expect(screen.getAllByRole("button")).toHaveLength(1);
    await openMenu();
    expect(screen.getByRole("button", { name: "Markdown…" })).toBeVisible();
    expect(screen.getByRole("button", { name: "Print…" })).toBeVisible();
    expect(screen.getByRole("button", { name: "PDF…" })).toBeVisible();
  });

  it("saves Markdown without accepting a webview-controlled path", async () => {
    invoke.mockResolvedValueOnce("/tmp/report.md");
    render(<ExportControls markdown="# report" />);
    await openMenu();
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Markdown…" }));
    const [command, args] = invoke.mock.calls[0];
    expect(command).toBe("save_report_md");
    expect(args.markdown).toBe("# report");
    expect(args.suggestedName).toBe("Pipeline review.md");
    expect(args).not.toHaveProperty("path");
  });

  it("opens the native print view with clean content and provenance", async () => {
    invoke.mockResolvedValueOnce(undefined);
    render(
      <ExportControls
        markdown="# raw"
        pdfMarkdown="## Clean"
        provenanceMarkdown="# Provenance"
      />,
    );
    await openMenu();
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Print…" }));
    expect(invoke).toHaveBeenCalledWith("print_report_html", {
      markdown: "## Clean",
      provenanceMarkdown: "# Provenance",
    });
  });

  it("saves the complete PDF with cleaned content and reveals only its returned path", async () => {
    invoke
      .mockResolvedValueOnce("/tmp/report.pdf")
      .mockResolvedValueOnce(undefined);
    const loadFullReport = vi.fn().mockResolvedValue({
      markdown: "# Full raw report",
      pdfMarkdown: "# Full clean report",
    });
    render(
      <ExportControls
        runId="saved-run"
        markdown="# Preview"
        inputPath="/papers/original.pdf"
        provenanceMarkdown="# Details"
        loadFullReport={loadFullReport}
      />,
    );
    await openMenu();
    await userEvent.setup().click(screen.getByRole("button", { name: "PDF…" }));
    expect(invoke).toHaveBeenCalledWith("save_report_pdf", {
      request: {
        markdown: "# Full clean report",
        provenanceMarkdown: "# Details",
        runId: "saved-run",
        inputPath: "/papers/original.pdf",
      },
      onProgress: expect.anything(),
    });
    expect(invoke).not.toHaveBeenCalledWith(
      "print_report_html",
      expect.anything(),
    );
    expect(await screen.findByText("Saved report.pdf")).toBeVisible();
    expect(notify).not.toHaveBeenCalled();
    await userEvent
      .setup()
      .click(await screen.findByRole("button", { name: "Show in folder" }));
    expect(invoke).toHaveBeenLastCalledWith("reveal_export_in_folder", {
      path: "/tmp/report.pdf",
    });
  });

  it("silently returns to export when the PDF save dialog is cancelled", async () => {
    invoke.mockResolvedValueOnce(null);
    render(<ExportControls markdown="# Report" />);
    await openMenu();
    await userEvent.setup().click(screen.getByRole("button", { name: "PDF…" }));
    expect(await screen.findByRole("button", { name: "Export" })).toBeEnabled();
    expect(notify).not.toHaveBeenCalled();
    expect(
      screen.queryByRole("button", { name: "Show in folder" }),
    ).not.toBeInTheDocument();
  });

  it("shows export progress and recovers from a native renderer error", async () => {
    let rejectExport: (reason: string) => void = () => {};
    invoke.mockImplementation((command, args) => {
      if (command !== "save_report_pdf") return Promise.resolve();
      args.onProgress.onmessage({
        message: "Creating PDF…",
        settingUp: false,
      });
      return new Promise((_resolve, reject) => {
        rejectExport = reject;
      });
    });
    render(<ExportControls markdown="# Report" />);
    await openMenu();
    await userEvent.setup().click(screen.getByRole("button", { name: "PDF…" }));
    // The button keeps its label; the progress shows once, under it.
    expect(screen.getByRole("button", { name: "Export" })).toBeDisabled();
    expect(screen.getByRole("status")).toHaveTextContent("Creating PDF…");
    expect(screen.getAllByText("Creating PDF…")).toHaveLength(1);
    expect(invoke).toHaveBeenLastCalledWith(
      "save_report_pdf",
      expect.any(Object),
    );
    await act(async () => rejectExport("Native renderer failed."));
    expect(screen.getByRole("button", { name: "Export" })).toBeEnabled();
    expect(
      screen.queryByRole("button", { name: "Cancel setup" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Show in folder" }),
    ).not.toBeInTheDocument();
  });

  it("offers safe, forensic, and custom packages only for saved runs", async () => {
    render(<ExportControls runId="saved-run" markdown="# report" />);
    await openMenu();
    await userEvent
      .setup()
      .click(screen.getByRole("radio", { name: "Share findings" }));
    expect(
      screen.getByRole("button", { name: /Shareable package/ }),
    ).toHaveTextContent(
      "Excludes unverified findings, source documents, and raw model responses",
    );
    await userEvent
      .setup()
      .click(screen.getByRole("radio", { name: "Keep an archive" }));
    expect(
      screen.getByRole("button", { name: /Complete archive/ }),
    ).toHaveTextContent("Includes private material");
    expect(
      screen.getByRole("button", { name: "Custom package…" }),
    ).toBeVisible();
  });

  it("exports the safe shareable selection by default and displays its checksum", async () => {
    openDialog.mockResolvedValueOnce("/tmp/exports");
    invoke.mockResolvedValueOnce({
      exportedPath: "/tmp/exports/pipeline-shareable-saved-run",
      fileCount: 7,
      bytes: 2048,
      checksum: "a".repeat(64),
      mode: "shareable",
      sensitivity: "shareable",
    });
    render(<ExportControls runId="saved-run" markdown="# report" />);
    await openMenu();
    await userEvent
      .setup()
      .click(screen.getByRole("radio", { name: "Share findings" }));
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: /Shareable package/ }));
    expect(confirmDialog).not.toHaveBeenCalled();
    expect(invoke).toHaveBeenCalledWith("export_run_package", {
      runId: "saved-run",
      destination: "/tmp/exports",
      mode: "shareable",
      selection: {
        report: true,
        verifiedFindings: true,
        provenance: true,
        workflow: false,
        sourceDocuments: false,
        rawResponses: false,
        logs: false,
        supportingArtifacts: false,
      },
    });
    expect(await screen.findByText(/shareable package ready/i)).toBeVisible();
    expect(screen.getByText(/SHA-256 a{64}/)).toBeVisible();
  });

  it("requires explicit confirmation for a forensic archive", async () => {
    confirmDialog.mockResolvedValueOnce(false);
    render(<ExportControls runId="saved-run" markdown="# report" />);
    await openMenu();
    await userEvent
      .setup()
      .click(screen.getByRole("radio", { name: "Keep an archive" }));
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: /Complete archive/ }));
    expect(confirmDialog.mock.calls[0][0]).toMatch(
      /source documents, raw model responses, logs/i,
    );
    expect(openDialog).not.toHaveBeenCalled();
    expect(invoke).not.toHaveBeenCalled();
  });

  it("marks sensitive custom choices and confirms them", async () => {
    confirmDialog.mockResolvedValueOnce(false);
    render(<ExportControls runId="saved-run" markdown="# report" />);
    await openMenu();
    await userEvent
      .setup()
      .click(screen.getByRole("radio", { name: "Keep an archive" }));
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Custom package…" }));
    await userEvent
      .setup()
      .click(
        screen.getByRole("checkbox", { name: "Source documents · Sensitive" }),
      );
    expect(
      screen.getByText(/selection includes private material/i),
    ).toBeVisible();
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Export package…" }));
    expect(confirmDialog).toHaveBeenCalled();
    expect(invoke).not.toHaveBeenCalled();
  });

  it("confirms a custom package that holds the full report", async () => {
    confirmDialog.mockResolvedValueOnce(false);
    render(<ExportControls runId="saved-run" markdown="# report" />);
    await openMenu();
    await userEvent
      .setup()
      .click(screen.getByRole("radio", { name: "Keep an archive" }));
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Custom package…" }));
    expect(
      screen.getByRole("checkbox", {
        name: "Full report · Includes unverified findings",
      }),
    ).toBeChecked();
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Export package…" }));
    expect(confirmDialog.mock.calls[0][0]).toMatch(/unverified findings/);
    expect(invoke).not.toHaveBeenCalled();
  });

  it("reveals only the exact completed package path returned by the backend", async () => {
    openDialog.mockResolvedValueOnce("/tmp/exports");
    invoke
      .mockResolvedValueOnce({
        exportedPath: "/tmp/exports/package",
        fileCount: 1,
        bytes: 10,
        checksum: "abc",
        mode: "shareable",
        sensitivity: "shareable",
      })
      .mockResolvedValueOnce(undefined);
    render(<ExportControls runId="saved-run" markdown="# report" />);
    await openMenu();
    await userEvent
      .setup()
      .click(screen.getByRole("radio", { name: "Share findings" }));
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: /Shareable package/ }));
    await userEvent
      .setup()
      .click(await screen.findByRole("button", { name: "Show in folder" }));
    expect(invoke).toHaveBeenLastCalledWith("reveal_export_in_folder", {
      path: "/tmp/exports/package",
    });
  });

  it("traps focus in the export dialog and restores the trigger on Escape", async () => {
    const user = userEvent.setup();
    render(<ExportControls markdown="# report" />);
    const trigger = screen.getByRole("button", { name: "Export" });
    await user.click(trigger);
    expect(screen.getByRole("dialog", { name: "Export report" })).toBeVisible();
    // Focus starts on the first choice and stays inside the dialog.
    expect(screen.getByRole("radio", { name: "Read or print" })).toHaveFocus();
    await user.tab();
    expect(
      screen.getByRole("dialog", { name: "Export report" }),
    ).toContainElement(document.activeElement as HTMLElement);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(trigger).toHaveFocus();
  });

  it("keeps custom selection inside the export dialog", async () => {
    const user = userEvent.setup();
    render(<ExportControls runId="saved-run" markdown="# report" />);
    await openMenu();
    await user.click(screen.getByRole("radio", { name: "Keep an archive" }));
    await user.click(screen.getByRole("button", { name: "Custom package…" }));
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    expect(
      screen.getByRole("checkbox", { name: "Source documents · Sensitive" }),
    ).toBeVisible();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("floats the package result over the report and lets it be dismissed", async () => {
    openDialog.mockResolvedValueOnce("/tmp/exports");
    invoke.mockResolvedValueOnce({
      exportedPath: "/tmp/exports/package",
      fileCount: 1,
      bytes: 10,
      checksum: "abc",
      mode: "forensic",
      sensitivity: "sensitive",
    });
    confirmDialog.mockResolvedValueOnce(true);
    render(<ExportControls runId="saved-run" markdown="# report" />);
    await openMenu();
    await userEvent
      .setup()
      .click(screen.getByRole("radio", { name: "Keep an archive" }));
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: /Complete archive/ }));
    const card = await screen.findByText(/Complete archive ready/);
    expect(card.closest("[aria-live]")).toHaveClass("absolute");
    expect(notify).not.toHaveBeenCalled();
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Dismiss export result" }));
    expect(
      screen.queryByText(/Complete archive ready/),
    ).not.toBeInTheDocument();
  });

  it("names saved files after the reviewed document", async () => {
    invoke.mockResolvedValue(null);
    render(
      <ExportControls
        runId="saved-run"
        markdown="# report"
        inputPath="/papers/Minimum wage draft.docx"
      />,
    );
    await openMenu();
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Markdown…" }));
    expect(invoke).toHaveBeenCalledWith("save_report_md", {
      markdown: "# report",
      suggestedName: "Minimum wage draft review.md",
    });
  });

  it("groups the formats and offers only the manuscript copy that matches", async () => {
    render(
      <ExportControls
        runId="saved-run"
        markdown="# report"
        inputPath="/papers/draft.pdf"
        findings={{
          issues: [
            { id: "a", title: "A", severity: "high", section: "", body: "" },
          ],
          paperOrder: true,
        }}
      />,
    );
    await openMenu();
    const groups = screen
      .getAllByRole("region")
      .map((group) => group.getAttribute("aria-label"));
    expect(groups).toEqual(["On your manuscript", "Report", "Findings list"]);
    expect(
      screen.getByRole("button", { name: "PDF with highlights…" }),
    ).toBeEnabled();
    expect(
      screen.queryByRole("button", { name: "Word with comments…" }),
    ).not.toBeInTheDocument();
    for (const name of ["PDF…", "Word…", "HTML…"])
      expect(
        screen.getByRole("button", { name }),
      ).toHaveAccessibleDescription();
    // Their labels say it all.
    for (const name of ["Markdown…", "Print…"])
      expect(screen.getByRole("button", { name })).not.toHaveAttribute(
        "aria-describedby",
      );
    expect(
      screen.getByText(/quotations from the manuscript and model-written/),
    ).toBeVisible();
  });

  it.each(["pending", "failed"])(
    "exports all rows from either action when a hidden note’s save is %s",
    async (save) => {
      const issues = ["First", "Second", "Third", "Fourth"].map((title, i) => ({
        id: String(i),
        title,
        severity: i % 2 ? "high" : "low",
        section: "",
        body: "",
      }));
      const runId = `filtered-export-${save}`;
      // Returning null from the native file picker means Cancel.
      let failNextSave = save === "failed";
      invoke.mockImplementation(async (command: string) => {
        if (command === "save_annotations" && failNextSave) {
          failNextSave = false;
          throw new Error("disk full");
        }
        return command === "get_annotations" ? "{}" : null;
      });
      render(
        <>
          <ExportControls
            runId={runId}
            markdown="# report"
            findings={{ issues, paperOrder: true }}
          />
          <IssuesTable runId={runId} issues={issues} paperOrder />
        </>,
      );
      const user = userEvent.setup();
      await user.click(screen.getByRole("combobox", { name: "Sort findings" }));
      await user.click(screen.getByRole("option", { name: "Severity" }));
      await user.click(screen.getByRole("button", { name: /^First/ }));
      const note = screen.getByPlaceholderText("Add a note…");
      vi.useFakeTimers();
      try {
        fireEvent.change(note, { target: { value: "Check the sample" } });
        fireEvent.click(
          screen.getByRole("combobox", { name: "Filter by severity" }),
        );
        fireEvent.click(screen.getByRole("option", { name: /^High/ }));
        expect(screen.queryByRole("button", { name: /^First/ })).toBeNull();
        if (save === "failed") {
          await act(async () => {
            await vi.advanceTimersByTimeAsync(600);
          });
          expect(screen.getByRole("alert")).toHaveTextContent("disk full");
        }
        fireEvent.click(
          screen.getByRole("button", {
            name: "Export all 4 findings with notes…",
          }),
        );
        fireEvent.click(screen.getByRole("button", { name: "Export" }));
        await act(async () => {
          fireEvent.click(
            within(screen.getByRole("dialog")).getByRole("button", {
              name: "All 4 findings with notes…",
            }),
          );
        });
        const saved = invoke.mock.calls.filter(
          ([command]) => command === "save_text_file",
        );
        expect(saved).toHaveLength(2);
        const content = saved[0][1].content;
        expect(saved[1][1].content).toEqual(content);
        expect(content).toMatch(
          /1\. First[\s\S]*Check the sample[\s\S]*2\. Second[\s\S]*3\. Third[\s\S]*4\. Fourth/,
        );
        expect(
          invoke.mock.calls.some(([command]) => command === "save_annotations"),
        ).toBe(save === "failed");
        expect(notify).not.toHaveBeenCalled();
        if (save === "failed") {
          expect(screen.getByRole("alert")).toHaveTextContent("disk full");
          await act(async () => {
            fireEvent.click(screen.getByRole("button", { name: "Retry" }));
          });
        }
        expect(screen.queryByRole("alert")).toBeNull();
      } finally {
        vi.useRealTimers();
      }
    },
  );

  it("exports the findings with the notes saved for the report", async () => {
    invoke.mockImplementation(async (command: string) =>
      command === "get_annotations"
        ? JSON.stringify({ b: { status: "", note: "Ask Ana" } })
        : null,
    );
    render(
      <ExportControls
        runId="saved-run"
        markdown="# report"
        inputPath="/papers/draft.tex"
        findings={{
          issues: [
            {
              id: "a",
              title: "First",
              severity: "low",
              section: "Data",
              body: "One.",
            },
            {
              id: "b",
              title: "Second",
              severity: "high",
              section: "Methods",
              body: "Two.",
            },
          ],
          paperOrder: true,
        }}
      />,
    );
    await openMenu();
    await userEvent
      .setup()
      .click(
        screen.getByRole("button", { name: "All 2 findings with notes…" }),
      );
    const [, args] = invoke.mock.calls.find(
      ([command]) => command === "save_text_file",
    )!;
    expect(args.suggestedName).toBe("draft findings.md");
    expect(args.content).toContain("## 1. First _(low)_");
    expect(args.content).toContain("## 2. Second _(high)_");
    expect(args.content).toContain("> **Note:** Ask Ana");
  });

  it("keeps an unsaved core package inside the same menu", async () => {
    openDialog.mockResolvedValueOnce("/tmp/core");
    invoke.mockResolvedValueOnce(undefined);
    render(
      <ExportControls
        markdown="# report"
        report={fakeReport}
        extractedText="text"
      />,
    );
    await openMenu();
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Report files…" }));
    expect(invoke).toHaveBeenCalledWith("save_all_artifacts", {
      dir: "/tmp/core",
      markdown: "# report",
      extractedText: "text",
      report: fakeReport,
    });
    expect(await screen.findByText("Saved report files")).toBeVisible();
    expect(screen.getByText("Existing files were not replaced.")).toBeVisible();
    expect(notify).not.toHaveBeenCalled();
  });
});
