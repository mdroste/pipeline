import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import {
  projectClient,
  type HomeSettings,
  type ProjectAction,
  type ProjectHome,
} from "../../lib/projectClient";
import {
  readProjectHome,
  invalidatesProjectHome,
} from "../../lib/projectQueries";
import { listenConversationEvents } from "../../lib/workbench/events";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { Workspace } from "../../lib/workbench/sessionTypes";
import { listenNative } from "../../lib/nativeEvents";
import { appEvents } from "../../lib/appEvents";
import { currentManuscript } from "../../lib/project-overview/manuscript";

import { useWorkspacePaneVisible } from "../workspacePaneVisibility";

export function useProjectSurfaceData(
  workspaceId: string,
  setRevisionId: Dispatch<SetStateAction<string | null>>,
) {
  const visible = useWorkspacePaneVisible();
  const [data, setData] = useState<ProjectHome | null>(null);
  const [workspace, setWorkspace] = useState<Workspace | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const background = useRef<Promise<void> | null>(null);
  const [watch, setWatch] = useState(false);
  // Every failure shown in this banner passes through here, so a caught error
  // of any shape reaches the researcher as text rather than a raw object.
  const reportError = useCallback(
    (cause: unknown) => setError(workbenchErrorMessage(cause)),
    [],
  );
  const clearError = useCallback(() => setError(null), []);
  const latestRead = useRef(0);
  // Only the first load may share a read already in flight. Every later read
  // follows a change, so it starts a new read: one that began before the
  // change could show the old data. Of overlapping reads, the newest wins.
  const read = useCallback(
    async (fresh: boolean) => {
      const request = ++latestRead.current;
      const { home, workspace: ws } = await readProjectHome(workspaceId, {
        fresh,
      });
      if (request !== latestRead.current) return;
      setData(home);
      setWorkspace((current) =>
        current?.id === ws.id && current.revision > ws.revision ? current : ws,
      );
      setRevisionId(
        (current) =>
          current ??
          currentManuscript(home).paper?.revision?.id ??
          home.papers.find((document) => !document.paper.archived)?.revision
            ?.id ??
          null,
      );
    },
    [workspaceId],
  );
  const refresh = useCallback(() => read(true), [read]);
  useEffect(
    () =>
      appEvents.on("projects-changed", ({ updated }) => {
        if (updated?.id === workspaceId) setWorkspace(updated);
      }),
    [workspaceId],
  );
  const shown = useRef(false);
  useEffect(() => {
    // Load on first display and reconcile any changes made while hidden.
    if (!visible) return;
    const first = !shown.current;
    shown.current = true;
    void read(!first).catch((e) => reportError(workbenchErrorMessage(e)));
  }, [read, reportError, visible]);
  // A chat can create and capture its copy while this surface remains mounted.
  // Refresh saved review data without rescanning or modifying the project folder.
  useEffect(() => {
    if (!visible) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let live = true;
    const reload = () => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        if (!live || busyRef.current || background.current) return;
        const reloaded: Promise<void> = refresh()
          .catch((e) => reportError(workbenchErrorMessage(e)))
          .finally(() => {
            if (background.current === reloaded) background.current = null;
          });
        background.current = reloaded;
      }, 100);
    };
    const offNavigation = appEvents.on("workspace-destination", (event) => {
      if (event.workspaceId === workspaceId && event.tab === "edits") reload();
    });
    const offTurn = listenConversationEvents(({ payload }) => {
      if (invalidatesProjectHome(payload, workspaceId)) reload();
    }).catch(() => () => {});
    const offChecks = listenNative("project-check-completed", ({ payload }) => {
      if (payload.workspaceId !== workspaceId) return;
      if (payload.error) reportError(payload.error);
      reload();
    }).catch(() => () => {});
    return () => {
      live = false;
      clearTimeout(timer);
      offNavigation();
      void offTurn.then((off) => off()).catch(() => {});
      void offChecks.then((off) => off()).catch(() => {});
    };
  }, [workspaceId, refresh, reportError, visible]);
  const run = useCallback(
    async (operation: () => Promise<unknown>) => {
      if (busyRef.current) return;
      busyRef.current = true;
      setBusy(true);
      setError(null);
      try {
        // A user action waits for a quiet folder check rather than racing it.
        if (background.current) await background.current;
        await operation();
      } catch (e) {
        setError(workbenchErrorMessage(e));
      } finally {
        try {
          await refresh();
        } catch (e) {
          setError(workbenchErrorMessage(e));
        }
        busyRef.current = false;
        setBusy(false);
      }
    },
    [refresh],
  );
  // An embedded view wrote something that other views show. Queue behind any
  // quiet check, so an older answer cannot replace the newer one.
  const changed = useCallback(() => {
    const reloaded: Promise<void> = (background.current ?? Promise.resolve())
      .then(() => {
        if (visible) return refresh();
      })
      .catch((e) => reportError(e))
      .finally(() => {
        if (background.current === reloaded) background.current = null;
      });
    background.current = reloaded;
  }, [refresh, reportError, visible]);
  const act = useCallback(
    async (action: ProjectAction) =>
      run(() => projectClient.mutate(workspaceId, action)),
    [run, workspaceId],
  );
  const saveSettings = useCallback(
    async (patch: Partial<HomeSettings>, failed?: (cause: unknown) => void) => {
      if (!data) return;
      const action: ProjectAction = {
        action: "saveHome",
        expectedRevision: data.settings.revision,
        settings: { ...data.settings.body, ...patch },
      };
      if (!failed) return act(action);
      // `run` drops an action while another one works, which is no save either.
      let failure: unknown = new Error(
        "Pipeline is still finishing another change. Try again.",
      );
      await run(() =>
        projectClient.mutate(workspaceId, action).then(
          () => (failure = null),
          (cause: unknown) => (failure = cause),
        ),
      );
      if (failure) failed(failure);
    },
    [act, data, run, workspaceId],
  );

  // Focus and timer checks are not user actions: they never disable the surface,
  // show "Saving…", or clear an error the researcher is reading.
  const backgroundRefresh = useCallback(() => {
    if (busyRef.current || background.current) return;
    // The inventory itself is re-read by `refresh`, so this check returns none.
    const checked: Promise<void> = projectClient
      .checkForChanges(workspaceId)
      .then(() => {
        if (visible) return refresh();
      })
      .catch((e) => {
        // Something else holds the project, such as a Git action. The next
        // check finds whatever it changed.
        if ((e as { code?: unknown } | null)?.code === "storage_conflict")
          return;
        const message = workbenchErrorMessage(e);
        setError((current) => current ?? message);
      })
      .finally(() => {
        if (background.current === checked) background.current = null;
      });
    background.current = checked;
  }, [refresh, workspaceId, visible]);

  // Bounded polling is optional; a focus refresh handles the usual external-editor
  // round trip. Neither mechanism changes captured document revisions or selection.
  useEffect(() => {
    if (!workspace?.root || (!visible && !watch)) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const focus = () => {
      clearTimeout(timer);
      timer = setTimeout(backgroundRefresh, 400);
    };
    window.addEventListener("focus", focus);
    const interval = watch
      ? setInterval(() => {
          if (document.visibilityState === "visible") focus();
        }, 30_000)
      : undefined;
    return () => {
      window.removeEventListener("focus", focus);
      clearTimeout(timer);
      if (interval) clearInterval(interval);
    };
  }, [backgroundRefresh, watch, workspace?.root, visible]);

  return {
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
  };
}
export type ProjectSurfaceData = ReturnType<typeof useProjectSurfaceData>;
