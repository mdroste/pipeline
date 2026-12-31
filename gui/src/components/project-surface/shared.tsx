import type { ReactNode } from "react";
import type {
  Annotation,
  HomeSettings,
  ProjectAction,
  ProjectHome,
  ProjectRecord,
  ResearchTask,
} from "../../lib/projectClient";
import type {
  PaperWithRevision,
  ResearchNote,
} from "../../lib/workbench/researchTypes";
import type { Workspace } from "../../lib/workbench/sessionTypes";
import { dateTimeLabel } from "../../lib/time";

export type ProjectTab =
  import("../../lib/workspaceNavigation").WorkspaceDestination;

import { muted } from "../../ui/classes";
import "./ProjectPage.css";
export { muted };

export const op = () => `project-${crypto.randomUUID()}`;

export const NOTE_KINDS: Array<[ResearchNote["kind"], string]> = [
  ["question", "Question"],
  ["assumption", "Assumption"],
  ["decision", "Decision"],
  ["next_step", "Next step"],
  ["notation", "Notation"],
  ["handoff", "Handoff"],
];
export const noteKindLabel = (kind: string) =>
  NOTE_KINDS.find(([value]) => value === kind)?.[1] ??
  kind.replaceAll("_", " ");

/** A note's state in the words every notes list uses. Suggested notes are
 * the assistant's proposals; only Saved notes are the researcher's own. */
const NOTE_STATES: Record<ResearchNote["state"], string> = {
  proposed: "Suggested",
  accepted: "Saved",
  rejected: "Declined",
  retired: "No longer current",
};
export const noteStateLabel = (state: string) =>
  NOTE_STATES[state as ResearchNote["state"]] ?? state.replaceAll("_", " ");

const EDIT_STATES: Record<string, string> = {
  isolated: "In progress",
  review: "Ready to review",
  applied: "Accepted",
  accepted: "Accepted",
  rejected: "Discarded",
  recovery_required: "Interrupted",
  imported: "From the sender’s computer",
};
/** An assistant edit's state in plain words. */
export const editStateLabel = (state: string) =>
  EDIT_STATES[state] ?? state.replaceAll("_", " ");

export const TASK_STATUSES: Array<[string, string]> = [
  ["open", "Open"],
  ["investigating", "In progress"],
  ["deferred", "Later"],
  ["completed", "Done"],
  ["rejected", "Dropped"],
];
export const isOpenTask = (status: string) =>
  !["completed", "rejected"].includes(status);

export const folderName = (path: string) =>
  path
    .replace(/[\\/]+$/, "")
    .split(/[\\/]/)
    .pop() || path;

export const versionLabel = (paper: PaperWithRevision) =>
  paper.revision
    ? `${paper.paper.title} · ${dateTimeLabel(paper.revision.capturedAt)}`
    : paper.paper.title;
/** A version that is no longer its document's latest, named by when it was
 * saved. */
export const earlierVersionLabel = (capturedAt?: string | null) =>
  capturedAt ? `Version of ${dateTimeLabel(capturedAt)}` : "Earlier version";

/** Shared state and actions the tab components receive from the surface. */
export interface SurfaceApi {
  workspaceId: string;
  data: ProjectHome;
  workspace: Workspace | null;
  act: (action: ProjectAction) => Promise<void>;
  run: (operation: () => Promise<unknown>) => Promise<void>;
  /** A control that shows its own failure passes `failed`; without it the
   * failure goes to the project banner. */
  saveSettings: (
    patch: Partial<HomeSettings>,
    failed?: (cause: unknown) => void,
  ) => Promise<void>;
  /** Shows a failure in the project banner; any caught error is safe to pass. */
  reportError: (cause: unknown) => void;
  openAnnotation: (annotation: ProjectRecord<Annotation>) => void;
  setTab: (tab: ProjectTab) => void;
  taskId: string;
  setTaskId: (id: string, selected?: ProjectRecord<ResearchTask>) => void;
}

export function Card({
  title,
  action,
  children,
  className = "",
}: {
  title: string;
  action?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={`project-section ${className}`}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="font-semibold">{title}</h2>
        {action}
      </div>
      {children}
    </section>
  );
}
