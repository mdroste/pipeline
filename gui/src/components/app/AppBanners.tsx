import type { ProviderLimitNotice } from "../../lib/reviewRuntimeTypes";
import { router } from "../../lib/router";
import ProviderLimitBanner from "../ProviderLimitBanner";
import UpdateBanner from "../UpdateBanner";
import WorkspaceBackgroundTurnNotice from "../WorkspaceBackgroundTurnNotice";
import DropboxSyncNotice from "../sync/DropboxSyncNotice";
import CloseProtectionBanner from "./CloseProtectionBanner";

/**
 * Every app-wide banner, drawn in the one place above page content. Each asks
 * the banner slot for a turn, so at most one shows: the most urgent. The rest
 * wait under Notices in the Activity tray.
 */
export default function AppBanners({
  closeProtectionUnavailable,
  onDismissCloseProtection,
  confirmRestart,
  waitingConversation,
  onOpenWaitingConversation,
  providerLimitNotices,
}: {
  closeProtectionUnavailable: boolean;
  onDismissCloseProtection: () => void;
  confirmRestart: () => Promise<boolean>;
  /** Set while a conversation outside the open page waits for approval. */
  waitingConversation: { title: string | null } | null;
  onOpenWaitingConversation: () => void;
  /** Usage-limit notices for the review on screen, if any. */
  providerLimitNotices: ProviderLimitNotice[];
}) {
  return (
    <>
      {closeProtectionUnavailable && (
        <CloseProtectionBanner onDismiss={onDismissCloseProtection} />
      )}
      <DropboxSyncNotice />
      <UpdateBanner confirmRestart={confirmRestart} />
      {waitingConversation && (
        <WorkspaceBackgroundTurnNotice
          banner
          title={waitingConversation.title}
          waiting={1}
          onOpen={onOpenWaitingConversation}
        />
      )}
      {providerLimitNotices.length > 0 && (
        <ProviderLimitBanner
          notices={providerLimitNotices}
          onOpenSettings={() =>
            void router.navigate({
              page: "settings",
              section: "providers",
              targetId: "usage-limit-fallback",
            })
          }
        />
      )}
    </>
  );
}
