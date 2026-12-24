import { useState, type ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { appEvents } from "../../lib/appEvents";
import { displayPath } from "../../lib/displayPath";
import { folderClient, type ProjectFolder } from "../../lib/projectFolders";
import { projectClient } from "../../lib/projectClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import TextField from "../../ui/TextField";
import { confirmDialog } from "../DialogService";
import WorkspaceMenu from "../WorkspaceMenu";
import { MenuItem } from "../../ui/Menu";
import FolderScope, { locateFolder } from "./FolderScope";
import { Card, muted, type SurfaceApi } from "./shared";

/** The project's folders. The main one is changed in Folder & exclusions. */
export default function ProjectFolders({
  api,
  folders,
  onShowFolder,
  folderSettings,
}: {
  api: SurfaceApi;
  folders: ProjectFolder[];
  /** The settings of one further folder, given that folder's own API. */
  folderSettings: (
    scoped: SurfaceApi,
    changed: () => void,
    locate: () => void,
  ) => ReactNode;
  /** Makes Files and Changes show one of the folders. */
  onShowFolder?: (id: string) => void;
}) {
  const { workspaceId } = api;
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(
    null,
  );
  const [shown, setShown] = useState<string | null>(null);
  const attempt = async (work: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await work();
      appEvents.emit("project-folders-changed", { workspaceId });
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  };
  const add = () =>
    attempt(async () => {
      const root = await open({
        directory: true,
        multiple: false,
        title: "Choose another folder of this project",
      });
      if (typeof root !== "string") return;
      const added = await folderClient.add(workspaceId, root);
      // The first reading of its files, as for a project's own folder.
      await projectClient.mutate(added.id, { action: "refresh" });
    });
  const remove = async (folder: ProjectFolder) => {
    if (
      await confirmDialog(
        "Its files stay where they are. Conversations that work in it return to the main folder. With Dropbox sync, it is removed from this project on your other computers too.",
        {
          title: `Remove ${folder.name} from this project?`,
          confirmLabel: "Remove folder",
        },
      )
    )
      await attempt(() => folderClient.remove(workspaceId, folder.id));
  };
  return (
    <Card
      title="Folders"
      action={
        <Button
          disabled={busy || !folders.length || !folders[0].root}
          onClick={() => void add()}
        >
          Add folder…
        </Button>
      }
    >
      {error && (
        <Notice tone="error" role="alert" title="Couldn't change the folders.">
          {error}
        </Notice>
      )}
      <ul className="divide-y divide-line">
        {folders.map((folder) => (
          <li key={folder.id} className="space-y-2 py-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="min-w-0 flex-1">
                {renaming?.id === folder.id ? (
                  <form
                    className="flex flex-wrap items-end gap-2"
                    onSubmit={(event) => {
                      event.preventDefault();
                      const { id, name } = renaming;
                      void attempt(async () => {
                        await folderClient.rename(workspaceId, id, name);
                        setRenaming(null);
                      });
                    }}
                  >
                    <TextField
                      label="Folder name"
                      value={renaming.name}
                      autoFocus
                      maxLength={60}
                      onChange={(event) =>
                        setRenaming({ id: folder.id, name: event.target.value })
                      }
                    />
                    <Button type="submit" disabled={busy}>
                      Save
                    </Button>
                    <Button onClick={() => setRenaming(null)}>Cancel</Button>
                  </form>
                ) : (
                  <>
                    <p className="font-medium">
                      {folder.name}
                      {folder.main && (
                        <span className={`ml-2 font-normal ${muted}`}>
                          Main folder
                        </span>
                      )}
                    </p>
                    <p className={`break-all ${muted}`}>
                      {folder.root
                        ? displayPath(folder.root)
                        : "Not set up on this computer"}
                    </p>
                  </>
                )}
              </div>
              {!folder.main && renaming?.id !== folder.id && (
                <div className="flex items-center gap-1">
                  {folder.root ? (
                    <Button
                      size="sm"
                      aria-expanded={shown === folder.id}
                      onClick={() =>
                        setShown((id) => (id === folder.id ? null : folder.id))
                      }
                    >
                      Settings
                    </Button>
                  ) : (
                    <Button
                      size="sm"
                      disabled={busy}
                      onClick={() =>
                        void attempt(() => locateFolder(workspaceId, folder))
                      }
                    >
                      Choose folder…
                    </Button>
                  )}
                  <WorkspaceMenu label={`Actions for ${folder.name}`}>
                    {folder.root && (
                      <MenuItem
                        disabled={busy}
                        onSelect={() =>
                          void attempt(() => locateFolder(workspaceId, folder))
                        }
                      >
                        Change location…
                      </MenuItem>
                    )}
                    <MenuItem
                      disabled={busy}
                      onSelect={() =>
                        setRenaming({ id: folder.id, name: folder.name })
                      }
                    >
                      Rename…
                    </MenuItem>
                    <MenuItem
                      disabled={busy}
                      onSelect={() => void remove(folder)}
                    >
                      Remove from project…
                    </MenuItem>
                  </WorkspaceMenu>
                </div>
              )}
            </div>
            {folder.missingRootAt && (
              <Notice tone="warning">
                This folder could not be found. It may have been moved or is on
                a disk that is not connected.
              </Notice>
            )}
            {shown === folder.id && (
              <FolderScope
                folder={folder}
                project={{
                  ...api,
                  setTab: (tab) => {
                    onShowFolder?.(folder.id);
                    api.setTab(tab);
                  },
                }}
              >
                {(scoped, changed) =>
                  folderSettings(
                    scoped,
                    changed,
                    () => void attempt(() => locateFolder(workspaceId, folder)),
                  )
                }
              </FolderScope>
            )}
          </li>
        ))}
      </ul>
    </Card>
  );
}
