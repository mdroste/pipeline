import type { DetectedToolchain } from "../../lib/workbench/toolchains";
import { Badge, Button } from "../../ui";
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
    <li className="flex items-start gap-3 rounded-ui-md border border-line px-3 py-2">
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
 * The research programs projects can run, and which of them this computer
 * has: the details behind the guide's Research tools row. Detection is
 * read-only: it installs nothing and does not start Stata or MATLAB. The
 * guide starts it when its last step opens.
 */
export default function ToolsDetails({
  status: {
    tools: { report, detecting },
    detectTools,
  },
}: {
  status: GuideStatus;
}) {
  const found = report?.tools ?? [];
  const missing = TOOL_ORDER.filter(
    (kind) => !found.some((tool) => tool.kind === kind),
  ).map((kind) => TOOL_NOTES[kind].name);
  return (
    <div className="space-y-3">
      <p className="text-ui-meta text-ink-muted">
        In a project, Pipeline can build your paper and run your analysis with
        the programs already on this computer, and record the versions each run
        used. It doesn’t install them.
      </p>
      {report && (
        <div className="space-y-3">
          {found.length > 0 && (
            <ul aria-label="Research tools" className="space-y-2">
              {TOOL_ORDER.flatMap((kind) =>
                found
                  .filter((tool) => tool.kind === kind)
                  .map((tool) => (
                    <ToolRow key={`${tool.kind}:${tool.path}`} tool={tool} />
                  )),
              )}
            </ul>
          )}
          <p className="text-ui-meta text-ink-muted">
            {missing.length > 0 && (
              <>
                {found.length ? "Not found" : "No research tools found"}:{" "}
                {missing.join(", ")}.{" "}
              </>
            )}
            You can still use a program Pipeline didn’t find: enter its path
            when you set up a run in a project.
          </p>
          <p className="text-ui-meta text-ink-muted">{report.boundary}</p>
        </div>
      )}
      <Button size="sm" disabled={detecting} onClick={detectTools}>
        {detecting ? "Checking this computer…" : "Check again"}
      </Button>
    </div>
  );
}
