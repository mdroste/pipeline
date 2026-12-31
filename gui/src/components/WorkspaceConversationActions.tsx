// Per-conversation lifecycle controls: a small actions menu on each row of a
// list, and the shared move dialog that the menu and the research panel's
// unfiled notice both open. ConversationMenuItems is the one action list for a
// conversation: rows show it in their ⋯ menu and on right-click, and the open
// conversation's menu and its tabs add it to their own items.

import { lazy, Suspense, useRef, useState } from "react";
import type {
  WorkbenchSession,
  Workspace,
} from "../lib/workbench/sessionTypes";
import { copyText } from "../lib/clipboard";
import { SHOW_IN_FOLDER } from "../lib/platform";
import IconButton from "../ui/IconButton";
import Dialog from "../ui/Dialog";
import { Menu, MenuGroups, MenuItem } from "../ui/Menu";
import { Icon } from "../ui/icons";
import Notice from "../ui/Notice";
import Button from "../ui/Button";
import Field from "../ui/Field";
import Select from "../ui/Select";

const DeliveredAutomationFiles = lazy(
  () => import("./DeliveredAutomationFiles"),
);

export interface ConversationActions {
  onRename: () => void;
  onGenerateTitle: () => void;
  onMove: () => void;
  /** Only unfiled conversations keep their own working folder. */
  onRevealFiles?: () => void;
  /** Saves the messages as a Markdown file the researcher names. */
  onExport?: () => void;
  /** An export is being saved, and only one runs at a time. */
  exporting?: boolean;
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
  onExport,
  exporting = false,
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
          onExport && (
            <MenuItem disabled={exporting} onSelect={onExport}>
              {exporting ? "Exporting…" : "Export…"}
            </MenuItem>
          ),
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
        <Icon name="more" />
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
  return (
    <Dialog
      open
      onClose={onClose}
      dismissible={!busy}
      inertBackground
      size="sm"
      title={`Move “${session.title}”`}
      description="The conversation takes the new project’s settings. Your messages move with it. Choose its document again afterwards."
      onSubmit={(event) => {
        event.preventDefault();
        if (targets.length) onMove(target || null);
      }}
      footer={
        <>
          <Button disabled={busy} onClick={onClose}>
            Cancel
          </Button>
          <Button
            type="submit"
            variant="primary"
            disabled={busy || !targets.length}
          >
            {busy ? "Moving…" : "Move"}
          </Button>
        </>
      }
    >
      {targets.length ? (
        <Field label="Destination">
          {(field) => (
            <Select
              id={field.id}
              labelledBy={field.labelId}
              value={target}
              onChange={setTarget}
              disabled={busy}
              className="w-full"
              options={targets.map((candidate) => ({
                value: candidate.id ?? "",
                label: candidate.name,
              }))}
            />
          )}
        </Field>
      ) : (
        <p className="text-ink-muted">
          Create a project before moving this conversation.
        </p>
      )}
      {error && (
        <Notice role="alert" tone="error" className="mt-3">
          {error}
        </Notice>
      )}
    </Dialog>
  );
}
