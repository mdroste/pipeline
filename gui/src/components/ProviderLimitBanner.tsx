import { connectionDescription, type ConnectionId } from "../lib/connections";
import { PROVIDER_LABELS } from "../lib/providers";
import type { ProviderLimitNotice } from "../lib/reviewRuntimeTypes";
import { isMac } from "../lib/platform";
import Banner from "../ui/Banner";
import Button from "../ui/Button";
import { BANNER_PRIORITY, useBannerTurn } from "./app/bannerSlot";

const accountName = (provider: string, connection?: ConnectionId | null) =>
  connection
    ? connectionDescription(connection).service
    : (PROVIDER_LABELS[provider as keyof typeof PROVIDER_LABELS] ?? provider);

/** A review hit a model account's usage limit; says what Pipeline did next. */
export default function ProviderLimitBanner({
  notices,
  onOpenSettings,
}: {
  notices: ProviderLimitNotice[];
  onOpenSettings: () => void;
}) {
  const blocking = [...notices]
    .reverse()
    .find(
      (notice) =>
        notice.status === "exhausted" ||
        notice.status === "fallback_failed" ||
        notice.status === "fallback_blocked",
    );
  const latest = blocking ?? notices[notices.length - 1];
  const shown = useBannerTurn(
    "provider-limit",
    latest
      ? {
          priority: blocking
            ? BANNER_PRIORITY.reviewBlocked
            : BANNER_PRIORITY.reviewFallback,
          label: "Model usage limit reached",
        }
      : null,
  );
  if (!latest || !shown) return null;
  const recovered = notices.filter(
    (notice) => notice.status === "recovered",
  ).length;
  const name = accountName(latest.provider, latest.connection);
  const fallback = latest.fallback_provider
    ? `${accountName(latest.fallback_provider, latest.fallback_connection)}${latest.fallback_model ? ` (${latest.fallback_model})` : ""}`
    : null;
  const summary = blocking
    ? latest.status === "fallback_blocked"
      ? `${name} reached its account usage limit. No backup call was attempted. ${latest.message}`
      : latest.status === "fallback_failed"
        ? `${name} reached its account usage limit, and ${fallback ?? "the backup provider"} also failed.`
        : `${name} reached its account usage limit. No backup provider is set.`
    : latest.status === "recovered"
      ? `${name} reached its account usage limit. Pipeline continued with ${fallback}.`
      : `${name} reached its account usage limit. Switching this call to ${fallback}.`;

  return (
    <Banner
      tone={blocking ? "danger" : "warning"}
      role="alert"
      title="Model usage limit reached."
      // On macOS the banner row drags the window; its button still clicks.
      data-tauri-drag-region={isMac ? "deep" : undefined}
      actions={
        <Button size="sm" onClick={onOpenSettings}>
          Backup provider settings
        </Button>
      }
    >
      {summary}
      {recovered > 1
        ? ` ${recovered} calls have used the backup provider.`
        : ""}
    </Banner>
  );
}
