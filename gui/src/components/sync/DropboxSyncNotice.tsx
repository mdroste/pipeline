import {
  dismissIncomingSyncNotice,
  useDropboxSyncBackground,
} from "../../hooks/useDropboxSync";
import { router } from "../../lib/router";

export default function DropboxSyncNotice() {
  const { status, error, incoming } = useDropboxSyncBackground();
  if (!status?.config?.enabled) return null;
  const needsAttention =
    !!error || status.conflictCount > 0 || status.pending.length > 0;
  if (!needsAttention && !incoming) return null;
  return (
    <div
      role="status"
      className="flex shrink-0 items-center gap-3 border-b border-line bg-surface px-4 py-2 text-xs"
    >
      <span className="min-w-0 flex-1">
        {needsAttention
          ? `Dropbox sync needs attention${status.conflictCount ? ` · ${status.conflictCount} conflict${status.conflictCount === 1 ? "" : "s"}` : ""}. Local work is kept.`
          : "Changes received from another computer. Reopen the project to load its latest state."}
      </span>
      <button
        type="button"
        className="shrink-0 underline"
        onClick={() =>
          void router.navigate({
            page: "settings",
            section: "storage",
            targetId: "dropbox-sync",
          })
        }
      >
        Review sync
      </button>
      {!needsAttention && (
        <button
          type="button"
          aria-label="Dismiss incoming sync notice"
          onClick={dismissIncomingSyncNotice}
        >
          Dismiss
        </button>
      )}
    </div>
  );
}
