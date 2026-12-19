import Banner from "../../ui/Banner";
import ReportIssueLink from "../ReportIssueLink";
import { BANNER_PRIORITY, useBannerTurn } from "./bannerSlot";

/** Shown when the window's quit warning for unsaved work could not be set up. */
export default function CloseProtectionBanner({
  onDismiss,
}: {
  onDismiss: () => void;
}) {
  const shown = useBannerTurn("close-protection", {
    priority: BANNER_PRIORITY.closeProtection,
    label: "Unsaved changes aren't protected when you quit",
  });
  if (!shown) return null;
  return (
    <Banner tone="warning" role="alert" onDismiss={onDismiss}>
      Pipeline cannot warn you about unsaved changes when you quit. Save your
      review designs and settings first.
      <ReportIssueLink />
    </Banner>
  );
}
