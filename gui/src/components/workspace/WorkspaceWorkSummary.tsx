import { memo, useState } from "react";
import { Icon } from "../../ui/icons";
import {
  workSummary,
  type TurnWork,
  type WorkStep,
} from "../../lib/workspaceActivity";
import "./WorkspaceActivity.css";
import { formatDuration } from "../../lib/format";

const STATE_NOTES: Partial<Record<WorkStep["state"], string>> = {
  failed: "failed",
  declined: "declined",
  running: "did not finish",
};

/**
 * The work behind one answer, folded to a single quiet line. The steps render
 * only once opened, so a long conversation does not build every list.
 */
const WorkspaceWorkSummary = memo(function WorkspaceWorkSummary({
  work,
}: {
  work: TurnWork;
}) {
  const [open, setOpen] = useState(false);
  return (
    <details
      className="workspace-work"
      data-after={work.after || undefined}
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>
        <Icon name="chevron-right" className="workspace-work-chevron" />
        <span>{workSummary(work)}</span>
      </summary>
      {open && (
        <ol className="workspace-work-steps">
          {work.steps.map((step) => (
            <li key={step.key}>
              <span className="workspace-work-verb">{step.verb}</span>
              {step.detail &&
                (step.code ? (
                  <code className="workspace-work-detail">{step.detail}</code>
                ) : (
                  <span className="workspace-work-detail" title={step.title}>
                    {step.detail}
                  </span>
                ))}
              {STATE_NOTES[step.state] && (
                <span className="workspace-work-note">
                  {STATE_NOTES[step.state]}
                </span>
              )}
              {step.durationMs !== null && step.durationMs >= 1000 && (
                <span className="workspace-work-time">
                  {formatDuration(step.durationMs / 1000)}
                </span>
              )}
            </li>
          ))}
          {work.hidden > 0 && (
            <li className="workspace-work-more">
              {work.hidden === 1 ? "1 more step" : `${work.hidden} more steps`}
            </li>
          )}
        </ol>
      )}
    </details>
  );
});
export default WorkspaceWorkSummary;
