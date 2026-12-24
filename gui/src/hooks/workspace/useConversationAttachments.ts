import { useRef, useState } from "react";
import type { SourceSummary } from "../../components/workspace/ConversationEmptyState";
import useComposerFileDrop from "../useComposerFileDrop";
import type { WorkspacePageController } from "../useWorkspacePageController";

interface WaitingFiles {
  sessionId: string;
  paths: string[];
  view: "import" | "documents";
}

/**
 * Files on their way into the open conversation, and the sources it has. The
 * page keeps them, because adding files can first move the conversation to a
 * project, and that draws the whole desk anew.
 */
export default function useConversationAttachments({
  chrome: { harnessEditor, setInspector },
  context: { contextBusy, contextBusyRef, setContextBusy },
  conversation: { active, setError, snapshot, submitting },
  selection: { sessionId, workspaceId },
}: WorkspacePageController) {
  const paneRef = useRef<HTMLElement>(null);
  const setBusy = (value: boolean) => {
    contextBusyRef.current = value;
    setContextBusy(value);
    if (value) setInspector(null);
  };
  const [waiting, setWaiting] = useState<WaitingFiles | null>(null);
  const dropState = useComposerFileDrop({
    targetRef: paneRef,
    workspaceId:
      snapshot?.session.id === sessionId ? snapshot?.session.workspaceId : null,
    projectId: workspaceId,
    sessionId,
    blocked: submitting || Boolean(active) || contextBusy || harnessEditor,
    onBusy: setBusy,
    onError: setError,
    onNeedsProject: (paths) => {
      if (sessionId) setWaiting({ sessionId, paths, view: "import" });
    },
  });
  // The open conversation's sources, as its tray names them.
  const [sources, setSources] = useState<{
    sessionId: string;
    items: SourceSummary[];
  } | null>(null);
  return {
    /** The part of the page that takes dropped files. */
    paneRef,
    dropState,
    /** Holds the conversation still while files are being added. */
    setBusy,
    /** Files waiting for this conversation to be in a project that can hold them. */
    waiting: waiting?.sessionId === sessionId ? waiting : null,
    /** Reopens the menu at `view` once the conversation is in its project. */
    waitIn: (session: string, view: WaitingFiles["view"]) =>
      setWaiting((current) => ({
        sessionId: session,
        paths: current?.sessionId === session ? current.paths : [],
        view,
      })),
    clearWaiting: () => setWaiting(null),
    sources: sources?.sessionId === sessionId ? sources.items : undefined,
    reportSources: (session: string, items: SourceSummary[]) =>
      setSources({ sessionId: session, items }),
  };
}
export type ConversationAttachments = ReturnType<
  typeof useConversationAttachments
>;
