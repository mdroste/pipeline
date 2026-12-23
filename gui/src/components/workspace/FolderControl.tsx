// The composer's Works in selector: which of the project's folders this
// conversation changes. It reads the others. A project with one folder has
// nothing to choose, so the selector stays away.
import { useRef, useState } from "react";
import Popover from "../../ui/Popover";
import { appEvents } from "../../lib/appEvents";
import { displayPath } from "../../lib/displayPath";
import { folderClient } from "../../lib/projectFolders";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type {
  ConversationSnapshot,
  SessionSnapshot,
} from "../../lib/workbench/sessionTypes";
import useProjectFolders from "../../hooks/useProjectFolders";
import { ChoicePanel, ComposerChip } from "./composerChoices";

export default function FolderControl({
  snapshot,
  disabled,
  onSnapshot,
}: {
  snapshot: ConversationSnapshot;
  disabled: boolean;
  onSnapshot: (snapshot: SessionSnapshot) => void;
}) {
  const chip = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const project = snapshot.workspace?.id ?? null;
  const { folders } = useProjectFolders(project);
  if (folders.length < 2) return null;
  const current =
    folders.find((folder) => folder.id === snapshot.folder?.id) ??
    folders.find((folder) => folder.main)!;
  const choose = async (id: string) => {
    if (saving) return;
    if (id === current.id) return setOpen(false);
    const next = folders.find((folder) => folder.id === id)!;
    if (!next.root)
      return setError(
        `Choose where ${next.name} is on this computer in Project settings first.`,
      );
    setSaving(true);
    setError("");
    try {
      onSnapshot(
        await folderClient.workIn(
          snapshot.session.id,
          next.main ? null : next.id,
        ),
      );
      setOpen(false);
      chip.current?.focus();
      // Moving gives back an untouched copy, which the Changes page lists.
      if (project)
        appEvents.emit("project-folders-changed", { workspaceId: project });
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
    } finally {
      setSaving(false);
    }
  };
  return (
    <>
      <ComposerChip
        buttonRef={chip}
        label={`Works in: ${current.name}`}
        text={current.name}
        compact={current.name}
        title={`Works in ${current.name}`}
        open={open}
        onClick={() => {
          setError("");
          setOpen((value) => !value);
        }}
      />
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={chip}
        label="Works in"
        side="top"
        align="start"
        width={320}
      >
        <ChoicePanel
          title="Works in"
          meta="Reads the other folders"
          disabled={disabled}
          value={current.id}
          options={folders.map((folder) => ({
            value: folder.id,
            label: folder.name,
            description: folder.root
              ? displayPath(folder.root)
              : "Not set up on this computer",
          }))}
          onChoose={(id) => void choose(id)}
        >
          {error && (
            <p role="alert" className="px-3 py-2 text-ui-meta text-danger">
              {error}
            </p>
          )}
        </ChoicePanel>
      </Popover>
    </>
  );
}
