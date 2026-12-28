import { useMemo, useState } from "react";
import DeckVariant from "./DeckVariant";
import { studioClient, type EditorFile } from "../../lib/studioClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import FileWorkspace, { type FilePassage } from "./FileWorkspace";
import ReviewSourceNote from "./ReviewSourceNote";
import { pathUnder, workspaceFileAdapter } from "../../lib/fileWorkspaceClient";
import ImportDocumentDialog from "../project-surface/ImportDocumentDialog";
import type { FileLocation } from "../../lib/fileLinks";
import { notify } from "../DialogService";
import { appEvents } from "../../lib/appEvents";
import ScriptRunControls from "../project-surface/ScriptRunControls";
import { Button, Tooltip } from "../../ui";
export default function ProjectFiles({
  workspaceId,
  root,
  paths,
  initial,
  onAsk,
  onAskFile,
  onSaved,
  onNavigate,
  onRunFile,
  onShowRun,
  onReviewCopy,
}: {
  workspaceId: string;
  onReviewCopy?: (id: string) => void;
  /** The project folder on this computer, for Copy full path. */
  root?: string | null;
  paths: string[];
  initial?: FileLocation | null;
  onAsk?: (passage: FilePassage, prompt?: string) => void;
  onAskFile?: (path: string) => void;
  onSaved?: () => void;
  onNavigate?: (location: FileLocation) => void;
  /** Opens the run setup for a script. */
  onRunFile?: (path: string) => void;
  /** Opens the output of a script's run. */
  onShowRun?: (path: string, runId: string) => void;
}) {
  const [deck, setDeck] = useState<EditorFile | null>(null);
  const [importPath, setImportPath] = useState<string | null>(null);
  const adapter = useMemo(
    () => ({
      ...workspaceFileAdapter({ workspaceId }),
      ...(root && { absolutePath: (path: string) => pathUnder(root, path) }),
    }),
    [workspaceId, root],
  );
  return (
    <>
      {deck && (
        <DeckVariant
          workspaceId={workspaceId}
          source={deck}
          onAskFrame={
            onAsk &&
            ((passage) =>
              onAsk(
                passage,
                "Draft a shorter version of this Beamer frame. Preserve its claims, qualifications, numbers, citations, figure paths, overlays and speaker notes. Show the proposed TeX for review.",
              ))
          }
          onReview={
            onReviewCopy &&
            ((id) => {
              setDeck(null);
              onReviewCopy(id);
            })
          }
          onClose={() => setDeck(null)}
          onCreated={(path) => {
            setDeck(null);
            onSaved?.();
            appEvents.emit("open-file", { workspaceId, location: { path } });
          }}
        />
      )}
      {importPath && (
        <ImportDocumentDialog
          workspaceId={workspaceId}
          path={importPath}
          folder={false}
          onClose={() => setImportPath(null)}
          onImported={async (document) => {
            notify(`Added ${document.paper.title} to Documents.`, "success");
            onSaved?.();
          }}
        />
      )}
      <FileWorkspace
        key={adapter.id}
        adapter={adapter}
        paths={paths}
        initial={initial}
        locationNote={(active) => (
          <ReviewSourceNote workspaceId={workspaceId} active={active} />
        )}
        onAsk={onAsk}
        onAskFile={onAskFile}
        onRunFile={onRunFile && onShowRun ? onRunFile : undefined}
        runControls={
          onRunFile && onShowRun
            ? ({ path, dirty, beamer, save, execute }) =>
                beamer ? (
                  <Tooltip label="Choose and order frames">
                    <Button
                      size="sm"
                      variant="quiet"
                      disabled={dirty}
                      // A disabled control shows no themed tooltip; the
                      // native one still says why.
                      title={
                        dirty
                          ? "Save the deck before creating a variant"
                          : undefined
                      }
                      onClick={() => {
                        void studioClient
                          .editor(workspaceId, path, null)
                          .then(setDeck)
                          .catch((e) =>
                            notify(
                              `Couldn't open the deck. ${workbenchErrorMessage(e)}`,
                            ),
                          );
                      }}
                    >
                      Talk variant…
                    </Button>
                  </Tooltip>
                ) : (
                  <ScriptRunControls
                    key={path}
                    workspaceId={workspaceId}
                    path={path}
                    dirty={dirty}
                    save={save}
                    execute={execute}
                    onSetup={onRunFile}
                    onShowRun={onShowRun}
                  />
                )
            : undefined
        }
        onSaved={onSaved}
        onNavigate={onNavigate}
        onFileDrag={(drag) =>
          appEvents.emit("project-file-drag", { ...drag, workspaceId })
        }
        onAddToDocuments={async (path) => {
          const file = await adapter.read(path);
          if (file.streamToken) adapter.release?.(file.streamToken);
          if (!file.externalPath)
            throw new Error("This file has no local copy.");
          setImportPath(file.externalPath);
        }}
      />
    </>
  );
}
