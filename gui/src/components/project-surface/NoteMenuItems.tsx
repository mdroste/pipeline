// The one action list for a project note. The project context's note cards
// and the Notes view show these items, in this order, on right-click. Each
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
  /** Pin in project brief, checked while the note is in the brief. */
  brief?: { checked: boolean; toggle: () => void };
  /** Hide from the assistant, checked while it is hidden. */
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
            <MenuItem checked={brief.checked} onSelect={brief.toggle}>
              Pin in project brief
            </MenuItem>
          ),
          hidden && (
            <MenuItem checked={hidden.checked} onSelect={hidden.toggle}>
              Hide from the assistant
            </MenuItem>
          ),
        ],
      ]}
    />
  );
}
