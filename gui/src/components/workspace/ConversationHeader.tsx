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
  conversationItems,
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
  /** The open conversation's own actions, listed after its panes. */
  conversationItems: ReactNode;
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
          <Icon name="plus" />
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
          Assistant settings
        </MenuItem>
        <MenuItem onSelect={() => onPanel("outline")}>Outline</MenuItem>
        <MenuItem onSelect={() => onPanel("context")}>
          What the assistant sees
        </MenuItem>
        <MenuItem onSelect={() => onPanel("activity")}>Queue history</MenuItem>
        {conversationItems && <MenuSeparator />}
        {conversationItems}
      </WorkspaceMenu>
      {tabs}
    </header>
  );
}
