import { useEffect } from "react";
import type { DetectedToolchain } from "../../lib/workbench/toolchains";
import { Badge, Button } from "../../ui";
import ReportIssueLink from "../ReportIssueLink";
import { TOOL_NOTES, TOOL_ORDER, type Tone } from "./guide";
import type { GuideStatus } from "./useGuideStatus";

function Row({
  tone,
  status,
  name,
  detail,
  path,
}: {
  tone: Tone;
  status: string;
  name: string;
  detail: string;
  path?: string;
}) {
  return (
    <li className="flex items-start gap-3 rounded-ui-md border border-line px-3 py-2.5">
      <span aria-hidden="true" className="mt-2">
        <Badge kind={tone} label="" />
      </span>
      <div className="min-w-0 flex-1">
        <p className="text-ui-label">
          <span className="font-medium">{name}</span>
          <span className="text-ink-muted"> · {status}</span>
        </p>
        <p className="text-ui-meta text-ink-muted">{detail}</p>
        {path && (
          <p className="mt-0.5 break-all font-mono text-ui-meta text-ink-muted">
            {path}
          </p>
        )}
      </div>
    </li>
  );
}

function ToolRow({ tool }: { tool: DetectedToolchain }) {
  const note = TOOL_NOTES[tool.kind];
  return (
    <Row
      tone="ok"
      name={tool.label || note.name}
      status={tool.version ? `Found · ${tool.version}` : "Found"}
      detail={[note.use, tool.note].filter(Boolean).join(" ")}
      path={tool.path}
    />
  );
}

/**
 * Lists the research programs projects can run, and which of them this
 * computer has. Detection is read-only: it installs nothing and does not start
 * Stata or MATLAB.
 */
export default function ToolsStep({
  status: {
    tools: { report, detecting, error },
    detectTools,
  },
  headingId,
}: {
  status: GuideStatus;
  headingId: string;
}) {
  // Look once when the step first opens; Check again repeats it.
  useEffect(() => {
    if (!report && !detecting && !error) detectTools();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const found = report?.tools ?? [];
  const missing = TOOL_ORDER.filter(
    (kind) => !found.some((tool) => tool.kind === kind),
  ).map((kind) => TOOL_NOTES[kind].name);
  return (
    <section aria-labelledby={headingId} className="space-y-4">
      <div>
        <h3
          id={headingId}
          tabIndex={-1}
          className="text-ui-body font-semibold outline-none"
        >
          Tools for your projects
        </h3>
        <p className="mt-1 text-ui-label text-ink-muted">
          In a project, Pipeline can build your paper and run your analysis with
          the programs already on this computer, and record the versions each
          run used. It doesn't install them.
        </p>
      </div>

      {error && (
        <p role="alert" className="text-ui-label text-danger">
          The check did not finish: {error}
          <ReportIssueLink />
        </p>
      )}

      <div aria-live="polite" aria-busy={detecting || undefined}>
        {detecting && !report ? (
          <p role="status" className="text-ui-label text-ink-muted">
            Looking for research tools on this computer…
          </p>
        ) : (
          report && (
            <div className="space-y-3">
              {found.length > 0 && (
                <ul aria-label="Research tools" className="space-y-2">
                  {TOOL_ORDER.flatMap((kind) =>
                    found
                      .filter((tool) => tool.kind === kind)
                      .map((tool) => (
                        <ToolRow
                          key={`${tool.kind}:${tool.path}`}
                          tool={tool}
                        />
                      )),
                  )}
                </ul>
              )}
              <p className="text-ui-label text-ink-muted">
                {missing.length > 0 && (
                  <>
                    {found.length ? "Not found" : "No research tools found"}:{" "}
                    {missing.join(", ")}.{" "}
                  </>
                )}
                You can still use a program Pipeline didn't find: enter its path
                when you set up a run in a project.
              </p>
            </div>
          )
        )}
      </div>

      {report && (
        <p className="text-ui-meta text-ink-muted">{report.boundary}</p>
      )}

      {(report || error) && (
        <Button disabled={detecting} onClick={detectTools}>
          {detecting ? "Checking this computer…" : "Check again"}
        </Button>
      )}
    </section>
  );
}
