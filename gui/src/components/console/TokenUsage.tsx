import type { TokenTotals } from "../../lib/reviewRuntimeTypes";
import {
  freshInputTokens,
  usageDescription,
  fmtTokens,
} from "../../lib/consolePresentation";
import Tooltip from "../../ui/Tooltip";

/** Logical input split into fresh, cache-read, and cache-write tokens, with a
 *  proportional bar. Cache traffic is a subset of input, never additional. */
export default function TokenUsage({
  usage,
  label,
}: {
  usage: TokenTotals;
  label: string;
}) {
  const fresh = freshInputTokens(usage);
  const parts = [
    {
      name: "fresh",
      value: fresh,
      bar: "bg-ink-muted",
      text: "text-ink",
    },
    {
      name: "cache read",
      value: usage.cached,
      bar: "bg-ink",
      text: "text-ink",
    },
    {
      name: "cache write",
      value: usage.cacheWrite,
      bar: "bg-line-strong",
      text: "text-ink",
    },
  ].filter((part) => part.value > 0);
  const description = usageDescription(usage);
  return (
    <Tooltip label={description}>
      <div
        className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 tabular-nums"
        aria-label={description}
        tabIndex={0}
      >
        <span className="text-ink-muted">{label}</span>
        <span className="text-ink">
          <span className="font-medium">{fmtTokens(usage.input)}</span> input
        </span>
        {usage.input > 0 && (
          <span
            aria-hidden
            className="flex h-1.5 w-20 overflow-hidden rounded-full bg-line"
          >
            {parts.map((part) => (
              <span
                key={part.name}
                className={part.bar}
                style={{ width: `${(part.value / usage.input) * 100}%` }}
              />
            ))}
          </span>
        )}
        {parts.map((part) => (
          <span key={part.name} className={part.text}>
            {fmtTokens(part.value)} {part.name}
          </span>
        ))}
        <span className="text-ink">
          → <span className="font-medium">{fmtTokens(usage.output)}</span>{" "}
          output
        </span>
      </div>
    </Tooltip>
  );
}
