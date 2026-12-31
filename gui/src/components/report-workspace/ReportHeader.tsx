import { useEffect, useRef, useState } from "react";
import Badge, { type StatusTone } from "../../ui/Badge";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import { Menu } from "../../ui/Menu";
import PageHeader from "../../ui/PageHeader";
import Tooltip from "../../ui/Tooltip";
import ExportControls from "../ExportControls";
import { router } from "../../lib/router";
import {
  provenanceMarkdown as renderProvenanceMarkdown,
  type RunProvenance,
} from "../../lib/runProvenance";
import type { Issue } from "../../lib/issues";
import type { PipelineReport } from "../../lib/reviewTypes";
import type { RunManifest } from "../../lib/artifactTypes";
import { reportStatusDisplay } from "../../lib/reportPresentation";
import { workspaceClient } from "../../lib/workbench/workspaceClient";
import ApplyEdits from "./ApplyEdits";
import ReportAttention, {
  type ReportAttentionNotices,
} from "./ReportAttention";
import {
  AutomateItem,
  ReportRevisionsButton,
  useRevisionProject,
} from "./ReportRevisions";
import "./reportHeader.css";

interface Props {
  onBack?: () => void;
  /** The project the report was opened from, for the location trail. */
  projectId?: string;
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
  /** Opens Findings at the findings whose quotes need checking. */
  onQuotes?: () => void;
  /** The findings, for the header's export of them with the notes. */
  findings?: { issues: Issue[]; paperOrder: boolean } | null;
}

const TONE: Record<string, StatusTone> = {
  good: "ok",
  caution: "attention",
  stopped: "idle",
  bad: "error",
};

/** The project's name, once known; "Project" until then. */
function useProjectName(projectId?: string) {
  const [name, setName] = useState("Project");
  useEffect(() => {
    if (!projectId) return;
    let live = true;
    setName("Project");
    void workspaceClient
      .getWorkspace(projectId)
      .then((project) => {
        if (live) setName(project.name);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [projectId]);
  return name;
}

const TRAIL_LINK =
  "rounded-ui-xs text-ui-label text-ink-muted transition-colors hover:text-ink";

/**
 * Where the report sits: "<Project> › Reviews ›" when it was opened from a
 * project, "Review history ›" when opened from history, then its title.
 */
export function ReportLocation({
  projectId,
  onBack,
}: {
  projectId?: string;
  onBack?: () => void;
}) {
  const projectName = useProjectName(projectId);
  const separator = (
    <Icon size="sm" name="chevron-right" className="shrink-0 text-ink-muted" />
  );
  const project = (destination: "overview" | "reviews") =>
    void router.navigate({
      page: "workspace",
      projectId: projectId!,
      surface: "project",
      destination,
    });
  return (
    <nav
      aria-label="Location"
      className="flex max-w-full shrink-0 items-center gap-1.5"
    >
      {projectId ? (
        <>
          <Tooltip label={projectName}>
            <button
              type="button"
              className={`${TRAIL_LINK} min-w-0 max-w-48 truncate`}
              onClick={() => project("overview")}
            >
              {projectName}
            </button>
          </Tooltip>
          {separator}
          <button
            type="button"
            className={`${TRAIL_LINK} shrink-0`}
            onClick={() => project("reviews")}
          >
            Reviews
          </button>
        </>
      ) : (
        <button type="button" className={TRAIL_LINK} onClick={onBack}>
          Review history
        </button>
      )}
      {separator}
    </nav>
  );
}

/** One row: where the report came from, its title and status, what needs
 *  attention, and what to do with it. The date sits in the tab row. */
export default function ReportHeader({
  onBack,
  projectId,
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
  onQuotes,
  findings = null,
}: Props) {
  const display = reportStatusDisplay(status, report?.quality);
  const tone = TONE[display.tone] ?? "error";
  const moreAnchor = useRef<HTMLButtonElement>(null);
  const [moreOpen, setMoreOpen] = useState(false);
  // In a project, Automate follow-up is in the Revisions menu.
  const inRevisions = useRevisionProject() !== null;
  const inputPath = runManifest?.input_path;
  const edits = report?.products?.edits;
  const isWord = /\.docx?$/i.test(inputPath ?? "");
  const quotes =
    (report?.quality?.partially_verified_evidence ?? 0) +
    (report?.quality?.unverified_evidence ?? 0);
  return (
    <div className="report-header">
      <PageHeader
        variant="workspace"
        title={title}
        context={
          (projectId || onBack) && (
            <ReportLocation projectId={projectId} onBack={onBack} />
          )
        }
        action={
          <>
            <Badge
              kind={tone}
              label={display.heading}
              showLabel
              className="shrink-0 font-medium"
            />
            <ReportAttention
              attention={display.notes}
              notices={notices}
              onQuotes={quotes > 0 ? onQuotes : undefined}
            />
            {report && provenance && (
              <div className="ml-auto flex shrink-0 items-center gap-2">
                <ReportRevisionsButton automatePath={inputPath} />
                {exportEnabled && runId && edits && inputPath && !isWord && (
                  <ApplyEdits
                    runId={runId}
                    set={edits}
                    inputPath={inputPath}
                    projectId={projectId}
                    handoffId={runManifest?.input_identity?.review_handoff_id}
                  />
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
                    inputPath={inputPath}
                    findings={findings}
                  />
                ) : (
                  <Tooltip label="Export is available in your own reviews.">
                    {/* A disabled button gets no pointer events; its wrapper
                  carries the explanation. */}
                    <span tabIndex={0} className="inline-flex rounded-ui-sm">
                      <Button size="sm" disabled>
                        Export (example only)
                      </Button>
                    </span>
                  </Tooltip>
                )}
                {inputPath && !inRevisions && (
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
                      <AutomateItem path={inputPath} />
                    </Menu>
                  </>
                )}
              </div>
            )}
          </>
        }
      />
    </div>
  );
}
