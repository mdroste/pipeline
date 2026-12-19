import { useContext, useEffect, useState } from "react";
import type { ResearchExecution } from "../../lib/workbench/executionTypes";
import { executionClient } from "../../lib/workbench/executionClient";
import { workspaceFileAdapter } from "../../lib/fileWorkspaceClient";
import { scriptClient } from "../../lib/scriptClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { appEvents } from "../../lib/appEvents";
import { diagnostics, ScriptContext, type Issue } from "./scriptContext";
import Figures, { figures, outputs } from "./Figures";
import { Button, Notice } from "../../ui";

export function IssueLinks({
  workspaceId,
  path,
  items,
}: {
  workspaceId: string;
  path: string;
  items: Issue[];
}) {
  return items.length ? (
    <ul className="space-y-1">
      {items.map((issue) => (
        <li key={issue.line}>
          <button
            className="underline"
            onClick={() =>
              appEvents.emit("open-file", {
                workspaceId,
                location: { path, line: issue.line },
              })
            }
          >
            Open {path} at line {issue.line}
          </button>
          {" · "}
          <span
            className={
              issue.severity === "error" ? "text-danger" : "text-ink-muted"
            }
          >
            {issue.message}
          </span>
        </li>
      ))}
    </ul>
  ) : null;
}
export default function RunInspection({
  workspaceId,
  run,
  related,
  path,
}: {
  workspaceId: string;
  run: ResearchExecution;
  related: ResearchExecution[];
  path: string;
}) {
  const report = useContext(ScriptContext)?.report;
  const [issues, setIssues] = useState<Issue[]>([]);
  const [log, setLog] = useState("");
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const stata = run.adapter === "stata";
  const batch = stata
    ? outputs(run).find((f) => /\.log$/i.test(f.path))
    : undefined;
  useEffect(() => {
    let live = true;
    const inspect = async () => {
      let output = run.stderr ?? "";
      if (batch) {
        const bytes = await scriptClient.preview(
          workspaceId,
          run.id,
          batch.artifactId,
        );
        if (!live) return;
        output = new TextDecoder()
          .decode(Uint8Array.from(atob(bytes), (c) => c.charCodeAt(0)))
          .slice(-256 * 1024);
        setLog(output);
      } else if (
        run.stderr == null &&
        (run.adapter === "python" || run.outcome === "failed")
      ) {
        output =
          (await executionClient.executionOutput(workspaceId, run.id)).stderr ??
          "";
      }
      if (!live) return;
      const code = batch
        ? (
            await workspaceFileAdapter({ workspaceId })
              .readInline?.(path)
              .catch(() => undefined)
          )?.text
        : null;
      if (!live) return;
      const items = diagnostics(
        path,
        run.cwd,
        output,
        code ? { path, code, line: 1 } : undefined,
      );
      setIssues(items);
      report?.({ path, items });
    };
    void inspect().catch((e) => {
      if (live) setError(workbenchErrorMessage(e));
    });
    return () => {
      live = false;
      report?.(null);
    };
  }, [
    workspaceId,
    run.id,
    run.outcome,
    batch?.artifactId,
    path,
    attempt,
    report,
  ]);
  const list = figures(workspaceId, run);
  return (
    <>
      <IssueLinks workspaceId={workspaceId} path={path} items={issues} />
      {error && (
        <Notice
          tone="error"
          role="alert"
          title="Couldn't check the output for errors."
          action={
            <Button
              size="sm"
              onClick={() => {
                setError("");
                setAttempt((n) => n + 1);
              }}
            >
              Retry
            </Button>
          }
        >
          {error}
        </Notice>
      )}
      {batch && (
        <details open={run.outcome === "failed"}>
          <summary className="cursor-pointer">
            Stata batch log · {batch.path} (last 256k characters)
          </summary>
          <pre className="max-h-48 overflow-auto select-text whitespace-pre-wrap">
            {log}
          </pre>
        </details>
      )}
      {stata && !batch && (
        <p>
          No batch log was saved. Check the expected .log path and the output
          checks in the run setup.
        </p>
      )}
      <Figures
        items={list}
        history={related
          .filter((r) => r.id !== run.id)
          .flatMap((r) => figures(workspaceId, r))}
      />
      {Array.isArray(run.outputManifest?.notRetained) &&
        run.outputManifest.notRetained.map((item, i) => (
          <p key={i}>
            Output unavailable · {String(item?.path)} · {String(item?.reason)}
          </p>
        ))}
    </>
  );
}
