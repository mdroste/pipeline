/** Subscription allowances belong to accounts. Review counts use only
 * reported tokens from saved runs and are never estimates of plan spend. */
import { openChatgptUsage } from "../../lib/chatgptNotes";
import { runtimeClient } from "../../lib/workbench/runtimeClient";
import { reviewHistoryClient } from "../../lib/reviewHistoryClient";
import { router } from "../../lib/router";
import { formatTokens } from "../../lib/usageEstimate";
import Notice from "../../ui/Notice";
import Progress from "../../ui/Progress";
import { useSource } from "./data";
import { date, Row } from "./Rows";

const millis = (n: number) => (n < 1e12 ? n * 1000 : n);
function Meter({
  label,
  left,
  reset,
  observed,
}: {
  label: string;
  left: number;
  reset: number | null;
  observed?: number;
}) {
  const remaining = Math.min(100, Math.max(0, Math.round(left)));
  const expired = reset && millis(reset) <= Date.now();
  return (
    <div className="dash-meter">
      <div>
        <strong>{label}</strong>
        <span>{expired ? "Refresh needed" : remaining + "% left"}</span>
      </div>
      {!expired && (
        <Progress
          label={label + " remaining"}
          value={remaining}
          tone="neutral"
        />
      )}
      <span className="dash-meta">
        {[
          reset && !expired ? "Resets " + date(millis(reset)) : null,
          observed ? "As of " + date(millis(observed)) : null,
        ]
          .filter(Boolean)
          .join(" · ")}
      </span>
    </div>
  );
}
export default function Usage({
  revision,
  accountRevision,
}: {
  revision: number;
  /** Allowances refresh on their own, slower clock. */
  accountRevision: number;
}) {
  const gpt = useSource("gpt", accountRevision, () =>
    runtimeClient.accountState(),
  );
  const claude = useSource("claude", accountRevision, () =>
    runtimeClient.claudeRateLimits(),
  );
  const history = useSource("reviews", revision, () =>
    reviewHistoryClient.list(),
  );
  const reported =
    history.data?.filter((r) => r.input_tokens + r.output_tokens > 0) ?? [];
  const count = reported.reduce(
    (total, r) => total + r.input_tokens + r.output_tokens,
    0,
  );
  // OpenAI shows a plan's usage in ChatGPT and tells connected apps nothing.
  const onChatgpt = gpt.data?.status === "chatgpt";
  const limits = claude.data?.windows?.length
    ? claude.data.windows
    : claude.data
      ? [claude.data]
      : [];
  return (
    <>
      {onChatgpt && (
        <Row
          title="ChatGPT plan"
          meta="See usage in ChatGPT"
          onClick={openChatgptUsage}
        />
      )}
      {limits.map((l, i) =>
        l.usedPercent !== null &&
        !l.isUsingOverage &&
        l.status !== "rejected" ? (
          <Meter
            key={i}
            label={
              "Claude · " +
              ({ five_hour: "5 hr", seven_day: "Weekly" }[
                l.rateLimitType ?? ""
              ] ??
                l.rateLimitType?.replaceAll("_", " ") ??
                "Plan")
            }
            left={100 - l.usedPercent}
            reset={l.resetsAt}
            observed={l.observedAt}
          />
        ) : (
          <p key={i} className="dash-meta">
            Claude ·{" "}
            {l.isUsingOverage
              ? "Using extra usage"
              : l.status === "rejected"
                ? "Usage limit reached"
                : "Allowance unavailable"}
          </p>
        ),
      )}
      {!limits.length && (
        <Row
          title={claude.pending ? "Checking allowances…" : "Models"}
          meta={
            onChatgpt || gpt.pending
              ? "Claude · No allowance reported"
              : "ChatGPT and Claude · No allowance reported"
          }
          onClick={() =>
            void router.navigate({ page: "settings", section: "providers" })
          }
        />
      )}
      <Row
        title={
          reported.length ? formatTokens(count) + " tokens" : "Review usage"
        }
        meta={
          history.pending
            ? "Reading Review history…"
            : !reported.length
              ? "No reported usage"
              : reported.length +
                " of " +
                history.data?.length +
                " saved reviews reporting"
        }
        onClick={() => void router.navigate({ page: "history" })}
      />
      {[gpt, claude, history].some((r) => r.error) && (
        <Notice tone="error" variant="inline">
          Some usage reports could not be refreshed.
        </Notice>
      )}
    </>
  );
}
