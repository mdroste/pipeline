import type { DepsReport } from "../../lib/settingsTypes";
import { Badge, Button } from "../../ui";
import { Icon, type IconName } from "../../ui/icons";
import {
  connectionRows,
  foundToolNames,
  fullParserInstalled,
  pdfMethodStatus,
  readyConnections,
  type Tone,
} from "./guide";
import type { GuideStatus } from "./useGuideStatus";

interface SummaryRow {
  label: string;
  status: string;
  tone: Tone;
  /** The guide step that changes it. */
  step: number;
  action: "Change" | "Set up";
}

/** The guide's last step: what is ready, then the two examples. */
export default function FinishStep({
  dependencies,
  dependenciesLoading,
  status,
  onStepChange,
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
  onOpenExampleReview: () => void;
  onOpenExampleProject: () => void;
  onNewReview: () => void;
  onNewProject: () => void;
  headingId: string;
}) {
  const connections = connectionRows({
    dependencies,
    dependenciesLoading,
    account: status.account,
    accountError: status.accountError,
    apiCheck: status.apiCheck,
    settings: status.settings,
  });
  const ready = readyConnections(connections);
  const pdf = pdfMethodStatus({
    settings: status.settings,
    parserInstalled:
      status.parserInstalled ?? fullParserInstalled(dependencies),
  });
  const { report, detecting } = status.tools;
  const tools = report
    ? foundToolNames(report.tools.map((tool) => tool.kind))
    : [];

  const rows: SummaryRow[] = [
    ready.length
      ? {
          label: "Models",
          status: ready.join(", "),
          tone: "ok",
          step: 0,
          action: "Change",
        }
      : {
          label: "Models",
          status: status.apiCheck?.failed.length
            ? "API connection check failed"
            : connections.some(
                  (row) => row.id === "api" && row.tone === "attention",
                )
              ? "API key saved · connection unverified"
              : connections.some((row) => row.status === "Checking…")
                ? "Checking…"
                : "None connected yet",
          tone: "attention",
          step: 0,
          action: "Set up",
        },
    {
      label: "Reading PDFs",
      status: pdf.checking ? "Checking…" : `With ${pdf.method}`,
      tone: pdf.tone,
      step: 1,
      action: pdf.tone === "ok" ? "Change" : "Set up",
    },
    {
      label: "Project tools",
      status: report
        ? tools.length
          ? `Found ${tools.join(", ")}`
          : "None found"
        : detecting
          ? "Checking…"
          : "Not checked",
      tone: tools.length ? "ok" : "idle",
      step: 2,
      action: report ? "Change" : "Set up",
    },
  ];

  const examples: {
    title: string;
    description: string;
    icon: IconName;
    onClick: () => void;
  }[] = [
    {
      title: "See an example review",
      description:
        "A finished review of an invented paper. Check the evidence for each comment and see what each reviewer wrote.",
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
          Try it out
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
        {rows.map((row) => (
          <li key={row.label} className="flex items-center gap-3 px-3 py-2">
            <span aria-hidden="true">
              <Badge kind={row.tone} label="" />
            </span>
            <p className="min-w-0 flex-1 text-ui-label">
              <span className="font-medium">{row.label}</span>
              <span className="text-ink-muted"> · {row.status}</span>
            </p>
            <Button
              variant="link"
              aria-label={`${row.action} ${row.label}`}
              onClick={() => onStepChange(row.step)}
            >
              {row.action}
            </Button>
          </li>
        ))}
      </ul>

      <div className="grid gap-3 sm:grid-cols-2">
        {examples.map((example) => (
          <button
            key={example.title}
            type="button"
            onClick={example.onClick}
            className="flex flex-col gap-2 rounded-xl border border-line p-4 text-left hover:bg-sunken focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
          >
            <span className="flex items-center gap-2 font-medium">
              <Icon name={example.icon} className="h-4 w-4 text-ink-muted" />
              {example.title}
            </span>
            <span className="text-ui-label text-ink-muted">
              {example.description}
            </span>
          </button>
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
