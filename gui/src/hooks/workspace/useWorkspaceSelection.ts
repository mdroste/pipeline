import { useEffect, useMemo, useRef, useState } from "react";
import {
  readOptionalPreference,
  writeOptionalPreference,
} from "../../lib/optionalPreference";
import { router } from "../../lib/router";
import type {
  WorkbenchSession,
  Workspace,
} from "../../lib/workbench/sessionTypes";
import type { WorkspaceEntryTarget } from "../useWorkspaceRouteEntry";
import useWorkspaceSessionList, {
  useOlderSessions,
} from "../useWorkspaceSessionList";
import type { WorkspaceChrome } from "./useWorkspaceChrome";
import type { WorkspaceConversationState } from "./useWorkspaceConversationRuntime";

/** The project and conversation the page has open, and the lists they are in. */
export function useWorkspaceSelection(
  entryTarget: WorkspaceEntryTarget | undefined,
) {
  const [workspaces, setWorkspaces] = useState<Workspace[]>([]);
  const [workspaceId, setWorkspaceId] = useState<string | null>(
    () =>
      entryTarget?.projectId ??
      (entryTarget?.sessionId
        ? null
        : readOptionalPreference("pipeline.workspace.workspaceId")),
  );
  const [sessions, setSessions] = useState<WorkbenchSession[]>([]);
  const [sessionId, setSessionId] = useState<string | null>(() =>
    entryTarget?.sessionId || entryTarget?.projectId
      ? null
      : readOptionalPreference("pipeline.workspace.sessionId"),
  );
  const workspaceRef = useRef(workspaceId);
  workspaceRef.current = workspaceId;
  const sessionListSequence = useRef(0);
  // A route entry being applied still names where the researcher is going; the
  // state on the way there must not replace it as the place to reopen.
  const enteringRoute = useRef(Boolean(entryTarget));
  // A deep link can name a conversation in another project, or one absent
  // from the first page. Wait for its project before choosing a list and
  // for its saved provider before connecting a model catalog.
  const [initialRoute, setInitialRoute] = useState(
    Boolean(entryTarget?.sessionId),
  );
  const resolving = initialRoute && Boolean(entryTarget?.sessionId);
  const openingSession =
    sessionId ?? (resolving ? (entryTarget?.sessionId ?? null) : null);
  // A conversation a route entry opened in another project. It may be archived
  // or on a later page, so that project's list must not choose a different one.
  const routedSession = useRef<string | null>(null);
  // The project the sidebar just chose, whose desk is revealed once it mounts.
  const selectedProject = useRef<string | null>(null);
  return {
    workspaces,
    setWorkspaces,
    workspaceId,
    setWorkspaceId,
    workspaceRef,
    selectedProject,
    sessions,
    setSessions,
    sessionId,
    setSessionId,
    openingSession,
    sessionListSequence,
    enteringRoute,
    setInitialRoute,
    resolving,
    routedSession,
  };
}
export type WorkspaceSelection = ReturnType<typeof useWorkspaceSelection>;

/** The open project's conversation list, with its older pages and archive. */
export function useProjectSessions(
  {
    workspaceId,
    workspaceRef,
    sessionListSequence,
    setSessions,
    setSessionId,
  }: WorkspaceSelection,
  setError: (message: string) => void,
) {
  const [archivedScope, setArchivedScope] = useState<string | null | undefined>(
    undefined,
  );
  const showArchived = archivedScope === workspaceId;
  const setShowArchived = (enabled: boolean) =>
    setArchivedScope(enabled ? workspaceId : undefined);
  const {
    position,
    hasOlder: hasOlderSessions,
    setHasOlder,
    loadOlder: loadOlderSessions,
  } = useOlderSessions(
    workspaceRef,
    sessionListSequence,
    setSessions,
    showArchived,
    setError,
  );
  const paging = useMemo(
    () => ({ position, setHasOlder }),
    [position, setHasOlder],
  );
  const loadSessions = useWorkspaceSessionList(
    workspaceRef,
    sessionListSequence,
    setSessions,
    setSessionId,
    showArchived,
    setError,
    paging,
  );
  return {
    showArchived,
    setShowArchived,
    hasOlderSessions,
    loadOlderSessions,
    loadSessions,
  };
}
export type ProjectSessions = ReturnType<typeof useProjectSessions>;

/** Keeps the lists and the saved place in step with what is open. */
export function useSelectionEffects(
  {
    workspaceId,
    sessionId,
    resolving,
    routedSession,
    selectedProject,
    enteringRoute,
  }: WorkspaceSelection,
  { loadSessions, showArchived }: ProjectSessions,
  { setProjectRequest, surface, destination }: WorkspaceChrome,
  { snapshot, sessionRef }: WorkspaceConversationState,
) {
  const lastListScope = useRef<string | null | undefined>(undefined);
  useEffect(() => {
    if (resolving) return;
    const keepSelection = lastListScope.current === workspaceId;
    lastListScope.current = workspaceId;
    const routed = routedSession.current;
    routedSession.current = null;
    void loadSessions(
      workspaceId,
      showArchived,
      keepSelection || (routed !== null && routed === sessionRef.current),
    );
  }, [loadSessions, workspaceId, resolving]);

  // The sidebar switches projects in place. Reveal the new desk only after
  // it mounts, so an assistant-only layout cannot hide the requested Overview.
  useEffect(() => {
    writeOptionalPreference("pipeline.workspace.workspaceId", workspaceId);
    if (workspaceId && selectedProject.current === workspaceId) {
      selectedProject.current = null;
      setProjectRequest((request) => request + 1);
    }
  }, [workspaceId, selectedProject, setProjectRequest]);

  useEffect(() => {
    writeOptionalPreference("pipeline.workspace.sessionId", sessionId);
  }, [sessionId]);

  useEffect(() => {
    if (
      sessionId &&
      snapshot?.session.id === sessionId &&
      snapshot.session.workspaceId === workspaceId
    ) {
      try {
        localStorage.setItem(
          `pipeline.workspace.lastSession.${workspaceId ?? "unfiled"}`,
          sessionId,
        );
      } catch {
        /* Optional preference. */
      }
    }
  }, [sessionId, workspaceId, snapshot?.session.id]);

  useEffect(() => {
    if (enteringRoute.current) return;
    router.remember({
      page: "workspace",
      surface,
      ...(workspaceId ? { projectId: workspaceId, destination } : {}),
      ...(sessionId ? { sessionId } : {}),
    });
  }, [workspaceId, sessionId, surface, destination, enteringRoute]);
}
