import { lazy, Suspense, useState } from "react";
import { useProjectEnvironment } from "../lib/projectEnvironment";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import { confirmDialog } from "./DialogService";
import { restoreProject } from "./projectActions";
import { workbenchErrorMessage } from "../lib/workbenchError";
const ProjectDialog = lazy(() => import("./WorkspaceProjectDialog"));

/**
 * Open a research folder as a project: an existing project for that folder
 * opens (after restoring it from Deleted projects if needed); otherwise the
 * new-project form opens with the folder filled in. `dialogs` must stay
 * mounted outside any menu that starts it, since a menu closes on choice.
 */
export function useOpenFolder({
  onOpenProject,
}: {
  onOpenProject: (id: string, destination: "files") => Promise<unknown>;
}) {
  const { choose, embeddedDialogs } = useProjectEnvironment();
  const [initialFolder, setInitialFolder] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const openFolder = async () => {
    if (pending) return;
    setPending(true);
    setError(null);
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
              {
                title: `Restore “${existing.name}”?`,
                confirmLabel: "Restore and open",
              },
            ))
          )
            return;
          await restoreProject(existing);
        }
        await onOpenProject(existing.id, "files");
      } else {
        setInitialFolder(folder);
      }
    } catch (cause) {
      setError(`Couldn't open the folder. ${workbenchErrorMessage(cause)}`);
    } finally {
      setPending(false);
    }
  };
  const dialogs = initialFolder && (
    <Suspense
      fallback={
        <p role="status" className="sr-only">
          Opening new project…
        </p>
      }
    >
      <ProjectDialog
        initialFolder={initialFolder}
        onClose={() => setInitialFolder(null)}
        onCreated={async (project) => {
          await onOpenProject(project.id, "files");
          setInitialFolder(null);
        }}
      />
    </Suspense>
  );
  return { openFolder, pending, error, dialogs };
}
