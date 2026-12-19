// The one action list for a file or folder. The file list's row menu, its
// search results, and the file tabs all show these items, so a file offers the
// same actions wherever it appears. Callers pass the actions they can carry
// out; the rest come from the adapter (reveal, open externally) or need
// nothing (copying a path).
import type { ReactNode } from "react";
import type { FileAdapter } from "../../lib/fileWorkspaceClient";
import { baseName } from "../../lib/fileTree";
import { copyText } from "../../lib/clipboard";
import { SHOW_IN_FOLDER, SYSTEM_TRASH } from "../../lib/platform";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { MenuGroups, MenuItem } from "../../ui";

export interface FileMenuActions {
  open?: () => void;
  openBeside?: () => void;
  ask?: () => void;
  addToDocuments?: () => void;
  run?: () => void;
  newFile?: () => void;
  newFolder?: () => void;
  addFiles?: () => void;
  collapse?: () => void;
  rename?: () => void;
  move?: () => void;
  trash?: () => void;
}

export default function FileMenuItems({
  adapter,
  path,
  kind,
  actions,
  onError,
  closeGroup = [],
}: {
  adapter: FileAdapter;
  path: string;
  /** Links and other entries get only reveal and copy. */
  kind: "file" | "folder" | "link" | "other";
  actions: FileMenuActions;
  onError: (message: string) => void;
  /** Tab items (close, close others) shown first. */
  closeGroup?: ReactNode[];
}) {
  const file = kind === "file";
  const attempt = (work: Promise<void> | undefined) =>
    void work?.catch((e) =>
      onError(`Couldn't open ${path}. ${workbenchErrorMessage(e)}`),
    );
  const full = adapter.absolutePath?.(path);
  return (
    <MenuGroups
      groups={[
        closeGroup,
        [
          file && actions.open && (
            <MenuItem onSelect={actions.open}>Open</MenuItem>
          ),
          file && actions.openBeside && (
            <MenuItem onSelect={actions.openBeside}>Open to the side</MenuItem>
          ),
          file && adapter.external && (
            <MenuItem onSelect={() => attempt(adapter.external?.(path))}>
              Open externally
            </MenuItem>
          ),
          file && adapter.openCopyWith && (
            <MenuItem onSelect={() => attempt(adapter.openCopyWith?.(path))}>
              Open a copy with…
            </MenuItem>
          ),
          adapter.reveal && (
            <MenuItem onSelect={() => attempt(adapter.reveal?.(path))}>
              {SHOW_IN_FOLDER}
            </MenuItem>
          ),
        ],
        [
          file && actions.ask && (
            <MenuItem onSelect={actions.ask}>Ask about this</MenuItem>
          ),
          file && actions.addToDocuments && (
            <MenuItem onSelect={actions.addToDocuments}>
              Add to Documents
            </MenuItem>
          ),
          file && actions.run && (
            <MenuItem onSelect={actions.run}>Run…</MenuItem>
          ),
        ],
        kind === "folder"
          ? [
              actions.newFile && (
                <MenuItem onSelect={actions.newFile}>New file here…</MenuItem>
              ),
              actions.newFolder && (
                <MenuItem onSelect={actions.newFolder}>
                  New folder here…
                </MenuItem>
              ),
              actions.addFiles && (
                <MenuItem onSelect={actions.addFiles}>Add files here…</MenuItem>
              ),
              actions.collapse && (
                <MenuItem onSelect={actions.collapse}>Collapse all</MenuItem>
              ),
            ]
          : [],
        [
          <MenuItem onSelect={() => void copyText(path, "path")}>
            Copy path
          </MenuItem>,
          full && (
            <MenuItem onSelect={() => void copyText(full, "full path")}>
              Copy full path
            </MenuItem>
          ),
          <MenuItem onSelect={() => void copyText(baseName(path), "name")}>
            Copy name
          </MenuItem>,
        ],
        [
          actions.rename && (
            <MenuItem shortcut="F2" onSelect={actions.rename}>
              Rename…
            </MenuItem>
          ),
          actions.move && <MenuItem onSelect={actions.move}>Move…</MenuItem>,
          actions.trash && (
            <MenuItem danger shortcut="Del" onSelect={actions.trash}>
              Move to {SYSTEM_TRASH}
            </MenuItem>
          ),
        ],
      ]}
    />
  );
}
