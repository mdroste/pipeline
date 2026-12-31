// The one action list for a project note. The project context's note cards
// and the Notes view show these items on the row and on right-click. Each
// place passes the actions it can carry out, and the rest stay hidden.
import { copyText } from "../../lib/clipboard";
import { MenuGroups, MenuItem } from "../../ui";

export interface NoteMenuActions {
  edit?: () => void;
  accept?: () => void;
  reject?: () => void;
  /** Set a saved note aside once it no longer holds, such as a finished next
   * step. It stays under No longer current. */
  retire?: () => void;
  /** Bring back a note that was set aside. */
  restore?: () => void;
  /** The note's text, for Copy note text. */
  text?: string;
  /** Whether the note is part of the project context. */
  brief?: { checked: boolean; toggle: () => void };
  /** Whether the note is hidden from the assistant. */
  hidden?: { checked: boolean; toggle: () => void };
}

export default function NoteMenuItems({
  actions,
}: {
  actions: NoteMenuActions;
}) {
  const { edit, accept, reject, retire, restore, text, brief, hidden } =
    actions;
  return (
    <MenuGroups
      groups={[
        [
          edit && <MenuItem onSelect={edit}>Edit note</MenuItem>,
          accept && <MenuItem onSelect={accept}>Accept</MenuItem>,
          reject && <MenuItem onSelect={reject}>Decline</MenuItem>,
          retire && (
            <MenuItem onSelect={retire}>Mark no longer current</MenuItem>
          ),
          restore && <MenuItem onSelect={restore}>Make current again</MenuItem>,
        ],
        [
          text && (
            <MenuItem onSelect={() => void copyText(text, "note text")}>
              Copy note text
            </MenuItem>
          ),
        ],
        [
          brief && (
            <MenuItem onSelect={brief.toggle}>
              {brief.checked
                ? "Remove from project context"
                : "Add to project context"}
            </MenuItem>
          ),
          hidden && (
            <MenuItem onSelect={hidden.toggle}>
              {hidden.checked
                ? "Show to the assistant"
                : "Hide from the assistant"}
            </MenuItem>
          ),
        ],
      ]}
    />
  );
}
