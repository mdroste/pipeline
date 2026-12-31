/** The saved automations and schedules Pipeline could not read, at the top of
 * the Automations page. Their IDs are only in the copied diagnostic. */
import { copyText } from "../../lib/clipboard";
import Button from "../../ui/Button";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";

export interface StorageIssue {
  /** What the store kept aside: "run" or "schedule". */
  kind: string;
  id: string;
  diagnostic: string;
}

export default function RepairNotice({ issues }: { issues: StorageIssue[] }) {
  if (!issues?.length) return null;
  return (
    <Notice
      tone="warning"
      title={`Automation records needing repair (${issues.length})`}
      action={
        <Button
          size="sm"
          onClick={() =>
            void copyText(JSON.stringify(issues, null, 2), "diagnostic")
          }
        >
          Copy diagnostic
        </Button>
      }
    >
      <Fold variant="quiet" title="Show records">
        <ul>
          {issues.map((issue) => (
            <li key={issue.kind + issue.id}>
              {issue.kind === "schedule" ? "Schedule" : "Automation"} ·{" "}
              {issue.diagnostic}
            </li>
          ))}
        </ul>
      </Fold>
    </Notice>
  );
}
