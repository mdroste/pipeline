import type useAgentFileLocks from "../../hooks/useAgentFileLocks";
import { MenuItem, Spinner } from "../../ui";
import { couldnt } from "../../lib/workbenchError";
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
          : inherited
            ? "Selection unlocked for assistants, except files in a locked folder."
            : "Selection unlocked for assistants.",
        "success",
      );
    } catch (error) {
      onError(couldnt("change the locks", error));
    }
  }
  return (
    <>
      {inherited > 0 && (
        <p className="px-2 py-1 text-ui-meta text-ink-muted">
          {inherited} locked by folder
        </p>
      )}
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
        <p className="px-2 py-1">
          <Spinner inline label="Loading locks…" />
        </p>
      )}
    </>
  );
}
