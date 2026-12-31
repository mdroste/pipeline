import { describe, it, expect, vi, beforeEach } from "vitest";
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import ExportControls from "./ExportControls";
import { reviewedFileKind } from "./ReportFormatItems";
import type { PipelineReport } from "../lib/reviewTypes";
import {
  forgetReportDraft,
  publishDecisions,
} from "../lib/reportDraftRecovery";

const invoke = vi.hoisted(() => vi.fn());
const notify = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("./DialogService", () => ({ confirmDialog: vi.fn(), notify }));

async function openMenu() {
  await userEvent.setup().click(screen.getByRole("button", { name: /Export/ }));
}

function item(name: string) {
  return screen.getByRole("button", { name });
}

describe("report format exports", () => {
  beforeEach(() => {
    invoke.mockReset();
    notify.mockReset();
  });

  it("recognizes the reviewed file type from the saved input path", () => {
    expect(reviewedFileKind("/papers/Draft.DOCX")).toBe("docx");
    expect(reviewedFileKind("C:\\papers\\paper.Pdf")).toBe("pdf");
    expect(reviewedFileKind("/papers/main.tex")).toBeNull();
    expect(reviewedFileKind("/papers/project")).toBeNull();
    expect(reviewedFileKind(undefined)).toBeNull();
  });

  it("offers only the manuscript copy that matches the reviewed file", async () => {
    render(
      <ExportControls
        runId="run-1"
        markdown="# report"
        inputPath="/papers/draft.docx"
      />,
    );
    await openMenu();
    expect(item("HTML…")).toBeEnabled();
    expect(item("Word…")).toBeEnabled();
    expect(item("Word with comments…")).toBeEnabled();
    expect(
      screen.queryByRole("button", { name: /PDF with highlights/ }),
    ).toBeNull();
    expect(
      screen.getByText(/quotations from the manuscript and model-written/),
    ).toBeVisible();
  });

  it("offers no manuscript copy for LaTeX or folder inputs", async () => {
    render(
      <ExportControls
        runId="run-1"
        markdown="# report"
        inputPath="/papers/main.tex"
      />,
    );
    await openMenu();
    expect(
      screen.queryByRole("region", { name: "On your manuscript" }),
    ).toBeNull();
    expect(screen.queryByRole("button", { name: /with comments/ })).toBeNull();
    expect(item("Word…")).toBeEnabled();
  });

  it("is offered only for saved runs", async () => {
    render(<ExportControls markdown="# report" inputPath="/p/a.pdf" />);
    await openMenu();
    expect(screen.queryByRole("button", { name: /HTML…/ })).toBeNull();
  });

  it("saves HTML through the backend dialog without passing a path", async () => {
    invoke.mockResolvedValueOnce({
      path: "/Users/me/Desktop/draft review.html",
      findings: 4,
      anchored: 0,
      unanchored: 0,
    });
    render(<ExportControls runId="run-1" markdown="# report" />);
    await openMenu();
    await userEvent.setup().click(item("HTML…"));
    expect(invoke).toHaveBeenCalledWith("save_report_html", {
      runId: "run-1",
    });
    expect(await screen.findByText("Saved draft review.html")).toBeVisible();
    expect(
      screen.getByText("/Users/me/Desktop/draft review.html"),
    ).toBeVisible();
    expect(notify).not.toHaveBeenCalled();
  });

  it("reports how many findings were placed on the original", async () => {
    invoke.mockResolvedValueOnce({
      path: "/tmp/paper with review highlights.pdf",
      findings: 5,
      anchored: 3,
      unanchored: 2,
    });
    render(
      <ExportControls
        runId="run-1"
        markdown="# report"
        inputPath="/tmp/paper.pdf"
      />,
    );
    await openMenu();
    await userEvent.setup().click(item("PDF with highlights…"));
    expect(invoke).toHaveBeenCalledWith("save_report_annotated_pdf", {
      runId: "run-1",
    });
    expect(
      await screen.findByText("Saved paper with review highlights.pdf"),
    ).toBeVisible();
    expect(
      screen.getByText("3 of 5 findings highlighted. 2 added as page notes."),
    ).toBeVisible();
    expect(notify).not.toHaveBeenCalled();
  });

  it("stays quiet when the save dialog is cancelled and explains failures", async () => {
    invoke.mockResolvedValueOnce(null);
    render(
      <ExportControls
        runId="run-1"
        markdown="# report"
        inputPath="/tmp/draft.docx"
      />,
    );
    await openMenu();
    await userEvent.setup().click(item("Word with comments…"));
    expect(invoke).toHaveBeenCalledWith("save_report_docx_comments", {
      runId: "run-1",
    });
    expect(notify).not.toHaveBeenCalled();

    invoke.mockRejectedValueOnce(
      new Error("The Word (.docx) file has changed since this Review ran"),
    );
    await openMenu();
    await userEvent.setup().click(item("Word…"));
    expect(notify).toHaveBeenCalledWith(
      "Couldn’t export. The Word (.docx) file has changed since this Review ran",
      "error",
    );
  });

  describe("a report of edits", () => {
    const report = {
      products: {
        edits: {
          edits: ["a", "b", "c"].map((id) => ({ id, original: id })),
          brief: {},
        },
      },
    } as unknown as PipelineReport;
    const open = async (notes: Record<string, { status: string }>) => {
      invoke.mockImplementation(async (command: string) =>
        command === "get_annotations"
          ? JSON.stringify(notes)
          : {
              path: "/out/draft with review highlights.pdf",
              findings: 3,
              anchored: 2,
              unanchored: 1,
            },
      );
      render(
        <ExportControls
          runId={`edits-${Object.keys(notes).join("")}`}
          markdown="# report"
          inputPath="/papers/draft.pdf"
          report={report}
        />,
      );
      await openMenu();
      return screen.findByRole("button", { name: "PDF with highlights…" });
    };

    it("puts the chosen edits on the manuscript", async () => {
      const button = await open({
        a: { status: "accept" },
        b: { status: "reject" },
      });
      expect(button).toHaveAccessibleDescription(
        "Your 1 chosen edit, as highlights and notes on a copy of your PDF.",
      );
      await userEvent.setup().click(button);
      expect(invoke).toHaveBeenCalledWith("save_report_annotated_pdf", {
        runId: "edits-ab",
        edits: [{ edit: "a" }],
      });
      // An edit can change several places, so the count is of changes.
      expect(
        await screen.findByText(
          "2 of 3 changes highlighted. 1 added as page notes.",
        ),
      ).toBeVisible();
    });

    it("puts every edit not skipped there before any is chosen", async () => {
      const button = await open({ c: { status: "reject" } });
      expect(button).toHaveAccessibleDescription(
        "2 suggested edits, as highlights and notes on a copy of your PDF.",
      );
    });

    it("refreshes an open selection and drops it when the next read fails", async () => {
      await open({ a: { status: "accept" } });
      const runId = "edits-a";
      act(() =>
        publishDecisions(
          runId,
          {
            a: { status: "reject", note: "" },
            b: { status: "accept", note: "", text: "My sentence." },
          },
          { text: "{}" },
        ),
      );
      const name = "PDF with highlights…";
      await userEvent
        .setup()
        .click(await screen.findByRole("button", { name }));
      expect(invoke).toHaveBeenCalledWith("save_report_annotated_pdf", {
        runId,
        edits: [{ edit: "b", text: "My sentence." }],
      });
      forgetReportDraft(runId);
      invoke.mockRejectedValueOnce(new Error("Read failed"));
      await openMenu();
      expect(notify).toHaveBeenCalledWith(
        expect.stringContaining("Read failed"),
        "error",
      );
      expect(screen.queryByRole("button", { name })).toBeNull();
    });
  });
});
