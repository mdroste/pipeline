import { useEffect, useState, type ReactNode } from "react";
import { Badge, Button, Notice } from "../../ui";
import { Icon, type IconName } from "../../ui/icons";
import EnginesPanel from "../EnginesPanel";
import ReportIssueLink from "../ReportIssueLink";
import { foundToolNames, type setupSummary, type Tone } from "./guide";
import ToolsDetails from "./ToolsDetails";
import type { GuideStatus } from "./useGuideStatus";

/** One quiet status row: what it is, where it stands, and one action. The
 * status is written out, so the dot beside it is decoration. The dot and the
 * action sit on the row's first line, and the action's button (taller than
 * that line) never adds height to the row. */
function StatusRow({
  label,
  tone,
  status,
  detail,
  action,
  children,
}: {
  label: string;
  tone: Tone;
  status: string;
  detail?: string;
  action?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <li className="px-3 py-2.5">
      <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
        <span
          aria-hidden="true"
          className="flex h-[1lh] items-center self-start text-ui-label"
        >
          <Badge kind={tone} label="" />
        </span>
        <div className="min-w-[12rem] flex-1 text-ui-label">
          <p>
            <span className="font-medium">{label}</span>
            <span className="text-ink-muted"> · {status}</span>
          </p>
          {detail && <p className="text-ui-meta text-ink-muted">{detail}</p>}
        </div>
        {action && <div className="-my-2">{action}</div>}
      </div>
      <div className="mt-3 empty:hidden">{children}</div>
    </li>
  );
}

/**
 * The guide's last step: what is ready (model, PDF reading, research tools),
 * each with its own action in place, then the two examples that need no
 * setup. The Full Parser installs here and keeps installing in the
 * background after the guide closes.
 */
export default function ReadyStep({
  summary,
  status,
  onStepChange,
  onCheckDependencies,
  onOpenPdfSettings,
  onOpenExampleReview,
  onOpenExampleProject,
  onNewReview,
  onNewProject,
  headingId,
}: {
  summary: ReturnType<typeof setupSummary>;
  status: GuideStatus;
  onStepChange: (step: number) => void;
  onCheckDependencies: () => void;
  onOpenPdfSettings: () => void;
  onOpenExampleReview: () => void;
  onOpenExampleProject: () => void;
  onNewReview: () => void;
  onNewProject: () => void;
  headingId: string;
}) {
  const [toolsOpen, setToolsOpen] = useState(false);
  const { report, detecting, error } = status.tools;
  // Look once when the step first opens; Check again repeats it.
  useEffect(() => {
    if (!report && !detecting && !error) status.detectTools();
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const { model, pdf, missingTools, parserInstalled } = summary;
  const connected = model.tone === "ok";
  const tools = report
    ? foundToolNames(report.tools.map((tool) => tool.kind))
    : [];

  const examples: {
    title: string;
    description: string;
    icon: IconName;
    onClick: () => void;
  }[] = [
    {
      title: "See an example review",
      description: "Follow a sample review from setup to its report.",
      icon: "review",
      onClick: onOpenExampleReview,
    },
    {
      title: "Explore an example project",
      description: "Tour a sample project's files, notes, and action items.",
      icon: "project",
      onClick: onOpenExampleProject,
    },
  ];

  return (
    <section
      aria-labelledby={headingId}
      className="relative flex flex-col gap-5"
    >
      {/* The step's pill names it on screen; this takes focus on arrival. */}
      <h3 id={headingId} tabIndex={-1} className="sr-only">
        Setup summary
      </h3>

      <ul
        aria-label="Setup summary"
        className="divide-y divide-line rounded-ui-md border border-line"
      >
        <StatusRow
          label="Model access"
          {...model}
          action={
            <Button
              variant="link"
              aria-label={connected ? "Change model" : "Connect a model"}
              onClick={() => onStepChange(0)}
            >
              {connected ? "Change" : "Connect a model"}
            </Button>
          }
        />
        <StatusRow
          label="PDF reading"
          {...pdf}
          action={
            <Button variant="link" onClick={onOpenPdfSettings}>
              PDF settings
            </Button>
          }
        >
          {missingTools && (
            <Notice tone="error" role="alert" className="mb-3">
              Pipeline’s bundled PDF tools are missing, so no method can read
              PDFs. Reinstall Pipeline.
            </Notice>
          )}
          {!missingTools && parserInstalled !== true && (
            <EnginesPanel
              allowUninstall={false}
              onSystemChange={onCheckDependencies}
              onEngineStatusChange={status.onEngineStatusChange}
            />
          )}
        </StatusRow>
        <StatusRow
          label="Optional tools"
          tone={tools.length ? "ok" : "idle"}
          status={
            report
              ? tools.length
                ? `Found ${tools.join(", ")}`
                : "None found"
              : detecting
                ? "Checking…"
                : error
                  ? "Couldn’t check"
                  : "Not checked"
          }
          action={
            <Button
              variant="link"
              aria-expanded={toolsOpen}
              aria-label="Optional tools details"
              onClick={() => setToolsOpen((open) => !open)}
            >
              {toolsOpen ? "Hide details" : "Details"}
            </Button>
          }
        >
          {error && (
            <Notice
              tone="error"
              role="alert"
              action={
                <Button
                  size="sm"
                  disabled={detecting}
                  onClick={status.detectTools}
                >
                  Retry
                </Button>
              }
            >
              Couldn’t look for research tools: {error}
              <ReportIssueLink />
            </Notice>
          )}
          {toolsOpen && <ToolsDetails status={status} />}
        </StatusRow>
      </ul>

      {model.tone === "attention" && (
        <p className="text-ui-label text-ink-muted">
          Both examples run without a model.
        </p>
      )}
      <div className="grid gap-3 sm:grid-cols-2">
        {examples.map((example) => (
          <Button
            key={example.title}
            align="start"
            onClick={example.onClick}
            className="h-auto flex-col items-start gap-2 rounded-ui-md border-line p-4 font-normal"
          >
            <span className="flex items-center gap-2 font-medium">
              <Icon name={example.icon} className="h-4 w-4 text-ink-muted" />
              {example.title}
            </span>
            <span className="text-ui-label text-ink-muted">
              {example.description}
            </span>
          </Button>
        ))}
      </div>

      <p className="text-ui-label text-ink-muted">
        Or start on your own work:{" "}
        <Button variant="link" className="align-baseline" onClick={onNewReview}>
          New review
        </Button>{" "}
        ·{" "}
        <Button
          variant="link"
          className="align-baseline"
          onClick={onNewProject}
        >
          New project
        </Button>
      </p>
    </section>
  );
}
