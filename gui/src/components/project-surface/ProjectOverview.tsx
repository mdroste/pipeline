// One Overview for every project: a status line, the research question, the
// one suggested next step (the page's only primary button), then short
// sections whose "See all" opens the matching project view. A project saved
// with a layout choice from earlier versions opens this page too; the stored
// choice is kept but no longer read.
import { useEffect, useRef, useState } from "react";
import { useProjectEnvironment } from "../../lib/projectEnvironment";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { OverviewAction } from "../../lib/project-overview/types";
import { useDeskToolbar } from "../deskToolbar";
import { Icon } from "../../ui/icons";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import { Menu, MenuItem, MenuSeparator } from "../../ui/Menu";
import { WatchNotice } from "./map/ChecksExtras";
import { requestComposer } from "./composerRequest";
import {
  useOverviewData,
  type OverviewPanel,
  type OverviewProps,
  type LayoutProps,
} from "./overview/useOverviewData";
import Panels from "./overview/Panels";
import { nextStep, type NextStep } from "./overview/nextStep";
import {
  NeedsAttention,
  NextStepRow,
  PaperParts,
  PickUp,
  SinceLastVisit,
} from "./overview/Sections";
import { OverviewStatusLine, VersionControlSummary } from "./overview/Status";
import "../../ui/page.css";
import "./ProjectHome.css";
import "./ProjectPage.css";
import "./map/ProjectMap.css";
import "./overview/overview.css";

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
  const { checkRemote, reading, watching, brief, waiting, thin } = model;
  const { map } = reading;
  const desk = useDeskToolbar();
  const inDesk = desk !== null;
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
  const [checking, setChecking] = useState(false);
  const fetchRemote = () => {
    setChecking(true);
    void checkRemote()
      .catch((cause: unknown) =>
        props.reportError(workbenchErrorMessage(cause)),
      )
      .finally(() => setChecking(false));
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
        .catch(() => props.reportError("Couldn't open the link."));
    else fetchRemote();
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
  const step = nextStep(
    model,
    Boolean(workspace?.root),
    desk?.conversationShown ? props.transcript?.sessionId : undefined,
  );
  const runStep = (next: NextStep) => {
    const run = next.run;
    if (run.kind === "action") act(run.action);
    else if (run.kind === "resume") shared.resume(run.tile);
    else if (run.kind === "attach") props.onAttachFolder();
    else if (run.kind === "add-document") props.onImportPaper(false);
    else onStartConversation();
  };
  const openBrief = () => {
    setNoteId(brief?.id);
    setPanel("brief");
  };
  return (
    <div
      className="project-home command-center research-dashboard"
      data-thin={thin || undefined}
    >
      <header className="overview-heading" data-compact={inDesk || undefined}>
        <div className="overview-identity">
          {!inDesk && props.onAllProjects && (
            <div className="overview-eyebrow">
              <button type="button" onClick={props.onAllProjects}>
                All projects
              </button>
            </div>
          )}
          {props.showProjectName !== false && (
            <h1
              className={inDesk ? "sr-only" : undefined}
              title={workspace?.name}
            >
              {workspace?.name ?? "Project"}
            </h1>
          )}
          <OverviewStatusLine {...shared} />
        </div>
        <div className="overview-actions">
          <AddMenu {...shared} />
          {(waiting || step.run.kind !== "ask") && (
            <Button size="sm" onClick={onStartConversation}>
              <Icon name="assistant" />
              Ask
            </Button>
          )}
          <IconButton
            label="Project settings"
            size="sm"
            onClick={() => setTab("project-settings")}
          >
            <Icon name="settings" />
          </IconButton>
        </div>
      </header>
      <p className="ov-brief">
        {brief && <span className="ov-brief-text">{brief.body}</span>}
        <button
          type="button"
          className="ov-link"
          data-project-tour="brief"
          aria-label={brief ? "Edit project context" : undefined}
          onClick={openBrief}
        >
          {brief ? "Edit" : "Add the research question and context"}
        </button>
      </p>
      <WatchNotice
        fallen={watching.fallen}
        onShow={(id) =>
          act({ kind: "tab", label: "Checks", tab: "checks", targetId: id })
        }
        onAcknowledge={watching.acknowledge}
      />
      {reading.error ? (
        <Notice
          tone="warning"
          role="alert"
          title="Couldn't read the project folder."
          action={
            <Button size="sm" onClick={() => reading.reload()}>
              Retry
            </Button>
          }
        >
          {map
            ? "Showing what Pipeline read last. "
            : "The paper's outline, tables and figures, and checks are not shown. "}
          {reading.error}
        </Notice>
      ) : map && reading.loading ? (
        <p className="overview-meta" role="status">
          Updating project status…
        </p>
      ) : null}
      {waiting ? (
        <div className="overview-reading">
          <Spinner label="Reading the project folder…" />
        </div>
      ) : (
        <>
          <NextStepRow step={step} onRun={() => runStep(step)} />
          <div className="overview-grid">
            <NeedsAttention {...shared} skip={step.rowId} />
            <PickUp {...shared} skip={step.tileId} />
            <PaperParts {...shared} />
            <SinceLastVisit {...shared} />
          </div>
        </>
      )}
      <footer className="overview-footer">
        <VersionControlSummary
          {...shared}
          checking={checking}
          onCheck={fetchRemote}
        />
        <div className="overview-actions">
          {!thin && (
            <button
              type="button"
              className="project-home-link"
              data-project-tour="open-report"
              onClick={() => setPanel("draft")}
            >
              Builds &amp; reviews
            </button>
          )}
          {Object.values(model.signals.sources ?? {}).some(
            (source) =>
              source.state === "error" ||
              (source.state === "ready" && !source.complete),
          ) && (
            <button
              type="button"
              className="project-home-link"
              onClick={() => setPanel("draft")}
            >
              Some status unavailable
            </button>
          )}
          <button
            type="button"
            className="project-home-link"
            data-project-tour="status-tasks"
            onClick={() => {
              close();
              setTab("tasks");
            }}
          >
            Action items
            <Icon name="chevron-right" />
          </button>
        </div>
      </footer>
      <Panels {...shared} panel={panel} close={close} noteTarget={noteTarget} />
    </div>
  );
}

/** Add to the project: a menu of what can be added here, not a panel. */
function AddMenu({ project }: LayoutProps) {
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const compose = (kind: "note" | "action-item") => {
    requestComposer(project.workspaceId, kind);
    project.setTab(kind === "note" ? "memory" : "tasks");
  };
  return (
    <>
      <Button
        ref={anchor}
        size="sm"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Icon name="plus" />
        Add
        <Icon name="chevron-down" />
      </Button>
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={anchor}
        label="Add to project"
        align="end"
      >
        <MenuItem onSelect={() => project.onImportPaper(false)}>
          Document…
        </MenuItem>
        <MenuItem onSelect={() => project.onImportPaper(true)}>
          LaTeX folder…
        </MenuItem>
        {!project.workspace?.root && (
          <MenuItem onSelect={project.onAttachFolder}>Project folder…</MenuItem>
        )}
        <MenuSeparator />
        <MenuItem onSelect={() => compose("note")}>Note</MenuItem>
        <MenuItem onSelect={() => compose("action-item")}>Action item</MenuItem>
      </Menu>
    </>
  );
}
