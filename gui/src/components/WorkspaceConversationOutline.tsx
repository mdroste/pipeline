import { useMemo, useState } from "react";
import SidebarPanel, { SidebarHeader } from "./SidebarPanel";
import WorkspaceIcon from "./WorkspaceIcon";
import Button from "../ui/Button";
import EmptyState from "../ui/EmptyState";
import IconButton from "../ui/IconButton";
import Select from "../ui/Select";
import usePersistentPanelWidth from "../hooks/usePersistentPanelWidth";

export interface ConversationEntry {
  id: string;
  text: string;
  role: string;
}
const PAGE_SIZE = 100;
const MESSAGE_TYPES = [
  { value: "all", label: "Prompts and responses" },
  { value: "You", label: "Prompts only" },
  { value: "assistant", label: "Responses only" },
];

export default function WorkspaceConversationOutline({
  entries,
  selectedId,
  onJump,
  onClose,
  embedded = false,
  hideHeader = false,
  onOlder,
  loadingOlder = false,
}: {
  entries: ConversationEntry[];
  selectedId: string | null;
  onJump: (id: string) => void;
  onClose: () => void;
  embedded?: boolean;
  hideHeader?: boolean;
  onOlder?: () => void;
  loadingOlder?: boolean;
}) {
  const [width, setWidth] = usePersistentPanelWidth(
    "pipeline.workspace.outlineWidth",
    288,
    240,
    440,
  );
  const [query, setQuery] = useState("");
  const [role, setRole] = useState("all");
  const [page, setPage] = useState(0);
  const matches = useMemo(
    () =>
      entries
        .map((entry, index) => ({ ...entry, number: index + 1 }))
        .filter(
          (entry) =>
            (role === "all" ||
              (role === "assistant"
                ? entry.role !== "You"
                : entry.role === role)) &&
            entry.text
              .toLocaleLowerCase()
              .includes(query.trim().toLocaleLowerCase()),
        ),
    [entries, query, role],
  );
  const lastPage = Math.max(0, Math.ceil(matches.length / PAGE_SIZE) - 1);
  const currentPage = Math.min(page, lastPage);
  return (
    <SidebarPanel
      fill={embedded}
      aria-label="Conversation outline"
      side="right"
      width={width}
      defaultWidth={288}
      min={240}
      max={440}
      onResize={setWidth}
      resizeLabel="Resize conversation outline"
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.stopPropagation();
          onClose();
        }
      }}
    >
      {!hideHeader && (
        <SidebarHeader
          title="Outline"
          actions={
            <IconButton
              label="Close conversation outline"
              size="sm"
              onClick={onClose}
            >
              <WorkspaceIcon name="close" />
            </IconButton>
          }
        />
      )}
      <div className="space-y-2 px-5 py-4">
        <input
          autoFocus
          type="search"
          aria-label="Search prompts and responses"
          placeholder="Find a prompt or response…"
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            setPage(0);
          }}
          className="ui-input w-full"
        />
        <Select
          label="Outline message type"
          value={role}
          onChange={(next) => {
            setRole(next);
            setPage(0);
          }}
          className="w-full"
          options={MESSAGE_TYPES}
        />
        <p role="status" className="text-ui-meta text-ink-muted">
          {matches.length} {matches.length === 1 ? "message" : "messages"}
          {query ? " found" : ""}
          {onOlder ? " in loaded history" : ""}
        </p>
        {onOlder && (
          <Button size="sm" disabled={loadingOlder} onClick={onOlder}>
            {loadingOlder
              ? "Searching older messages…"
              : "Search older messages"}
          </Button>
        )}
      </div>
      <nav
        aria-label="Prompts and responses"
        className="min-h-0 flex-1 overflow-auto px-3 pb-4"
      >
        {matches
          .slice(currentPage * PAGE_SIZE, (currentPage + 1) * PAGE_SIZE)
          .map((entry) => (
            <button
              type="button"
              key={entry.id}
              aria-current={selectedId === entry.id ? "location" : undefined}
              title={entry.text.slice(0, 400)}
              onClick={() => onJump(entry.id)}
              className={`mb-1 block w-full rounded-lg px-2 py-3 text-left transition-colors hover:bg-sunken ${selectedId === entry.id ? "bg-sunken" : ""}`}
            >
              <span className="mb-1 block ui-section-label">
                {entry.number} · {entry.role === "You" ? "Prompt" : "Response"}
              </span>
              <span className="line-clamp-2 break-words text-xs">
                {entry.text.replace(/\s+/g, " ").slice(0, 220)}
              </span>
            </button>
          ))}
        {!matches.length && (
          <div className="p-2">
            {query || role !== "all" ? (
              <EmptyState
                compact
                title={
                  onOlder ? "No matches in loaded history." : "No matches."
                }
                action={
                  <Button
                    size="sm"
                    onClick={() => {
                      setQuery("");
                      setRole("all");
                      setPage(0);
                    }}
                  >
                    Clear filters
                  </Button>
                }
              />
            ) : (
              <EmptyState
                compact
                title={
                  onOlder
                    ? "No messages in loaded history."
                    : "No messages yet."
                }
              />
            )}
          </div>
        )}
      </nav>
      {lastPage > 0 && (
        <div className="flex items-center justify-between border-t p-3 text-xs">
          <Button
            size="sm"
            disabled={currentPage === 0}
            onClick={() => setPage(currentPage - 1)}
          >
            Previous
          </Button>
          <span>
            {currentPage + 1} / {lastPage + 1}
          </span>
          <Button
            size="sm"
            disabled={currentPage === lastPage}
            onClick={() => setPage(currentPage + 1)}
          >
            Next
          </Button>
        </div>
      )}
    </SidebarPanel>
  );
}
