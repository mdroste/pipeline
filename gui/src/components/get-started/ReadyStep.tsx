import { useEffect, useState, type ReactNode } from "react";
import type { DepsReport } from "../../lib/settingsTypes";
import { Badge, Button, Notice } from "../../ui";
import { Icon, type IconName } from "../../ui/icons";
import EnginesPanel from "../EnginesPanel";
import ReportIssueLink from "../ReportIssueLink";
import {
  bundledPdfTools,
  connectionRows,
  foundToolNames,
  fullParserInstalled,
  pdfMethodStatus,
  readyConnections,
  type Tone,
} from "./guide";
import ToolsDetails from "./ToolsDetails";
import type { GuideStatus } from "./useGuideStatus";

/** One quiet status row: what it is, where it stands, and one action. The
 * status is written out, so the dot beside it is decoration. */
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
      <div className="flex flex-wrap items-start gap-x-3 gap-y-1">
        <span aria-hidden="true" className="mt-1.5">
          <Badge kind={tone} label="" />
        </span>
        <div className="min-w-[12rem] flex-1 text-ui-label">
          <p>
            <span className="font-medium">{label}</span>
            <span className="text-ink-muted"> · {status}</span>
          </p>
          {detail && <p className="text-ui-meta text-ink-muted">{detail}</p>}
        </div>
        {action}
      </div>
      {children && <div className="mt-3">{children}</div>}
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
  dependencies,
  dependenciesLoading,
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
  dependencies: DepsReport | null;
  dependenciesLoading: boolean;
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
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const connections = connectionRows({
    dependencies,
    dependenciesLoading,
    account: status.account,
    accountError: status.accountError,
    apiCheck: status.apiCheck,
    settings: status.settings,
  });
  const ready = readyConnections(connections);
  const parserInstalled =
    status.parserInstalled ?? fullParserInstalled(dependencies);
  const pdf = pdfMethodStatus({ settings: status.settings, parserInstalled });
  const tools = report
    ? foundToolNames(report.tools.map((tool) => tool.kind))
    : [];

  const modelStatus = ready.length
    ? ready.join(", ")
    : status.apiCheck?.failed.length
      ? "API connection check failed"
      : connections.some(
            (row) => row.id === "api" && row.state === "not-checked",
          )
        ? "API key saved · connection unverified"
        : connections.some((row) => row.state === "checking")
          ? "Checking…"
          : "None connected yet";

  const examples: {
    title: string;
    description: string;
    icon: IconName;
    onClick: () => void;
  }[] = [
    {
      title: "See an example review",
      description:
        "No model needed. Follow a sample review from setup to the report and check a finding against the paper.",
      icon: "review",
      onClick: onOpenExampleReview,
    },
    {
      title: "Explore an example project",
      description:
        "A guided walk through a sample project's files, notes, and action items. Your changes are discarded when you close it.",
      icon: "project",
      onClick: onOpenExampleProject,
    },
  ];

  return (
    <section aria-labelledby={headingId} className="space-y-5">
      <div>
        <h3
          id={headingId}
          tabIndex={-1}
          className="text-ui-body font-semibold outline-none"
        >
          You’re ready
        </h3>
        <p className="mt-1 text-ui-label text-ink-muted">
          {ready.length
            ? "Pipeline is set up. Start with an example to see what it does."
            : "Both examples run without a model connection, so you can try them now."}
        </p>
      </div>

      <ul
        aria-label="Setup summary"
        className="divide-y divide-line rounded-ui-md border border-line"
      >
        <StatusRow
          label="Model"
          tone={ready.length ? "ok" : "attention"}
          status={modelStatus}
          action={
            <Button
              variant="link"
              aria-label={ready.length ? "Change model" : "Connect a model"}
              onClick={() => onStepChange(0)}
            >
              {ready.length ? "Change" : "Connect"}
            </Button>
          }
        />
        <StatusRow
          label="Reading PDFs"
          tone={pdf.tone}
          status={pdf.checking ? "Checking…" : `With ${pdf.method}`}
          detail={pdf.checking ? undefined : pdf.detail}
          action={
            <Button variant="link" onClick={onOpenPdfSettings}>
              PDF settings
            </Button>
          }
        >
          {bundledPdfTools(dependencies) === "missing" && (
            <Notice tone="error" role="alert" className="mb-3">
              Pipeline’s bundled PDF tools are missing, so no method can read
              PDFs. Reinstall Pipeline.
            </Notice>
          )}
          {parserInstalled !== true && (
            <EnginesPanel
              allowUninstall={false}
              onSystemChange={onCheckDependencies}
              onEngineStatusChange={status.onEngineStatusChange}
            />
          )}
        </StatusRow>
        <StatusRow
          label="Research tools"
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
              aria-label="Research tools details"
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
        <Button variant="link" onClick={onNewReview}>
          New review
        </Button>{" "}
        ·{" "}
        <Button variant="link" onClick={onNewProject}>
          New project
        </Button>
      </p>
    </section>
  );
}
