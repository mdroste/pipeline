import { useRef, useState } from "react";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import { Menu, MenuItem } from "../../ui/Menu";
import ExportControls from "../ExportControls";
import { router } from "../../lib/router";
import {
  provenanceMarkdown as renderProvenanceMarkdown,
  type RunProvenance,
} from "../../lib/runProvenance";
import type { PipelineReport } from "../../lib/reviewTypes";
import type { RunManifest } from "../../lib/artifactTypes";
import { reportStatusDisplay } from "../../lib/reportPresentation";
import ReportAttention, {
  type ReportAttentionNotices,
} from "./ReportAttention";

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
  /** Notices to open from the header; null when they show as a band instead. */
  notices?: ReportAttentionNotices | null;
}

const TONE: Record<string, { pill: string; dot: string }> = {
  good: { pill: "bg-success-soft text-success", dot: "bg-success" },
  caution: { pill: "bg-warning-soft text-warning", dot: "bg-warning" },
  stopped: { pill: "bg-sunken text-ink-muted", dot: "bg-gray-400" },
  bad: { pill: "bg-danger-soft text-danger", dot: "bg-danger" },
};

/** One row: where the report came from, its title and status, what needs
 *  attention, and what to do with it. Run details sit in the tab row. */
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
  notices = null,
}: Props) {
  const display = reportStatusDisplay(status, report?.quality);
  const tone = TONE[display.tone] ?? TONE.bad;
  const moreAnchor = useRef<HTMLButtonElement>(null);
  const [moreOpen, setMoreOpen] = useState(false);
  const automatePath = runManifest?.input_path;
  return (
    <header className="flex min-h-[52px] shrink-0 items-center gap-3 border-b border-line px-[var(--ui-page-gutter)] py-2">
      {onBack && (
        <>
          <button
            type="button"
            aria-label="Back to history"
            onClick={onBack}
            className="shrink-0 rounded-sm text-ui-label text-ink-muted transition-colors hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-gray-400"
          >
            History
          </button>
          <span aria-hidden="true" className="shrink-0 text-ink-muted">
            /
          </span>
        </>
      )}
      <h1
        title={title}
        className="min-w-0 shrink truncate text-[15px] font-semibold leading-6 text-ink"
      >
        {title}
      </h1>
      <span
        className={`inline-flex h-6 shrink-0 items-center gap-1.5 rounded-full px-2.5 text-ui-meta font-medium ${tone.pill}`}
      >
        <span className={`h-1.5 w-1.5 rounded-full ${tone.dot}`} />
        {display.heading}
      </span>
      <ReportAttention attention={display.notes} notices={notices} />
      {report && provenance && (
        <div className="ml-auto flex shrink-0 items-center gap-2">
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
          {automatePath && (
            <>
              <IconButton
                ref={moreAnchor}
                label="More report actions"
                size="sm"
                aria-haspopup="menu"
                aria-expanded={moreOpen}
                onClick={() => setMoreOpen((value) => !value)}
              >
                <Icon name="more" />
              </IconButton>
              <Menu
                open={moreOpen}
                onClose={() => setMoreOpen(false)}
                anchorRef={moreAnchor}
                label="More report actions"
              >
                <MenuItem
                  description="Chain this review into an automation, for example to address the findings and review again."
                  onSelect={() =>
                    void router.navigate({
                      page: "tasks",
                      automatePath,
                    })
                  }
                >
                  Automate follow-up
                </MenuItem>
              </Menu>
            </>
          )}
        </div>
      )}
    </header>
  );
}
