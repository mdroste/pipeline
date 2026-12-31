// The file workspace is mounted on demand. Private chats can browse their
// working folder. In projects the list comes from assistant messages, so a
// large shared folder is never scanned to find a conversation's files.
import { pathIn } from "../lib/projectFolders";
import { useContext, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import remarkGfm from "remark-gfm";
import remarkMath from "remark-math";
import remarkParse from "remark-parse";
import { unified } from "unified";
import { normalizeMathDelimiters } from "../lib/mathMarkdown";
import { appEvents } from "../lib/appEvents";
import { resolveFileLink, type FileLocation } from "../lib/fileLinks";
import {
  releaseFileStream,
  type FileAdapter,
} from "../lib/fileWorkspaceClient";
import { conversationClient } from "../lib/workbench/conversationClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import type {
  ConversationSnapshot,
  TranscriptCursor,
  TranscriptItem,
} from "../lib/workbench/sessionTypes";
import { isMessage, payloadText } from "../lib/workspaceTranscript";
import { Button, Notice, Spinner, Tag } from "../ui";
import FileWorkspace from "./file-workspace/FileWorkspace";
import { ArtifactsHeaderSlot } from "./WorkspaceArtifactsPane";

const CONVERSATION_PATH = "conversation.md";
const markdown = unified().use(remarkParse).use(remarkGfm).use(remarkMath);

/** A message's link targets, in the order they resolve: links and images as
 * they appear, then each reference's definition. */
function messageUrls(text: string): string[] {
  const tree = markdown.parse(normalizeMathDelimiters(text));
  const urls: string[] = [];
  const definitions = new Map<string, string>();
  const references = new Set<string>();
  function visit(node: (typeof tree.children)[number]) {
    if (node.type === "link" || node.type === "image") urls.push(node.url);
    if (node.type === "definition" && !definitions.has(node.identifier))
      definitions.set(node.identifier, node.url);
    if (node.type === "linkReference" || node.type === "imageReference")
      references.add(node.identifier);
    if ("children" in node) node.children.forEach(visit);
  }
  tree.children.forEach(visit);
  for (const reference of references) {
    const url = definitions.get(reference);
    if (url) urls.push(url);
  }
  return urls;
}

/**
 * Project files the assistant linked to. `parsed` holds each message's link
 * targets from the last call, so only new or changed messages are parsed; it
 * is replaced with this call's messages, so it never outgrows the transcript.
 * Targets resolve against `root` every time.
 */
function linkedPaths(
  items: TranscriptItem[],
  root: string,
  parsed: Map<string, string[]>,
): string[] {
  const paths = new Set<string>();
  const current = new Map<string, string[]>();
  for (const item of items) {
    if (!isMessage(item) || item.itemKind.toLowerCase().includes("user"))
      continue;
    const text = payloadText(item);
    if (!text.includes("[")) continue;
    const urls = current.get(text) ?? parsed.get(text) ?? messageUrls(text);
    current.set(text, urls);
    for (const url of urls) {
      const location = resolveFileLink(CONVERSATION_PATH, url, root);
      if (location) paths.add(location.path);
    }
  }
  parsed.clear();
  for (const [text, urls] of current) parsed.set(text, urls);
  return [...paths];
}

function normalizeLocation(location: FileLocation | null, root: string) {
  if (!location) return null;
  // Paths from the transcript have already been decoded. Encode once for the
  // shared resolver while preserving native Windows drive and UNC syntax.
  const href = location.path.split("/").map(encodeURIComponent).join("/");
  const mapped = resolveFileLink(CONVERSATION_PATH, href, root);
  return mapped ? { ...location, path: mapped.path } : location;
}

export default function ConversationArtifacts({
  snapshot,
  active,
  initial,
  onClose,
}: {
  snapshot: ConversationSnapshot;
  active: boolean;
  initial: FileLocation | null;
  onClose: () => void;
}) {
  const header = useContext(ArtifactsHeaderSlot);
  const sessionId = snapshot.session.id;
  const [scope, setScope] = useState<Awaited<
    ReturnType<typeof conversationClient.listConversationFiles>
  > | null>(null);
  const [history, setHistory] = useState<{
    paths: string[];
    next: TranscriptCursor | null;
  } | null>(null);
  const [loadingOlder, setLoadingOlder] = useState(false);
  const scan = useRef(0);
  const [opened, setOpened] = useState<FileLocation | null>(initial);
  useEffect(
    () => () => {
      scan.current++;
    },
    [sessionId],
  );
  const [error, setError] = useState("");
  // The file list's own failure, which the next good load clears. An earlier-
  // message search keeps its error in `error`.
  const [scopeError, setScopeError] = useState("");
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let current = true;
    void conversationClient.listConversationFiles(sessionId).then(
      (result) => {
        if (!current) return;
        setScope(result);
        setScopeError("");
      },
      (cause) => {
        if (current) setScopeError(workbenchErrorMessage(cause));
      },
    );
    return () => {
      current = false;
    };
  }, [sessionId, active, attempt]);
  const root = scope?.scopeRoot;
  const privateFolder = Boolean(scope?.listing);
  const location = useMemo(
    () => (root ? normalizeLocation(initial, root) : initial),
    [initial, root],
  );
  const adapter = useMemo<FileAdapter>(
    () => ({
      id: `conversation:${sessionId}:${root ?? ""}`,
      artifactSessionId: sessionId,
      read: (path) =>
        conversationClient.previewConversationFile(sessionId, path),
      readInline: (path) =>
        conversationClient.readConversationFile(sessionId, path),
      save: (file, content) =>
        conversationClient.saveConversationFile({
          sessionId,
          path: file.path,
          scopeRoot: file.scopeRoot ?? "",
          expectedHash: file.hash,
          content,
        }),
      stat: (paths) =>
        conversationClient.statConversationFiles(sessionId, paths),
      release: releaseFileStream,
      external: (path) =>
        conversationClient.openConversationFile(sessionId, path),
      openCopyWith: (path) =>
        conversationClient.openConversationFileWith(sessionId, path),
      ...(privateFolder
        ? {
            list: async (directory: string) => {
              const { listing } =
                await conversationClient.listConversationFiles(
                  sessionId,
                  directory,
                );
              if (!listing) throw new Error("This working folder has changed.");
              return listing;
            },
          }
        : {}),
    }),
    [sessionId, root, privateFolder],
  );
  const parsedMessages = useRef(new Map<string, string[]>());
  const recent = useMemo(
    () =>
      root && !privateFolder
        ? linkedPaths(snapshot.items, root, parsedMessages.current)
        : [],
    [root, privateFolder, snapshot.items],
  );
  const paths = useMemo(
    () => [...new Set([...recent, ...(history?.paths ?? [])])],
    [recent, history?.paths],
  );
  const before = history ? history.next : snapshot.olderCursor;
  const projectId =
    root && root === (snapshot.folder ?? snapshot.workspace)?.root
      ? (snapshot.workspace?.id ?? null)
      : null;
  const openInFiles = (file: FileLocation) => {
    if (!projectId) return;
    const folder = snapshot.folder && { ...snapshot.folder, main: false };
    const location = { ...file, path: pathIn(folder, file.path) };
    sessionStorage.setItem(
      `pipeline.openFile.${projectId}`,
      JSON.stringify(location),
    );
    onClose();
    appEvents.emit("open-file", { workspaceId: projectId, location });
  };
  const loadOlder = async () => {
    if (!before || !root || loadingOlder) return;
    const generation = ++scan.current;
    setLoadingOlder(true);
    setError("");
    let cursor: TranscriptCursor | null = before;
    const visited = new Set<string>();
    try {
      while (cursor && scan.current === generation) {
        const key = JSON.stringify(cursor);
        if (visited.has(key)) throw new Error("Couldn’t read earlier history.");
        visited.add(key);
        const page = await conversationClient.transcriptPage(sessionId, cursor);
        if (scan.current !== generation) return;
        // Earlier pages are read once, so they keep no parsed messages.
        const found = linkedPaths(page.items, root, new Map());
        setHistory((previous) => ({
          paths: [...new Set([...(previous?.paths ?? []), ...found])],
          next: page.nextCursor,
        }));
        cursor = page.nextCursor;
      }
    } catch (cause) {
      if (scan.current === generation) setError(workbenchErrorMessage(cause));
    } finally {
      if (scan.current === generation) setLoadingOlder(false);
    }
  };
  const openProjectFiles = () => {
    if (!projectId) return;
    const selected = opened ?? location;
    if (selected) openInFiles(selected);
    else {
      onClose();
      appEvents.emit("workspace-destination", {
        workspaceId: projectId,
        tab: "files",
      });
    }
  };
  return (
    <div className="flex h-full min-h-0 flex-col">
      {(scopeError || error) && (
        <Notice
          tone="error"
          role="alert"
          className="m-3"
          action={
            !scope && (
              <Button
                size="sm"
                onClick={() => {
                  setScopeError("");
                  setAttempt((value) => value + 1);
                }}
              >
                Retry
              </Button>
            )
          }
        >
          {scopeError || error}
        </Notice>
      )}
      {scope ? (
        <>
          {header &&
            createPortal(
              <>
                {privateFolder && <Tag>Working folder</Tag>}
                {projectId && (
                  <Button variant="quiet" size="sm" onClick={openProjectFiles}>
                    Open project files
                  </Button>
                )}
              </>,
              header,
            )}
          <div className="min-h-0 flex-1">
            <FileWorkspace
              key={adapter.id}
              adapter={adapter}
              paths={paths}
              initial={location}
              initialFileListOpen={!initial}
              allowSplit={false}
              editOnDemand
              onOpenInFiles={projectId ? openInFiles : undefined}
              onNavigate={setOpened}
              fileListLabel={
                privateFolder || paths.length ? "Files" : undefined
              }
            />
          </div>
          {!privateFolder && before && (
            <div className="flex shrink-0 flex-wrap gap-2 border-t border-line px-4 py-2">
              <Button disabled={loadingOlder} onClick={() => void loadOlder()}>
                {loadingOlder
                  ? "Finding files…"
                  : "Find files in earlier messages"}
              </Button>
              {loadingOlder && (
                <Button
                  onClick={() => {
                    scan.current++;
                    setLoadingOlder(false);
                  }}
                >
                  Stop searching
                </Button>
              )}
            </div>
          )}
        </>
      ) : (
        !scopeError && <Spinner label="Loading files…" />
      )}
    </div>
  );
}
