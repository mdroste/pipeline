import { useEffect, useId, useState } from "react";
import { executionClient } from "../../lib/workbench/executionClient";
import type { ResearchExecution } from "../../lib/workbench/executionTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { appEvents } from "../../lib/appEvents";

import usePersistentPanelWidth from "../../hooks/usePersistentPanelWidth";
import { IconButton } from "../../ui";
import { Icon } from "../../ui/icons";
import ResizeHandle from "../ResizeHandle";
import JobLog from "../research-studio/JobLog";
import ExecutionEvidence from "../research-panel/ExecutionEvidence";
import { formatDate } from "./shared";

const running = (run: ResearchExecution) =>
  ["queued", "running"].includes(run.outcome);

// Only jump within the requested project file. A traceback may also
// contain dependencies with the same basename or paths outside the project.
function failedLine(run: ResearchExecution | undefined, path: string) {
  if (run?.outcome !== "failed" || !run.stderr) return;
  const normalize = (value: string) =>
    value.replaceAll("\\", "/").replace(/^\.\//, "");
  const relative = normalize(path);
  const full = normalize(run.cwd).replace(/\/$/, "") + "/" + relative;
  for (const row of run.stderr.split("\n")) {
    const match =
      row.match(/^\s*File "([^"]+)", line (\d+)/) ??
      row.match(/^\s*(.+?):(\d+)(?::|$)/);
    if (!match) continue;
    const file = normalize(match[1]);
    const line = Number(match[2]);
    if (
      (file === relative || file === full) &&
      Number.isSafeInteger(line) &&
      line > 0
    )
      return line;
  }
}

export default function ProjectRunDock({
  workspaceId,
  path,
  runId,
  request = 0,
  active,
  onClose,
}: {
  workspaceId: string;
  path: string;
  runId: string;
  request?: number;
  active: boolean;
  onClose: () => void;
}) {
  const id = useId();
  const [height, setHeight] = usePersistentPanelWidth(
    "pipeline.files.outputHeight",
    240,
    140,
    600,
  );
  const [expanded, setExpanded] = useState(true);
  const [selected, setSelected] = useState(runId);
  const [runs, setRuns] = useState<ResearchExecution[]>([]);
  const [error, setError] = useState("");
  const [logError, setLogError] = useState("");
  const [refresh, setRefresh] = useState(0);
  const [stopping, setStopping] = useState(false);
  useEffect(() => {
    setSelected(runId);
    setExpanded(true);
    setLogError("");
  }, [runId, path, request]);
  useEffect(() => {
    if (!active) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    const load = async () => {
      try {
        const next = await executionClient.listExecutions(workspaceId);
        if (!live) return;
        setRuns(next);
        setError(
          next.some((run) => run.id === selected)
            ? ""
            : "This run is unavailable. Refresh to try again.",
        );
        if (!next.some((run) => run.id === selected && running(run))) return;
      } catch (cause) {
        if (!live) return;
        setError(workbenchErrorMessage(cause));
        return;
      }
      timer = setTimeout(() => void load(), 1000);
    };
    void load();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [workspaceId, selected, active, refresh]);
  const run = runs.find((item) => item.id === selected);
  const line = failedLine(run, path);
  const related = run?.profileId
    ? runs
        .filter((item) => item.profileId === run.profileId)
        .sort((a, b) => b.createdAt.localeCompare(a.createdAt))
    : run
      ? [run]
      : [];
  const retry = () => {
    setLogError("");
    setRefresh((value) => value + 1);
  };
  const stop = async () => {
    setStopping(true);
    try {
      await executionClient.cancelExecution(selected);
      retry();
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
    } finally {
      setStopping(false);
    }
  };
  return (
    <section
      id={id}
      aria-label="Run output"
      className="relative flex shrink-0 flex-col border-t border-line bg-surface text-xs"
      style={{ height: expanded ? height : undefined, maxHeight: "60%" }}
    >
      {expanded && (
        <ResizeHandle
          label="Resize run output"
          edge="top"
          currentWidth={height}
          defaultWidth={240}
          min={140}
          max={600}
          minRemaining={180}
          controlsId={id}
          onResize={setHeight}
        />
      )}
      <header className="flex min-w-0 shrink-0 items-center gap-2 px-2 py-1">
        <button
          type="button"
          className="file-action shrink-0"
          aria-expanded={expanded}
          aria-controls={`${id}-body`}
          onClick={() => setExpanded(!expanded)}
        >
          {expanded ? "Collapse output" : "Expand output"}
        </button>
        <button
          type="button"
          className="min-w-0 truncate text-ink-muted hover:underline"
          title={`Open ${path}`}
          onClick={() =>
            appEvents.emit("open-file", { workspaceId, location: { path } })
          }
        >
          {path}
        </button>
        <span role="status" className="shrink-0 text-ink-muted">
          {run?.outcome.replaceAll("_", " ") ?? "Loading…"}
        </span>
        <div className="ml-auto flex shrink-0 items-center">
          {run && running(run) && (
            <button
              type="button"
              className="file-action"
              disabled={stopping}
              onClick={() => void stop()}
            >
              {stopping ? "Stopping…" : "Stop run"}
            </button>
          )}
          <button
            type="button"
            className="file-action"
            aria-label="Refresh run output"
            onClick={retry}
          >
            Refresh
          </button>
          <IconButton size="sm" label="Close run output" onClick={onClose}>
            <Icon name="close" />
          </IconButton>
        </div>
      </header>
      <div
        id={`${id}-body`}
        hidden={!expanded}
        className="min-h-0 flex-1 space-y-2 overflow-auto px-3 pb-3"
      >
        {(error || logError) && (
          <p role="alert">
            {error || logError}{" "}
            <button type="button" className="underline" onClick={retry}>
              Retry
            </button>
          </p>
        )}
        {run && (
          <>
            {run.outcome === "failed" && (
              <p className="text-danger">
                Run failed.{" "}
                {line && (
                  <button
                    type="button"
                    className="underline"
                    onClick={() =>
                      appEvents.emit("open-file", {
                        workspaceId,
                        location: { path, line },
                      })
                    }
                  >
                    Open {path} at line {line}
                  </button>
                )}{" "}
                Open Errors and warnings for details.
              </p>
            )}
            {related.length > 1 && (
              <select
                aria-label="Run to inspect"
                className="max-w-full rounded border border-line bg-surface px-2 py-1"
                value={selected}
                onChange={(event) => {
                  setSelected(event.target.value);
                  setLogError("");
                }}
              >
                {related.map((item) => (
                  <option key={item.id} value={item.id}>
                    {formatDate(item.createdAt)} ·{" "}
                    {item.outcome.replaceAll("_", " ")} · {item.id.slice(-6)}
                  </option>
                ))}
              </select>
            )}
            {run.validation.importedFrom != null && (
              <p>Imported run; this command did not run on this computer.</p>
            )}
            <JobLog
              key={`${selected}:${refresh}`}
              workspaceId={workspaceId}
              executionId={selected}
              job={undefined}
              execution={run}
              live={active && expanded}
              onError={setLogError}
            />
            <details>
              <summary className="cursor-pointer text-ink-muted">
                Command, inputs, and saved outputs
                {run.exitStatus !== null ? ` · exit ${run.exitStatus}` : ""}
              </summary>
              <pre className="overflow-auto select-text whitespace-pre-wrap py-2 [overflow-wrap:anywhere]">
                {JSON.stringify(run.command)}
                {"\n"}
                {run.cwd}
              </pre>
              <ExecutionEvidence
                key={selected}
                workspaceId={workspaceId}
                run={run}
              />
            </details>
          </>
        )}
      </div>
    </section>
  );
}
