// The report header's Export: one dialog with three purposes. "Read or print"
// groups the choices by what they make: a copy of the researcher's own
// manuscript (only the one that matches the reviewed file), the report in
// each format, and the findings list with the researcher's notes. Sharing and
// archiving write folders from a saved run. Suggested file names follow
// lib/reportFileNames. Progress and results show once, in the card under the
// button (ExportResultCard); the button itself keeps its label.
import { Icon } from "../ui/icons";
import IconButton from "../ui/IconButton";
import Button from "../ui/Button";
import Checkbox from "../ui/Checkbox";
import Notice from "../ui/Notice";
import SegmentedControl from "../ui/SegmentedControl";
import { reportExportClient } from "../lib/reportExportClient";
import type { ExportMode, ExportSelection } from "../lib/reportExportClient";
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { Issue } from "../lib/issues";
import type { PipelineReport } from "../lib/reviewTypes";
import { reportFindingOrder } from "../lib/reportPresentation";
import { reportFileName } from "../lib/reportFileNames";
import ExportDialog from "./ExportDialog";
import { confirmDialog, notify } from "./DialogService";
import ReportFormatItems, {
  ExportItem,
  manuscriptFormat,
  type MarkedEdits,
} from "./ReportFormatItems";
import ExportResultCard, {
  ExportProgress,
  type SavedExport,
} from "./ExportResultCard";
import { useArtifactLabels } from "./report-viewer/artifactLabels";
import {
  editDecisions,
  findingsExportLabel,
  findingsMarkdown,
  parseNotes,
  readNotes,
  useDecisionRevision,
} from "./report-workspace/findingNotes";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { fileName, formatBytes } from "../lib/format";

interface Props {
  runId?: string | null;
  markdown: string;
  pdfMarkdown?: string;
  /** Replaces `markdown` and `pdfMarkdown` when those are a cut preview. */
  loadFullReport?: () => Promise<{ markdown: string; pdfMarkdown: string }>;
  provenanceMarkdown?: string;
  report?: PipelineReport;
  extractedText?: string;
  /** Saved input path; enables exports onto the reviewed .docx or PDF. */
  inputPath?: string | null;
  /** The report's findings, for the findings list with the notes. */
  findings?: { issues: Issue[]; paperOrder: boolean } | null;
}

type Purpose = "read" | "share" | "archive";
const PURPOSES: { value: Purpose; label: string }[] = [
  { value: "read", label: "Read or print" },
  { value: "share", label: "Share findings" },
  { value: "archive", label: "Keep an archive" },
];

const SAFE_SELECTION: ExportSelection = {
  report: true,
  verifiedFindings: true,
  provenance: true,
  workflow: false,
  sourceDocuments: false,
  rawResponses: false,
  logs: false,
  supportingArtifacts: false,
};

const CUSTOM_ITEMS: [keyof ExportSelection, string][] = [
  ["report", "Full report · Includes unverified findings"],
  ["verifiedFindings", "Verified findings and limitations"],
  ["provenance", "Report details with private information removed"],
  ["workflow", "Saved workflow"],
  ["supportingArtifacts", "Supporting files · May contain private information"],
  ["sourceDocuments", "Source documents · Sensitive"],
  ["rawResponses", "Raw reviewer responses · Sensitive"],
  ["logs", "Activity log · Sensitive"],
];

const packageName = (mode: ExportMode) =>
  mode === "forensic"
    ? "Complete archive"
    : `${mode[0].toUpperCase()}${mode.slice(1)} package`;

function ExportGroup({
  title,
  children,
}: {
  title: string;
  children: ReactNode;
}) {
  return (
    <section className="mb-4" aria-label={title}>
      <h3 className="mb-1 px-3 text-ui-label font-semibold text-ink">
        {title}
      </h3>
      {children}
    </section>
  );
}

export default function ExportControls({
  runId,
  markdown,
  pdfMarkdown,
  loadFullReport,
  provenanceMarkdown,
  report,
  extractedText,
  inputPath,
  findings = null,
}: Props) {
  const trigger = useRef<HTMLButtonElement>(null);
  const labels = useArtifactLabels();
  const [menuOpen, setMenuOpen] = useState(false);
  const [purpose, setPurpose] = useState<Purpose>("read");
  const [customOpen, setCustomOpen] = useState(false);
  const [selection, setSelection] = useState<ExportSelection>(SAFE_SELECTION);
  const [progress, setProgress] = useState<string | null>(null);
  const [saved, setSaved] = useState<SavedExport | null>(null);
  const manuscript = runId ? manuscriptFormat(inputPath) : null;
  // A report of edits puts those on the manuscript. Decisions are read each
  // time the dialog opens, so the last one counts.
  const edits = report?.products?.edits;
  const revision = useDecisionRevision(menuOpen && edits ? runId : null);
  const [selectionRead, setSelectionRead] = useState<{
    runId: string;
    edits: typeof edits;
    revision: number;
    marked: MarkedEdits;
  }>();
  const marked =
    selectionRead &&
    selectionRead.runId === runId &&
    selectionRead.edits === edits &&
    selectionRead.revision === revision
      ? selectionRead.marked
      : undefined;
  useEffect(() => {
    setSelectionRead(undefined);
    if (!menuOpen || !runId || !edits) return;
    let live = true;
    editDecisions(runId, edits).then(
      ({ accepted, undecided }) => {
        if (live)
          setSelectionRead({
            runId,
            edits,
            revision,
            marked: accepted.length
              ? { choices: accepted, accepted: true }
              : { choices: undecided, accepted: false },
          });
      },
      (cause: unknown) => {
        if (live)
          notify(
            `Couldn't read your decisions: ${workbenchErrorMessage(cause)}`,
          );
      },
    );
    return () => {
      live = false;
    };
  }, [menuOpen, runId, edits, revision]);

  const customSensitive = useMemo(
    () =>
      selection.report ||
      selection.sourceDocuments ||
      selection.rawResponses ||
      selection.logs ||
      selection.supportingArtifacts,
    [selection],
  );

  const handleSaveMd = async () => {
    setMenuOpen(false);
    try {
      const full = await loadFullReport?.();
      await reportExportClient.saveMarkdown({
        markdown: full?.markdown ?? markdown,
        suggestedName: reportFileName(inputPath, "review", "md"),
      });
    } catch (e: unknown) {
      notify(`Couldn't save the Markdown file: ${workbenchErrorMessage(e)}`);
    }
  };

  const handleFindings = async () => {
    if (!findings) return;
    setMenuOpen(false);
    try {
      // Include the latest draft, even before the next save.
      const annotations = runId
        ? parseNotes((await readNotes(runId)).text)
        : {};
      await reportExportClient.saveText({
        content: findingsMarkdown(
          reportFindingOrder(findings.issues, findings.paperOrder),
          annotations,
          labels,
        ),
        suggestedName: reportFileName(inputPath, "findings", "md"),
      });
    } catch (e: unknown) {
      notify(`Couldn't export the findings: ${workbenchErrorMessage(e)}`);
    }
  };

  const handlePrint = async () => {
    setMenuOpen(false);
    try {
      const full = await loadFullReport?.();
      await reportExportClient.print({
        markdown: full?.pdfMarkdown ?? pdfMarkdown ?? markdown,
        provenanceMarkdown: provenanceMarkdown ?? null,
      });
    } catch (e: unknown) {
      notify(`Couldn't open the print view: ${workbenchErrorMessage(e)}`);
    }
  };

  const handleSavePdf = async () => {
    setMenuOpen(false);
    setSaved(null);
    setProgress("Preparing PDF…");
    try {
      const full = await loadFullReport?.();
      const path = await reportExportClient.savePdf(
        {
          markdown: full?.pdfMarkdown ?? pdfMarkdown ?? markdown,
          provenanceMarkdown: provenanceMarkdown ?? null,
          runId: runId ?? null,
          inputPath: inputPath ?? null,
        },
        ({ message }) => {
          setProgress(message);
        },
      );
      if (path) setSaved({ heading: `Saved ${fileName(path) || path}`, path });
    } catch (e: unknown) {
      notify(`Couldn't save the PDF: ${workbenchErrorMessage(e)}`);
    } finally {
      setProgress(null);
    }
  };

  const handleLegacyCore = async () => {
    if (!report || extractedText === undefined) return;
    setMenuOpen(false);
    setSaved(null);
    setProgress("Preparing report files…");
    try {
      const dir = await open({
        directory: true,
        multiple: false,
        title: "Choose folder for core report files",
      });
      if (!dir) return;
      await reportExportClient.saveCore({
        dir,
        markdown,
        extractedText,
        report,
      });
      setSaved({
        heading: "Saved report files",
        path: dir,
        details: ["Existing files were not replaced."],
      });
    } catch (e: unknown) {
      notify(`Couldn't export the report files: ${workbenchErrorMessage(e)}`);
    } finally {
      setProgress(null);
    }
  };

  const runPackageExport = async (
    mode: ExportMode,
    chosen: ExportSelection,
  ) => {
    if (!runId) return;
    setMenuOpen(false);
    if (mode === "forensic") {
      const confirmed = await confirmDialog(
        "Export the complete review? It includes source documents, raw model responses, logs, the workflow, settings, and file list. These may contain private information.",
        {
          title: "Export sensitive complete archive",
          confirmLabel: "Export archive",
        },
      );
      if (!confirmed) return;
    } else if (mode === "custom" && customSensitive) {
      const confirmed = await confirmDialog(
        "This custom package includes sensitive items, such as the full report with unverified findings, source material, raw responses, logs, or supporting files. Export the selected items?",
        {
          title: "Export sensitive custom package",
          confirmLabel: "Export selected items",
        },
      );
      if (!confirmed) return;
    }
    const name = packageName(mode);
    setProgress(`Preparing ${name.toLowerCase()}…`);
    setSaved(null);
    try {
      const destination = await open({
        directory: true,
        multiple: false,
        title: `Choose parent folder for ${name.toLowerCase()}`,
      });
      if (!destination) return;
      setProgress("Copying files and calculating checksums…");
      const next = await reportExportClient.package({
        runId,
        destination,
        mode,
        selection: chosen,
      });
      setSaved({
        heading: `${packageName(next.mode)} ready · ${next.fileCount} files · ${formatBytes(next.bytes)}`,
        path: next.exportedPath,
        code: `SHA-256 ${next.checksum}`,
      });
      setCustomOpen(false);
    } catch (e: unknown) {
      notify(`Couldn't export the package: ${workbenchErrorMessage(e)}`);
    } finally {
      setProgress(null);
    }
  };

  const setCustomItem = (key: keyof ExportSelection, checked: boolean) =>
    setSelection((current) => ({ ...current, [key]: checked }));

  const startFormat = (next: string) => {
    setMenuOpen(false);
    setSaved(null);
    setProgress(next);
  };
  const finishFormat = (next: SavedExport | null) => {
    setProgress(null);
    if (next) setSaved(next);
  };

  return (
    <div className="relative flex flex-col items-end gap-2">
      <Button
        ref={trigger}
        size="sm"
        aria-haspopup="dialog"
        aria-expanded={menuOpen}
        aria-busy={Boolean(progress)}
        onClick={() => {
          setMenuOpen((open) => !open);
          setCustomOpen(false);
        }}
        disabled={Boolean(progress)}
        className="disabled:cursor-wait"
      >
        Export
      </Button>

      {menuOpen && (
        <ExportDialog
          onClose={() => {
            setMenuOpen(false);
            setCustomOpen(false);
          }}
        >
          <SegmentedControl
            label="Export purpose"
            value={purpose}
            options={PURPOSES}
            onChange={(value) => {
              setPurpose(value);
              setCustomOpen(false);
            }}
            className="mb-5"
          />
          {purpose === "read" ? (
            <>
              {manuscript && (!edits || marked) && (
                <ExportGroup title="On your manuscript">
                  <ReportFormatItems
                    runId={runId!}
                    formats={[manuscript]}
                    edits={edits ? marked : undefined}
                    busy={Boolean(progress)}
                    onStart={startFormat}
                    onFinish={finishFormat}
                  />
                </ExportGroup>
              )}
              <ExportGroup title="Report">
                <ExportItem
                  label="PDF…"
                  description="A formatted report with equations, ready to read or share."
                  disabled={Boolean(progress)}
                  onSelect={() => void handleSavePdf()}
                />
                {runId && (
                  <ReportFormatItems
                    runId={runId}
                    formats={["docx", "html"]}
                    busy={Boolean(progress)}
                    onStart={startFormat}
                    onFinish={finishFormat}
                  />
                )}
                <ExportItem
                  label="Markdown…"
                  description="The report as plain text with Markdown formatting."
                  onSelect={() => void handleSaveMd()}
                />
                {!runId && report && extractedText !== undefined && (
                  <ExportItem
                    label="Report files…"
                    description="The report, the extracted text, and the report data, in a folder you choose."
                    onSelect={() => void handleLegacyCore()}
                  />
                )}
                <ExportItem
                  label="Print…"
                  description="Opens the report in your system's print dialog."
                  onSelect={() => void handlePrint()}
                />
              </ExportGroup>
              {findings && findings.issues.length > 0 && (
                <ExportGroup title="Findings list">
                  <ExportItem
                    label={`${findingsExportLabel(findings.issues.length)}…`}
                    description="Markdown in report order, including evidence and any hidden findings."
                    onSelect={() => void handleFindings()}
                  />
                </ExportGroup>
              )}
              <p className="px-3 text-ui-meta text-ink-muted">
                These files contain quotations from the manuscript and
                model-written text.
              </p>
            </>
          ) : purpose === "share" ? (
            <>
              <p className="mb-3 text-ui-body text-ink-muted">
                Create a folder of verified findings and report details for
                collaborators.
              </p>
              {runId ? (
                <ExportItem
                  label="Shareable report…"
                  description="Verified findings, limitations, and report details with private information removed. Excludes unverified findings, source documents, and raw model responses."
                  onSelect={() =>
                    void runPackageExport("shareable", SAFE_SELECTION)
                  }
                />
              ) : (
                <p className="text-ui-body text-ink-muted">
                  Sharing a findings package is available for saved reviews.
                </p>
              )}
            </>
          ) : customOpen ? (
            <>
              <div className="mb-3 flex items-start justify-between gap-3">
                <div>
                  <h3 className="text-ui-body font-semibold text-ink">
                    Custom export
                  </h3>
                  <p className="mt-1 text-ui-meta text-ink-muted">
                    Choose the types of files to export. Pipeline includes a
                    file list and checksums to help detect changes.
                  </p>
                </div>
                <IconButton
                  label="Close custom export"
                  onClick={() => setCustomOpen(false)}
                >
                  <Icon name="close" className="h-4 w-4" />
                </IconButton>
              </div>
              <div className="space-y-2 text-ui-body text-ink">
                {CUSTOM_ITEMS.map(([key, label]) => (
                  <Checkbox
                    key={key}
                    label={label}
                    checked={selection[key]}
                    onChange={(checked) => setCustomItem(key, checked)}
                  />
                ))}
              </div>
              {customSensitive && (
                <Notice tone="warning" className="mt-3">
                  This selection includes private material. Check the files
                  before sharing them.
                </Notice>
              )}
              <Button
                variant="primary"
                block
                className="mt-4"
                onClick={() => void runPackageExport("custom", selection)}
                disabled={!Object.values(selection).some(Boolean)}
              >
                Export selected items…
              </Button>
            </>
          ) : (
            <>
              <p className="mb-3 text-ui-body text-ink-muted">
                Keep the full review, or choose which files to include.
              </p>
              {runId ? (
                <>
                  <ExportItem
                    label="Complete review archive… · Includes private material"
                    description="All review files, including source documents, raw responses, logs, and settings."
                    onSelect={() =>
                      void runPackageExport("forensic", SAFE_SELECTION)
                    }
                  />
                  <ExportItem
                    label="Custom selection…"
                    description="Choose which kinds of files the archive holds."
                    onSelect={() => setCustomOpen(true)}
                  />
                </>
              ) : (
                <p className="text-ui-body text-ink-muted">
                  Archives are available for saved reviews.
                </p>
              )}
            </>
          )}
        </ExportDialog>
      )}

      {/* Floats over the report so the header keeps its height. */}
      <div
        aria-live="polite"
        className="absolute right-0 top-full z-30 mt-2 w-[28rem] max-w-[calc(100vw-2rem)]"
      >
        {progress ? (
          <ExportProgress message={progress} />
        ) : (
          saved && (
            <ExportResultCard saved={saved} onDismiss={() => setSaved(null)} />
          )
        )}
      </div>
    </div>
  );
}
