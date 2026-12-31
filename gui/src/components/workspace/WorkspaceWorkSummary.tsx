import { memo, useState } from "react";
import Fold from "../../ui/Fold";
import {
  workSummary,
  type TurnWork,
  type WorkStep,
} from "../../lib/workspaceActivity";
import "./WorkspaceActivity.css";
import { formatDuration, plural } from "../../lib/format";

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
    <Fold
      variant="quiet"
      className="workspace-work"
      data-after={work.after || undefined}
      title={workSummary(work)}
      onToggle={setOpen}
    >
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
              {plural(work.hidden, "more step")}
            </li>
          )}
        </ol>
      )}
    </Fold>
  );
});
export default WorkspaceWorkSummary;
