import { isBehind, exhibitName } from "../../lib/project-map/derive";
import { useProjectEnvironment } from "../../lib/projectEnvironment";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import type {
  TranscriptItem,
  WorkbenchSession,
} from "../../lib/workbench/sessionTypes";
import type { ContextItem } from "../../lib/deskClient";
import { projectDate } from "../../lib/projectIndex";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { attentionRows } from "../../lib/project-overview/arrange";
import {
  loadAttentionPreferences,
  saveAttentionPreferences,
  deferred,
  orderAttention,
  type AttentionPreferences,
} from "../../lib/project-overview/attention";
import {
  briefNotes,
  leftOff,
  projectSessions,
} from "../../lib/project-overview/conversations";
import {
  draftBlock,
  isThinProject,
} from "../../lib/project-overview/manuscript";
import {
  markActivitySeen,
  type Visit,
} from "../../lib/project-overview/visits";
import {
  recentWork,
  type RecentWork,
} from "../../lib/project-overview/continuation";
import { repositoryBlock } from "../../lib/project-overview/repository";
import { pickUpTiles } from "../../lib/project-overview/pickup";
import { roundBlock, syncBlock } from "../../lib/project-overview/review";
import { sinceBlock } from "../../lib/project-overview/since";
import { catchUpInput } from "../../lib/project-overview/catchupInput";
import { catchUp } from "../../lib/project-map/catchup";
import { projectSignalsStamp } from "../../lib/project-overview/stamp";
import type {
  OverviewAction,
  OverviewBlock,
} from "../../lib/project-overview/types";
import useProjectSignals from "../../hooks/useProjectSignals";
import useProjectMap from "../../hooks/useProjectMap";
import useProjectSince from "../../hooks/useProjectSince";
import OverviewSince, { CatchUpPane } from "./map/OverviewSince";
import OverviewPaper, { OverviewStatus } from "./map/OverviewPaper";
import OverviewExhibits from "./map/OverviewExhibits";
import OverviewChecks, { OverviewFolder } from "./map/OverviewChecks";
import OverviewTheory from "./map/OverviewTheory";
import { WatchNotice } from "./map/ChecksExtras";
import useWatchedChecks from "../../hooks/useWatchedChecks";
import OverviewResponses from "./map/OverviewResponses";
import { theoryRows } from "../../lib/project-map/theory";
import { responseCoverage } from "../../lib/project-map/responses";
import { payloadText } from "../../lib/workspaceTranscript";
import type { SurfaceApi } from "./shared";
import WorkspaceIcon from "../WorkspaceIcon";
import OverviewDialog, { OverviewPane } from "./OverviewDialog";
import OverviewRows from "./OverviewRows";
import OverviewBrief from "./OverviewBrief";
import OverviewWorkingSet from "./OverviewWorkingSet";
import OverviewAttention from "./OverviewAttention";
import OverviewSources from "./OverviewSources";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { useDeskToolbar } from "../deskToolbar";
import {
  AutomationFilesDialog,
  ConversationMenuItems,
} from "../WorkspaceConversationActions";
import "../../ui/page.css";
import "./ProjectHome.css";
import "./ProjectOverview.css";
import "./map/ProjectMap.css";

interface Props extends SurfaceApi {
  sessions: WorkbenchSession[];
  active?: boolean;
  transcript?: { sessionId: string; items: TranscriptItem[] } | null;
  onResume: (id: string) => void;
  onStartConversation: () => void;
  onAsk: (prompt: string, context?: ContextItem[]) => void;
  onAllProjects?: () => void;
  onOpenDocument: (
    revisionId: string,
    mode?: "read" | "edit" | "compare",
  ) => void;
  onOpenWork?: (work: RecentWork) => void;
  onOpenTarget?: (action: OverviewAction) => void;
  onImportPaper: (folder: boolean) => void;
  onAttachFolder: () => void;
  showProjectName?: boolean;
  /** `open` is false while the options pane is hidden but kept mounted. */
  options?: (onClose: () => void, open: boolean) => ReactNode;
  error?: string | null;
  onDismissError?: () => void;
  busy?: boolean;
  initialPanel?: "brief" | "notes" | "draft";
  onPanelChange?: (panel: string | null) => void;
}

export default function ProjectOverview(props: Props) {
  const { navigate, openExternal, recordVisit, embeddedDialogs } =
    useProjectEnvironment();
  const {
    data,
    workspace,
    workspaceId,
    sessions,
    active = true,
    transcript = null,
    onResume,
    onStartConversation,
    onAsk,
    onOpenDocument,
    setTab,
  } = props;
  const [panel, setLocalPanel] = useState<string | null>(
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
  const setPanel = (next: string | null) => {
    setLocalPanel(next);
    props.onPanelChange?.(next);
  };
  const thin = isThinProject(data, workspace);
  // A desk names the project in its top bar and lists the other projects
  // there, so the page starts at the paper's status line.
  const inDesk = useDeskToolbar() !== null;
  const action = inDesk ? "ui-button ui-button--sm" : "ui-button";
  const own = useMemo(
    () => projectSessions(sessions, workspaceId),
    [sessions, workspaceId],
  );
  const sessionIds = useMemo(() => own.map((session) => session.id), [own]);
  // Reload status sources only when the project data changed, not on every read.
  const stamp = useMemo(() => projectSignalsStamp(data), [data]);
  const { signals, loading, reload, checkRemote } = useProjectSignals({
    workspaceId,
    root: workspace?.root ?? null,
    sessionIds,
    enabled: active && !thin,
    stamp,
  });
  // The paper, its exhibits and the code behind them, read from the folder.
  const reading = useProjectMap({
    workspaceId,
    root: workspace?.root ?? null,
    enabled: active && !thin,
    stamp,
    withChecks: true,
  });
  const map = reading.map;
  // Until the folder's first reading arrives the page cannot tell whether the
  // project has a paper, so it draws neither layout.
  const waiting = !thin && reading.pending && !map;

  const watching = useWatchedChecks(workspaceId, reading.checks);
  const files = data.inventory?.body.files;
  const [visit, setVisit] = useState<Visit>(() =>
    recordVisit(workspaceId, new Date(), files),
  );
  const [preferences, setPreferences] = useState<AttentionPreferences>(() =>
    embeddedDialogs ? {} : loadAttentionPreferences(workspaceId),
  );
  const [work, setWork] = useState<RecentWork[]>(() =>
    embeddedDialogs ? [] : recentWork(workspaceId),
  );
  useEffect(() => {
    if (!active) {
      setPanel(null);
      return;
    }
    setVisit(recordVisit(workspaceId, new Date(), files));
    setWork(embeddedDialogs ? [] : recentWork(workspaceId));
  }, [active, workspaceId, files, embeddedDialogs]);
  const brief = briefNotes(data).find(
    (note) => note.pinned || data.settings.body.briefNoteIds.includes(note.id),
  );
  const conversation = leftOff(
    data,
    sessions,
    workspaceId,
    transcript,
    payloadText,
  );
  const continuation =
    props.onOpenWork &&
    (!conversation ||
      (!conversation.draft &&
        Date.parse(work[0]?.at ?? "") >=
          Date.parse(conversation.session.updatedAt)))
      ? work[0]
      : undefined;
  // With two or more places to return to, each gets its own tile.
  const tiles = props.onOpenWork ? pickUpTiles(work, conversation) : [];
  const derived = thin
    ? []
    : [
        draftBlock(data, signals),
        syncBlock(data),
        roundBlock(signals),
        repositoryBlock(signals, new Date()),
      ].filter((block): block is OverviewBlock => Boolean(block));
  const changed = (map?.exhibits ?? [])
    .filter(isBehind)
    .map((item): ReturnType<typeof attentionRows>[number] => ({
      id: "output:" + item.id,
      text: exhibitName(item),
      category: "decision",
      detail:
        item.state.state === "behind_script"
          ? "Older than its script"
          : "Older than its data",
      version: JSON.stringify(item.state),
      action: {
        kind: "tab",
        tab: "exhibits",
        label: "Inspect",
        targetId: item.id,
      },
    }));
  const attention = orderAttention(
    [...changed, ...attentionRows(data, derived)],
    preferences,
  );
  const due = attention.filter((row) => !deferred(row, preferences));
  const since = thin ? null : sinceBlock(data, signals, visit);
  // What changed since the last visit, in the paper's terms and by who did it.
  const history = useProjectSince({
    workspaceId,
    root: workspace?.root ?? null,
    since: visit.since,
    enabled: active && !thin,
    stamp,
  });
  const caught = useMemo(() => {
    if (thin) return null;
    const input = catchUpInput({
      data,
      signals,
      visit,
      map,
      history,
      sessions: own,
      now: Date.now(),
    });
    return input ? catchUp(input) : null;
  }, [thin, data, signals, visit, map, history, own]);
  const showCatchUp = Boolean(caught?.groups.length);
  // Proofs to reread are those whose statements changed since the last visit.
  const theory = useMemo(
    () => (map?.statements?.length ? theoryRows(map, history) : []),
    [map, history],
  );
  const coverage = useMemo(
    () =>
      signals.responses?.length
        ? responseCoverage(signals.responses, data.applications, map)
        : null,
    [signals.responses, data.applications, map],
  );
  // Automations are not in the catch-up; their rows stay in its pane.
  const automationRows = since?.rows.filter((row) =>
    row.id.startsWith("automation-"),
  );
  const detailBlock = [...derived, showCatchUp ? null : since].find(
    (block) => block?.id === panel,
  );
  const repository = signals.repository;
  const close = () => setPanel(null);
  const sessionMenu = useContextMenu<(typeof own)[number]>();
  const menuSession = sessionMenu.target;
  const [filesFor, setFilesFor] = useState<string | null>(null);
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
  const savePreferences = (next: AttentionPreferences) => {
    try {
      if (!embeddedDialogs) saveAttentionPreferences(workspaceId, next);
      setPreferences(next);
    } catch {
      props.reportError("The priority could not be saved. Please try again.");
    }
  };
  const acknowledge = () => {
    try {
      setVisit(
        embeddedDialogs
          ? { since: new Date().toISOString(), baseline: null }
          : markActivitySeen(workspaceId, new Date(), files),
      );
      close();
    } catch {
      props.reportError("The activity marker could not be saved.");
    }
  };
  const hasDocuments = data.papers.some(
    (item) => item.revision && !item.paper.archived,
  );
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
  const workingSet = (
    <section className="overview-card overview-paper" aria-label="Working set">
      <div className="overview-card-heading">
        <h2>Working set</h2>
        {(work.length > 0 || own.length > 0) && (
          <button
            type="button"
            className="project-home-link"
            onClick={() => setPanel("conversation")}
          >
            Recent work →
          </button>
        )}
        <button
          type="button"
          className="ui-button"
          onClick={() => setPanel("add")}
        >
          <WorkspaceIcon name="plus" />
          Add
        </button>
      </div>
      {tiles.length > 0 ? (
        <section className="overview-pickup" aria-label="Resume work">
          <div className="overview-pickup-tiles">
            {tiles.map((tile) => (
              <button
                key={tile.id}
                aria-label={
                  tile.sessionId && tiles.length === 1
                    ? "Resume conversation →"
                    : undefined
                }
                type="button"
                className="overview-pickup-tile"
                title={tile.where}
                onClick={() =>
                  tile.sessionId
                    ? onResume(tile.sessionId)
                    : tile.work && props.onOpenWork?.(tile.work)
                }
              >
                <span className="overview-pickup-label">
                  {tile.label} · {projectDate(tile.at)}
                </span>
                <strong>{tile.title}</strong>
                <span className="overview-pickup-where">
                  {tile.draft ? "Unsent draft · " : ""}
                  {tile.where}
                </span>
              </button>
            ))}
          </div>
        </section>
      ) : !hasDocuments || continuation || conversation ? (
        <section className="overview-resume" aria-label="Resume work">
          <h3 title={continuation?.title ?? conversation?.session.title}>
            {continuation?.title ??
              conversation?.session.title ??
              "What would you like to work on?"}
          </h3>
          {(continuation || conversation) && (
            <p className="overview-resume-excerpt">
              {continuation
                ? continuation.location
                  ? `${continuation.location.path}${continuation.location.line ? ` · line ${continuation.location.line}` : ""}`
                  : continuation.tab === "documents"
                    ? "Saved document"
                    : "Your working view"
                : (conversation?.draft ?? conversation?.lastAsk)}
            </p>
          )}
          <div className="overview-card-footer">
            <span className="overview-meta">
              {continuation
                ? projectDate(continuation.at)
                : conversation
                  ? `${conversation.draft ? "Unsent draft · " : ""}${projectDate(conversation.session.updatedAt)}`
                  : ""}
            </span>
            <button
              type="button"
              className="ui-button ui-button--primary"
              onClick={() =>
                continuation
                  ? props.onOpenWork?.(continuation)
                  : conversation
                    ? onResume(conversation.session.id)
                    : onStartConversation()
              }
            >
              {continuation
                ? "Continue work"
                : conversation
                  ? "Resume conversation"
                  : "Start conversation"}{" "}
              →
            </button>
          </div>
        </section>
      ) : null}
      <OverviewWorkingSet
        limit={4 - (tiles.length || (continuation || conversation ? 1 : 0))}
        recentRevisions={tiles.flatMap((t) =>
          t.work?.revisionId ? [t.work.revisionId] : [],
        )}
        data={data}
        workspace={workspace}
        onAction={act}
        onError={props.reportError}
      />
      <div className="overview-card-footer overview-actions">
        {hasDocuments && (
          <button
            type="button"
            className="project-home-link"
            onClick={() => navigateTab("documents")}
          >
            All documents →
          </button>
        )}
        <button
          type="button"
          className="project-home-link"
          onClick={() =>
            workspace?.root ? navigateTab("files") : props.onAttachFolder()
          }
        >
          {workspace?.root ? "Open files" : "Attach folder"} →
        </button>
        {derived.some((block) => block.id === "draft") && (
          <button
            type="button"
            className="project-home-link"
            data-project-tour="open-report"
            onClick={() => setPanel("draft")}
          >
            Builds & reviews →
          </button>
        )}
      </div>
    </section>
  );
  const attentionCard = due.length > 0 && (
    <section
      className="overview-card overview-decisions"
      aria-label="Attention"
    >
      <div className="overview-card-heading">
        <h2>Attention · {due.length}</h2>
        <button
          type="button"
          className="project-home-link"
          onClick={() => setPanel("needs")}
        >
          All items →
        </button>
      </div>
      <OverviewAttention
        rows={attention}
        preferences={preferences}
        onPreferences={savePreferences}
        onAction={act}
        preview
      />
    </section>
  );
  const sinceCard = showCatchUp ? (
    <OverviewSince
      catchUp={caught!}
      onAction={act}
      onOpen={() => setPanel("since")}
      onSeen={acknowledge}
    />
  ) : (
    since && (
      <section
        className="overview-card overview-activity"
        aria-label="Recent changes"
      >
        <div className="overview-card-heading">
          <h2>Since your last visit</h2>
          <button
            type="button"
            className="project-home-link"
            onClick={() => setPanel("since")}
          >
            Inspect changes →
          </button>
        </div>
        <OverviewRows block={since} preview onAction={act} pageSize={2} />
      </section>
    )
  );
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
                ← All projects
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
          {inDesk && map?.paper && <OverviewStatus map={map} onAction={act} />}
        </div>
        <div className="overview-actions">
          <button
            type="button"
            className={action}
            onClick={onStartConversation}
          >
            Ask
          </button>
          <button
            type="button"
            className={action}
            data-project-tour="brief"
            onClick={() => {
              setNoteId(undefined);
              setPanel("brief");
            }}
          >
            Context
          </button>
          <button
            type="button"
            className={action}
            onClick={() => setPanel("options")}
            aria-haspopup="dialog"
          >
            <WorkspaceIcon name="settings" />
            Options
          </button>
        </div>
      </header>
      {due[0]?.category === "blocker" ? (
        <>
          {attentionCard}
          {watchNotice}
        </>
      ) : (
        <>
          {watchNotice}
          {attentionCard}
        </>
      )}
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
      {!inDesk && map?.paper && <OverviewStatus map={map} onAction={act} />}
      {!waiting && (
        <div className="overview-columns overview-summary">
          <div>{workingSet}</div>
          {sinceCard && <div>{sinceCard}</div>}
        </div>
      )}
      <div className="overview-inventory">
        {map && !map.paper && map.state !== "empty" && (
          <OverviewFolder map={map} onAction={act} onReload={reading.reload} />
        )}

        {map && !map.paper && Boolean(reading.checks?.checks.length) && (
          <OverviewChecks
            checks={reading.checks}
            loading={reading.loading}
            onAction={act}
          />
        )}
      </div>
      {waiting && (
        <p className="overview-meta overview-reading" role="status">
          Reading the project folder…
        </p>
      )}
      {map?.paper && (
        <div className="overview-columns">
          <div>
            <OverviewPaper
              map={map}
              changes={caught?.sections}
              onAction={act}
            />
            <OverviewExhibits map={map} onAction={act} />
            <OverviewTheory rows={theory} onAction={act} />
          </div>
          <div>
            <OverviewChecks
              checks={reading.checks}
              loading={reading.loading}
              onAction={act}
            />
            {coverage && (
              <OverviewResponses coverage={coverage} onAction={act} />
            )}
          </div>
        </div>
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
          {attention.length > 0 && !due.length && (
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
            Action items →
          </button>
        </div>
      </footer>
      <OverviewDialog
        onClose={close}
        error={props.error}
        onDismissError={props.onDismissError}
        busy={props.busy}
        open={active && panel !== null}
        title={
          panel === "draft"
            ? "Builds & reviews"
            : (detailBlock?.title ??
              {
                brief: "Project context",
                notes: "Project context",
                options: "Project options",
                add: "Add to project",
                conversation: "Recent work",
                needs: "Attention",
                since: caught?.title ?? "Recent changes",
              }[panel ?? ""] ??
              "Attention")
        }
      >
        <OverviewPane open={active && (panel === "brief" || panel === "notes")}>
          <OverviewBrief
            {...props}
            selectedNoteId={noteTarget.id}
            selectedNoteRequest={noteTarget.request}
            onAsk={(prompt, context) => {
              close();
              onAsk(prompt, context);
            }}
          />
        </OverviewPane>
        <OverviewPane open={active && panel === "options"}>
          {props.options?.(close, active && panel === "options") ?? (
            <button
              type="button"
              className="ui-button"
              onClick={() => navigateTab("project-settings")}
            >
              Project settings
            </button>
          )}
        </OverviewPane>
        <OverviewPane open={active && panel === "needs"}>
          {data.tasksCursor && (
            <p className="overview-meta">
              More action items may be available in All action items.
            </p>
          )}
          <OverviewAttention
            rows={attention}
            preferences={preferences}
            onPreferences={savePreferences}
            onAction={act}
          />
          <button
            type="button"
            className="ui-button"
            onClick={() => navigateTab("tasks")}
          >
            All action items
          </button>
        </OverviewPane>
        <OverviewPane open={active && panel === "add"}>
          <div className="overview-tool-grid">
            <button
              type="button"
              className="ui-button"
              onClick={() => {
                close();
                props.onImportPaper(false);
              }}
            >
              Add document
            </button>
            <button
              type="button"
              className="ui-button"
              onClick={() => {
                close();
                props.onImportPaper(true);
              }}
            >
              Import LaTeX folder
            </button>
            <button
              type="button"
              className="ui-button"
              onClick={() => {
                close();
                workspace?.root ? setTab("files") : props.onAttachFolder();
              }}
            >
              {workspace?.root ? "Open files" : "Attach folder"}
            </button>
            <button
              type="button"
              className="ui-button"
              onClick={() => setPanel("notes")}
            >
              Add a note
            </button>
            <button
              type="button"
              className="ui-button"
              onClick={() => navigateTab("tasks")}
            >
              Add an action item
            </button>
          </div>
        </OverviewPane>
        <OverviewPane open={active && Boolean(detailBlock)}>
          {detailBlock && (
            <OverviewRows
              key={detailBlock.id}
              block={detailBlock}
              busy={loading}
              onAction={act}
              pageSize={6}
            />
          )}
          {panel === "since" && (
            <button
              type="button"
              className="ui-button"
              disabled={loading}
              onClick={acknowledge}
            >
              Mark these changes seen
            </button>
          )}
          {panel === "repository" && (
            <button
              type="button"
              className="ui-button"
              onClick={() => navigateTab("version-control")}
            >
              Version control
            </button>
          )}
        </OverviewPane>
        <OverviewPane open={active && showCatchUp && panel === "since"}>
          {caught && (
            <CatchUpPane
              catchUp={caught}
              busy={loading}
              onAction={act}
              onSeen={acknowledge}
            />
          )}
          {since && automationRows?.length ? (
            <OverviewRows
              block={{ ...since, title: "Automations", rows: automationRows }}
              onAction={act}
              pageSize={3}
            />
          ) : null}
        </OverviewPane>
        <OverviewPane open={active && panel === "draft"}>
          <OverviewSources
            signals={signals}
            onRefresh={reload}
            tasksPartial={Boolean(data.tasksCursor)}
          />
        </OverviewPane>
        <OverviewPane open={active && panel === "conversation"}>
          {work.map((item) => (
            <div className="overview-conversation" key={item.id}>
              <span>
                {item.title}
                <small>{projectDate(item.at)}</small>
              </span>
              <button
                type="button"
                className="project-home-link"
                onClick={() => {
                  close();
                  props.onOpenWork?.(item);
                }}
              >
                Continue →
              </button>
            </div>
          ))}
          {own.map((session) => (
            <div
              className="overview-conversation"
              key={session.id}
              onContextMenu={sessionMenu.onContextMenu(session)}
            >
              <span>
                {session.title}
                <small>{projectDate(session.updatedAt)}</small>
              </span>
              <button
                type="button"
                className="project-home-link"
                onClick={() => {
                  close();
                  onResume(session.id);
                }}
              >
                Resume conversation →
              </button>
            </div>
          ))}
          {menuSession && (
            <ContextMenu
              menu={sessionMenu}
              label={`Actions for ${menuSession.title}`}
            >
              <ConversationMenuItems
                session={menuSession}
                onOpen={() => {
                  close();
                  onResume(menuSession.id);
                }}
                onShowAutomationFiles={() => setFilesFor(menuSession.id)}
              />
            </ContextMenu>
          )}
          {filesFor && (
            <AutomationFilesDialog
              sessionId={filesFor}
              onClose={() => setFilesFor(null)}
            />
          )}
        </OverviewPane>
      </OverviewDialog>
    </div>
  );
}
