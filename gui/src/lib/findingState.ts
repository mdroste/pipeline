// The words for where a finding stands. A report, a review collection and the
// project's revision list each keep their own decisions; the words for them
// are the same everywhere, so they are written once, here.
import type { ProjectIssueStatus } from "./reviewCollectionTypes";

const UNDECIDED = "Undecided";
const ON_LIST = "On revision list";
const ADDRESSED = "Addressed";
const DISMISSED = "Dismissed";
export const REPORTED_AGAIN = "Reported again";

/** By a finding's place on the project's revision list. */
export const REVISION_STATE_LABELS = {
  new: UNDECIDED,
  planned: ON_LIST,
  addressed: ADDRESSED,
  dismissed: DISMISSED,
} as const;

/** By the status a review collection stores. */
export const COLLECTION_STATE_LABELS: Record<ProjectIssueStatus, string> = {
  open: UNDECIDED,
  addressed: ADDRESSED,
  dismissed: DISMISSED,
  regressed: REPORTED_AGAIN,
};

/** A decision a report saved when reports had Accept, Reject and Done
 *  controls, or null for any other value. */
export function reportDecisionLabel(
  status: string | null | undefined,
): string | null {
  switch (status) {
    case "accept":
      return "Accepted";
    case "reject":
      return "Rejected";
    case "done":
      return "Done";
    default:
      return null;
  }
}
