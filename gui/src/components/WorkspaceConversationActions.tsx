// Per-conversation lifecycle controls for the project and unfiled chat lists: a small
// actions menu on each row, and the shared move dialog that the menu and the
// research panel's unfiled notice both open. ConversationMenuItems is the one
// action list for a conversation: rows show it in their ⋯ menu and on
// right-click, and conversation tabs add it to their own items.

import { lazy, Suspense, useId, useRef, useState } from "react";
import useModalDialog from "../hooks/useModalDialog";
import type {
  WorkbenchSession,
  Workspace,
} from "../lib/workbench/sessionTypes";
import { copyText } from "../lib/clipboard";
import { SHOW_IN_FOLDER } from "../lib/platform";
import IconButton from "../ui/IconButton";
import { Menu, MenuGroups, MenuItem } from "../ui/Menu";
import { Icon } from "../ui/icons";
import ReportIssueLink from "./ReportIssueLink";

const DeliveredAutomationFiles = lazy(
  () => import("./DeliveredAutomationFiles"),
);

export interface ConversationActions {
  onRename: () => void;
  onGenerateTitle: () => void;
  onMove: () => void;
  /** Only unfiled conversations keep their own working folder. */
  onRevealFiles?: () => void;
  onArchive: () => void;
  onDelete: () => void;
}

/** "Show working files in File Explorer", or Finder, or the folder. */
const showWorkingFiles = () =>
  SHOW_IN_FOLDER.replace("Show in", "Show working files in");

/**
 * Places that can't rename or delete, like the sidebar's recent list, leave
 * those actions out, and their items are hidden.
 */
export function ConversationMenuItems({
  session,
  onOpen,
  onOpenProject,
  onShowAutomationFiles,
  onRename,
  onGenerateTitle,
  onMove,
  onRevealFiles,
  onArchive,
  onDelete,
}: Partial<ConversationActions> & {
  session: Pick<WorkbenchSession, "title" | "archivedAt">;
  onOpen?: () => void;
  onOpenProject?: () => void;
  onShowAutomationFiles: () => void;
}) {
  return (
    <MenuGroups
      groups={[
        [
          onOpen && <MenuItem onSelect={onOpen}>Open</MenuItem>,
          onOpenProject && (
            <MenuItem onSelect={onOpenProject}>Open project</MenuItem>
          ),
          <MenuItem onSelect={onShowAutomationFiles}>
            Files from automations…
          </MenuItem>,
        ],
        [
          <MenuItem
            onSelect={() => void copyText(session.title, "conversation title")}
          >
            Copy title
          </MenuItem>,
        ],
        [
          onRevealFiles && (
            <MenuItem onSelect={onRevealFiles}>{showWorkingFiles()}</MenuItem>
          ),
        ],
        [
          onRename && <MenuItem onSelect={onRename}>Rename…</MenuItem>,
          onGenerateTitle && (
            <MenuItem onSelect={onGenerateTitle}>Generate title</MenuItem>
          ),
          onMove && <MenuItem onSelect={onMove}>Move to project…</MenuItem>,
          onArchive && (
            <MenuItem onSelect={onArchive}>
              {session.archivedAt ? "Restore" : "Archive"}
            </MenuItem>
          ),
        ],
        [
          onDelete && (
            <MenuItem danger onSelect={onDelete}>
              Delete…
            </MenuItem>
          ),
        ],
      ]}
    />
  );
}

/** Files that automations delivered to a conversation, in a dialog. */
export function AutomationFilesDialog({
  sessionId,
  onClose,
}: {
  sessionId: string;
  onClose: () => void;
}) {
  return (
    <Suspense fallback={null}>
      <DeliveredAutomationFiles
        key={sessionId}
        sessionId={sessionId}
        onClose={onClose}
      />
    </Suspense>
  );
}

export function ConversationMenu({
  session,
  disabled,
  onOpen,
  ...actions
}: ConversationActions & {
  session: WorkbenchSession;
  disabled: boolean;
  onOpen?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [filesOpen, setFilesOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  return (
    <>
      <IconButton
        ref={trigger}
        size="sm"
        label={`Conversation actions for ${session.title}`}
        tooltip="Conversation actions"
        aria-haspopup="menu"
        aria-expanded={open}
        disabled={disabled}
        onClick={() => setOpen((value) => !value)}
      >
        <Icon name="more" className="h-4 w-4" />
      </IconButton>
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={trigger}
        label={`Actions for ${session.title}`}
      >
        <ConversationMenuItems
          session={session}
          onOpen={onOpen}
          onShowAutomationFiles={() => setFilesOpen(true)}
          {...actions}
        />
      </Menu>
      {filesOpen && (
        <AutomationFilesDialog
          sessionId={session.id}
          onClose={() => setFilesOpen(false)}
        />
      )}
    </>
  );
}

export function MoveConversationDialog({
  session,
  workspaces,
  busy,
  error,
  onMove,
  onClose,
}: {
  session: Pick<WorkbenchSession, "workspaceId" | "title">;
  workspaces: Pick<Workspace, "id" | "name" | "archivedAt">[];
  busy: boolean;
  error: string | null;
  onMove: (workspaceId: string | null) => void;
  onClose: () => void;
}) {
  const titleId = useId();
  const targets: Array<{ id: string | null; name: string }> = [
    ...(session.workspaceId ? [{ id: null, name: "Unfiled" }] : []),
    ...workspaces
      .filter(
        (workspace) =>
          !workspace.archivedAt && workspace.id !== session.workspaceId,
      )
      .map((workspace) => ({ id: workspace.id, name: workspace.name })),
  ];
  const [target, setTarget] = useState<string>(targets[0]?.id ?? "");
  const dialog = useModalDialog<HTMLFormElement>(
    () => {
      if (!busy) onClose();
    },
    true,
    true,
  );
  return (
    <div className="fixed inset-0 z-30 flex items-center justify-center bg-black/30 p-4">
      <form
        ref={dialog}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        onSubmit={(event) => {
          event.preventDefault();
          if (targets.length) onMove(target || null);
        }}
        className="w-full max-w-md rounded-xl border border-gray-200 bg-white p-5 text-sm shadow-xl dark:border-neutral-700 dark:bg-neutral-900"
      >
        <h2 id={titleId} className="text-sm font-semibold">
          Move “{session.title}”
        </h2>
        <p className="mt-2 text-xs leading-5 text-gray-500 dark:text-neutral-400">
          Use the new project’s settings and saved context. Your messages move
          with the conversation; select its document again afterward.
        </p>
        {targets.length ? (
          <label className="mt-3 block text-ui-label font-medium">
            Destination
            <select
              aria-label="Destination project"
              value={target}
              onChange={(event) => setTarget(event.target.value)}
              disabled={busy}
              className="mt-1 w-full rounded-md border border-gray-300 bg-white px-2 py-1.5 text-sm font-normal dark:border-neutral-700 dark:bg-neutral-950"
            >
              {targets.map((candidate) => (
                <option key={candidate.id ?? ""} value={candidate.id ?? ""}>
                  {candidate.name}
                </option>
              ))}
            </select>
          </label>
        ) : (
          <p className="mt-3 text-xs text-gray-500">
            Create a project before moving this conversation.
          </p>
        )}
        {error && (
          <p role="alert" className="mt-3 text-xs text-danger">
            {error}
            <ReportIssueLink />
          </p>
        )}
        <div className="mt-4 flex justify-end gap-2">
          <button
            type="button"
            disabled={busy}
            onClick={onClose}
            className="rounded-md border border-gray-300 px-3 py-1.5 text-ui-label dark:border-neutral-700"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={busy || !targets.length}
            className="ui-button ui-button--primary ui-button--sm"
          >
            {busy ? "Moving…" : "Move"}
          </button>
        </div>
      </form>
    </div>
  );
}
