// Only saved reports linked to a verified project get revision controls.
// The reader, Findings and the header share one list, so adding a finding is
// reflected everywhere at once. The header carries a single Revisions button;
// list errors show as a thin notice on the report and Findings.
import {
  createContext,
  useContext,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import useRevisionList, {
  type RevisionListState,
} from "../../hooks/useRevisionList";
import {
  revisionState,
  type Revision,
} from "../../lib/project-overview/revisions";
import { REVISION_STATE_LABELS } from "../../lib/findingState";
import { router } from "../../lib/router";
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import { Menu, MenuItem } from "../../ui/Menu";
import { RevisionNotice } from "../project-surface/RevisionList";

const Revisions = createContext<{
  list: RevisionListState;
  byId: Map<string, Revision>;
} | null>(null);

const MAX_REVISIONS = 60;

export type RevisionStatus = ReturnType<typeof revisionState>;

/** What a researcher can do with one finding on the project's list. */
export interface FindingRevision {
  status: RevisionStatus;
  title: string;
  busy: boolean;
  /** Put it on the list, or back on it after a decision. */
  add?: () => void;
  markAddressed?: () => void;
  dismiss?: () => void;
  discuss?: () => void;
  propose?: () => void;
}

function controls(list: RevisionListState, item: Revision): FindingRevision {
  const status = revisionState(item);
  const project = !!list.data?.workspaceId;
  return {
    status,
    title: item.issue.title,
    busy: list.busy,
    add:
      status !== "planned" ? () => void list.update(item, "open") : undefined,
    markAddressed:
      status === "planned"
        ? () => void list.update(item, "addressed")
        : undefined,
    dismiss:
      status === "planned" || status === "new"
        ? () => void list.update(item, "dismissed")
        : undefined,
    discuss: project ? () => void list.start([item], true) : undefined,
    propose: project ? () => void list.start([item]) : undefined,
  };
}

export function ReportRevisions({
  runId,
  projectId,
  children,
}: {
  runId?: string;
  projectId?: string;
  children: ReactNode;
}) {
  const list = useRevisionList({
    workspaceId: projectId,
    reportId: runId,
    disabled: !runId,
  });
  const byId = useMemo(
    () =>
      new Map(
        list.items.flatMap((item) =>
          item.issue.occurrences
            .filter((o) => o.run_id === runId)
            .map((o) => [o.issue_id, { ...item, source: o }] as const),
        ),
      ),
    [list.items, runId],
  );
  const value = useMemo(() => ({ list, byId }), [list, byId]);
  return <Revisions.Provider value={value}>{children}</Revisions.Provider>;
}

/** The list's load and sync problems, on the report and Findings. */
export function ReportRevisionNotice({ tab }: { tab: string }) {
  const context = useContext(Revisions);
  if (!context || (tab !== "report" && tab !== "issues")) return null;
  return <RevisionNotice list={context.list} className="px-4 py-2" />;
}

/** Looks up a finding's revision controls; null outside a linked project. */
export function useFindingRevisions():
  ((id: string) => FindingRevision | null) | null {
  const context = useContext(Revisions);
  return useMemo(() => {
    if (!context || context.byId.size === 0) return null;
    return (id: string) => {
      const item = context.byId.get(id);
      return item ? controls(context.list, item) : null;
    };
  }, [context]);
}

/** The project whose list has this report's findings, if any. */
export function useRevisionProject(): string | null {
  const context = useContext(Revisions);
  return (context?.byId.size && context.list.data?.workspaceId) || null;
}

/** Chains the reviewed document into an automation. */
export function AutomateItem({ path }: { path: string }) {
  return (
    <MenuItem
      description="Chain this review into an automation, for example to address the findings and review again."
      onSelect={() =>
        void router.navigate({ page: "tasks", automatePath: path })
      }
    >
      Automate follow-up
    </MenuItem>
  );
}

/** The header's one menu for what to do after a report in a project. */
export function ReportRevisionsButton({
  automatePath,
}: {
  /** The reviewed document, once the saved review names it. */
  automatePath?: string;
}) {
  const context = useContext(Revisions);
  const projectId = useRevisionProject();
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  if (!context || !projectId) return null;
  const { list } = context;
  const planned = list.items.filter(
    (item) => revisionState(item) === "planned",
  );
  const tooMany = planned.length > MAX_REVISIONS;
  return (
    <>
      <Button
        ref={anchor}
        size="sm"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      >
        {planned.length ? `Revisions (${planned.length})` : "Revisions"}
        <Icon size="sm" name="chevron-down" />
      </Button>
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={anchor}
        label="Revisions"
        width={320}
      >
        <MenuItem
          disabled={list.busy || tooMany || planned.length === 0}
          description={
            tooMany
              ? `Open the project revision list and search it to work through up to ${MAX_REVISIONS} revisions at once.`
              : planned.length === 0
                ? "Add findings to the revision list first."
                : "Start a conversation that proposes each change for your review."
          }
          onSelect={() => void list.start(planned)}
        >
          Work through these revisions ({planned.length})
        </MenuItem>
        <MenuItem
          onSelect={() =>
            void router.navigate({
              page: "workspace",
              projectId,
              surface: "project",
              destination: "reviews",
            })
          }
        >
          Open project revision list
        </MenuItem>
        {automatePath && <AutomateItem path={automatePath} />}
      </Menu>
    </>
  );
}

/**
 * A finding's revision actions. In Findings: the decision first, then the
 * two ways to work on it in a conversation. In the reader's meta line: one
 * compact button, or the finding's place on the list.
 */
export function ReportFindingActions({
  id,
  compact = false,
}: {
  id: string;
  compact?: boolean;
}) {
  const lookup = useFindingRevisions();
  const revision = lookup?.(id);
  if (!revision) return null;
  const { status, busy } = revision;
  if (compact)
    return status === "new" ? (
      <Button
        size="sm"
        aria-label={`Add to revision list: ${revision.title}`}
        disabled={busy}
        onClick={revision.add}
      >
        Add to revision list
      </Button>
    ) : (
      <span>{REVISION_STATE_LABELS[status]}</span>
    );
  return (
    <div className="mt-4 flex flex-wrap items-center gap-x-4 gap-y-2">
      <div className="flex flex-wrap items-center gap-2">
        {revision.add && (
          <Button
            size="sm"
            variant={status === "new" ? "primary" : "default"}
            disabled={busy}
            onClick={revision.add}
          >
            {status === "new" ? "Add to revision list" : "Reopen"}
          </Button>
        )}
        {revision.markAddressed && (
          <Button
            size="sm"
            variant="primary"
            disabled={busy}
            onClick={revision.markAddressed}
          >
            Mark addressed
          </Button>
        )}
        {revision.dismiss && (
          <Button size="sm" disabled={busy} onClick={revision.dismiss}>
            Dismiss
          </Button>
        )}
      </div>
      {(revision.discuss || revision.propose) && (
        <div className="flex flex-wrap items-center gap-1 text-ui-label text-ink-muted">
          {revision.discuss && (
            <Button
              size="sm"
              variant="quiet"
              disabled={busy}
              onClick={revision.discuss}
            >
              Discuss
            </Button>
          )}
          {revision.propose && (
            <Button
              size="sm"
              variant="quiet"
              disabled={busy}
              onClick={revision.propose}
            >
              Propose a revision
            </Button>
          )}
        </div>
      )}
    </div>
  );
}
