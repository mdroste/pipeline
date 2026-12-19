import type { ProviderLimitNotice } from "../lib/reviewRuntimeTypes";
import { isMac } from "../lib/platform";
import Banner from "../ui/Banner";
import Button from "../ui/Button";
import { BANNER_PRIORITY, useBannerTurn } from "./app/bannerSlot";

function providerName(provider: string | null): string {
  if (!provider) return "fallback provider";
  if (provider === "claude") return "Claude";
  if (provider === "codex") return "ChatGPT";
  if (provider === "antigravity") return "Antigravity";
  if (provider === "local") return "Local";
  return provider;
}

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
  const fallback = latest.fallback_provider
    ? `${providerName(latest.fallback_provider)}${latest.fallback_model ? ` (${latest.fallback_model})` : ""}`
    : null;
  const summary = blocking
    ? latest.status === "fallback_blocked"
      ? `${providerName(latest.provider)} reached its account usage limit. No backup call was attempted. ${latest.message}`
      : latest.status === "fallback_failed"
        ? `${providerName(latest.provider)} reached its account usage limit, and ${fallback ?? "the fallback"} also failed.`
        : `${providerName(latest.provider)} reached its account usage limit. No backup provider is set.`
    : latest.status === "recovered"
      ? `${providerName(latest.provider)} reached its account usage limit. Pipeline continued with ${fallback}.`
      : `${providerName(latest.provider)} reached its account usage limit. Switching this call to ${fallback}.`;

  return (
    <Banner
      tone={blocking ? "danger" : "warning"}
      role="alert"
      title="Model usage limit reached."
      // On macOS the banner row drags the window; its button still clicks.
      data-tauri-drag-region={isMac ? "deep" : undefined}
      actions={
        <Button size="sm" onClick={onOpenSettings}>
          Fallback settings
        </Button>
      }
    >
      {summary}
      {recovered > 1 ? ` ${recovered} calls have used the fallback.` : ""}
    </Banner>
  );
}
