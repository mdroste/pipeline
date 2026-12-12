// The shell owns navigation, selection and dialogs across layout switches.
// Only the active layout renders, with no subscriptions of its own.
import { useEffect, useState } from "react";
import { useProjectEnvironment } from "../../lib/projectEnvironment";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { OverviewAction } from "../../lib/project-overview/types";
import { useDeskToolbar } from "../deskToolbar";
import { Icon } from "../../ui/icons";
import { WatchNotice } from "./map/ChecksExtras";
import {
  useOverviewData,
  type OverviewPanel,
  type OverviewProps,
  type LayoutProps,
} from "./overview/useOverviewData";
import { useOverviewLayout } from "./overview/LayoutPicker";
import Panels from "./overview/Panels";
import { CompactDesk, WorkingSet } from "./overview/Sections";
import ActionInbox from "./overview/ActionInbox";
import QuickJump from "./overview/QuickJump";
import "../../ui/page.css";
import "./ProjectHome.css";
import "./ProjectOverview.css";
import "./map/ProjectMap.css";
import "./overview/layouts.css";

const views = {
  compactDesk: CompactDesk,
  workingSet: WorkingSet,
  actionInbox: ActionInbox,
  quickJump: QuickJump,
};

export default function ProjectOverview(props: OverviewProps) {
  const { navigate, openExternal } = useProjectEnvironment();
  const {
    workspace,
    active = true,
    onStartConversation,
    onOpenDocument,
    onAsk,
    setTab,
  } = props;
  const model = useOverviewData(props);
  const {
    signals,
    checkRemote,
    reading,
    watching,
    brief,
    attention,
    due,
    waiting,
    thin,
  } = model;
  const { map } = reading;
  const repository = signals.repository;
  const { layout, picker } = useOverviewLayout(props);
  const View = views[layout];
  const inDesk = useDeskToolbar() !== null;
  const repeatsTitle =
    layout !== "workingSet" &&
    !waiting &&
    workspace?.name === (model.primary?.paper.title ?? map?.paper?.title);
  const [panel, setLocalPanel] = useState<OverviewPanel | null>(
    props.initialPanel ?? null,
  );
  // A request counter, so asking for the same note again re-selects it after
  // the researcher changed the filter.
  const [noteTarget, setNoteTarget] = useState<{
    id?: string;
    request: number;
  }>({ request: 0 });
  const setNoteId = (id: string | undefined) =>
    setNoteTarget((previous) => ({ id, request: previous.request + 1 }));
  const setPanel = (next: OverviewPanel | null) => {
    setLocalPanel(next);
    props.onPanelChange?.(next);
  };
  const close = () => setPanel(null);
  useEffect(() => {
    if (!active) close();
  }, [active]);
  const navigateTab = (tab: Parameters<typeof setTab>[0]) => {
    close();
    setTab(tab);
  };
  const act = (action: OverviewAction) => {
    if (action.kind !== "fetch" && action.kind !== "link") close();
    if (action.kind === "tab") {
      if (action.targetId && props.onOpenTarget) props.onOpenTarget(action);
      else {
        if (action.tab === "tasks" && action.targetId)
          props.setTaskId(action.targetId);
        setTab(action.tab);
      }
    } else if (action.kind === "file") {
      if (props.onOpenTarget) props.onOpenTarget(action);
      else setTab("files");
    } else if (action.kind === "ask") {
      const context = action.context ?? [];
      onAsk(
        action.prompt,
        action.target && !context.some((item) => item.role === "main")
          ? [{ role: "main", object: action.target }, ...context]
          : context,
      );
    } else if (action.kind === "document")
      onOpenDocument(action.revisionId, action.mode);
    else if (action.kind === "run")
      void navigate({ page: "history", runId: action.runId });
    else if (action.kind === "review") setTab("review");
    else if (action.kind === "automation")
      void navigate({ page: "tasks", taskId: action.taskId });
    else if (action.kind === "notes") {
      setNoteId(action.noteId);
      setPanel("notes");
    } else if (action.kind === "link")
      void Promise.resolve()
        .then(() => openExternal(action.url))
        .catch(() => props.reportError("The link could not be opened."));
    else
      void checkRemote().catch((cause: unknown) =>
        props.reportError(workbenchErrorMessage(cause)),
      );
  };
  const shared: LayoutProps = {
    project: props,
    model,
    act,
    open: setPanel,
    resume: (tile) => {
      if (tile.sessionId) props.onResume(tile.sessionId);
      else if (tile.work) props.onOpenWork?.(tile.work);
    },
  };
  const watchNotice = (
    <WatchNotice
      fallen={watching.fallen}
      onShow={(id) =>
        act({
          kind: "tab",
          label: "Checks",
          tab: "checks",
          targetId: id,
        })
      }
      onAcknowledge={watching.acknowledge}
    />
  );
  return (
    <div
      className="project-home command-center research-dashboard"
      data-thin={thin || undefined}
      data-layout={layout}
    >
      <header className="overview-heading" data-compact={inDesk || undefined}>
        <div className="overview-identity">
          {!inDesk && props.onAllProjects && (
            <div className="overview-eyebrow">
              <button type="button" onClick={props.onAllProjects}>
                ← All projects
              </button>
            </div>
          )}
          {props.showProjectName !== false && (
            <h1
              className={inDesk || repeatsTitle ? "sr-only" : undefined}
              title={workspace?.name}
            >
              {workspace?.name ?? "Project"}
            </h1>
          )}
          {brief && (
            <button
              type="button"
              className="overview-question-preview"
              title={brief.body}
              onClick={() => {
                setNoteId(brief.id);
                setPanel("brief");
              }}
            >
              {brief.body}
            </button>
          )}
        </div>
        <div className="overview-actions">
          <button
            type="button"
            className="ui-button ui-button--sm ui-button--link"
            data-project-tour="brief"
            onClick={() => {
              setNoteId(undefined);
              setPanel("brief");
            }}
          >
            <Icon name="notes" />
            Context
          </button>
          <button
            type="button"
            className="ui-button ui-button--sm"
            onClick={() => setPanel("add")}
          >
            <Icon name="plus" />
            Add
          </button>
          <button
            type="button"
            className="ui-button ui-button--sm ui-button--primary"
            onClick={onStartConversation}
          >
            <Icon name="assistant" />
            Ask
          </button>
          <button
            type="button"
            aria-label="Options"
            title="Project options and Overview layout"
            className="ui-button ui-button--sm ui-button--link"
            aria-haspopup="dialog"
            onClick={() => setPanel("options")}
          >
            <Icon name="settings" />
            <span>Options</span>
          </button>
        </div>
      </header>
      {watchNotice}
      {reading.error ? (
        <p role="alert" className="overview-meta">
          {map ? "Showing the last scan. " : "Folder scan unavailable. "}
          {reading.error}{" "}
          <button
            type="button"
            className="project-home-link"
            onClick={() => reading.reload()}
          >
            Retry scan
          </button>
        </p>
      ) : map && reading.loading ? (
        <p className="overview-meta" role="status">
          Refreshing the saved map…
        </p>
      ) : null}
      {waiting ? (
        <p className="overview-meta overview-reading" role="status">
          Reading the project folder…
        </p>
      ) : (
        <View {...shared} />
      )}
      <footer className="overview-footer">
        {repository ? (
          <button
            type="button"
            className="project-home-link overview-repository"
            aria-label={`Repository: ${repository.branch ?? "Detached HEAD"}`}
            onClick={() => setPanel("repository")}
          >
            {repository.branch ?? "Repository"}
            <span>
              {" "}
              · {repository.changed + repository.untracked} local changes
              {signals.sources?.repository?.state === "error"
                ? " · last known"
                : ""}
              {repository.upstream
                ? repository.fetchedAt
                  ? ` · ${repository.ahead} ahead · ${repository.behind} behind at last fetch`
                  : " · remote unchecked"
                : ""}
            </span>
          </button>
        ) : (
          <span />
        )}
        <div className="overview-actions">
          {!workspace?.root && (
            <button
              type="button"
              className="project-home-link"
              onClick={props.onAttachFolder}
            >
              Attach folder →
            </button>
          )}
          {!thin && (
            <button
              type="button"
              className="project-home-link"
              data-project-tour="open-report"
              onClick={() => setPanel("draft")}
            >
              <Icon name="history" />
              Builds &amp; reviews →
            </button>
          )}
          {Object.values(signals.sources ?? {}).some(
            (source) =>
              source.state === "error" ||
              (source.state === "ready" && !source.complete),
          ) && (
            <button
              type="button"
              className="project-home-link"
              onClick={() => setPanel("draft")}
            >
              Some status unavailable →
            </button>
          )}
          {layout === "quickJump" && attention.length > 0 && !due.length && (
            <button
              type="button"
              className="project-home-link"
              onClick={() => setPanel("needs")}
            >
              Deferred items →
            </button>
          )}
          <button
            type="button"
            className="project-home-link"
            data-project-tour="status-tasks"
            onClick={() => navigateTab("tasks")}
          >
            <Icon name="tasks" />
            Action items →
          </button>
        </div>
      </footer>
      <Panels
        {...shared}
        panel={panel}
        close={close}
        picker={picker}
        noteTarget={noteTarget}
      />
    </div>
  );
}
