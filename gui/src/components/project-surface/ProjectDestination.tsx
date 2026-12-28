import { lazy, Suspense, useMemo, useState, useEffect } from "react";
import { workspaceDestinations } from "../../lib/workspaceNavigation";
import useRouteSnapshot from "../../hooks/useRouteSnapshot";
import { flushDrafts } from "../../lib/flushDrafts";
import { projectClient } from "../../lib/projectClient";
import {
  captureSourceContext,
  researchDraftInstruction,
} from "../../lib/researchContext";
import type { FilePassage } from "../file-workspace/FileWorkspace";
import { appEvents } from "../../lib/appEvents";
import { documentSourcePath } from "../../lib/project-overview/documentSource";
import {
  rememberWork,
  type RecentWork,
} from "../../lib/project-overview/continuation";
import type { OverviewAction } from "../../lib/project-overview/types";
import { projectMapStamp } from "../../lib/project-overview/stamp";
import type { OpenResearchObject } from "../../lib/deskClient";
import type { FileLocation } from "../../lib/fileLinks";
import RetainedWorkspaceView from "../RetainedWorkspaceView";
import { ProjectChatsOutlet } from "../WorkspaceChatList";
import ResearchReaderBoundary from "../ResearchReaderBoundary";
import ObjectPane from "../research-desk/ObjectPane";
import ProjectOverview from "./ProjectOverview";
import ProjectSettings from "./ProjectSettings";
import ProjectActionItems from "./ProjectActionItems";
import { requestComposer } from "./composerRequest";
import ProjectReviews, { reviewStarter } from "./ProjectReviews";
import { NotesPage } from "./NotesList";
import Button from "../../ui/Button";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";
import EmptyState from "../../ui/EmptyState";
import { renameProject } from "../projectActions";
import ProjectChanges from "./ProjectChanges";
import ProjectFileWorkspace from "./ProjectFileWorkspace";
import ProjectDocuments from "./ProjectDocuments";
import FolderScope, { FolderBar } from "./FolderScope";
import {
  folderClient,
  pathIn,
  splitFolderPath,
  type ProjectFolder,
} from "../../lib/projectFolders";
import ProjectPage from "./ProjectPage";
import ProjectExhibits from "./map/ProjectExhibits";
import ProjectChecksPage from "./map/ProjectChecksPage";
import ProjectJournal from "./map/ProjectJournal";
import ProjectAsk from "./map/ProjectAsk";
import { projectSessions } from "../../lib/project-overview/conversations";
import type { SurfaceApi, ProjectTab } from "./shared";
import type { ProjectReadingState } from "./useProjectReadingState";
import type { ProjectSelectionActions } from "./useProjectSelectionActions";
import type { WorkspaceProjectSurfaceProps } from "./types";
import "./ProjectPage.css";
const ResearchStudio = lazy(() => import("../WorkspaceResearchStudio"));
const ResearchPanel = lazy(() => import("../WorkspaceResearchPanel"));

/** The research panel tab each panel-backed view shows. */
const panelTab = {
  execution: "results",
  review: "release",
  exchange: "release",
} as const;

const listed = new WeakMap<object, string[]>();
/** Kept per reading: the file tree re-lists the folder when this changes. */
function listedPaths(data: SurfaceApi["data"]) {
  const inventory = data.inventory;
  if (!inventory) return NO_PATHS;
  const known = listed.get(inventory);
  if (known) return known;
  const paths = inventory.body.files.filter((f) => f.hash).map((f) => f.path);
  listed.set(inventory, paths);
  return paths;
}
const NO_PATHS: string[] = [];

interface Props extends Pick<
  WorkspaceProjectSurfaceProps,
  | "sessions"
  | "onResumeSession"
  | "onStartConversation"
  | "onAllProjects"
  | "onConversation"
  | "onReviewHandoff"
  | "navigationInSidebar"
  | "snapshot"
  | "onSnapshot"
> {
  api: SurfaceApi;
  reading: ProjectReadingState;
  selectionActions: ProjectSelectionActions;
  busy: boolean;
  tab: ProjectTab;
  object: OpenResearchObject | null;
  setObject: (object: OpenResearchObject | null) => void;
  comparison: OpenResearchObject | null;
  setComparison: (object: OpenResearchObject | null) => void;
  fileLocation: FileLocation | null;
  refresh: () => Promise<void>;
  /** Reloads project data after a write in an embedded view. */
  onChanged: () => void;
  clearError: () => void;
  error?: string | null;
  watch: boolean;
  setWatch: (watch: boolean) => void;
  attachFolder: () => Promise<void>;
  importPaper: (folder?: boolean) => Promise<void>;
  addVersion: () => Promise<void>;
  /** The project's folders, the main one first. */
  folders: ProjectFolder[];
}

export default function ProjectDestination({
  api,
  reading,
  selectionActions,
  busy,
  object,
  setObject,
  comparison,
  setComparison,
  fileLocation,
  refresh,
  onChanged,
  clearError,
  error,
  watch,
  setWatch,
  attachFolder,
  importPaper,
  addVersion,
  sessions = [],
  onResumeSession,
  onStartConversation,
  onAllProjects,
  onConversation,
  onReviewHandoff,
  navigationInSidebar,
  snapshot,
  onSnapshot,
  tab,
  folders,
}: Props) {
  const { workspaceId, data, workspace, run, reportError, setTab } = api;
  // A request counter, as for responses, so opening the same edit again
  // re-selects it after the researcher picked another one by hand.
  const [checkpointTarget, setCheckpointTarget] = useState<{
    id?: string;
    request: number;
  }>({ request: 0 });
  // Files and Changes show one of the project's folders at a time.
  const [folderId, setFolderId] = useState<string | null>(null);
  const folder =
    folders.find((item) => item.id === folderId && !item.main) ?? null;
  const openedFile = useMemo(() => {
    // A path in another folder waits until the folders are known.
    if (!fileLocation || (fileLocation.path.startsWith("@") && !folders.length))
      return { folder: null, location: null };
    const { folder, path } = splitFolderPath(fileLocation.path, folders);
    return { folder, location: { ...fileLocation, path } };
  }, [fileLocation, folders]);
  useEffect(() => {
    if (openedFile.location) setFolderId(openedFile.folder?.id ?? null);
  }, [openedFile]);
  // A link to an edit opens the folder the edit was made in.
  const editTarget = checkpointTarget.id;
  useEffect(() => {
    if (!editTarget || folders.length < 2) return;
    let live = true;
    void folderClient
      .ofEdit(workspaceId, editTarget)
      .then((id) => {
        if (live && id) setFolderId(id === workspaceId ? null : id);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [workspaceId, editTarget, checkpointTarget.request, folders.length]);
  const { route, revision } = useRouteSnapshot();
  const linkedEdit =
    route.page === "workspace" &&
    route.projectId === workspaceId &&
    route.destination === "edits"
      ? route.editId
      : undefined;
  const linkedFolder =
    route.page === "workspace" && route.projectId === workspaceId
      ? route.folderId
      : undefined;
  useEffect(() => {
    if (linkedFolder)
      setFolderId(linkedFolder === workspaceId ? null : linkedFolder);
  }, [linkedFolder, revision, workspaceId]);
  useEffect(() => {
    if (linkedEdit)
      setCheckpointTarget((previous) => ({
        id: linkedEdit,
        request: previous.request + 1,
      }));
  }, [linkedEdit, revision]);
  // Load the list on first use, then retain its unsaved revision notes when hidden.
  const [reviewsBeside, setReviewsBeside] = useState<boolean>();
  const [selectingRevisions, setSelectingRevisions] = useState(false);
  const [responseTarget, setResponseTarget] = useState<{
    id?: string;
    request: number;
  }>({ request: 0 });
  const [executionTarget, setExecutionTarget] = useState<{
    id?: string;
    request: number;
  }>({ request: 0 });
  const [exhibitTarget, setExhibitTarget] = useState<{
    id?: string;
    request: number;
  }>({ request: 0 });
  const [checkTarget, setCheckTarget] = useState<{
    id?: string;
    request: number;
  }>({ request: 0 });
  // The map views read the folder again only when the project's data changed.
  const mapStamp = useMemo(
    () => projectMapStamp(data, folders),
    [data, folders],
  );
  const askSource = async (
    passage: FilePassage & { checkpointId?: string | null },
    prompt?: string,
  ) => {
    const { path, hash, checkpointId, ...selection } = passage;
    const context = await captureSourceContext(workspaceId, {
      path: pathIn(folder, path),
      expectedHash: hash,
      checkpointId: checkpointId ?? null,
      selection,
    });
    await onConversation(
      prompt ??
        `Please help with the selected passage in ${pathIn(folder, path)}. ${researchDraftInstruction}`,
      undefined,
      context,
    );
  };
  const askFile = async (path: string) => {
    const context = await captureSourceContext(workspaceId, {
      path: pathIn(folder, path),
      expectedHash: null,
      checkpointId: null,
      selection: null,
    });
    await onConversation(
      `Please help with ${pathIn(folder, path)}. ${researchDraftInstruction}`,
      undefined,
      context,
    );
  };
  const openTarget = (action: OverviewAction) => {
    setObject(null);
    if (action.kind === "file")
      appEvents.emit("open-file", { workspaceId, location: action.location });
    if (action.kind === "tab") {
      if (action.tab === "tasks" && action.targetId)
        api.setTaskId(action.targetId);
      if (action.tab === "edits")
        setCheckpointTarget((previous) => ({
          id: action.targetId,
          request: previous.request + 1,
        }));
      if (action.tab === "responses")
        setResponseTarget((previous) => ({
          id: action.targetId,
          request: previous.request + 1,
        }));
      if (action.tab === "execution")
        setExecutionTarget((previous) => ({
          id: action.targetId,
          request: previous.request + 1,
        }));
      if (action.tab === "exhibits")
        setExhibitTarget((previous) => ({
          id: action.targetId,
          request: previous.request + 1,
        }));
      if (action.tab === "checks")
        setCheckTarget((previous) => ({
          id: action.targetId,
          request: previous.request + 1,
        }));
      setTab(action.tab);
    }
  };
  // Stable across renders: the file tree re-lists the folder when this changes.
  const filePaths = useMemo(
    () =>
      data.inventory?.body.files.filter((f) => f.hash).map((f) => f.path) ?? [],
    [data.inventory],
  );
  const {
    revisionId,
    setRevisionId,
    pinnedRevision,
    setPinnedRevision,
    initialSelection,
    setInitialSelection,
    pinnedSelection,
  } = reading;
  const {
    selectionAction,
    setSelectionAction,
    selectionBody,
    setSelectionBody,
    selection,
    submitSelection,
    openAnchors,
  } = selectionActions;
  const [historicalOwner, setHistoricalOwner] = useState<{
    revisionId: string;
    paperId: string;
  } | null>(null);
  const selectedDocument =
    data.papers.find((p) => p.revision?.id === revisionId) ??
    data.papers.find(
      (p) =>
        historicalOwner?.revisionId === revisionId &&
        p.paper.id === historicalOwner.paperId,
    );
  useEffect(() => {
    if (object) return;
    if (
      (tab === "documents" || tab === "writing") &&
      revisionId &&
      selectedDocument
    )
      rememberWork(workspaceId, {
        id: `${tab}:${revisionId}`,
        title: selectedDocument.paper.title,
        tab,
        revisionId,
      });
  }, [workspaceId, tab, revisionId, selectedDocument?.paper.title, object]);
  const openDocument = (
    id: string,
    mode: "read" | "edit" | "compare" = "read",
  ) => {
    setObject(null);
    setRevisionId(id);
    setInitialSelection(undefined);
    if (mode === "compare") setPinnedRevision(id);
    setTab(mode === "edit" ? "writing" : "documents");
  };
  const openWork = async (work: RecentWork) => {
    if (work.revisionId) {
      // Check historical captures too; never silently substitute another version.
      await projectClient.read(workspaceId, work.revisionId);
      openDocument(work.revisionId, work.tab === "writing" ? "edit" : "read");
    } else if (work.location)
      openTarget({ kind: "file", label: "Open", location: work.location });
    else
      openTarget({
        kind: "tab",
        label: "Open",
        tab: work.tab,
        targetId: work.targetId,
      });
  };
  useEffect(() => {
    let live = true;
    if (revisionId && !selectedDocument)
      void projectClient
        .read(workspaceId, revisionId)
        .then((view) => {
          if (live)
            setHistoricalOwner({ revisionId, paperId: view.revision.paperId });
        })
        .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [workspaceId, revisionId, selectedDocument?.paper.id]);
  const documentPath = selectedDocument
    ? (data.settings.body.outputSources?.[selectedDocument.paper.id] ??
      documentSourcePath(selectedDocument, workspace?.root, filePaths))
    : null;
  const studio = (view: "writing" | "responses") =>
    view === "writing" && revisionId && !selectedDocument ? (
      <div className="p-4">
        <Spinner label="Loading document…" />
      </div>
    ) : (
      <Suspense
        fallback={
          <div className="p-4">
            <Spinner label="Loading research tools…" />
          </div>
        }
      >
        <ResearchStudio
          key={
            view === "writing"
              ? `${view}:${selectedDocument?.paper.id ?? "project"}`
              : view
          }
          documentId={
            view === "writing" ? selectedDocument?.paper.id : undefined
          }
          documentPath={view === "writing" ? documentPath : undefined}
          active={!object && tab === view}
          tool={view === "writing" ? "manuscript" : view}
          workspaceId={workspaceId}
          data={data}
          onRefresh={refresh}
          responseTargetId={responseTarget.id}
          responseTargetRequest={responseTarget.request}
          onResponseOpen={(id, title) =>
            rememberWork(workspaceId, {
              id: `response:${id}`,
              tab: "responses",
              targetId: id,
              title,
            })
          }
          onAskSource={(passage) => void askSource(passage).catch(reportError)}
          onAsk={(prompt, context) =>
            onConversation(prompt, undefined, context)
          }
          onRelatedTarget={(tab, targetId) =>
            openTarget({
              kind: "tab",
              label: "Open linked work",
              tab,
              targetId,
            })
          }
          onDocument={(id, passage) => {
            setRevisionId(id);
            setInitialSelection(
              passage && {
                revisionId: id,
                revisionHash:
                  data.papers.find((p) => p.revision?.id === id)?.revision
                    ?.contentHash ?? "",
                start: passage.start,
                end: passage.end,
                page: null,
                region: null,
                quote: "",
              },
            );
            setTab("documents");
          }}
          onAnchors={openAnchors}
          onReviewHandoff={onReviewHandoff}
        />
      </Suspense>
    );
  const reviewEdit = (id: string) => {
    onChanged();
    openTarget({
      kind: "tab",
      tab: "edits",
      label: "Assistant edits",
      targetId: id,
    });
  };
  const files = (scoped: SurfaceApi, changed: () => void) => (
    <ProjectFileWorkspace
      onReviewCopy={reviewEdit}
      key={scoped.workspaceId}
      workspace={scoped.workspace}
      snapshot={snapshot?.session.workspaceId === workspaceId ? snapshot : null}
      active={!object && tab === "files"}
      onSnapshot={onSnapshot}
      onError={scoped.reportError}
      onChanged={changed}
      workspaceId={scoped.workspaceId}
      paths={
        scoped.workspaceId === workspaceId
          ? filePaths
          : listedPaths(scoped.data)
      }
      initial={
        (openedFile.folder?.id ?? workspaceId) === scoped.workspaceId
          ? openedFile.location
          : null
      }
      onNavigate={(location) => {
        if (tab !== "files") return;
        const path = pathIn(folder, location.path);
        rememberWork(workspaceId, {
          id: `file:${path}`,
          title: location.path.split("/").at(-1) ?? location.path,
          tab: "files",
          location: { ...location, path },
        });
      }}
      onSaved={changed}
      onAsk={(passage, prompt) =>
        void askSource(passage, prompt).catch(reportError)
      }
      onAskFile={(path) => void askFile(path).catch(reportError)}
    />
  );
  const changes = (scoped: SurfaceApi, changed: () => void) => (
    <ProjectChanges
      key={scoped.workspaceId}
      api={scoped}
      tab={tab}
      active={!object && (tab === "edits" || tab === "version-control")}
      selectedCheckpointId={checkpointTarget.id}
      selectedCheckpointRequest={checkpointTarget.request}
      onConversation={onConversation}
      onAttachFolder={() => void attachFolder()}
      onFilesChanged={changed}
    />
  );
  return (
    <fieldset disabled={busy} className="contents">
      <ProjectAsk
        output={
          tab === "writing" || tab === "documents"
            ? (documentPath ?? undefined)
            : undefined
        }
        workspaceId={workspaceId}
        root={workspace?.root ?? null}
        stamp={mapStamp}
        applications={data.applications}
        active={!object}
        onConversation={(text, context) =>
          run(() => onConversation(text, undefined, context))
        }
        onOpen={openTarget}
        reportError={reportError}
      />
      {object && (
        <div className="flex min-h-0 flex-1 gap-3 p-4">
          <ResearchReaderBoundary
            key={`object:${object.id}:${object.revision}`}
          >
            <ObjectPane
              workspaceId={workspaceId}
              object={object}
              onError={reportError}
              onClose={() => setObject(null)}
              onPin={() => setComparison(object)}
            />
          </ResearchReaderBoundary>
          {comparison && (
            <ResearchReaderBoundary
              key={`comparison:${comparison.id}:${comparison.revision}`}
            >
              <ObjectPane
                workspaceId={workspaceId}
                object={comparison}
                onError={reportError}
                onClose={() => setComparison(null)}
              />
            </ResearchReaderBoundary>
          )}
        </div>
      )}
      <RetainedWorkspaceView active={!object && tab === "overview"}>
        <div className="project-overview-host">
          <ProjectOverview
            busy={busy}
            key={workspaceId}
            {...api}
            error={error}
            onDismissError={clearError}
            sessions={sessions}
            active={!object && tab === "overview"}
            transcript={
              snapshot
                ? { sessionId: snapshot.session.id, items: snapshot.items }
                : null
            }
            onAsk={(prompt, context) =>
              void run(() => onConversation(prompt, undefined, context))
            }
            showProjectName={navigationInSidebar}
            onResume={(id) =>
              void run(() => onResumeSession?.(id) ?? Promise.resolve())
            }
            onStartConversation={() =>
              void run(() =>
                onStartConversation
                  ? onStartConversation()
                  : onConversation(""),
              )
            }
            onAllProjects={onAllProjects}
            onOpenDocument={openDocument}
            onOpenTarget={openTarget}
            onOpenWork={(work) => void openWork(work).catch(reportError)}
            onImportPaper={(folder) => void importPaper(folder)}
            onAttachFolder={() => void attachFolder()}
          />
        </div>
      </RetainedWorkspaceView>
      <RetainedWorkspaceView active={!object && tab === "checks"}>
        <ProjectPage view="checks">
          <ProjectChecksPage
            workspaceId={workspaceId}
            root={workspace?.root ?? null}
            stamp={mapStamp}
            active={!object && tab === "checks"}
            targetId={checkTarget.id}
            targetRequest={checkTarget.request}
            onOpenFile={(location) =>
              openTarget({ kind: "file", label: "Open", location })
            }
            onOpenExhibit={(id) =>
              openTarget({
                kind: "tab",
                label: "Show",
                tab: "exhibits",
                targetId: id,
              })
            }
            onAttachFolder={() => void attachFolder()}
          />
        </ProjectPage>
      </RetainedWorkspaceView>
      <RetainedWorkspaceView active={!object && tab === "journal"}>
        <ProjectPage view="journal">
          <ProjectJournal
            workspaceId={workspaceId}
            root={workspace?.root ?? null}
            data={data}
            sessions={projectSessions(sessions, workspaceId)}
            stamp={mapStamp}
            active={!object && tab === "journal"}
            onAction={(action) =>
              action.kind === "document"
                ? openDocument(action.revisionId, action.mode)
                : action.kind === "notes"
                  ? openTarget({ kind: "tab", label: "Notes", tab: "memory" })
                  : openTarget(action)
            }
          />
        </ProjectPage>
      </RetainedWorkspaceView>
      <RetainedWorkspaceView active={!object && tab === "exhibits"}>
        <ProjectExhibits
          sourcePaths={filePaths}
          outputRoots={data.papers
            .filter((p) => !p.paper.archived)
            .map(
              (p) =>
                data.settings.body.outputSources?.[p.paper.id] ??
                documentSourcePath(p, workspace?.root, filePaths),
            )
            .filter((p): p is string => Boolean(p))}
          onReviewCopy={(id) => {
            onChanged();
            openTarget({
              kind: "tab",
              tab: "edits",
              label: "Assistant edits",
              targetId: id,
            });
          }}
          workspaceId={workspaceId}
          root={workspace?.root ?? null}
          stamp={mapStamp}
          active={!object && tab === "exhibits"}
          targetId={exhibitTarget.id}
          targetRequest={exhibitTarget.request}
          onOpenFile={(location) =>
            openTarget({ kind: "file", label: "Open", location })
          }
          onAsk={(prompt) => void run(() => onConversation(prompt))}
          onAttachFolder={() => void attachFolder()}
          reportError={reportError}
        />
      </RetainedWorkspaceView>
      <RetainedWorkspaceView active={!object && tab === "memory"}>
        <ProjectPage view="memory">
          <NotesPage
            {...api}
            paperId={
              snapshot?.session.workspaceId === workspaceId
                ? snapshot.session.paperId
                : null
            }
          />
        </ProjectPage>
      </RetainedWorkspaceView>
      <RetainedWorkspaceView active={!object && tab === "tasks"}>
        <ProjectPage view="tasks">
          <ProjectActionItems
            {...api}
            onStartEdit={() => {
              // An action item belongs to the main folder, even if Changes
              // was last inspecting a proposal in a further folder.
              setFolderId(null);
              setCheckpointTarget({ request: 0 });
              requestComposer(workspaceId, "edit");
            }}
          />
        </ProjectPage>
      </RetainedWorkspaceView>
      <RetainedWorkspaceView active={!object && tab === "conversations"}>
        <ProjectPage view="conversations">
          {/* The workspace page supplies the list with its session actions. */}
          <ProjectChatsOutlet
            fallback={
              <EmptyState
                title="No conversations yet."
                action={
                  <Button
                    onClick={() =>
                      void run(() =>
                        onStartConversation
                          ? onStartConversation()
                          : onConversation(""),
                      )
                    }
                  >
                    New conversation
                  </Button>
                }
              />
            }
          />
        </ProjectPage>
      </RetainedWorkspaceView>
      <RetainedWorkspaceView active={!object && tab === "reviews"}>
        <ProjectPage view="reviews">
          <ProjectReviews
            workspaceId={workspaceId}
            workspaceName={workspace?.name}
            documents={data.papers}
            workspaceRoot={workspace?.root ?? null}
            onChanged={onChanged}
            onSelectingChange={setSelectingRevisions}
            startReview={
              <Button
                variant={selectingRevisions ? "default" : "primary"}
                onClick={reviewStarter(data.papers, () => setTab("review"))}
              >
                Start a review
              </Button>
            }
            active={!object && tab === "reviews"}
          />
        </ProjectPage>
      </RetainedWorkspaceView>
      <RetainedWorkspaceView active={!object && tab === "project-settings"}>
        <ProjectPage
          view="project-settings"
          action={
            <Button onClick={() => void renameProject(workspaceId)}>
              Rename project…
            </Button>
          }
        >
          <ProjectSettings
            {...api}
            active={!object && tab === "project-settings"}
            watch={watch}
            setWatch={setWatch}
            onChanged={onChanged}
            onImportPaper={(folder) => void importPaper(folder)}
            onAttachFolder={() => void attachFolder()}
            folders={folders}
            onShowFolder={setFolderId}
          />
        </ProjectPage>
      </RetainedWorkspaceView>
      <RetainedWorkspaceView active={!object && tab === "files"}>
        {tab === "files" && (
          <FolderBar
            folders={folders}
            current={folder}
            onChange={setFolderId}
          />
        )}
        {folder ? (
          <FolderScope key={folder.id} folder={folder} project={api}>
            {(scoped, changed) => files(scoped, changed)}
          </FolderScope>
        ) : (
          files(api, onChanged)
        )}
      </RetainedWorkspaceView>
      <RetainedWorkspaceView
        active={!object && (tab === "edits" || tab === "version-control")}
      >
        {(tab === "edits" || tab === "version-control") && (
          <FolderBar
            folders={folders}
            current={folder}
            edits={tab === "edits"}
            onChange={setFolderId}
          />
        )}
        {folder ? (
          <FolderScope key={folder.id} folder={folder} project={api}>
            {(scoped, changed) => changes(scoped, changed)}
          </FolderScope>
        ) : (
          changes(api, onChanged)
        )}
      </RetainedWorkspaceView>
      <RetainedWorkspaceView active={!object && tab === "documents"}>
        <ProjectDocuments
          {...api}
          onDiscoveryClose={refresh}
          paths={filePaths}
          onOpenSource={(path) =>
            openTarget({
              kind: "file",
              label: "Open source",
              location: { path },
            })
          }
          onAskSource={(path) => void run(() => askFile(path))}
          revisionId={revisionId}
          setRevisionId={setRevisionId}
          pinnedRevision={pinnedRevision}
          setPinnedRevision={setPinnedRevision}
          initialSelection={initialSelection}
          setInitialSelection={setInitialSelection}
          pinnedSelection={pinnedSelection}
          selectionAction={selectionAction}
          selectionBody={selectionBody}
          setSelectionBody={setSelectionBody}
          onSelection={selection}
          onSubmitSelection={() => void submitSelection()}
          onCancelSelection={() => setSelectionAction(null)}
          onImport={() => void importPaper()}
          onAddVersion={() => void addVersion()}
        />
      </RetainedWorkspaceView>
      {(["writing", "responses"] as const).map((view) => (
        <RetainedWorkspaceView key={view} active={!object && tab === view}>
          {view === "writing" ? (
            <div className="project-writing-workspace">
              <div className="project-writing-main">
                <div className="flex flex-wrap items-center gap-2">
                  {data.papers.some((p) => p.revision && !p.paper.archived) && (
                    <Select
                      label="Document"
                      size="sm"
                      className="max-w-64"
                      value={selectedDocument?.paper.id ?? ""}
                      options={[
                        { value: "", label: "Any file" },
                        ...data.papers
                          .filter(
                            (p) =>
                              p.revision &&
                              (!p.paper.archived || p === selectedDocument),
                          )
                          .map((p) => ({
                            value: p.paper.id,
                            label: p.paper.title,
                          })),
                      ]}
                      onChange={(id) => {
                        const document = data.papers.find(
                          (p) => p.paper.id === id,
                        );
                        try {
                          flushDrafts();
                          setRevisionId(document?.revision?.id ?? null);
                          setInitialSelection(undefined);
                        } catch (cause) {
                          reportError(cause);
                        }
                      }}
                    />
                  )}
                  <button
                    type="button"
                    className="file-action self-start"
                    aria-expanded={!!reviewsBeside}
                    onClick={() => setReviewsBeside(!reviewsBeside)}
                  >
                    {reviewsBeside
                      ? "Hide review findings"
                      : "Review findings beside source"}
                  </button>
                </div>
                {studio(view)}
              </div>
              {reviewsBeside !== undefined && (
                <aside
                  className="project-writing-reviews"
                  aria-label="Review findings beside source"
                  hidden={!reviewsBeside}
                >
                  <button
                    type="button"
                    className="ui-button ui-button--sm mb-3"
                    onClick={reviewStarter(data.papers, () => setTab("review"))}
                  >
                    Start a review
                  </button>
                  <ProjectReviews
                    workspaceId={workspaceId}
                    workspaceName={workspace?.name}
                    documents={data.papers}
                    workspaceRoot={workspace?.root ?? null}
                    onChanged={onChanged}
                    active={reviewsBeside && !object && tab === view}
                  />
                </aside>
              )}
            </div>
          ) : (
            studio(view)
          )}
        </RetainedWorkspaceView>
      ))}
      {(["execution", "review", "exchange"] as const).map((view) => (
        <RetainedWorkspaceView key={view} active={!object && tab === view}>
          <div className="project-panel">
            <Suspense
              fallback={
                <section className="workspace-panel-loading">
                  <Spinner
                    label={`Opening ${workspaceDestinations[view].label}…`}
                  />
                </section>
              }
            >
              <ResearchPanel
                embedded
                active={!object && tab === view}
                title={workspaceDestinations[view].label}
                workspace={workspace}
                snapshot={
                  snapshot?.session.workspaceId === workspaceId
                    ? snapshot
                    : null
                }
                onSnapshot={(next) => onSnapshot?.(next)}
                onError={reportError}
                onChanged={onChanged}
                onActionStart={clearError}
                onClose={() => setTab("overview")}
                initialTab={panelTab[view]}
                allowedTabs={[panelTab[view]]}
                resultsView="all"
                executionTargetId={
                  view === "execution" ? executionTarget.id : undefined
                }
                executionTargetRequest={executionTarget.request}
                releaseView={view === "exchange" ? "share" : "review"}
                onReviewHandoff={onReviewHandoff}
              />
            </Suspense>
          </div>
        </RetainedWorkspaceView>
      ))}
    </fieldset>
  );
}
