import Fold from "../ui/Fold";
import { Icon } from "../ui/icons";
import Progress from "../ui/Progress";
import Spinner from "../ui/Spinner";
import Well from "../ui/Well";
import { useCallback, useEffect, useRef } from "react";
import type { EngineDownloadProgress } from "../lib/engineTypes";
import { formatBytes } from "../lib/format";

export type PhaseStatus = "running" | "done" | "failed";

const PHASES: { id: string; label: string; activity: string }[] = [
  {
    id: "recognition",
    label: "OCR model",
    activity: "Installing the OCR model…",
  },
  { id: "runtime", label: "Python", activity: "Preparing Python…" },
  { id: "packages", label: "Packages", activity: "Installing packages…" },
  {
    id: "models",
    label: "Layout model",
    activity: "Installing the layout model…",
  },
];

const GPU_PHASES: typeof PHASES = [
  {
    id: "gpu",
    label: "Graphics card support",
    activity: "Setting up graphics card support…",
  },
];

function formatTimeLeft(seconds: number): string {
  if (seconds < 60) return "less than a minute left";
  const minutes = Math.ceil(seconds / 60);
  if (minutes < 60) return `about ${minutes} min left`;
  const remainder = minutes % 60;
  const hours = `about ${Math.floor(minutes / 60)} hr`;
  return remainder ? `${hours} ${remainder} min left` : `${hours} left`;
}

function transferSummary(download: EngineDownloadProgress): string {
  const { received_bytes, total_bytes, bytes_per_second } = download;
  const size = total_bytes
    ? `${formatBytes(received_bytes)} of ${formatBytes(total_bytes)}`
    : formatBytes(received_bytes);
  if (bytes_per_second <= 0) return size;
  const parts = [size, `${formatBytes(bytes_per_second)}/s`];
  if (total_bytes && total_bytes > received_bytes) {
    parts.push(
      formatTimeLeft((total_bytes - received_bytes) / bytes_per_second),
    );
  }
  return parts.join(" · ");
}

function StepIcon({ status }: { status: PhaseStatus | undefined }) {
  if (status === "done" || status === "failed") {
    return (
      <Icon
        size="sm"
        name={status === "done" ? "check" : "close"}
        className={`${status === "done" ? "text-success" : "text-danger"}`}
      />
    );
  }
  return (
    <span
      aria-hidden="true"
      className="h-3.5 w-3.5 rounded-full border-2 border-line-strong"
    />
  );
}

/**
 * Installation progress for a managed engine: the steps, the current transfer,
 * and the installer's log behind a disclosure.
 */
export default function EngineInstallStatus({
  active,
  phases,
  download,
  logLines,
}: {
  active: boolean;
  phases: Record<string, PhaseStatus>;
  download: EngineDownloadProgress | null;
  logLines: string[];
}) {
  const logRef = useRef<HTMLPreElement>(null);
  const followLog = useCallback(() => {
    if (logRef.current) logRef.current.scrollTop = logRef.current.scrollHeight;
  }, []);
  useEffect(followLog, [followLog, logLines]);

  const parserPhases = PHASES.some(({ id }) => phases[id]);
  const steps = phases.gpu
    ? parserPhases
      ? [...PHASES, ...GPU_PHASES]
      : GPU_PHASES
    : PHASES;
  const running = steps.find((phase) => phases[phase.id] === "running");
  const percent =
    download?.total_bytes && download.total_bytes > 0
      ? Math.min(
          100,
          Math.floor((download.received_bytes / download.total_bytes) * 100),
        )
      : null;
  const activity = download
    ? `Downloading ${download.label}`
    : (running?.activity ?? "Preparing the installation…");

  return (
    <Well className="space-y-3">
      <ol className="flex flex-wrap gap-x-4 gap-y-1.5">
        {steps.map((phase) => {
          const status = phases[phase.id];
          const shown = status === "running" && !active ? undefined : status;
          return (
            <li
              key={phase.id}
              aria-current={shown === "running" ? "step" : undefined}
              className={`flex items-center gap-1.5 text-ui-meta ${
                shown === "failed"
                  ? "font-medium text-danger"
                  : "text-ink-muted"
              }`}
            >
              {shown === "running" ? (
                <Spinner inline delay={0} label={phase.label} />
              ) : (
                <>
                  <StepIcon status={shown} />
                  {phase.label}
                </>
              )}
            </li>
          );
        })}
      </ol>

      {active && (
        <div className="space-y-1.5">
          <div className="flex items-baseline justify-between gap-3 text-ui-meta">
            <span className="min-w-0 truncate font-medium text-ink">
              {activity}
            </span>
            {percent !== null && (
              <span className="shrink-0 tabular-nums text-ink-muted">
                {percent}%
              </span>
            )}
          </div>
          <Progress
            label={activity}
            value={percent}
            tone={download?.retrying ? "attention" : "running"}
          />
          {download && (
            <p
              className={`text-ui-meta tabular-nums ${
                download.retrying ? "text-warning" : "text-ink-muted"
              }`}
            >
              {download.retrying
                ? `Connection interrupted. Reconnecting and continuing from ${formatBytes(download.received_bytes)}.`
                : transferSummary(download)}
            </p>
          )}
        </div>
      )}

      {logLines.length > 0 && (
        <Fold variant="quiet" title="Show details" onToggle={followLog}>
          <pre
            ref={logRef}
            className="max-h-40 overflow-y-auto whitespace-pre-wrap break-words font-mono text-ui-meta text-ink-muted"
          >
            {logLines.join("\n")}
          </pre>
        </Fold>
      )}
    </Well>
  );
}
