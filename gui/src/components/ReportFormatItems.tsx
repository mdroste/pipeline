// The export choices the backend writes from a saved run: a report as Word or
// HTML, and a copy of the reviewed manuscript with comments or highlights.
// Each is a noun with an ellipsis and a one-line description; the dialog
// decides which appear and in which group. A saved file is handed back to the
// dialog's result card; only a failure is a toast.
import {
  reportExportClient,
  type ReportFormat,
  type ReportFormatExport,
} from "../lib/reportExportClient";
import { useId } from "react";
import Button from "../ui/Button";
import { notify } from "./DialogService";
import type { EditChoice } from "../lib/reviewTypes";
import type { SavedExport } from "./ExportResultCard";
import { couldnt } from "../lib/workbenchError";
import { fileName } from "../lib/format";

type ReviewedFileKind = "docx" | "pdf";

/** The reviewed file's type, judged from the saved input path. */
export function reviewedFileKind(
  inputPath?: string | null,
): ReviewedFileKind | null {
  const lower = (inputPath ?? "").trim().toLowerCase();
  if (lower.endsWith(".docx")) return "docx";
  if (lower.endsWith(".pdf")) return "pdf";
  return null;
}

/** The copy of the manuscript that matches the reviewed file, if any. */
export function manuscriptFormat(
  inputPath?: string | null,
): ReportFormat | null {
  const kind = reviewedFileKind(inputPath);
  return kind === "docx"
    ? "docxComments"
    : kind === "pdf"
      ? "annotatedPdf"
      : null;
}

/** The edits an export puts on the manuscript: the chosen ones or, before
 *  any is chosen, those not decided against. */
export interface MarkedEdits {
  choices: EditChoice[];
  accepted: boolean;
}

const MARKED: Partial<Record<ReportFormat, string>> = {
  docxComments: "as comments on a copy of your .docx",
  annotatedPdf: "as highlights and notes on a copy of your PDF",
};

/** What the manuscript copy will carry, such as "Your 12 chosen edits…". */
function markedDescription(format: ReportFormat, edits: MarkedEdits) {
  const count = edits.choices.length;
  const noun = `edit${count === 1 ? "" : "s"}`;
  return `${edits.accepted ? `Your ${count} chosen ${noun}` : `${count} suggested ${noun}`}, ${MARKED[format]}.`;
}

interface FormatItem {
  label: string;
  description: string;
  progress: string;
}

const ITEMS: Record<ReportFormat, FormatItem> = {
  docx: {
    label: "Word…",
    description: "A new Word document with the report and findings.",
    progress: "Preparing Word document…",
  },
  html: {
    label: "HTML…",
    description:
      "A web page that opens offline, with findings, quotes, and filters.",
    progress: "Preparing HTML…",
  },
  docxComments: {
    label: "Word with comments…",
    description:
      "A copy of your .docx with each finding as a comment on the quoted passage.",
    progress: "Adding comments to a copy…",
  },
  annotatedPdf: {
    label: "PDF with highlights…",
    description:
      "A copy of your PDF with each quoted passage highlighted and a note per finding.",
    progress: "Highlighting a copy of the PDF…",
  },
};

function placementSummary(
  format: ReportFormat,
  result: ReportFormatExport,
  noun: string,
): string | null {
  if (format !== "docxComments" && format !== "annotatedPdf") return null;
  const placed =
    format === "docxComments"
      ? "commented on the quoted passage"
      : "highlighted";
  const fallback =
    format === "docxComments"
      ? "listed in a summary comment at the start"
      : "added as page notes";
  const summary = `${result.anchored} of ${result.findings} ${noun}${result.findings === 1 ? "" : "s"} ${placed}.`;
  return result.unanchored > 0
    ? `${summary} ${result.unanchored} ${fallback}.`
    : summary;
}

/** One export choice: its label on the first line, and below it what the file
 *  holds or leaves out, when the label doesn't say. */
export function ExportItem({
  label,
  description,
  disabled,
  onSelect,
}: {
  label: string;
  description?: string;
  disabled?: boolean;
  onSelect: () => void;
}) {
  const id = useId();
  // The name is the label alone; the second line describes it.
  return (
    <Button
      variant="quiet"
      align="start"
      block
      disabled={disabled}
      onClick={onSelect}
      aria-label={label}
      aria-describedby={description ? id : undefined}
      className="py-2"
    >
      <span className="block text-left">
        <span className="block text-ui-body font-medium text-ink">{label}</span>
        {description && (
          <span
            id={id}
            className="block text-ui-meta font-normal text-ink-muted"
          >
            {description}
          </span>
        )}
      </span>
    </Button>
  );
}

interface Props {
  runId: string;
  formats: ReportFormat[];
  /** For a report of edits: the ones to put on the manuscript. */
  edits?: MarkedEdits;
  busy: boolean;
  onStart: (progress: string) => void;
  /** The saved file, or null when nothing was saved. */
  onFinish: (saved: SavedExport | null) => void;
}

/** The given report formats, for a saved run. */
export default function ReportFormatItems({
  runId,
  formats,
  edits,
  busy,
  onStart,
  onFinish,
}: Props) {
  const save = async (format: ReportFormat) => {
    onStart(ITEMS[format].progress);
    let saved: SavedExport | null = null;
    try {
      const result = await reportExportClient.saveFormat(format, {
        runId,
        ...(edits ? { edits: edits.choices } : {}),
      });
      if (result) {
        const summary = placementSummary(
          format,
          result,
          edits ? "change" : "finding",
        );
        saved = {
          heading: `Saved ${fileName(result.path) || result.path}`,
          path: result.path,
          details: summary ? [summary] : undefined,
        };
      }
    } catch (e: unknown) {
      notify(couldnt("export", e), "error");
    } finally {
      onFinish(saved);
    }
  };

  return (
    <>
      {formats.map((format) => (
        <ExportItem
          key={format}
          label={ITEMS[format].label}
          description={
            edits ? markedDescription(format, edits) : ITEMS[format].description
          }
          disabled={busy || edits?.choices.length === 0}
          onSelect={() => void save(format)}
        />
      ))}
    </>
  );
}
