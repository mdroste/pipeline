import type { ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { appEvents } from "../../lib/appEvents";
import type { ProjectFolder } from "../../lib/projectFolders";
import { workspaceClient } from "../../lib/workbench/workspaceClient";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";
import { displayPath } from "../../lib/displayPath";
import { op, type SurfaceApi } from "./shared";
import { useProjectSurfaceData } from "./useProjectSurfaceData";

const NO_FOLDER = () => {};

/** Lets the researcher say where a folder is on this computer. */
export async function locateFolder(projectId: string, folder: ProjectFolder) {
  const root = await open({ directory: true, multiple: false });
  if (typeof root !== "string") return;
  await workspaceClient.registerWorkspaceRoot({
    workspaceId: folder.id,
    root,
    expectedRevision: folder.revision,
    operationId: op(),
  });
  appEvents.emit("project-folders-changed", { workspaceId: projectId });
}

/** Which of the project's folders a view shows. A project with one folder has
 * nothing to choose, so it shows nothing. */
export function FolderBar({
  folders,
  current,
  edits = false,
  onChange,
}: {
  folders: ProjectFolder[];
  current: ProjectFolder | null;
  /** Say which folders have edits to review. */
  edits?: boolean;
  onChange: (id: string) => void;
}) {
  if (folders.length < 2) return null;
  const main = folders.find((folder) => folder.main);
  return (
    <div className="flex shrink-0 items-center border-b border-line px-[var(--ui-page-gutter)] py-1.5">
      <Select
        label="Folder"
        size="sm"
        value={current?.id ?? main?.id ?? ""}
        options={folders.map((folder) => ({
          value: folder.id,
          label: folder.name,
          description: folder.root
            ? displayPath(folder.root)
            : "Not set up on this computer",
          badge:
            edits && folder.editsToReview
              ? `${folder.editsToReview} to review`
              : undefined,
        }))}
        onChange={onChange}
      />
    </div>
  );
}

/** Loads one further folder and gives a view the project API bound to it. */
export default function FolderScope({
  folder,
  project,
  children,
}: {
  folder: ProjectFolder;
  /** The project's own API, for what a folder doesn't have. */
  project: SurfaceApi;
  children: (api: SurfaceApi, changed: () => void) => ReactNode;
}) {
  if (!folder.root)
    return (
      <EmptyState
        title={`${folder.name} isn't set up on this computer.`}
        action={
          <Button
            onClick={() =>
              void locateFolder(project.workspaceId, folder).catch(
                project.reportError,
              )
            }
          >
            Choose folder…
          </Button>
        }
      />
    );
  return (
    <LoadedFolder folder={folder} project={project}>
      {children}
    </LoadedFolder>
  );
}

function LoadedFolder({
  folder,
  project,
  children,
}: Parameters<typeof FolderScope>[0]) {
  const model = useProjectSurfaceData(folder.id, NO_FOLDER);
  if (!model.data)
    return model.error ? (
      <div className="p-4">
        <Notice
          tone="error"
          role="alert"
          title={`Couldn't open ${folder.name}.`}
          action={
            <Button
              size="sm"
              onClick={() => {
                model.clearError();
                void model.refresh().catch(model.reportError);
              }}
            >
              Retry
            </Button>
          }
        >
          {model.error}
        </Notice>
      </div>
    ) : (
      <div className="p-4">
        <Spinner label={`Opening ${folder.name}…`} />
      </div>
    );
  return (
    <>
      {model.error && (
        <Notice tone="error" role="alert" title={folder.name}>
          {model.error}
        </Notice>
      )}
      {children(
        {
          ...project,
          workspaceId: folder.id,
          data: model.data,
          workspace: model.workspace,
          act: model.act,
          run: model.run,
          saveSettings: model.saveSettings,
          reportError: model.reportError,
        },
        model.changed,
      )}
    </>
  );
}
