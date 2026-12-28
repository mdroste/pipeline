import { MenuGroups, MenuItem } from "../../../ui/Menu";
import { copyText } from "../../../lib/clipboard";

/** A file in an assistant edit, on right-click: the row's own actions, and
 * copying its path. */
export default function EditFileMenuItems({
  path,
  accepted,
  onPreview,
  onToggle,
}: {
  path: string;
  accepted: boolean;
  onPreview: (path: string) => void;
  onToggle?: (path: string, checked: boolean) => void;
}) {
  return (
    <MenuGroups
      groups={[
        [<MenuItem onSelect={() => onPreview(path)}>Show changes</MenuItem>],
        onToggle
          ? [
              <MenuItem
                checked={accepted}
                onSelect={() => onToggle(path, !accepted)}
              >
                Select to accept
              </MenuItem>,
            ]
          : [],
        [
          <MenuItem onSelect={() => void copyText(path, "path")}>
            Copy path
          </MenuItem>,
        ],
      ]}
    />
  );
}
