// The open conversation's header: find another conversation, start a new
// one, its files, its menu, and its tabs. The tabs name the conversation on
// screen; a hidden heading names it for screen readers.
import type { ReactNode, RefObject } from "react";
import { appEvents } from "../../lib/appEvents";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { Icon } from "../../ui/icons";
import WorkspaceMenu from "../WorkspaceMenu";

export type ConversationPanel = "settings" | "outline" | "context" | "activity";

export default function ConversationHeader({
  title,
  inProject,
  disabled,
  hasConversation,
  onNewConversation,
  files,
  menuRef,
  onPanel,
  exporting,
  onExport,
  archived,
  onArchive,
  tabs,
}: {
  title: string;
  /** In a project the page's heading names the project, so this is an h2. */
  inProject: boolean;
  /** Another editor is open, so the conversation cannot change. */
  disabled: boolean;
  hasConversation: boolean;
  onNewConversation?: () => void;
  files: {
    id: string;
    open: boolean;
    available: boolean;
    onToggle: () => void;
  };
  menuRef: RefObject<HTMLButtonElement | null>;
  onPanel: (panel: ConversationPanel) => void;
  exporting: boolean;
  onExport: () => void;
  /** Whether the open conversation is archived; null with none open. */
  archived: boolean | null;
  onArchive: () => void;
  tabs: ReactNode;
}) {
  return (
    <header className="workspace-chat-header workspace-chat-header-tabs">
      <IconButton
        label="Find conversation"
        size="sm"
        tooltipSide="bottom"
        className="workspace-conversation-find"
        disabled={disabled}
        onClick={() => appEvents.emit("open-search", { kind: "Conversations" })}
      >
        <Icon name="search" />
      </IconButton>
      <span className="workspace-conversation-header-space" />
      <div className="sr-only">
        {inProject ? <h2>{title}</h2> : <h1>{title}</h1>}
      </div>
      {onNewConversation && (
        <Button
          variant="quiet"
          size="sm"
          className="workspace-conversation-new"
          aria-label="New conversation"
          disabled={disabled}
          onClick={onNewConversation}
        >
          <Icon name="plus" className="h-3.5 w-3.5" />
          <span>New</span>
        </Button>
      )}
      <IconButton
        label="Conversation files"
        size="sm"
        tooltipSide="bottom"
        aria-controls={files.open ? files.id : undefined}
        aria-expanded={files.open}
        disabled={!files.available}
        onClick={files.onToggle}
      >
        <Icon name="folder" />
      </IconButton>
      <WorkspaceMenu
        label="Conversation menu"
        triggerRef={menuRef}
        disabled={!hasConversation || disabled}
      >
        <MenuItem onSelect={() => onPanel("settings")}>
          Assistant settings…
        </MenuItem>
        <MenuItem onSelect={() => onPanel("outline")}>Outline</MenuItem>
        <MenuItem onSelect={() => onPanel("context")}>
          What the assistant sees
        </MenuItem>
        <MenuItem onSelect={() => onPanel("activity")}>
          Activity and queued messages
        </MenuItem>
        <MenuSeparator />
        <MenuItem disabled={exporting} onSelect={onExport}>
          {exporting ? "Exporting…" : "Export conversation"}
        </MenuItem>
        {archived !== null && (
          <MenuItem onSelect={onArchive}>
            {archived ? "Restore conversation" : "Archive conversation"}
          </MenuItem>
        )}
      </WorkspaceMenu>
      {tabs}
    </header>
  );
}
