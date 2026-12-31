// The open conversation's messages as a list to search and jump from. The
// side pane it opens in has the title and the close button.
import { useMemo, useState } from "react";
import Button from "../ui/Button";
import EmptyState from "../ui/EmptyState";
import Select from "../ui/Select";
import TextField from "../ui/TextField";

export interface ConversationEntry {
  id: string;
  text: string;
  /** Who wrote it, as the transcript names them. */
  role: string;
}
const PAGE_SIZE = 100;
const MESSAGE_TYPES = [
  { value: "all", label: "All messages" },
  { value: "You", label: "Yours" },
  { value: "assistant", label: "Answers" },
];

export default function WorkspaceConversationOutline({
  entries,
  selectedId,
  onJump,
  onClose,
  onOlder,
  loadingOlder = false,
}: {
  entries: ConversationEntry[];
  selectedId: string | null;
  onJump: (id: string) => void;
  onClose: () => void;
  onOlder?: () => void;
  loadingOlder?: boolean;
}) {
  const [query, setQuery] = useState("");
  const [role, setRole] = useState("all");
  const [page, setPage] = useState(0);
  const matches = useMemo(
    () =>
      entries.filter(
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
  const found =
    query.trim() && matches.length ? `${matches.length} found` : null;
  return (
    <aside
      aria-label="Conversation outline"
      className="flex min-h-0 min-w-0 flex-1 flex-col"
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.stopPropagation();
          onClose();
        }
      }}
    >
      <div className="space-y-2 px-5 py-4">
        <TextField
          autoFocus
          type="search"
          label="Search messages"
          hideLabel
          placeholder="Search messages…"
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            setPage(0);
          }}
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
        <p
          role="status"
          className={found ? "text-ui-meta text-ink-muted" : "sr-only"}
        >
          {found}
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
        aria-label="Messages"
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
              className="ui-row block w-full px-2 py-3 text-left"
            >
              <span className="mb-0.5 block text-ui-meta text-ink-muted">
                {entry.role}
              </span>
              <span className="line-clamp-2 break-words text-ui-meta">
                {entry.text.replace(/\s+/g, " ").slice(0, 220)}
              </span>
            </button>
          ))}
        {!matches.length && (
          <div className="p-2">
            {query || role !== "all" ? (
              <EmptyState
                compact
                title="No matches."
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
        <div className="flex items-center justify-between border-t p-3 text-ui-meta">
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
    </aside>
  );
}
