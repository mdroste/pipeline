import { lazy, Suspense, useState } from "react";
import { useProjectEnvironment } from "../lib/projectEnvironment";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import { confirmDialog } from "./DialogService";
import { workbenchErrorMessage } from "../lib/workbenchError";
const ProjectDialog = lazy(() => import("./WorkspaceProjectDialog"));

export default function ProjectFolderAction({
  onOpenProject,
  refresh,
  disabled = false,
}: {
  onOpenProject: (id: string, destination: "files") => Promise<unknown>;
  refresh?: () => unknown;
  disabled?: boolean;
}) {
  const { choose, embeddedDialogs } = useProjectEnvironment();
  const [initialFolder, setInitialFolder] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const openFolder = async () => {
    if (pending) return;
    setPending(true);
    setActionError(null);
    try {
      const folder = await choose({ directory: true, multiple: false });
      if (typeof folder !== "string") return;
      const existing = embeddedDialogs
        ? null
        : await workspaceClient.forFolder(folder);
      if (existing) {
        if (existing.archivedAt) {
          if (
            !(await confirmDialog(
              `Restore “${existing.name}” to open its folder?`,
              { title: "Archived project", confirmLabel: "Restore and open" },
            ))
          )
            return;
          await workspaceClient.updateWorkspace({
            workspaceId: existing.id,
            expectedRevision: existing.revision,
            archived: false,
            operationId: crypto.randomUUID(),
          });
          await refresh?.();
        }
        await onOpenProject(existing.id, "files");
      } else {
        setInitialFolder(folder);
      }
    } catch (cause) {
      setActionError(workbenchErrorMessage(cause));
    } finally {
      setPending(false);
    }
  };

  return (
    <>
      <button
        type="button"
        className="ui-button"
        disabled={pending || disabled}
        onClick={() => void openFolder()}
        title="Open a research folder or local Git repository"
      >
        Open folder
      </button>
      {actionError && (
        <p className="text-ui-label text-danger" role="alert">
          {actionError}
        </p>
      )}
      {initialFolder && (
        <Suspense fallback={<p role="status">Opening new project…</p>}>
          <ProjectDialog
            initialFolder={initialFolder}
            onClose={() => setInitialFolder(null)}
            onCreated={async (project) => {
              await onOpenProject(project.id, "files");
              setInitialFolder(null);
            }}
          />
        </Suspense>
      )}
    </>
  );
}
