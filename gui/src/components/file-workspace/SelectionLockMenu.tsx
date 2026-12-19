import type useAgentFileLocks from "../../hooks/useAgentFileLocks";
import { MenuItem } from "../../ui";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { notify } from "../DialogService";

export default function SelectionLockMenu({
  selected,
  locks,
  root,
  onError,
}: {
  selected: Set<string>;
  locks: ReturnType<typeof useAgentFileLocks>;
  root: string;
  onError: (error: string) => void;
}) {
  const toLock: string[] = [],
    toUnlock: string[] = [];
  let inherited = 0;
  for (const path of selected) {
    const { direct, folder } = locks.protection(path);
    if (direct) toUnlock.push(direct);
    if (!direct && !folder) toLock.push(path);
    if (folder) inherited++;
  }
  async function apply(locked: boolean) {
    onError("");
    try {
      await locks.setSelectedFiles(root, locked ? toLock : toUnlock, locked);
      notify(
        locked
          ? "Selection locked for assistants."
          : "Removed direct locks from the selection.",
        "success",
      );
    } catch (error) {
      onError(`Couldn't change the locks. ${workbenchErrorMessage(error)}`);
    }
  }
  return (
    <>
      <p className="px-2 py-1 text-xs text-ink-muted">
        {selected.size} selected
        {inherited > 0 && " · " + inherited + " covered by a folder lock"}
      </p>
      <MenuItem
        disabled={!locks.paths || !toLock.length}
        onSelect={() => void apply(true)}
      >
        Lock selected for assistants
      </MenuItem>
      <MenuItem
        disabled={!locks.paths || !toUnlock.length}
        onSelect={() => void apply(false)}
      >
        Unlock selected for assistants
      </MenuItem>
      {!locks.paths && !locks.error && (
        <p role="status" className="px-2 py-1 text-xs text-ink-muted">
          Reading file locks…
        </p>
      )}
    </>
  );
}
