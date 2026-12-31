import {
  dismissIncomingSyncNotice,
  useDropboxSyncBackground,
} from "../../hooks/useDropboxSync";
import { plural } from "../../lib/format";
import { router } from "../../lib/router";
import Banner from "../../ui/Banner";
import Button from "../../ui/Button";
import { BANNER_PRIORITY, useBannerTurn } from "../app/bannerSlot";

/** The app-wide banner for Dropbox sync problems and incoming changes. */
export default function DropboxSyncNotice() {
  const { status, error, incoming } = useDropboxSyncBackground();
  const synced = status?.config?.enabled ? status : null;
  // Routine catching up (`status.progress`) is not a problem; only errors,
  // conflicts and records that couldn't sync raise this notice.
  const needsAttention =
    !!synced &&
    (!!error || synced.conflictCount > 0 || synced.pending.length > 0);
  const shown = useBannerTurn(
    "dropbox-sync",
    needsAttention
      ? {
          priority: BANNER_PRIORITY.syncProblem,
          label: "Dropbox sync needs attention",
        }
      : synced && incoming
        ? {
            priority: BANNER_PRIORITY.syncIncoming,
            label: "Changes received from another computer",
          }
        : null,
  );
  if (!synced || !shown) return null;
  return (
    <Banner
      tone={needsAttention ? "warning" : "neutral"}
      onDismiss={needsAttention ? undefined : dismissIncomingSyncNotice}
      dismissLabel="Dismiss incoming sync notice"
      actions={
        <Button
          size="sm"
          onClick={() =>
            void router.navigate({
              page: "settings",
              section: "storage",
              targetId: "dropbox-sync",
            })
          }
        >
          Review sync
        </Button>
      }
    >
      {needsAttention
        ? `Dropbox sync needs attention${synced.conflictCount ? ` · ${plural(synced.conflictCount, "conflict")}` : ""}. Local work is kept.`
        : "Changes received from another computer. Reopen the project to load its latest state."}
    </Banner>
  );
}
