import AddToDashboard from "../dashboard/AddToDashboard";
import CollectionToolbar from "./CollectionToolbar";
import {
  readOptionalPreference,
  writeOptionalPreference,
} from "../../lib/optionalPreference";
import { useProjectEnvironment } from "../../lib/projectEnvironment";
import { useState, useEffect, useRef } from "react";
import { useComposerRequest } from "./composerRequest";
import EmptyState from "../../ui/EmptyState";
import Skeleton from "../../ui/Skeleton";
import Select from "../../ui/Select";
import { type ProjectRecord, type ResearchTask } from "../../lib/projectClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import {
  TASK_STATUSES,
  button,
  input,
  muted,
  linkButton,
  isOpenTask,
  type SurfaceApi,
} from "./shared";
import ReportIssueLink from "../ReportIssueLink";
import { copyText } from "../../lib/clipboard";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { MenuGroups, MenuItem, MenuLabel } from "../../ui/Menu";

type Task = ProjectRecord<ResearchTask>;
const STATUS_OPTIONS = TASK_STATUSES.map(([value, label]) => ({
  value,
  label,
}));

/** An action item's row actions, then copying it, then its status. */
function ActionItemMenuItems({
  task,
  showPassage,
  startEdit,
  setStatus,
}: {
  task: Task;
  showPassage?: () => void;
  startEdit?: () => void;
  setStatus: (status: string) => void;
}) {
  return (
    <MenuGroups
      groups={[
        [
          showPassage && (
            <MenuItem onSelect={showPassage}>Show passage</MenuItem>
          ),
          startEdit && <MenuItem onSelect={startEdit}>Start an edit</MenuItem>,
        ],
        [
          <MenuItem
            onSelect={() => void copyText(task.body.objective, "action item")}
          >
            Copy text
          </MenuItem>,
        ],
        [
          <MenuLabel>Status</MenuLabel>,
          ...TASK_STATUSES.map(([value, label]) => (
            <MenuItem
              key={value}
              checked={task.body.status === value}
              onSelect={() => {
                if (task.body.status !== value) setStatus(value);
              }}
            >
              {label}
            </MenuItem>
          )),
        ],
      ]}
    />
  );
}

/** Folds a refreshed first page into the loaded history: known items update
 * in place and new ones are listed first. */
function mergeFirstPage(history: Task[], page: Task[]): Task[] {
  const fresh = new Map(page.map((t) => [t.id, t]));
  const known = new Set(history.map((t) => t.id));
  return [
    ...page.filter((t) => !known.has(t.id)),
    ...history.map((t) => fresh.get(t.id) ?? t),
  ];
}

export default function ProjectActionItems(props: SurfaceApi) {
  const { projectClient, embeddedDialogs } = useProjectEnvironment();
  const {
    data,
    workspace,
    workspaceId,
    run,
    setTaskId,
    setTab,
    openAnnotation,
    act,
  } = props;
  const [objective, setObjective] = useState("");
  const [creating, setCreating] = useState(false);
  // Overview's Add → Action item opens this form and puts the cursor in it.
  const composer = useRef<HTMLTextAreaElement>(null);
  const [focusRequest, setFocusRequest] = useState(0);
  useComposerRequest(workspaceId, "action-item", () => {
    setCreating(true);
    setFocusRequest((n) => n + 1);
  });
  useEffect(() => {
    if (focusRequest) composer.current?.focus();
  }, [focusRequest]);
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState(() => {
    const value = embeddedDialogs
      ? null
      : readOptionalPreference("pipeline.actionItems.filter");
    return ["all", "completed", "rejected"].includes(value ?? "")
      ? value!
      : "open";
  });
  const [attempt, setAttempt] = useState(0);
  const generation = useRef(0);
  const [expectedOutputs, setExpectedOutputs] = useState("");
  const [expectedChecks, setExpectedChecks] = useState("");
  const [history, setHistory] = useState(data.tasks);
  const [cursor, setCursor] = useState(data.tasksCursor);
  const [pageError, setPageError] = useState("");
  const [loading, setLoading] = useState(false);
  const current = useRef(workspaceId);
  current.current = workspaceId;
  // Refreshes keep the older pages already shown and their cursor; an edited
  // older item stays in place because the refreshed first page carries it.
  const shown = useRef(workspaceId);
  useEffect(() => {
    if (shown.current === workspaceId) {
      setHistory((old) => mergeFirstPage(old, data.tasks));
      return;
    }
    shown.current = workspaceId;
    setHistory(data.tasks);
    setCursor(data.tasksCursor);
    setPageError("");
  }, [workspaceId, data.tasks, data.tasksCursor]);
  useEffect(() => {
    const version = ++generation.current;
    setLoading(true);
    setPageError("");
    const timer = setTimeout(
      () => {
        void projectClient
          .taskPage(workspaceId, null, query, filter)
          .then(
            (page) => {
              if (generation.current !== version) return;
              setHistory(page.records);
              setCursor(page.nextCursor);
            },
            (cause) => {
              if (generation.current === version)
                setPageError(workbenchErrorMessage(cause));
            },
          )
          .finally(() => {
            if (generation.current === version) setLoading(false);
          });
      },
      query ? 100 : 0,
    );
    return () => {
      clearTimeout(timer);
      generation.current++;
    };
  }, [workspaceId, query, filter, attempt, projectClient]);
  const listed = history.filter(
    (task) =>
      (filter === "all" ||
        (filter === "open"
          ? isOpenTask(task.body.status)
          : task.body.status === filter)) &&
      task.body.objective
        .toLocaleLowerCase()
        .includes(query.trim().toLocaleLowerCase()),
  );
  const earlier = async () => {
    if (!cursor || loading) return;
    const base = workspaceId;
    const version = generation.current;
    setLoading(true);
    setPageError("");
    try {
      const page = await projectClient.taskPage(
        workspaceId,
        cursor,
        query,
        filter,
      );
      if (current.current !== base || generation.current !== version) return;
      setHistory((old) => [
        ...old,
        ...page.records.filter(
          (t) => !old.some((existing) => existing.id === t.id),
        ),
      ]);
      setCursor(page.nextCursor);
    } catch (e) {
      if (current.current === base && generation.current === version)
        setPageError(workbenchErrorMessage(e));
    } finally {
      if (generation.current === version) setLoading(false);
    }
  };
  const canEdit = Boolean(workspace?.root) && data.fileAcceptance;
  // The row's buttons and status, shared by them and the right-click menu.
  const passageOf = (task: Task) => {
    const anchor = task.body.anchorId
      ? data.anchors.find((a) => a.id === task.body.anchorId)
      : undefined;
    return task.body.anchorId
      ? () => {
          if (anchor) openAnnotation(anchor);
        }
      : undefined;
  };
  const editFor = (task: Task) =>
    canEdit && isOpenTask(task.body.status)
      ? () => {
          setTaskId(task.id, task);
          setTab("edits");
        }
      : undefined;
  const setStatus = (task: Task, status: string) =>
    void act({
      action: "updateTask",
      taskId: task.id,
      expectedRevision: task.revision,
      status,
    });
  const menu = useContextMenu<Task>();
  return (
    <section className="space-y-3">
      <CollectionToolbar
        label="Action items"
        query={query}
        onQuery={setQuery}
        filter={filter}
        onFilter={(value) => {
          setFilter(value);
          if (!embeddedDialogs)
            writeOptionalPreference("pipeline.actionItems.filter", value);
        }}
        count={listed.length}
        more={Boolean(cursor)}
        action={
          !embeddedDialogs &&
          filter === "open" && (
            <AddToDashboard
              item={{
                kind: "actions",
                scope: workspaceId,
                query: query.trim(),
              }}
            />
          )
        }
        onAdd={() => setCreating(!creating)}
        filters={[
          { value: "open", label: "Open" },
          { value: "all", label: "All" },
          { value: "completed", label: "Completed" },
          { value: "rejected", label: "Rejected" },
        ]}
      />
      <div hidden={!creating}>
        <div className="flex flex-wrap gap-2 sm:flex-nowrap">
          <textarea
            ref={composer}
            aria-label="New action item"
            value={objective}
            onChange={(e) => setObjective(e.target.value)}
            rows={2}
            className={input}
            placeholder="What needs doing?"
          />
          <button
            className={button}
            disabled={!objective.trim()}
            onClick={() =>
              void run(async () => {
                const task = await projectClient.mutate<ResearchTask>(
                  workspaceId,
                  {
                    action: "createTask",
                    objective,
                    anchorId: null,
                    expectedOutputs: expectedOutputs
                      .split("\n")
                      .map((s) => s.trim())
                      .filter(Boolean),
                    expectedChecks: expectedChecks
                      .split("\n")
                      .map((s) => s.trim())
                      .filter(Boolean),
                  },
                );
                setTaskId(task.id);
                setObjective("");
                setExpectedOutputs("");
                setExpectedChecks("");
                setCreating(false);
                setAttempt((v) => v + 1);
              })
            }
          >
            Save action item
          </button>
        </div>
        <details>
          <summary className={`cursor-pointer ${muted}`}>
            Intended outputs and checks (optional)
          </summary>
          <div className="mt-2 grid gap-3 sm:grid-cols-2">
            <textarea
              aria-label="Intended outputs"
              value={expectedOutputs}
              onChange={(e) => setExpectedOutputs(e.target.value)}
              className={input}
              rows={3}
              placeholder="Files or results this action item should produce, one per line"
            />
            <textarea
              aria-label="Checks to run"
              value={expectedChecks}
              onChange={(e) => setExpectedChecks(e.target.value)}
              className={input}
              rows={3}
              placeholder="How to check the result, one per line"
            />
          </div>
        </details>
      </div>
      {loading && <Skeleton label="Loading action items…" lines={2} />}
      {!loading && !pageError && !listed.length && (
        <EmptyState
          compact
          title={
            query.trim() || filter !== "open"
              ? "No matches."
              : "No open action items."
          }
        />
      )}
      {listed.map((t) => (
        <div
          key={t.id}
          className="flex flex-wrap items-center gap-3 rounded-lg border border-line bg-surface p-3"
          onContextMenu={menu.onContextMenu(t)}
        >
          <span
            className={`min-w-0 flex-1 text-sm ${isOpenTask(t.body.status) ? "" : "text-ink-muted line-through decoration-gray-300"}`}
          >
            {t.body.objective}
          </span>
          {t.body.anchorId && (
            <button className={linkButton} onClick={passageOf(t)}>
              Show passage
            </button>
          )}
          {editFor(t) && (
            <button className={linkButton} onClick={editFor(t)}>
              Start an edit
            </button>
          )}
          <Select
            label={`Status: ${t.body.objective}`}
            size="sm"
            align="end"
            value={t.body.status}
            onChange={(status) => setStatus(t, status)}
            options={STATUS_OPTIONS}
          />
        </div>
      ))}
      <ContextMenu
        menu={menu}
        label={`Actions for ${menu.target?.body.objective ?? "action item"}`}
      >
        {menu.target && (
          <ActionItemMenuItems
            task={menu.target}
            showPassage={passageOf(menu.target)}
            startEdit={editFor(menu.target)}
            setStatus={(status) => setStatus(menu.target!, status)}
          />
        )}
      </ContextMenu>
      {pageError && (
        <p role="alert">
          {pageError}
          <ReportIssueLink />
          <button className={button} onClick={() => setAttempt((v) => v + 1)}>
            Retry
          </button>
        </p>
      )}
      {cursor && (
        <button
          className={button}
          disabled={loading}
          onClick={() => void earlier()}
        >
          {loading ? "Loading older action items…" : "Show older action items"}
        </button>
      )}
    </section>
  );
}
