// The one action list for a project document. The Documents toolbar's More
// menu, its document picker and the Overview's working-set cards show these
// items, in this order, in their menus and on right-click. Each place passes
// the actions it can carry out, and the rest stay hidden.
import { copyText } from "../../lib/clipboard";
import { SHOW_IN_FOLDER } from "../../lib/platform";
import { MenuGroups, MenuItem } from "../../ui";

export interface DocumentMenuActions {
  source?: () => void;
  /** Lists the files saved with a document captured from a folder. */
  capturedFile?: () => void;
  chooseSource?: () => void;
  attach?: () => void;
  askSource?: () => void;
  fileLocks?: () => void;
  captureOffice?: () => void;
  read?: () => void;
  edit?: () => void;
  compare?: () => void;
  /** The document's name, for Copy name. */
  title?: string;
  /** The source file in the project folder, for Copy path. */
  sourcePath?: string | null;
  reveal?: () => void;
  external?: () => void;
  addVersion?: () => void;
  makeCurrent?: () => void;
  details?: () => void;
  archive?: { archived: boolean; toggle: () => void };
}

export default function DocumentMenuItems({
  actions,
}: {
  actions: DocumentMenuActions;
}) {
  const {
    read,
    edit,
    compare,
    title,
    sourcePath,
    reveal,
    external,
    addVersion,
    makeCurrent,
    details,
    archive,
  } = actions;
  return (
    <MenuGroups
      groups={[
        [
          read && <MenuItem onSelect={read}>Read</MenuItem>,
          edit && <MenuItem onSelect={edit}>Open in Editor</MenuItem>,
          actions.source && (
            <MenuItem onSelect={actions.source}>Open source in Files</MenuItem>
          ),
          actions.capturedFile && (
            <MenuItem onSelect={actions.capturedFile}>
              Open a captured file…
            </MenuItem>
          ),
          external && <MenuItem onSelect={external}>Open externally</MenuItem>,
          reveal && <MenuItem onSelect={reveal}>{SHOW_IN_FOLDER}</MenuItem>,
        ],
        [
          actions.attach && (
            <MenuItem onSelect={actions.attach}>
              Add document to conversation
            </MenuItem>
          ),
          actions.askSource && (
            <MenuItem onSelect={actions.askSource}>
              Ask about the source
            </MenuItem>
          ),
          actions.chooseSource && (
            <MenuItem onSelect={actions.chooseSource}>Choose source…</MenuItem>
          ),
        ],
        [
          compare && <MenuItem onSelect={compare}>Compare</MenuItem>,
          actions.captureOffice && (
            <MenuItem onSelect={actions.captureOffice}>
              Capture and compare saved version
            </MenuItem>
          ),
          addVersion && <MenuItem onSelect={addVersion}>Add version…</MenuItem>,
          makeCurrent && (
            <MenuItem onSelect={makeCurrent}>Make current version</MenuItem>
          ),
          actions.fileLocks && (
            <MenuItem onSelect={actions.fileLocks}>Assistant locks…</MenuItem>
          ),
        ],
        [
          title && (
            <MenuItem onSelect={() => void copyText(title, "name")}>
              Copy name
            </MenuItem>
          ),
          sourcePath && (
            <MenuItem onSelect={() => void copyText(sourcePath, "path")}>
              Copy path
            </MenuItem>
          ),
        ],
        [details && <MenuItem onSelect={details}>Details…</MenuItem>],
        [
          archive && (
            <MenuItem onSelect={archive.toggle}>
              {archive.archived ? "Restore document" : "Archive document"}
            </MenuItem>
          ),
        ],
      ]}
    />
  );
}
