import { Fragment } from "react";
import { Button } from "../../ui";
import { TOOL_NAMES, TOOL_ORDER } from "./guide";
import type { GuideStatus } from "./useGuideStatus";

/**
 * The research programs projects can run that this computer has: the details
 * behind the guide's Research tools row. Detection is read-only: it installs
 * nothing and does not start Stata or MATLAB. The guide starts it when its
 * last step opens.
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
  ).map((kind) => TOOL_NAMES[kind]);
  return (
    <div className="space-y-2 pl-[1.125rem]">
      {found.length > 0 && (
        <ul aria-label="Research tools" className="space-y-1 text-ui-meta">
          {TOOL_ORDER.flatMap((kind) =>
            found
              .filter((tool) => tool.kind === kind)
              .map((tool) => (
                <li
                  key={`${tool.kind}:${tool.path}`}
                  className="grid items-baseline gap-x-3 sm:grid-cols-[13rem_minmax(0,1fr)]"
                >
                  <span>
                    {tool.label || TOOL_NAMES[tool.kind]}
                    {tool.version && (
                      <span className="text-ink-muted"> · {tool.version}</span>
                    )}
                  </span>
                  <span className="font-mono text-ink-muted [overflow-wrap:anywhere]">
                    {/* A long path wraps after a separator, not inside a name. */}
                    {tool.path.split(/(?<=[/\\])/).map((part, index) => (
                      <Fragment key={index}>
                        {part}
                        <wbr />
                      </Fragment>
                    ))}
                  </span>
                  {/* Every Stata and MATLAB carries a note on how runs use it.
                      On the others a note is a warning about that program. */}
                  {tool.note && kind !== "stata" && kind !== "matlab" && (
                    <span className="col-span-full text-ink-muted">
                      {tool.note}
                    </span>
                  )}
                </li>
              )),
          )}
        </ul>
      )}
      {report && missing.length > 0 && (
        <p className="text-ui-meta text-ink-muted">
          Not found: {missing.join(", ")}.
        </p>
      )}
      <Button size="sm" disabled={detecting} onClick={detectTools}>
        {detecting ? "Checking this computer…" : "Check again"}
      </Button>
    </div>
  );
}
