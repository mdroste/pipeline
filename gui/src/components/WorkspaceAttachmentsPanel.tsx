import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { conversationClient } from "../lib/workbench/conversationClient";
import { harnessClient } from "../lib/workbench/harnessClient";
import { researchClient } from "../lib/workbench/researchClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import {
  importResearchFiles,
  isReadable,
  paperSource,
  RESEARCH_FILE_EXTENSIONS,
} from "../lib/workspaceAttachments";
import {
  addContextObject,
  addContextObjectsWhenReady,
} from "./WorkspaceContextTray";
import Button from "../ui/Button";
import EmptyState from "../ui/EmptyState";
import Skeleton from "../ui/Skeleton";
import Tag from "../ui/Tag";
import type {
  ConversationSnapshot,
  SessionSnapshot,
} from "../lib/workbench/sessionTypes";
import type { EffectiveHarness } from "../lib/workbench/harnessTypes";
import type { PaperWithRevision } from "../lib/workbench/researchTypes";
import Notice from "../ui/Notice";

/**
 * The two ways to bring a document into a conversation. "import" adds files
 * from the computer and lists what was just added; "documents" lists what the
 * project already holds. Either way a document is added as a source (this
 * exact version), or sent with every message in its latest version.
 */
export default function WorkspaceAttachmentsPanel({
  mode,
  snapshot,
  onSnapshot,
  onBusy,
  onAddFiles,
  onClose,
  pendingFiles,
  onPendingFilesConsumed,
}: {
  mode: "import" | "documents";
  snapshot: ConversationSnapshot;
  onSnapshot: (next: SessionSnapshot) => void;
  onBusy: (busy: boolean) => void;
  /** Switches from the project's documents to adding files. */
  onAddFiles: () => void;
  onClose: () => void;
  pendingFiles?: string[];
  onPendingFilesConsumed?: () => void;
}) {
  const [papers, setPapers] = useState<PaperWithRevision[]>([]);
  const [loading, setLoading] = useState(mode === "documents");
  const [harness, setHarness] = useState<EffectiveHarness | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const busyRef = useRef(false);
  const workspaceId = snapshot.session.workspaceId;
  useEffect(() => {
    let disposed = false;
    if (workspaceId)
      void Promise.all([
        mode === "documents"
          ? researchClient.listPapers(workspaceId)
          : Promise.resolve([]),
        harnessClient.effectiveHarness(snapshot.session.id),
      ])
        .then(([nextPapers, nextHarness]) => {
          if (!disposed) {
            setPapers(nextPapers);
            setHarness(nextHarness);
          }
        })
        .catch((cause) => {
          if (!disposed) setError(workbenchErrorMessage(cause));
        })
        .finally(() => {
          if (!disposed) setLoading(false);
        });
    return () => {
      disposed = true;
    };
  }, [mode, workspaceId, snapshot.session.id]);

  const act = async (fn: () => Promise<void>) => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    onBusy(true);
    setError(null);
    try {
      await fn();
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
    } finally {
      busyRef.current = false;
      setBusy(false);
      onBusy(false);
    }
  };
  const pendingStarted = useRef(false);
  const [retryFiles, setRetryFiles] = useState<string[]>([]);
  const importPending = (paths: string[]) =>
    act(async () => {
      if (!workspaceId) return;
      setRetryFiles(paths);
      const { imported, failures, failedPaths } = await importResearchFiles(
        workspaceId,
        paths,
      );
      setPapers((old) => [
        ...old.filter(
          (item) => !imported.some((next) => next.paper.id === item.paper.id),
        ),
        ...imported,
      ]);
      const sources = imported
        .map(paperSource)
        .filter((source) => source !== null);
      if (sources.length) addContextObjectsWhenReady(workspaceId, sources);
      setRetryFiles(failedPaths);
      if (failures.length) setError(failures.join("\n"));
      onPendingFilesConsumed?.();
    });
  // `act` skips work while another import runs, so wait until the panel is
  // idle before claiming the dropped files.
  useEffect(() => {
    if (
      !harness ||
      !workspaceId ||
      !pendingFiles?.length ||
      pendingStarted.current ||
      busy
    )
      return;
    pendingStarted.current = true;
    void importPending(pendingFiles);
  }, [harness, workspaceId, pendingFiles, busy]);
  const importFiles = (directory: boolean) =>
    act(async () => {
      if (!workspaceId) return;
      const paths = await open(
        directory
          ? { directory: true, multiple: false }
          : {
              multiple: true,
              filters: [
                {
                  name: "Research files",
                  extensions: RESEARCH_FILE_EXTENSIONS,
                },
              ],
            },
      );
      if (!paths) return;
      const { failures } = await importResearchFiles(
        workspaceId,
        typeof paths === "string" ? [paths] : paths,
        (imported) =>
          setPapers((old) => [
            imported,
            ...old.filter((item) => item.paper.id !== imported.paper.id),
          ]),
      );
      if (failures.length) setError(failures.join("\n"));
    });
  const selectPaper = (paperId: string | null) =>
    act(async () => {
      const latest = await conversationClient.sessionSnapshot(
        snapshot.session.id,
      );
      // An attached paper brings its own context, whatever the profile.
      const updated = await conversationClient.updateSession({
        sessionId: latest.session.id,
        expectedRevision: latest.session.revision,
        operationId: `composer-document-${crypto.randomUUID()}`,
        paperId: paperId ?? undefined,
        clearPaper: paperId === null,
      });
      onSnapshot({
        ...latest,
        session: updated.record,
        sequence: updated.sequence,
      });
      onClose();
    });
  return (
    <div className="space-y-3">
      {harness && !harness.enabledModules.includes("paper_context") && (
        <Notice className="text-ui-meta">
          This profile doesn’t send project documents by itself. Choose Send
          with every message to send one.
        </Notice>
      )}
      {mode === "import" && (
        <div className="flex flex-wrap gap-2">
          <Button
            variant="primary"
            disabled={busy}
            onClick={() => void importFiles(false)}
          >
            {busy ? "Working…" : "Choose files…"}
          </Button>
          <Button disabled={busy} onClick={() => void importFiles(true)}>
            Add source folder…
          </Button>
        </div>
      )}
      {error && (
        <Notice role="alert" tone="error" className="whitespace-pre-wrap">
          {error}
        </Notice>
      )}
      {retryFiles.length > 0 && !busy && (
        <Button onClick={() => void importPending(retryFiles)}>
          Retry failed files
        </Button>
      )}
      {loading ? (
        <Skeleton label="Loading documents" lines={3} />
      ) : (
        <div className="max-h-60 divide-y divide-line overflow-auto empty:hidden">
          {papers.map((item) => {
            const source = paperSource(item);
            const everyMessage = snapshot.session.paperId === item.paper.id;
            return (
              <div key={item.paper.id} className="py-2 first:pt-0">
                <div className="flex items-center gap-2">
                  <p
                    className="min-w-0 truncate text-ui-label font-medium"
                    title={item.paper.title}
                  >
                    {item.paper.title}
                  </p>
                  {everyMessage && <Tag>Every message</Tag>}
                </div>
                {item.revision?.extraction.status === "failed" && (
                  <Notice tone="error" variant="inline" className="mt-1">
                    {item.revision.extraction.error
                      ? `Couldn’t read the text. ${String(item.revision.extraction.error)}`
                      : "Couldn’t read the text."}
                  </Notice>
                )}
                <div className="-ml-2.5 flex flex-wrap gap-1">
                  <Button
                    variant="quiet"
                    size="sm"
                    aria-label={`Add ${item.paper.title}`}
                    disabled={busy || !source}
                    onClick={() => {
                      if (!workspaceId || !source) return;
                      addContextObject(workspaceId, source);
                      onClose();
                    }}
                  >
                    Add
                  </Button>
                  {!everyMessage && (
                    <Button
                      variant="quiet"
                      size="sm"
                      tooltip="Send its latest version with every message, in place of the project’s main document"
                      disabled={busy || !harness || !isReadable(item)}
                      onClick={() => void selectPaper(item.paper.id)}
                    >
                      Send with every message
                    </Button>
                  )}
                </div>
              </div>
            );
          })}
          {!papers.length && mode === "documents" && (
            <EmptyState
              compact
              title="No documents in this project yet."
              action={
                <Button size="sm" disabled={busy} onClick={onAddFiles}>
                  Add files…
                </Button>
              }
            />
          )}
        </div>
      )}
      {snapshot.session.paperId && (
        <Button
          variant="link"
          disabled={busy}
          onClick={() => void selectPaper(null)}
        >
          Use the project’s main document
        </Button>
      )}
    </div>
  );
}
