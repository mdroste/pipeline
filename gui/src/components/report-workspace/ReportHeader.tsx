import PageHeader from "../../ui/PageHeader";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import ExportControls from "../ExportControls";
import { router } from "../../lib/router";
import {
  formatRunDuration,
  provenanceMarkdown as renderProvenanceMarkdown,
  type RunProvenance,
} from "../../lib/runProvenance";
import type { PipelineReport } from "../../lib/reviewTypes";
import type { RunManifest } from "../../lib/artifactTypes";
import { reportStatusDisplay } from "../../lib/reportPresentation";

interface Props {
  onBack?: () => void;
  status: string;
  title: string;
  provenance: RunProvenance | null;
  report: PipelineReport | null;
  runManifest: RunManifest | null;
  runId?: string | null;
  markdown: string;
  pdfMarkdown: string;
  loadFullReport?: () => Promise<{ markdown: string; pdfMarkdown: string }>;
  extractedText?: string;
  exportEnabled?: boolean;
}
export default function ReportHeader({
  onBack,
  status,
  title,
  provenance,
  report,
  runManifest,
  runId,
  markdown,
  pdfMarkdown,
  loadFullReport,
  extractedText,
  exportEnabled = true,
}: Props) {
  const display = reportStatusDisplay(status, report?.quality);
  return (
    <PageHeader
      variant="workspace"
      title={title}
      context={
        <div className="min-w-0">
          {" "}
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
            <span
              className={`h-1.5 w-1.5 rounded-full ${
                display.tone === "good"
                  ? "bg-success"
                  : display.tone === "caution"
                    ? "bg-warning"
                    : display.tone === "stopped"
                      ? "bg-gray-400"
                      : "bg-danger"
              }`}
            />
            <span className="text-ui-meta font-semibold text-ink">
              {display.heading}
            </span>
            {display.notes.length > 0 && (
              <span className="min-w-0 break-words text-ui-meta text-ink-muted">
                {display.notes.join(" · ")}
              </span>
            )}
          </div>
          <p className="mt-1 truncate text-ui-meta text-ink-muted">
            {provenance ? (
              <>
                {provenance.workflow}
                <span className="mx-1.5 text-gray-300 dark:text-gray-700">
                  ·
                </span>
                <span title={provenance.provider_summary}>
                  {provenance.provider_summary}
                </span>
                <span className="mx-1.5 text-gray-300 dark:text-gray-700">
                  ·
                </span>
                <span title={provenance.model_summary}>
                  {provenance.model_summary}
                </span>
                <span className="mx-1.5 text-gray-300 dark:text-gray-700">
                  ·
                </span>
                {formatRunDuration(provenance.duration_secs)}
              </>
            ) : (
              "Report details unavailable · saved outputs are still accessible"
            )}
          </p>
        </div>
      }
      action={
        <>
          {" "}
          {onBack && (
            <IconButton label="Back to history" onClick={onBack}>
              <Icon name="chevron-left" />
            </IconButton>
          )}
          {report && provenance && (
            <>
              {runManifest?.input_path && (
                <button
                  type="button"
                  title="Chain this review into an automation — for example, address the findings and review again"
                  onClick={() =>
                    void router.navigate({
                      page: "tasks",
                      automatePath: runManifest.input_path,
                    })
                  }
                  className="ui-button ui-button--sm"
                >
                  Automate follow-up
                </button>
              )}
              {exportEnabled ? (
                <ExportControls
                  runId={runId}
                  markdown={markdown}
                  pdfMarkdown={pdfMarkdown}
                  loadFullReport={loadFullReport}
                  provenanceMarkdown={renderProvenanceMarkdown(provenance)}
                  report={report}
                  extractedText={extractedText}
                  inputPath={runManifest?.input_path}
                />
              ) : (
                <button
                  type="button"
                  disabled
                  className="ui-button ui-button--sm"
                  title="Export is available in your own reviews."
                >
                  Export (example only)
                </button>
              )}
            </>
          )}
        </>
      }
    />
  );
}
