/**
 * A project's folders. The main one is the project itself; each further one is
 * a record of its own, whose id every file, edit and version control request
 * takes in place of the project's. Outside its folder a file is written
 * `@Name/path`, the way assistants and the project map write it.
 */
import { invoke } from "@tauri-apps/api/core";
import type { FileLocation } from "./fileLinks";
import type { SessionSnapshot } from "./workbench/sessionTypes";

export interface ProjectFolder {
  id: string;
  name: string;
  main: boolean;
  /** Null until a folder is chosen on this computer. */
  root: string | null;
  missingRootAt: string | null;
  revision: number;
  /** Assistant edits there that wait for the researcher. */
  editsToReview: number;
  /** The newest of them. */
  nextEdit?: string | null;
  /** Differs when the folder's file list does. */
  filesStamp?: string | null;
}

/** Where a folder's path goes until one is chosen on this computer. */
export const NOT_SET_UP_HERE = "Not set up on this computer";

const operation = () => `folder-${crypto.randomUUID()}`;
/** Further folders seen so far, and the project each belongs to. */
const projects = new Map<string, string>();

/** The project an id belongs to: itself, unless it is a further folder. */
export const projectOf = (id: string) => projects.get(id) ?? id;

export const folderClient = {
  async list(workspaceId: string): Promise<ProjectFolder[]> {
    const folders = await invoke<ProjectFolder[]>("workbench_project_folders", {
      workspaceId,
    });
    if (!Array.isArray(folders)) return [];
    for (const folder of folders)
      if (!folder.main) projects.set(folder.id, workspaceId);
    return folders;
  },
  add: (workspaceId: string, root: string) =>
    invoke<ProjectFolder>("workbench_add_project_folder", {
      request: { workspaceId, root, operationId: operation() },
    }),
  rename: (workspaceId: string, folderId: string, name: string) =>
    invoke<ProjectFolder>("workbench_rename_project_folder", {
      request: { workspaceId, folderId, operationId: operation() },
      name,
    }),
  remove: (workspaceId: string, folderId: string) =>
    invoke<ProjectFolder>("workbench_remove_project_folder", {
      request: { workspaceId, folderId, operationId: operation() },
    }),
  /** Null is the project's main folder. */
  workIn: (sessionId: string, folderId: string | null) =>
    invoke<SessionSnapshot>("workbench_set_conversation_folder", {
      sessionId,
      folderId,
    }),
  /** The folder an assistant edit was made in. */
  ofEdit: (workspaceId: string, checkpointId: string) =>
    invoke<string | null>("workbench_edit_folder", {
      workspaceId,
      checkpointId,
    }),
};

/** Where the project's folders are on this computer. `main` stands in when
 * they can't be read, as before a project could have several. */
export const folderRoots = (workspaceId: string, main: string | null) =>
  folderClient
    .list(workspaceId)
    .catch(() => [] as ProjectFolder[])
    .then((folders) => {
      const roots = folders.flatMap((folder) => folder.root ?? []);
      return roots.length ? roots : main ? [main] : [];
    });

/** How a file in `folder` is written outside it. */
export const pathIn = (
  folder: Pick<ProjectFolder, "main" | "name"> | null | undefined,
  path: string,
) => (!folder || folder.main ? path : `@${folder.name}/${path}`);

/** The folder a path names and the path there. A path that names none is in
 * the main folder, even one that starts with `@`. */
export function splitFolderPath(
  path: string,
  folders: ProjectFolder[],
): { folder: ProjectFolder | null; path: string } {
  const named = /^@([^/]+)\/(.+)$/.exec(path);
  const folder =
    named &&
    folders.find(
      (f) => !f.main && f.name.toLowerCase() === named[1].toLowerCase(),
    );
  return folder ? { folder, path: named[2] } : { folder: null, path };
}

/** A location sent from inside a further folder, as its project names it. */
export function inProject(
  id: string,
  location: FileLocation,
  folders: ProjectFolder[],
): FileLocation {
  const folder = folders.find((f) => f.id === id);
  return { ...location, path: pathIn(folder, location.path) };
}
