import DiscoverOutputs from "./project-surface/DiscoverOutputs";
import {
  isWorkspaceDestination,
  workspaceDestinations,
  workspaceSections,
} from "../lib/workspaceNavigation";
import { loadDeskLayout, saveDeskLayout } from "../lib/deskLayout";
import { appEvents } from "../lib/appEvents";
import { router, type RouterSnapshot } from "../lib/router";
import type { OpenResearchObject } from "../lib/deskClient";
import { memo, useCallback, useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import { researchClient } from "../lib/workbench/researchClient";
import { projectClient } from "../lib/projectClient";
import { briefNotes } from "../lib/project-overview/conversations";
import { isThinProject } from "../lib/project-overview/manuscript";
import {
  button,
  folderName,
  muted,
  op,
  type ProjectTab,
  type SurfaceApi,
} from "./project-surface/shared";
import { useProjectReadingState } from "./project-surface/useProjectReadingState";
import { useProjectSurfaceData } from "./project-surface/useProjectSurfaceData";
import { useProjectSelectionActions } from "./project-surface/useProjectSelectionActions";
import ProjectDestination from "./project-surface/ProjectDestination";
import ProjectSubnav from "./project-surface/ProjectSubnav";
import type { WorkspaceProjectSurfaceProps } from "./project-surface/types";
import ReportIssueLink from "./ReportIssueLink";
import Notice from "../ui/Notice";
import Button from "../ui/Button";
import Spinner from "../ui/Spinner";

import ImportDocumentDialog from "./project-surface/ImportDocumentDialog";
import { documentExtensions, documentType } from "../lib/documentTypes";
import useRouteSnapshot from "../hooks/useRouteSnapshot";
import { displayPath } from "../lib/displayPath";
import useProjectFolders from "../hooks/useProjectFolders";
import {
  inProject,
  projectOf,
  type ProjectFolder,
} from "../lib/projectFolders";

/** A saved or linked view the project no longer offers opens the overview. */
const offered = (tab: string): ProjectTab =>
  isWorkspaceDestination(tab) ? tab : "overview";

function WorkspaceProjectSurface({
  workspaceId,
  sessions = [],
  onResumeSession,
  onStartConversation,
  onAllProjects,
  onConversation,
  onWorkspaceChanged,
  onReviewHandoff,
  destination,
  onDestination,
  navigationInSidebar = false,
  snapshot = null,
  onSnapshot,
  onProjectBrief,
}: WorkspaceProjectSurfaceProps) {
  const [discoveryWorkspace, setDiscoveryWorkspace] = useState<string | null>(
    null,
  );
  const [pendingImport, setPendingImport] = useState<{
    path: string;
    folder: boolean;
  } | null>(null);
  const [layout] = useState(() => loadDeskLayout(workspaceId));
  const [tab, setLocalTab] = useState<ProjectTab>(() =>
    offered(destination ?? layout.tab),
  );
  const setTab = useCallback(
    (requested: ProjectTab) => {
      const next = offered(requested);
      setLocalTab(next);
      onDestination?.(next);
    },
    [onDestination],
  );
  const [object, setObject] = useState<OpenResearchObject | null>(
    layout.object,
  );
  useEffect(() => {
    return appEvents.on("workspace-destination", (d) => {
      if (d.workspaceId === workspaceId && isWorkspaceDestination(d.tab)) {
        setObject(null);
        setTab(d.tab as ProjectTab);
      }
    });
  }, [workspaceId]);
  useEffect(() => {
    if (!destination) return;
    const next = offered(destination);
    // A link to a retired view lands on the overview, and the sidebar follows.
    if (next !== destination) onDestination?.(next);
    if (next !== tab) {
      setLocalTab(next);
      setObject(null);
    }
  }, [destination]);
  const foldersRef = useRef<ProjectFolder[]>([]);
  const [fileLocation, setFileLocation] = useState<
    import("../lib/fileLinks").FileLocation | null
  >(() => {
    try {
      return JSON.parse(
        sessionStorage.getItem(`pipeline.openFile.${workspaceId}`) ?? "null",
      );
    } catch {
      return null;
    }
  });
  useEffect(() => {
    const off = appEvents.on("open-file", (detail) => {
      // A view of a further folder names it in place of the project.
      if (projectOf(detail.workspaceId) === workspaceId) {
        setFileLocation(
          inProject(detail.workspaceId, detail.location, foldersRef.current),
        );
        setObject(null);
        setTab("files");
      }
    });
    try {
      if (sessionStorage.getItem(`pipeline.openFile.${workspaceId}`)) {
        setObject(null);
        setTab("files");
        sessionStorage.removeItem(`pipeline.openFile.${workspaceId}`);
      }
    } catch {
      /* Navigation storage is optional. */
    }
    return off;
  }, [workspaceId]);
  // A route may name a file, so a link or notification can land on it. It
  // applies once: later route changes must not pull the researcher back here.
  const followedFile = useRef(-1);
  useEffect(() => {
    const follow = ({ route, revision }: RouterSnapshot) => {
      if (
        route.page !== "workspace" ||
        !route.file ||
        (route.projectId && route.projectId !== workspaceId)
      )
        return;
      if (revision === followedFile.current) return;
      followedFile.current = revision;
      setFileLocation({
        path: route.file,
        page: route.filePage,
        line: route.fileLine,
      });
      setObject(null);
      setTab("files");
    };
    follow(router.getSnapshot());
    return router.subscribe(follow);
  }, [workspaceId]);
  const { folders } = useProjectFolders(workspaceId);
  const announceFolders = useCallback(
    () => appEvents.emit("project-folders-changed", { workspaceId }),
    [workspaceId],
  );
  foldersRef.current = folders;
  // The project's own folder is checked with its data. The others are checked
  // when the researcher comes back, as after a run in another program.
  const further = folders
    .filter((folder) => !folder.main && folder.root)
    .map((folder) => folder.id)
    .join(" ");
  useEffect(() => {
    if (!further) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const check = () => {
      clearTimeout(timer);
      timer = setTimeout(
        () =>
          void Promise.allSettled(
            further.split(" ").map((id) => projectClient.checkForChanges(id)),
          ).then(() => announceFolders()),
        400,
      );
    };
    check();
    window.addEventListener("focus", check);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("focus", check);
    };
  }, [further, announceFolders]);
  const [comparison, setComparison] = useState<OpenResearchObject | null>(
    layout.comparison,
  );
  const deskRoot = useRef<HTMLElement>(null);
  const [taskId, setTaskId] = useState("");
  const reading = useProjectReadingState(workspaceId, layout, setTab);
  const {
    revisionId,
    setRevisionId,
    pinnedRevision,
    setInitialSelection,
    openAnnotation,
  } = reading;
  useEffect(
    () =>
      saveDeskLayout(workspaceId, {
        tab,
        revisionId,
        pinnedRevision,
        object,
        comparison,
        assistantWidth: layout.assistantWidth,
      }),
    [
      workspaceId,
      tab,
      revisionId,
      pinnedRevision,
      object,
      comparison,
      layout.assistantWidth,
    ],
  );
  const dataModel = useProjectSurfaceData(workspaceId, setRevisionId);
  const location = useRouteSnapshot();
  const followedDocument = useRef(-1);
  const {
    data,
    setData,
    workspace,
    error,
    busy,
    watch,
    setWatch,
    reportError,
    clearError,
    refresh,
    changed,
    run,
    act,
    saveSettings,
  } = dataModel;
  // The project reloads when a response ends, which can leave an edit to
  // review in any of the folders.
  useEffect(() => {
    if (further && data) announceFolders();
  }, [further, data, announceFolders]);
  useEffect(() => {
    const { route, revision } = location;
    if (
      !data ||
      route.page !== "workspace" ||
      route.projectId !== workspaceId ||
      !route.revisionId ||
      followedDocument.current === revision
    )
      return;
    followedDocument.current = revision;
    setObject(null);
    setRevisionId(route.revisionId);
    setInitialSelection(
      route.documentHash &&
        route.documentStart !== undefined &&
        route.documentEnd !== undefined
        ? {
            revisionId: route.revisionId,
            revisionHash: route.documentHash,
            start: route.documentStart,
            end: route.documentEnd,
            page: route.documentPage ?? null,
            region: null,
            quote: "",
          }
        : undefined,
    );
    setTab("documents");
  }, [location, data, workspaceId, setRevisionId, setInitialSelection, setTab]);
  useEffect(
    () =>
      appEvents.on("project-notes-changed", (event) => {
        if (event.workspaceId === workspaceId) changed();
      }),
    [workspaceId, changed],
  );
  // A failure belongs to the view it happened in.
  useEffect(() => clearError(), [clearError, tab, object]);

  const attachFolder = () =>
    run(async () => {
      if (!workspace) return;
      const selected = await open({ directory: true, multiple: false });
      if (typeof selected !== "string") return;
      const result = await workspaceClient.registerWorkspaceRoot({
        workspaceId,
        root: selected,
        expectedRevision: workspace.revision,
        operationId: op(),
      });
      onWorkspaceChanged(result.record);
      setDiscoveryWorkspace(workspaceId);
      await projectClient.mutate(workspaceId, { action: "refresh" });
    });
  const importPaper = (folder = false) =>
    run(async () => {
      const selected = await open({
        multiple: false,
        directory: folder,
        filters: folder
          ? undefined
          : [{ name: "Research document", extensions: documentExtensions }],
      });
      if (typeof selected !== "string") return;
      setPendingImport({ path: selected, folder });
    });
  const paperOfRevision = async (id: string) => {
    const { revision } = await projectClient.read(workspaceId, id);
    const paper = data?.papers.find((p) => p.paper.id === revision.paperId);
    if (!paper)
      throw new Error(
        "This version's document is no longer in the project, so it can't take a new version.",
      );
    return paper;
  };
  const addVersion = () =>
    run(async () => {
      if (!revisionId) return;
      // Each paper lists only its latest version, and an earlier one can be open.
      const paper =
        data?.papers.find((p) => p.revision?.id === revisionId) ??
        (await paperOfRevision(revisionId));
      const path = await open({
        multiple: false,
        directory: paper.revision?.inputKind === "source_tree",
      });
      if (typeof path !== "string") return;
      const imported = await researchClient.importPaper({
        workspaceId,
        paperId: paper.paper.id,
        title: paper.paper.title,
        role: paper.paper.role,
        documentType: documentType(paper.paper),
        path,
        operationId: op(),
      });
      setRevisionId(imported.revision?.id ?? null);
      setInitialSelection(undefined);
    });
  const selectionActions = useProjectSelectionActions({
    workspaceId,
    data,
    run,
    reportError,
    reading,
    setTaskId,
    setTab,
    onConversation,
  });

  const thin = data ? isThinProject(data, workspace) : false;
  const thinBrief = data && thin ? (briefNotes(data)[0]?.body ?? null) : null;
  useEffect(() => {
    onProjectBrief?.(thinBrief);
  }, [thinBrief]);

  const openObject = useCallback((value: OpenResearchObject) => {
    if (value.kind === "paper") {
      setObject(null);
      setRevisionId(value.id);
      setInitialSelection({
        revisionId: value.id,
        revisionHash: value.revision,
        start: value.start ?? null,
        end: value.end ?? null,
        page: null,
        region: null,
        quote: "",
      });
      setTab("documents");
    } else setObject(value);
  }, []);
  useEffect(
    () =>
      appEvents.on("open-object", (detail) => {
        if (detail.workspaceId === workspaceId) openObject(detail.object);
      }),
    [workspaceId, openObject],
  );
  if (!data)
    return (
      <section className="flex-1 p-8">
        {error ? (
          <Notice
            tone="error"
            role="alert"
            title="Couldn't open this project."
            action={
              <Button
                size="sm"
                onClick={() => {
                  clearError();
                  void refresh().catch(reportError);
                }}
              >
                Retry
              </Button>
            }
          >
            {error}
            <ReportIssueLink />
          </Notice>
        ) : (
          <Spinner label="Opening project…" />
        )}
      </section>
    );
  const api: SurfaceApi = {
    workspaceId,
    data,
    workspace,
    act,
    run,
    saveSettings,
    reportError,
    openAnnotation,
    setTab,
    taskId,
    setTaskId: (id, selected) => {
      setTaskId(id);
      if (selected)
        setData(
          (old) =>
            old && {
              ...old,
              tasks: [selected, ...old.tasks.filter((task) => task.id !== id)],
            },
        );
    },
  };
  const subtitle = workspace?.root
    ? folderName(workspace.root)
    : "No folder attached";
  return (
    <section
      ref={deskRoot}
      className="flex min-h-0 min-w-0 flex-1 flex-col bg-surface"
    >
      {discoveryWorkspace === workspaceId && (
        <DiscoverOutputs
          workspaceId={workspaceId}
          connected
          onDone={async () => {
            await refresh().catch(reportError);
            setDiscoveryWorkspace(null);
          }}
        />
      )}
      {pendingImport && (
        <ImportDocumentDialog
          workspaceId={workspaceId}
          path={pendingImport.path}
          folder={pendingImport.folder}
          onClose={() => setPendingImport(null)}
          onImported={async (document) => {
            setRevisionId(document.revision?.id ?? null);
            setInitialSelection(undefined);
            setTab("documents");
            await refresh();
          }}
        />
      )}
      {/* Standalone chrome for direct-rendered surfaces (fixtures, tests).
          Inside the app, WorkspacePage owns navigation in its sidebar. */}
      {!navigationInSidebar && (
        <header className="flex flex-wrap items-center gap-4 border-b border-line bg-surface px-6 py-4">
          <div className="min-w-0 flex-1">
            <h1 className="truncate text-ui-title font-semibold">
              {workspace?.name ?? "Project"}
            </h1>
            <p
              className={`truncate ${muted}`}
              title={displayPath(workspace?.root) ?? undefined}
            >
              {subtitle}
            </p>
          </div>
          <nav aria-label="Project sections" className="flex flex-wrap gap-2">
            {workspaceSections.map((section) => (
              <button
                key={section.id}
                type="button"
                className={button}
                aria-current={
                  workspaceDestinations[tab].section === section.id
                    ? "page"
                    : undefined
                }
                onClick={() => {
                  setObject(null);
                  setTab(section.destination);
                }}
              >
                {section.label}
              </button>
            ))}
          </nav>
        </header>
      )}
      {error && (
        <Notice
          tone="error"
          role="alert"
          className="m-4"
          onDismiss={clearError}
          dismissLabel="Dismiss this error"
        >
          {error}
          <ReportIssueLink />
        </Notice>
      )}
      {/* The header names the section and shows its views as tabs. Changes
          draws its own, since its views are not one destination each. */}
      {!object && tab !== "edits" && tab !== "version-control" && (
        <ProjectSubnav
          tab={tab}
          onSelect={setTab}
          // Checks read the folder; a project without one has only its overview.
          views={tab === "overview" && !workspace?.root ? [] : undefined}
        />
      )}
      <ProjectDestination
        api={api}
        folders={folders}
        reading={reading}
        selectionActions={selectionActions}
        busy={busy}
        object={object}
        setObject={setObject}
        comparison={comparison}
        setComparison={setComparison}
        fileLocation={fileLocation}
        refresh={refresh}
        onChanged={changed}
        clearError={clearError}
        error={error}
        watch={watch}
        setWatch={setWatch}
        attachFolder={attachFolder}
        importPaper={importPaper}
        addVersion={addVersion}
        sessions={sessions}
        onResumeSession={onResumeSession}
        onStartConversation={onStartConversation}
        onAllProjects={onAllProjects}
        onConversation={onConversation}
        onReviewHandoff={onReviewHandoff}
        navigationInSidebar={navigationInSidebar}
        snapshot={snapshot}
        onSnapshot={onSnapshot}
        tab={tab}
      />
      {busy && (
        <div className="border-t border-line bg-surface px-6 py-2">
          <Spinner inline label="Saving…" />
        </div>
      )}
    </section>
  );
}

export default memo(WorkspaceProjectSurface);
