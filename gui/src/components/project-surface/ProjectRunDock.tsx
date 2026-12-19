import { useEffect, useId, useState } from "react";
import { executionClient } from "../../lib/workbench/executionClient";
import type { ResearchExecution } from "../../lib/workbench/executionTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { appEvents } from "../../lib/appEvents";

import usePersistentPanelWidth from "../../hooks/usePersistentPanelWidth";
import { Button, IconButton, Notice, Select, Tooltip } from "../../ui";
import { Icon } from "../../ui/icons";
import { dateTimeLabel } from "../../lib/time";
import ResizeHandle from "../ResizeHandle";
import JobLog, { failureReasons } from "../research-studio/JobLog";
import ExecutionEvidence from "../research-panel/ExecutionEvidence";
import { plainLabel } from "../research-panel/format";
import RunInspection from "./RunInspection";

const running = (run: ResearchExecution) =>
  ["queued", "running"].includes(run.outcome);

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
    // While the selected run is active, read only that run; reload the list,
    // which also feeds the related-runs menu, once it ends or disappears.
    const follow = async () => {
      if (document.visibilityState !== "hidden") {
        try {
          const current = await executionClient.executionSummary(
            workspaceId,
            selected,
          );
          if (!live) return;
          if (!current || !running(current)) return void load();
          setRuns((all) =>
            all.map((item) => (item.id === current.id ? current : item)),
          );
        } catch (cause) {
          if (!live) return;
          setError(workbenchErrorMessage(cause));
          return;
        }
      }
      timer = setTimeout(() => void follow(), 1000);
    };
    const load = async () => {
      try {
        const next = await executionClient.listExecutions(workspaceId);
        if (!live) return;
        setRuns(next);
        setError(
          next.some((run) => run.id === selected)
            ? ""
            : "This run is no longer available.",
        );
        if (!next.some((run) => run.id === selected && running(run))) return;
      } catch (cause) {
        if (!live) return;
        setError(workbenchErrorMessage(cause));
        return;
      }
      timer = setTimeout(() => void follow(), 1000);
    };
    void load();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [workspaceId, selected, active, refresh]);
  const run = runs.find((item) => item.id === selected);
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
  const problem = error
    ? { lead: "Couldn't load this run.", detail: error }
    : logError
      ? { lead: "Couldn't load the run's output.", detail: logError }
      : null;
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
        <Tooltip label={`Open ${path}`}>
          <button
            type="button"
            className="min-w-0 truncate text-ink-muted hover:underline"
            onClick={() =>
              appEvents.emit("open-file", { workspaceId, location: { path } })
            }
          >
            {path}
          </button>
        </Tooltip>
        <span role="status" className="shrink-0 text-ink-muted">
          {run ? plainLabel(run.outcome) : "Loading run…"}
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
        {problem && (
          <Notice
            tone="error"
            role="alert"
            title={problem.lead}
            action={
              <Button size="sm" onClick={retry}>
                Retry
              </Button>
            }
          >
            {problem.detail}
          </Notice>
        )}
        {run && (
          <>
            {run.outcome === "failed" &&
              (failureReasons(run).length > 0 ? (
                <Notice
                  tone="error"
                  title="The command ended normally, but Pipeline’s checks failed."
                >
                  <ul className="list-disc pl-4">
                    {failureReasons(run).map((reason) => (
                      <li key={reason}>{reason}</li>
                    ))}
                  </ul>
                </Notice>
              ) : (
                <Notice tone="error">
                  Run failed. Open Errors and warnings for details.
                </Notice>
              ))}
            {related.length > 1 && (
              <Select
                size="sm"
                label="Run to inspect"
                className="max-w-full"
                value={selected}
                onChange={(value) => {
                  setSelected(value);
                  setLogError("");
                }}
                options={related.map((item, index) => ({
                  value: item.id,
                  label: `Run ${related.length - index} · ${dateTimeLabel(item.createdAt)} · ${plainLabel(item.outcome)}`,
                }))}
              />
            )}
            {run.validation.importedFrom != null && (
              <p>Imported run; this command did not run on this computer.</p>
            )}
            {expanded && active && !running(run) && (
              <RunInspection
                key={selected + refresh}
                workspaceId={workspaceId}
                path={path}
                related={related}
                run={run}
              />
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
