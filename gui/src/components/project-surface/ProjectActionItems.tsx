import { addToDashboard } from "../dashboard/AddToDashboard";
import CollectionToolbar from "./CollectionToolbar";
import {
  readOptionalPreference,
  writeOptionalPreference,
} from "../../lib/optionalPreference";
import { useProjectEnvironment } from "../../lib/projectEnvironment";
import { useState, useEffect, useRef } from "react";
import { useComposerRequest } from "./composerRequest";
import { Button, Fold, IconButton, Menu, Notice, TextField } from "../../ui";
import { Icon } from "../../ui/icons";
import EmptyState from "../../ui/EmptyState";
import Skeleton from "../../ui/Skeleton";
import Select from "../../ui/Select";
import { type ProjectRecord, type ResearchTask } from "../../lib/projectClient";
import { useUnsavedText } from "../../lib/unsavedText";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { TASK_STATUSES, isOpenTask, type SurfaceApi } from "./shared";
import { copyText } from "../../lib/clipboard";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { MenuGroups, MenuItem, MenuLabel } from "../../ui/Menu";

type Task = ProjectRecord<ResearchTask>;
const STATUS_OPTIONS = TASK_STATUSES.map(([value, label]) => ({
  value,
  label,
}));

function ListActions({
  workspaceId,
  query,
}: {
  workspaceId: string;
  query: string;
}) {
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <IconButton
        ref={anchor}
        label="Action item list options"
        aria-haspopup="menu"
        aria-expanded={open}
        size="sm"
        onClick={() => setOpen(!open)}
      >
        <Icon name="more" />
      </IconButton>
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={anchor}
        label="Action item list options"
      >
        <MenuItem
          onSelect={() =>
            void addToDashboard({
              kind: "actions",
              scope: workspaceId,
              query: query.trim(),
            })
          }
        >
          Add this list to Dashboard
        </MenuItem>
      </Menu>
    </>
  );
}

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
            <MenuItem onSelect={showPassage}>Show in document</MenuItem>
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

export default function ProjectActionItems(
  props: SurfaceApi & { onStartEdit?: () => void },
) {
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
  const addButton = useRef<HTMLButtonElement>(null);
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
  const [saving, setSaving] = useState(false);
  // Closing the form keeps its text; only Cancel clears it. The sample
  // project's action items are not the researcher's work.
  useUnsavedText(
    "new action item",
    !embeddedDialogs &&
      `${objective}${expectedOutputs}${expectedChecks}`.trim() !== "",
  );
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
          props.onStartEdit?.();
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
  const closeForm = () => {
    setCreating(false);
    setObjective("");
    setExpectedOutputs("");
    setExpectedChecks("");
    addButton.current?.focus();
  };
  const save = async () => {
    if (!objective.trim() || saving) return;
    setSaving(true);
    try {
      await run(async () => {
        const lines = (text: string) =>
          text
            .split("\n")
            .map((line) => line.trim())
            .filter(Boolean);
        const task = await projectClient.mutate<ResearchTask>(workspaceId, {
          action: "createTask",
          objective,
          anchorId: null,
          expectedOutputs: lines(expectedOutputs),
          expectedChecks: lines(expectedChecks),
        });
        setTaskId(task.id);
        closeForm();
        setAttempt((v) => v + 1);
      });
    } finally {
      setSaving(false);
    }
  };
  return (
    <section aria-label="Action items" className="project-collection space-y-3">
      <CollectionToolbar
        label="Action items"
        composing={creating}
        addRef={addButton}
        defaultFilter="open"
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
            <ListActions workspaceId={workspaceId} query={query} />
          )
        }
        onAdd={() => {
          setCreating(!creating);
          if (!creating) setFocusRequest((n) => n + 1);
        }}
        filters={[
          { value: "open", label: "Open" },
          { value: "all", label: "All" },
          { value: "completed", label: "Done" },
          { value: "rejected", label: "Dropped" },
        ]}
      />
      {creating && (
        <form
          className="space-y-2"
          onSubmit={(event) => {
            event.preventDefault();
            void save();
          }}
        >
          <TextField
            ref={composer}
            multiline
            hideLabel
            label="New action item"
            value={objective}
            onChange={(event) => setObjective(event.target.value)}
            disabled={saving}
            rows={2}
            placeholder="What needs doing?"
          />
          <Fold title="Intended outputs and checks (optional)">
            <div className="project-action-criteria">
              <TextField
                multiline
                label="Intended outputs"
                value={expectedOutputs}
                disabled={saving}
                onChange={(event) => setExpectedOutputs(event.target.value)}
                rows={3}
                placeholder="Files or results, one per line"
              />
              <TextField
                multiline
                label="Checks to run"
                value={expectedChecks}
                disabled={saving}
                onChange={(event) => setExpectedChecks(event.target.value)}
                rows={3}
                placeholder="How to check the result, one per line"
              />
            </div>
          </Fold>
          <div className="flex flex-wrap justify-end gap-2">
            <Button disabled={saving} onClick={closeForm}>
              Cancel
            </Button>
            <Button
              variant="primary"
              type="submit"
              disabled={saving || !objective.trim()}
            >
              {saving ? "Saving…" : "Save action item"}
            </Button>
          </div>
        </form>
      )}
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
      <div className="project-action-rows">
        {listed.map((t) => (
          <div
            key={t.id}
            className="project-action-row"
            onContextMenu={menu.onContextMenu(t)}
          >
            <span
              className={`project-action-text ${isOpenTask(t.body.status) ? "" : "text-ink-muted line-through"}`}
            >
              {t.body.objective}
            </span>
            {t.body.anchorId && (
              <Button size="sm" variant="link" onClick={passageOf(t)}>
                Show in document
              </Button>
            )}
            {editFor(t) && (
              <Button size="sm" variant="link" onClick={editFor(t)}>
                Start an edit
              </Button>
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
      </div>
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
        <Notice
          tone="error"
          role="alert"
          title="Couldn’t load the action items."
          action={
            <Button size="sm" onClick={() => setAttempt((v) => v + 1)}>
              Retry
            </Button>
          }
        >
          {pageError}
        </Notice>
      )}
      {cursor && (
        <Button disabled={loading} onClick={() => void earlier()}>
          {loading ? "Loading…" : "Show more"}
        </Button>
      )}
    </section>
  );
}
